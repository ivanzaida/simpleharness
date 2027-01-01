mod deciding;
pub mod event;
pub mod lane;
mod rows;
pub mod thinking;

use std::collections::{BTreeMap, HashMap};
use std::mem;
use std::sync::Arc;

use serde_json::Value;
use simpleharness_link::approval::{Decision, Need};
use simpleharness_link::chat::{Begun, Entry, Next, Picture, Question, Reply};
use simpleharness_link::commands::Command;
use simpleharness_link::mail::{Mail, NotRead};
use simpleharness_link::scripts::{ScriptEnded, ScriptNews};
use simpleharness_link::task::Task;
use simpleharness_link::told;
use simpleharness_link::turn::ToolAnswer;
use simpleharness_link::woken::Untold;
use simpleharness_ui::explained::Explained;

use crate::chat::approval::can_be_compared;
use crate::story::context::Contexts;
use crate::story::helpers::{Helping, Order};
use crate::story::lines::deciding::Deciding;
use crate::story::lines::event::{Event, News};
use crate::story::lines::lane::Lane;
use crate::story::lines::thinking::Activity;
use crate::story::steps::mail::Reader;
use crate::story::{
  Asked, AtWork, CompactsEnd, Does, Key, Line, Lost, OfTask, OwnMessage, Says, Showed, Told, Word, woken,
};

#[derive(Default)]
pub struct SoFar {
  last: u64,
  /// When some of it is taken back, the rest is read once more.
  events: Vec<Event>,
  chat: Chat,
  tasks: Vec<Task>,
  untold: Vec<Untold>,
  not_read_there: Vec<NotRead>,
  untold_lines: Vec<Arc<Line>>,
  lost: Option<Lost>,
  told: Told,
}

#[derive(Default)]
struct Chat {
  thinking: thinking::Activity,
  lane: Lane,
  helpers: BTreeMap<u32, Helping>,
  scripts: BTreeMap<u64, Running>,
  finished_commands: HashMap<u64, ScriptPlace>,
  asked: BTreeMap<u64, Arc<Asked>>,
  deciding: Option<Deciding>,
  contexts: Contexts,
  commands: HashMap<u32, Word>,
  has_new_command: bool,
}

impl SoFar {
  pub fn sending(&mut self, since: Option<u64>) {
    self.chat.thinking.sending(since);
    self.tell_what_it_does();
  }

  pub fn take(&mut self, next: Next) {
    match next {
      Next::Entries(entries) => self.add_all(entries),
      Next::Waiting { entries, untold, .. } => {
        self.add_all(entries);
        self.untold(untold);
      }
      Next::Back(to) => self.go_back(to),
    }
    // It can be known before the call that has written it.
    if !self.not_read_there.is_empty() {
      self.chat.mail_waits(&self.untold, &self.not_read_there);
    }
    self.tell();
  }

  fn add_all(&mut self, entries: Vec<Entry>) {
    for entry in entries {
      self.add(entry);
    }
  }

  fn untold(&mut self, untold: Vec<Untold>) {
    self.untold_lines = woken::keep(&self.untold_lines, woken::lines(&untold, |of| self.chat.words_of(of)));
    self.untold = untold;
    self.chat.mail_waits(&self.untold, &self.not_read_there);
  }

  pub fn is_not_read_there(&mut self, all: Vec<NotRead>) -> bool {
    let is_new = self.not_read_there != all;
    if is_new {
      self.not_read_there = all;
      self.chat.mail_waits(&self.untold, &self.not_read_there);
      self.tell();
    }
    is_new
  }

  pub fn tasks(&mut self, tasks: &[Task]) {
    for run in tasks
      .iter()
      .filter_map(|task| task.who.script.as_ref().map(|script| script.run))
    {
      if let Some(place) = self.chat.finished_commands.remove(&run) {
        let mut running = Running::from_history(run, &self.events);
        running.place = place;
        self.chat.scripts.insert(run, running);
      }
    }
    self.tasks = tasks.to_vec();
    self.chat.runs(&self.tasks);
    self.tell();
  }

  pub fn breaks_off(&mut self, at: Option<u64>) {
    self.is_lost(at.map(|at| Lost::BrokeOff { at }));
  }

  pub fn is_out_of_reach(&mut self, at: u64) {
    self.is_lost(Some(Lost::OutOfReach { at }));
  }

  fn is_lost(&mut self, lost: Option<Lost>) {
    self.lost = lost;
    if self.lost.is_some() {
      self.chat.thinking.sending(None);
    }
    self.chat.thinking.is_lost(lost, &mut self.chat.lane);
    self.chat.lane.is_lost(lost);
    for helping in self.chat.helpers.values_mut() {
      helping.is_lost(lost);
    }
    if !matches!(lost, Some(Lost::BrokeOff { .. })) {
      let all = self.chat.scripts.values_mut();
      for running in all.filter(|running| running.run.end.is_none()) {
        running.steps.is_lost(lost);
      }
    }
    self.tell();
  }

  pub fn last(&self) -> u64 {
    self.last
  }

  pub fn told(&self) -> Told {
    self.told.clone()
  }

  fn add(&mut self, entry: Entry) {
    let Some(mut event) = Event::from(entry).behind(self.last) else {
      return;
    };
    self.last = event.number;
    self.chat.lighten(&mut event);
    self.chat.take(&event);
    self.events.push(event);
  }

  fn go_back(&mut self, to: u64) {
    let kept = self.events.partition_point(|event| event.number <= to);
    let cut = self.events.drain(kept..).next();
    self.events.extend(cut.and_then(|event| event.up_to(to)));
    let mut chat = Chat::default();
    for event in &self.events {
      chat.take(event);
    }
    chat.runs(&self.tasks);
    chat.mail_waits(&self.untold, &self.not_read_there);
    chat.thinking.sending(self.chat.thinking.pending);
    chat.remember(&self.chat);
    self.chat = chat;
    self.last = self.last.min(to);
  }

  fn tell_what_it_does(&mut self) {
    let (chat, told) = (&self.chat, &mut self.told);
    let is_asked = chat.asked.values().any(|asked| asked.in_chat());
    told.thinking = chat.thinking.thought().filter(|_| self.lost.is_none());
    told.held = chat.lane.held(!chat.asked.is_empty());
    told.work = work(&chat.thinking, &chat.lane, is_asked, told.work.as_ref());
  }

  fn tell(&mut self) {
    if mem::take(&mut self.chat.has_new_command) {
      self.chat.runs(&self.tasks);
    }
    let (chat, told) = (&mut self.chat, &mut self.told);
    chat.scripts.retain(|run, running| {
      running.steps.settle(|_| None);
      running.run.steps = running.steps.lines_with_running();
      match &running.place {
        ScriptPlace::InCall(called) => {
          let lane = match called.helper {
            Some(helper) => chat.helpers.get_mut(&helper).map(|h| &mut h.lane),
            None => Some(&mut chat.lane),
          };
          if let Some(lane) = lane {
            lane.update_called(&called.id, &running.run);
          }
        }
        ScriptPlace::InChat(place) => chat.lane.update_script(*place, &running.run),
      }
      if running.run.end.is_none() || running.steps.has_tasks() {
        return true;
      }
      // A late task can recover its steps from the events we already keep for undo.
      if running.has_command {
        chat.finished_commands.insert(*run, running.place.clone());
      }
      false
    });
    let (thinking, asked) = (&chat.thinking, &chat.asked);
    let is_asked = asked.values().any(|asked| asked.in_chat());
    chat
      .lane
      .settle(|lane| at_work(thinking, lane, is_asked).map(|(_, does, _)| does));
    let lines = chat.lane.lines();
    match self.untold_lines.is_empty() {
      true => told.lines = lines.clone(),
      false => {
        let (lines, plan) = lines.split_at(lines.len() - usize::from(chat.lane.ends_with_the_plan()));
        keep(
          &mut told.lines,
          lines.iter().chain(&self.untold_lines).chain(plan).cloned().collect(),
        );
      }
    }
    let mail = match self.lost {
      Some(Lost::BrokeOff { .. }) => Vec::new(),
      Some(Lost::OutOfReach { .. }) | None => woken::keep(&told.mail, woken::queued(&self.untold)),
    };
    keep(&mut told.mail, mail);
    let asked = &chat.asked;
    let is_asked = |helper: u32| asked.values().any(|asked| asked.who.helper == Some(helper));
    let helpers = chat.helpers.iter_mut();
    let helpers: Vec<_> = helpers
      .map(|(helper, helping)| helping.told(is_asked(*helper)))
      .collect();
    keep(&mut told.helpers, helpers);
    keep(&mut told.asked, chat.asked.values().cloned().collect());
    let decided = chat.deciding.as_ref().map(|deciding| &deciding.decided);
    if told.decided.as_deref() != decided {
      told.decided = decided.cloned().map(Arc::new);
    }
    told.turn = chat.lane.turn();
    let context = chat.contexts.told();
    if told.context != context {
      told.context = context;
    }
    let answers = chat.lane.by();
    if told.answers.as_deref() != answers {
      told.answers = answers.cloned().map(Arc::new);
    }
    self.tell_what_it_does();
  }
}

pub fn at_work(does: &Activity, lane: &Lane, is_asked: bool) -> Option<(u64, Does, u64)> {
  // Other steps can go on while one waits for its answer.
  let does_now = does.does().filter(|_| !is_asked);
  does_now.or_else(|| {
    let (turn, waits, since) = does.runs()?;
    let is_silent = lane.is_silent_after_steps().filter(|_| !is_asked);
    let says = is_silent.or_else(|| (!lane.running().is_empty()).then_some(waits))?;
    Some((turn, says, since))
  })
}

pub fn work(does: &Activity, lane: &Lane, is_asked: bool, before: Option<&Arc<AtWork>>) -> Option<Arc<AtWork>> {
  let wrote = does.wrote();
  let (turn, does, since) = at_work(does, lane, is_asked)?;
  let ((behind, made), agent) = match turn {
    0 => Default::default(),
    _ => (lane.made(), lane.by().map(|by| by.agent.as_str().into())),
  };
  let work = AtWork {
    turn,
    behind,
    agent,
    does,
    since,
    wrote,
    made,
    running: lane.running().into(),
  };
  Some(match before {
    Some(before) if **before == work => before.clone(),
    _ => Arc::new(work),
  })
}

fn keep<T>(told: &mut Arc<[Arc<T>]>, now: Vec<Arc<T>>) {
  let is_same = told.len() == now.len() && told.iter().zip(&now).all(|(old, new)| Arc::ptr_eq(old, new));
  if !is_same {
    *told = now.into();
  }
}

impl Chat {
  fn lane(&mut self, helper: Option<u32>) -> Option<&mut Lane> {
    match helper {
      None => Some(&mut self.lane),
      Some(helper) => self.helpers.get_mut(&helper).map(|helping| &mut helping.lane),
    }
  }

  fn words_of(&self, of: &OfTask) -> Option<Explained> {
    let lane = match of.helper {
      None => &self.lane,
      Some(helper) => &self.helpers.get(&helper)?.lane,
    };
    lane.words_of(&of.call, of.begun, &of.command)
  }

  /// The text of a file that was read is shown nowhere, and there can be hundreds of them.
  fn lighten(&mut self, event: &mut Event) {
    if let News::CameBack { id, back } = &mut event.news
      && !back.answer.failed
      && self.lane(event.helper).is_some_and(|lane| lane.is_reading(id))
    {
      back.answer = Arc::new(ToolAnswer::ok(""));
    }
  }

  fn take(&mut self, event: &Event) {
    let (number, at, helper) = (event.number, event.at, event.helper);
    if helper.is_none() {
      self.thinking.take(event, Some(&mut self.lane));
      match &event.news {
        News::TakenBack(bytes) => self.contexts.takes_back(*bytes),
        _ => self.contexts.grows(event.bytes()),
      }
    }
    // An answer does not say itself to whose question it is.
    let of = match &event.news {
      News::Answered { question, .. } | News::Withdrawn(question) => {
        self.asked.get(question).and_then(|asked| asked.who.helper)
      }
      _ => helper,
    };
    if let Some(helping) = of.and_then(|helper| self.helpers.get_mut(&helper)) {
      helping.activity.take(event, None);
    }
    if let News::Woken { mail, .. } = &event.news {
      mail.iter().for_each(|mail| self.has_mail(mail));
    }
    if let News::Read { mail, .. } = &event.news {
      mail.iter().for_each(|mail| self.lane.is_read(mail));
    }
    if let Some(deciding) = &mut self.deciding {
      deciding.hears(event);
    }
    match &event.news {
      News::Begun(by, _) => self.begins(number, at, by),
      News::Handed {
        by,
        name,
        task,
        call,
        terms,
      } => {
        let message = helper.and_then(|helper| self.lane.message_it_begins_with(call, helper, terms.message));
        let order = Order {
          by,
          name,
          task,
          call,
          terms,
          is_message: message.is_some(),
        };
        self.hands(helper, number, at, &order);
        if let Some(message) = message {
          self.lane.is_read_at(message);
        }
      }
      News::Stage(stage) => self.helps(helper, |helping| helping.is_at(*stage, at)),
      News::StoppedBy(stopper) => self.helps(helper, |helping| helping.stopped_by(*stopper)),
      News::Asked(asked) => {
        self.asked.insert(number, asked.clone());
        if let Some(running) = asked.who.script.as_ref().and_then(|s| self.scripts.get_mut(&s.run)) {
          running.steps.asks(asked, at);
        } else if let Some(lane) = self.lane(helper) {
          lane.asks(asked, at);
        }
      }
      News::Answered { question, reply } => self.answered(*question, at, Some(reply)),
      News::Withdrawn(question) => self.answered(*question, at, None),
      _ => {}
    }
    if let News::Changed { call, files } = &event.news
      && let Some(run) = files
        .first()
        .and_then(|file| file.who.script.as_ref())
        .and_then(|s| self.scripts.get_mut(&s.run))
    {
      run.steps.changed(number, call, files);
      return;
    }
    let Some(lane) = self.lane(helper) else {
      return;
    };
    match &event.news {
      News::Runs {
        script,
        file,
        text,
        called,
      } => {
        let run = crate::story::Run {
          script: script.clone(),
          text: text.clone(),
          began: None,
          end: None,
          steps: Arc::default(),
        };
        let place = match called {
          Some(called) => ScriptPlace::InCall(called.clone()),
          None => {
            let command = Command::Script {
              name: script.name.clone(),
              file: file.clone(),
            };
            let says = Says::You {
              text: text.clone(),
              pictures: Arc::default(),
              at,
              is_meanwhile: false,
              was_planned: false,
              command: Some(command),
              device: None,
            };
            ScriptPlace::InChat(lane.started(says, run.clone()))
          }
        };
        self.scripts.insert(
          number,
          Running {
            place,
            run,
            steps: Lane::default(),
            has_command: false,
          },
        );
      }
      News::OfScript { run, what, pictures } => {
        if let Some(running) = self.scripts.get_mut(run) {
          self.has_new_command |= running.hears(&mut self.lane, number, at, what, pictures);
        }
      }
      News::SentBy(script, text) => lane.said(
        number,
        Says::FromScript {
          script: script.clone(),
          showed: Showed::Sent(text.clone()),
          is_named: true,
        },
      ),
      News::Said {
        text,
        pictures,
        planned_by,
        was_planned,
        is_meanwhile,
        command,
        device,
      } => {
        let says = match planned_by.clone() {
          None => Says::You {
            text: text.clone(),
            pictures: pictures.clone(),
            at,
            is_meanwhile: *is_meanwhile,
            was_planned: *was_planned,
            command: command.clone(),
            device: device.clone(),
          },
          Some(by) => Says::OwnMessage(OwnMessage {
            text: text.as_str().into(),
            by,
            at_in_ms: at,
            is_meanwhile: *is_meanwhile,
          }),
        };
        match is_meanwhile {
          true => lane.said_meanwhile(number, says),
          false => lane.said(number, says),
        }
      }
      News::Read { texts, .. } => {
        lane.goes_on();
        lane.says(number, Key::Entry(number), Says::Written(texts.clone()));
      }
      News::Woken { woken: None, .. } => lane.goes_on(),
      News::Woken {
        woken: Some(woken),
        is_meanwhile,
        ..
      } => {
        let says = Says::Woken(woken.with_words(|of| self.words_of(of)));
        let Some(lane) = self.lane(helper) else { return };
        match is_meanwhile {
          true if helper.is_some() => {
            lane.goes_on();
            lane.says(number, Key::Entry(number), says);
          }
          true => lane.said_meanwhile(number, says),
          false => lane.said(number, says),
        }
      }
      News::Thought(_) => lane.goes_on(),
      News::Text(text) => {
        lane.goes_on();
        lane.text(event.first(), text);
      }
      News::TakenBack(bytes) => {
        lane.goes_on();
        lane.takes_back(*bytes);
      }
      News::Called(called) => {
        lane.goes_on();
        self.has_new_command |= called.tool == "run_command";
        let aims = aim(&called.arguments, "task");
        let aims = aims.and_then(|task| self.commands.get(&task).cloned());
        let to = aim(&called.arguments, "helper").and_then(|to| self.helpers.get(&to));
        let to = to.map(|to| Reader::of(to.now()));
        if let Some(lane) = self.lane(helper) {
          lane.calls(number, at, called, aims, to);
        }
      }
      News::CameBack { id, back } => {
        lane.goes_on();
        let goes_on = lane.came_back(number, id, at, back.clone());
        self.commands.extend(goes_on);
      }
      News::Holds(holds) => {
        lane.goes_on();
        if helper.is_none() {
          self.contexts.holds(*holds);
        }
      }
      News::Fits(fits) => {
        lane.goes_on();
        if helper.is_none() {
          self.contexts.fits(*fits);
        }
      }
      News::Quiet => lane.goes_on(),
      News::Silent(unanswered) => lane.waits(number, Says::Unanswered(*unanswered)),
      News::SumsUp => lane.waits(number, Says::SumsUp { since: at }),
      News::SummedUp => {
        lane.goes_on();
        lane.has_summed_up(number);
      }
      News::Compacts {
        by,
        keep,
        was_planned,
        alone,
      } => lane.compacts(number, at, by, keep, *was_planned, *alone),
      News::Compacted(end) => {
        lane.compacted(at, end);
        if let CompactsEnd::Memory { memory, .. } = end {
          self.contexts.begin_anew(memory);
        }
      }
      News::Checked(checked) => lane.checked(number, checked),
      News::Ended(how) => match helper.and_then(|helper| self.helpers.get_mut(&helper)) {
        Some(helping) => {
          helping.ends(number, at, how);
          self.lane.hands(helping.now());
        }
        None => self.lane.ends(number, at, how, true),
      },
      News::Changed { call, files } => {
        lane.changed(number, call, files);
        if let Some(helping) = helper.and_then(|helper| self.helpers.get_mut(&helper)) {
          helping.changed(files);
          self.lane.hands(helping.now());
        }
      }
      News::Program { call, name, became } => lane.programs(number, call, |programs| programs.add(name, *became)),
      News::GoesOnFrom { chat, title } => {
        let (chat, title) = (*chat, title.clone());
        lane.says(number, Key::Entry(number), Says::GoesOnFrom { chat, title });
      }
      News::Begun(..) | News::Handed { .. } | News::Stage(_) | News::StoppedBy(_) => {}
      News::Asked(_) | News::Answered { .. } | News::Withdrawn(_) => {}
    }
  }

  fn has_mail(&mut self, mail: &Mail) {
    if let Some(why) = &mail.unread {
      self.lane.is_unread(mail, why);
    } else if let Some(helper) = mail.from.helper() {
      self.lane.is_asked_by(helper);
    }
  }

  fn mail_waits(&mut self, untold: &[Untold], there: &[NotRead]) {
    let mail = || untold.iter().filter_map(|untold| untold.of.mail());
    for mail in mail().filter(|mail| mail.unread.is_some()) {
      self.has_mail(mail);
    }
    let to_helpers = mail().filter(|mail| mail.unread.is_none() && mail.to.helper().is_some());
    let to_helpers = to_helpers.map(|mail| self.lane.call_that_wrote(&mail.written_by, mail.at, mail.entry));
    let there = there
      .iter()
      .map(|mail| self.lane.call_that_wrote(&mail.written_by, mail.at, None));
    let places = to_helpers.chain(there).flatten().collect();
    self.lane.is_not_read_yet(places);
  }

  fn helps(&mut self, helper: Option<u32>, does: impl FnOnce(&mut Helping)) {
    if let Some(helping) = helper.and_then(|helper| self.helpers.get_mut(&helper)) {
      does(helping);
      self.lane.hands(helping.now());
    }
  }

  fn begins(&mut self, number: u64, at: u64, by: &Begun) {
    self.contexts.begins(by);
    self.lane.begins(number, by, at);
    if !self.lane.goes_on_after_check() {
      self.lane.answers(number, Key::Entry(number), by);
    }
  }

  fn hands(&mut self, helper: Option<u32>, number: u64, at: u64, order: &Order<'_>) {
    if let Some(helper) = helper {
      let works_for = order.terms.works_for.as_ref().or(self.lane.by());
      let works_for = works_for.map(|by| by.agent.clone()).unwrap_or_default();
      let helping = self
        .helpers
        .entry(helper)
        .or_insert_with(|| Helping::new(helper, order.by));
      helping.begins(number, at, order, works_for);
      self.lane.hands(helping.now());
    }
  }

  fn answered(&mut self, question: u64, at: u64, reply: Option<&Arc<Reply>>) {
    let Some(asked) = self.asked.remove(&question) else {
      return;
    };
    if can_be_compared(&asked.question) {
      self.deciding = Some(Deciding::new(asked.clone(), reply.map(Arc::as_ref)));
    }
    let lane = if let Some(running) = asked
      .who
      .script
      .as_ref()
      .and_then(|script| self.scripts.get_mut(&script.run))
    {
      &mut running.steps
    } else if let Some(lane) = self.lane(asked.who.helper) {
      lane
    } else {
      return;
    };
    lane.answered(question, at, reply);
    // Unlike a refused app, a refused request for input has no program event.
    if let Some(Reply::Decision(Decision::Deny { .. })) = reply.map(Arc::as_ref)
      && let Question::Approval(approval) = &asked.question
      && approval
        .needs
        .iter()
        .any(|need| matches!(need, Need::MouseAndKeyboard { .. }))
    {
      lane.programs(question, &approval.call.id, |programs| programs.denied_input = true);
    }
  }

  fn runs(&mut self, tasks: &[Task]) {
    let mut scripts = HashMap::<u64, Vec<&Task>>::new();
    let mut agents = HashMap::<Option<u32>, Vec<&Task>>::new();
    for task in tasks {
      if let Some(script) = &task.who.script {
        scripts.entry(script.run).or_default().push(task);
      } else {
        agents.entry(task.who.helper).or_default().push(task);
      }
    }
    self.lane.runs(agents.get(&None).map_or(&[], Vec::as_slice));
    for (helper, helping) in &mut self.helpers {
      helping.lane.runs(agents.get(&Some(*helper)).map_or(&[], Vec::as_slice));
    }
    for (run, running) in &mut self.scripts {
      running.steps.runs(scripts.get(run).map_or(&[], Vec::as_slice));
    }
  }

  fn remember(&mut self, before: &Self) {
    self.lane.remember(&before.lane);
    for (helper, helping) in &mut self.helpers {
      if let Some(before) = before.helpers.get(helper) {
        helping.remember(before);
      }
    }
  }
}

fn aim(arguments: &Value, name: &str) -> Option<u32> {
  arguments.get(name)?.as_u64()?.try_into().ok()
}

#[derive(Clone)]
enum ScriptPlace {
  InChat(usize),
  InCall(simpleharness_link::scripts::Called),
}

fn reason(end: &ScriptEnded) -> Option<told::Told> {
  match end {
    ScriptEnded::Unusable(why) => Some(why.clone()),
    ScriptEnded::Failed(fault) if !fault.words.trim().is_empty() => Some(told::Told::said(fault.words.as_str())),
    _ => None,
  }
}

struct Running {
  place: ScriptPlace,
  run: crate::story::Run,
  steps: Lane,
  has_command: bool,
}

impl Running {
  fn from_history(run: u64, events: &[Event]) -> Self {
    let mut chat = Chat::default();
    let first = events.partition_point(|event| event.number < run);
    for event in &events[first..] {
      let belongs = match &event.news {
        News::Runs { script, .. } => script.run == run,
        News::OfScript { run: id, what, .. } => {
          let is_kept_with_the_steps =
            matches!(&**what, ScriptNews::Starts | ScriptNews::Step(_) | ScriptNews::Ended(_));
          *id == run && is_kept_with_the_steps
        }
        News::Asked(asked) => asked.who.script.as_ref().is_some_and(|s| s.run == run),
        News::Answered { question, .. } | News::Withdrawn(question) => chat.asked.contains_key(question),
        News::Changed { files, .. } => files
          .first()
          .and_then(|f| f.who.script.as_ref())
          .is_some_and(|s| s.run == run),
        _ => false,
      };
      if belongs {
        chat.take(event);
        if chat.scripts.get(&run).is_some_and(|r| r.run.end.is_some()) {
          break;
        }
      }
    }
    chat.scripts.remove(&run).expect("a finished run has a start")
  }

  fn hears(&mut self, lane: &mut Lane, number: u64, at: u64, what: &ScriptNews, pictures: &Arc<[Picture]>) -> bool {
    let is_of_the_person = matches!(self.place, ScriptPlace::InChat(_));
    let showed = match what {
      ScriptNews::Step(_) if !pictures.is_empty() => Some(Showed::Pictures(pictures.clone())),
      ScriptNews::Shows(text) => Some(Showed::Text(text.clone())),
      ScriptNews::ShowsFile(path) => Some(Showed::File(path.clone())),
      ScriptNews::ShowsMarkdown { text, .. } => Some(Showed::Markdown(text.as_str().into())),
      ScriptNews::Notice { title, text } => Some(Showed::Notice {
        title: title.clone(),
        text: text.clone(),
      }),
      // An agent has it in the answer of its call.
      ScriptNews::Ended(end) if is_of_the_person => reason(end).map(Showed::Reason),
      _ => None,
    };
    if let Some(showed) = showed {
      lane.shows(number, &self.run.script, showed, is_of_the_person);
    }
    match what {
      ScriptNews::Starts => self.run.began = Some(at),
      ScriptNews::Ended(end) => {
        self.run.end = Some((at, end.clone()));
        self.steps.is_lost(Some(Lost::BrokeOff { at }));
      }
      ScriptNews::Step(step) => match event::of_step(step.clone(), vec![]) {
        News::Called(call) => {
          self.steps.calls(number, at, &call, None, None);
          if call.tool == "run_command" {
            self.has_command = true;
            return true;
          }
        }
        News::CameBack { id, back } => {
          self.steps.came_back(number, &id, at, back);
        }
        _ => {}
      },
      ScriptNews::Shows(_)
      | ScriptNews::ShowsFile(_)
      | ScriptNews::ShowsMarkdown { .. }
      | ScriptNews::Notice { .. } => {}
    }
    false
  }
}
