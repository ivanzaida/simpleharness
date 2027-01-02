pub mod explored;
pub mod goal;
mod looked_back;
pub mod mail;
pub mod programs;
mod ran;
mod scheduled;
pub mod tested;
pub mod words;

use std::sync::Arc;

use serde_json::Value;
use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::helper::Stage;
use simpleharness_link::question::AskedInPage;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::turn::{Ended, ToolAnswer};
use simpleharness_ui::sent::Sent;
use simpleharness_ui::step::State;
use simpleharness_ui::waiting::Holds;

use crate::place::Pane;
use crate::story::asked::{Asking, Permit};
use crate::story::lines::event::{Back, Called};
use crate::story::steps::explored::Looks;
use crate::story::steps::mail::{OfMail, held_by_another};
use crate::story::steps::programs::Programs;
use crate::story::steps::ran::{How, Ran};
use crate::story::steps::tested::Tested;
use crate::story::steps::words::{Form, command, did, one_line, said, script, text};
use crate::story::{Brought, Goes, InBrowser, Opens, Outcome, Says, Step, Word};

/// The runner counts its commands from 1: it has none with this number, so the answer of the call is shown.
const FORGOTTEN: u32 = 0;

pub struct Call {
  pub agent: String,
  pub tool: String,
  pub arguments: Arc<Value>,
  pub at: u64,
  pub looks: Option<Looks>,
  pub permit: Permit,
  pub asking: Option<Asking>,
  pub in_page: Option<(u64, AskedInPage)>,
  pub changes: Vec<Edited>,
  pub handed: Option<Handed>,
  pub script: Option<Arc<crate::story::Run>>,
  pub task: Option<Task>,
  pub aims: Option<Word>,
  pub mail: OfMail,
  pub back: Option<(u64, Back)>,
  /// The runner takes the changes of an agent one at a time, and does not even ask about this one before its turn.
  pub awaits_its_turn: bool,
  pub has_begun: bool,
  its_turn_came: Option<u64>,
  /// The number of the entry with its answer.
  pub came_back: Option<u64>,
  pub programs: Programs,
  ran: Option<Ran>,
  was_let_go: bool,
}

#[derive(Clone)]
pub struct Handed {
  pub helper: u32,
  /// A helper can get something more to do, by another call.
  pub time: usize,
  pub call: String,
  pub name: String,
  pub agent: String,
  pub since: u64,
  pub stage: Stage,
  pub in_background: bool,
  pub in_worktree: bool,
  pub read_only: bool,
  pub over: Option<(u64, Ended)>,
  pub changed: Option<Lines>,
}

fn is_edit(tool: &str) -> bool {
  matches!(tool, "write_file" | "edit_file" | "apply_patch")
}

/// Of those the runner takes only one at a time from the same agent.
pub fn is_a_change(tool: &str) -> bool {
  is_edit(tool) || tool == "run_command"
}

fn is_of_one_let_go(answer: &str) -> bool {
  let said = answer.lines().next().unwrap_or_default();
  said.starts_with("Helper ") && said.contains("`, works on in the background. You were let go ")
}

impl Handed {
  fn terms(&self) -> impl Iterator<Item = Outcome> + use<> {
    let terms = [
      self.in_worktree.then_some(Outcome::InWorktree),
      self.read_only.then_some(Outcome::OnlyReads),
    ];
    terms.into_iter().flatten()
  }
}

pub enum Shown {
  Nothing,
  /// The line at work tells of it, and it has a line of its own only once it is over.
  Runs(Step),
  Together(Step),
  Alone(Says),
}

struct Framed<'a> {
  from: &'a str,
  inside: &'a str,
  after: &'a str,
}

struct Stands {
  state: State,
  result: Vec<Outcome>,
  form: Form,
}

impl Call {
  pub fn new(called: &Called, at: u64) -> Self {
    Self {
      agent: String::new(),
      tool: called.tool.clone(),
      arguments: called.arguments.clone(),
      at,
      looks: Looks::of(&called.tool, &called.arguments),
      permit: Permit::default(),
      asking: None,
      in_page: None,
      changes: Vec::new(),
      handed: None,
      script: None,
      task: None,
      aims: None,
      mail: OfMail::default(),
      back: None,
      awaits_its_turn: false,
      has_begun: false,
      its_turn_came: None,
      came_back: None,
      programs: Programs::default(),
      ran: None,
      was_let_go: false,
    }
  }

  pub fn matches_run(&self, run: &crate::story::Run) -> bool {
    self.is("use_command")
      && match &self.script {
        Some(before) => before.script.run == run.script.run,
        None => text(&self.arguments, "name").is_some_and(|name| name.trim_start_matches('/') == run.script.name),
      }
  }

  pub fn is(&self, tool: &str) -> bool {
    self.tool == tool
  }

  pub fn holds(&self) -> Option<Holds> {
    match &*self.tool {
      _ if self.awaits_its_turn => None,
      "browser" => Some(Holds::Page),
      "computer" => Some(Holds::Computer),
      "web_search" => Some(Holds::Search),
      "web_fetch" => Some(Holds::Site),
      "use_command" => {
        let name = text(&self.arguments, "name")?.trim_start_matches('/');
        Some(Holds::Command(one_line(&format!("/{name}"))))
      }
      _ => self.server().map(|server| Holds::Server(one_line(server))),
    }
  }

  pub fn is_question(&self) -> bool {
    matches!(&*self.tool, "ask_user" | "present_plan")
  }

  pub fn is_edit(&self) -> bool {
    is_edit(&self.tool)
  }

  pub fn since(&self) -> u64 {
    self.permit.since(self.its_turn_came.unwrap_or(self.at))
  }

  pub fn awaits_its_turn(&mut self, awaits: bool, at: u64) {
    if self.awaits_its_turn && !awaits {
      self.its_turn_came = Some(at);
    }
    self.awaits_its_turn = awaits;
  }

  /// Of a command that goes on in the background the agent speaks by its number, and that says nothing to a person.
  pub fn came_back(&mut self, at: u64, back: Back) -> Option<(u32, Word)> {
    let mut goes_on = None;
    if self.is("run_command") {
      let ran = Ran::read(&back.answer.text);
      let has_command = text(&self.arguments, "command").is_some();
      goes_on = ran.task().filter(|_| has_command).map(|task| (task, command(self)));
      self.ran = Some(ran);
    }
    self.was_let_go = self.is("delegate") && is_of_one_let_go(&back.answer.text);
    self.back = Some((at, back));
    goes_on
  }

  pub fn changed(&mut self, files: &[Edited]) {
    for file in files {
      match self.changes.iter_mut().find(|own| own.path == file.path) {
        Some(own) => {
          own.lines = sum([own.lines, file.lines]);
          own.how = file.how;
        }
        None => self.changes.push(file.clone()),
      }
    }
  }

  pub fn shown(&self, over: Option<&Ended>) -> Shown {
    let goes_on = self.back.is_none() && over.is_none();
    if goes_on && (!self.permit.open().is_empty() || self.mail.is_held_back || self.awaits_its_turn) {
      return Shown::Nothing;
    }
    if let Some(says) = self.suggests().filter(|_| goes_on) {
      return Shown::Alone(says);
    }
    if let Some(asking) = &self.asking {
      if let Some(answers) = asking.answers(over.is_none()) {
        return Shown::Alone(Says::Answers(answers));
      }
      if goes_on && asking.is_open() {
        return Shown::Nothing;
      }
    }
    if let Some(wrote) = self.wrote(over) {
      return Shown::Alone(Says::Wrote(wrote));
    }
    let stands = self.stands(over);
    let stopped = stands.result.first().cloned();
    if let Some(plan) = self
      .asking
      .as_ref()
      .and_then(|asking| asking.proposed_plan(over.is_none(), stopped))
    {
      return Shown::Alone(Says::ProposedPlan(plan));
    }
    let has_a_place_of_its_own = stands.form == Form::Wants
      || self.asks_in_page().is_some() && goes_on
      || self.is_question()
      || matches!(&*self.tool, "helpers" | "send_message")
      || (self.is("delegate") && !self.helper_is_done())
      || (self.is("run_command")
        && (self.starts() || self.is_in_background() || stands.result.contains(&Outcome::LeavesRunning)));
    let is_alone_once_done = matches!(
      &*self.tool,
      "update_plan"
        | "list_tasks"
        | "stop_task"
        | "send_to_task"
        | "send_to_terminal"
        | "start_chat"
        | "hold_file"
        | "chat_history"
    );
    let runs = matches!(stands.state, State::Running { .. });
    let step = self.step(stands);
    match () {
      () if has_a_place_of_its_own => Shown::Alone(Says::Step(step)),
      () if self.is("delegate") => Shown::Together(step),
      () if runs => Shown::Runs(step),
      () if is_alone_once_done => Shown::Alone(Says::Step(step)),
      () => Shown::Together(Step {
        is_joined: true,
        ..step
      }),
    }
  }

  fn helper_is_done(&self) -> bool {
    match (&self.handed, &self.back) {
      (Some(handed), _) => matches!(handed.over, Some((_, Ended::Done))),
      (None, Some((_, back))) => !back.answer.failed && !self.delegates_in_background(),
      (None, None) => false,
    }
  }

  fn delegates_in_background(&self) -> bool {
    match &self.handed {
      Some(handed) => handed.in_background,
      None => self.arguments.get("background") == Some(&Value::Bool(true)),
    }
  }

  pub fn waits(&self) -> bool {
    let is_asked = !self.permit.open().is_empty() || self.asking.as_ref().is_some_and(Asking::is_open);
    self.back.is_none() && is_asked
  }

  pub fn asks_in_page(&self) -> Option<&AskedInPage> {
    let asks = self.in_page.as_ref().filter(|_| self.back.is_none());
    asks.map(|(_, asked)| asked)
  }

  fn has_pictures(&self) -> bool {
    self.back.as_ref().is_some_and(|(_, back)| !back.pictures.is_empty())
  }

  fn brought(&self) -> Arc<[Brought]> {
    let Some((_, back)) = self.back.as_ref().filter(|(_, back)| !back.pictures.is_empty()) else {
      return Arc::default();
    };
    let from = self.pictures_are_from().map(Arc::<str>::from);
    let brought = back.pictures.iter().map(|picture| Brought {
      picture: picture.clone(),
      from: from.clone(),
    });
    brought.collect()
  }

  fn pictures_are_from(&self) -> Option<String> {
    let from = match &*self.tool {
      "read_file" => text(&self.arguments, "path")?.rsplit(['/', '\\']).next(),
      "browser" => return self.sites(),
      "computer" => return self.programs.names(),
      "web_fetch" => text(&self.arguments, "url"),
      "chat_history" => text(&self.arguments, "picture"),
      "use_command" => {
        let name = text(&self.arguments, "name")?.trim_start_matches('/');
        return Some(one_line(&format!("/{name}")));
      }
      _ => self.server().or(Some(self.tool_name())),
    };
    from.map(one_line).filter(|from| !from.is_empty())
  }

  pub fn starts(&self) -> bool {
    let begins_there = self.arguments.get("run_in_background") == Some(&Value::Bool(true));
    let went_there = self.ran.as_ref().is_some_and(Ran::is_in_background);
    begins_there || went_there || (self.back.is_none() && self.is_in_background())
  }

  fn is_in_background(&self) -> bool {
    self.task.as_ref().is_some_and(|task| task.background)
  }

  fn step(&self, stands: Stands) -> Step {
    if !self.programs.is_empty() {
      return self
        .programs
        .step(said(self), self.opens(stands.state), self.brought(), stands);
    }
    let Stands {
      state,
      mut result,
      form,
    } = stands;
    if let Some((_, back)) = &self.back {
      let text = &back.answer.text;
      if self.is("web_fetch")
        && !back.answer.failed
        && in_frame(text).is_some_and(|frame| frame.after.contains("[Read without a browser."))
      {
        result.push(Outcome::WithoutBrowser);
      } else if result == [Outcome::Failed] {
        if held_by_another(text).is_some() {
          result[0] = Outcome::HeldByAnother;
        } else if self.is("browser") && text.starts_with("There is no browser to read the web with.") {
          result[0] = Outcome::NeedsBrowser;
        } else if self.is("web_fetch") || self.is("browser") || self.is("web_search") {
          let reason = in_frame(text).map_or(text.as_str(), |frame| frame.after).trim_end();
          if reason.ends_with("No connection to the internet.") || reason.contains("ERR_INTERNET_DISCONNECTED") {
            result[0] = Outcome::Offline;
          } else if text.starts_with("Could not reach ") || text.starts_with("There is no host ") {
            result[0] = Outcome::Unreachable;
          }
        }
      }
    }
    if self.is("chat_history")
      && let Some((_, back)) = &self.back
    {
      result.extend(looked_back::places(&back.answer));
    }
    if self.is("browser")
      && let Some(sites) = self.sites()
    {
      result.insert(0, Outcome::AtSite(sites));
    }
    let is_done = matches!(state, State::Done { .. }) && form == Form::Did;
    let lines = match &self.handed {
      // Its line says only that it was started, and stays so.
      Some(handed) if handed.in_background || self.was_let_go => None,
      Some(handed) => handed.changed,
      None => sum(self.changes.iter().map(|file| file.lines)),
    };
    Step {
      did: did(self, form, is_done),
      lines,
      result,
      pictures: self.brought(),
      opens: match form {
        Form::Wants if self.is("run_command") && said(self).is_some() => match self.command() {
          Some(command) => Opens::NotRun { command },
          None => Opens::Nothing,
        },
        Form::Wants if !self.is("computer") => Opens::Nothing,
        _ => self.opens(state),
      },
      is_joined: false,
      state,
    }
  }

  fn stands(&self, over: Option<&Ended>) -> Stands {
    // Once it has its answer, how its turn ends says nothing of it any more.
    let over = over.filter(|_| self.back.is_none());
    if self.is("computer") && self.permit.is_withdrawn && self.back.as_ref().is_none_or(|(_, back)| back.answer.failed)
    {
      return Stands {
        form: Form::Wants,
        ..Stands::stopped(None, over)
      };
    }
    // A script has done something before it asks, and can go on after a no.
    let asks_on_its_way = self.is("browser") || self.is("computer");
    if self.permit.is_denied && !asks_on_its_way {
      return Stands {
        state: State::Done { after: None },
        result: vec![Outcome::Denied],
        form: Form::Wants,
      };
    }
    let was_never_allowed = self.permit.is_withdrawn || !self.permit.open().is_empty();
    if was_never_allowed && !asks_on_its_way && self.back.as_ref().is_none_or(|(_, back)| back.answer.failed) {
      return Stands {
        form: Form::Wants,
        ..Stands::stopped(None, over)
      };
    }
    if self.asking.as_ref().is_some_and(|asking| asking.is_withdrawn) {
      return Stands::stopped(None, over);
    }
    if let Some(stands) = self.mail_stands() {
      return stands;
    }
    let since = self.since();
    if self.is("run_command") {
      return self.command_stands(since, over);
    }
    if let Some(handed) = self.handed.as_ref().filter(|_| self.was_let_go) {
      return Stands {
        result: handed.terms().chain([Outcome::GoesOnInBackground]).collect(),
        ..Stands::done(None)
      };
    }
    if let Some(handed) = &self.handed {
      let is_awaited = self.back.is_none() && over.is_none();
      if handed.in_background || handed.over.is_some() || is_awaited {
        return handed.stands();
      }
    }
    let since = self.handed.as_ref().map_or(since, |handed| handed.since);
    match (&self.back, over) {
      (Some((at, back)), _) => {
        let after = self.takes_time().then(|| at.saturating_sub(since));
        if back.answer.failed && self.permit.is_denied && self.programs.is_empty() {
          Stands {
            result: vec![Outcome::Denied],
            ..Stands::failed(after)
          }
        } else if back.answer.failed {
          Stands::failed(after)
        } else {
          Stands::done(after)
        }
      }
      (None, Some(_)) => Stands::stopped(None, over),
      (None, None) => Stands::running(since),
    }
  }

  fn command_stands(&self, since: u64, over: Option<&Ended>) -> Stands {
    let task = self.task.as_ref();
    let since = task.map_or(since, |task| task.begun);
    let ran = task.and_then(|task| match task.state {
      TaskState::Running => None,
      TaskState::LeftRunning { at, .. } | TaskState::Ended { at, .. } | TaskState::Stopped { at } => {
        Some(at.saturating_sub(task.begun))
      }
    });
    let in_background = |outcome: Outcome| Stands {
      result: vec![outcome],
      ..Stands::done(None)
    };
    let (Some((at, back)), Some(answer)) = (&self.back, &self.ran) else {
      return match over {
        None => Stands::running(since),
        Some(_) if self.is_in_background() => in_background(Outcome::InBackground),
        Some(_) => Stands::stopped(ran, over),
      };
    };
    let after = match answer.how {
      // The task goes on until all is over that the command has left running.
      How::Ended {
        left_running: Some(_), ..
      } => answer.after,
      _ => ran.or(answer.after),
    };
    let after = after.or_else(|| Some(at.saturating_sub(since)));
    match answer.how {
      How::Began { .. } => in_background(Outcome::InBackground),
      How::WentOn { .. } => in_background(Outcome::GoesOnInBackground),
      How::Stopped => Stands::stopped(after, None),
      How::Ended { code, left_running } => {
        let tested = answer.tested;
        let tests_failed = tested.is_some_and(|tested| tested.failed > 0);
        // After tests that have passed something else in the same line has failed, and they alone would not say so.
        let exit = (code != 0 && !tests_failed).then_some(Outcome::Exit { code });
        let left = left_running.map(|_| Outcome::LeavesRunning);
        let result = [tested.map(Tested::outcome), exit, left];
        let stands = if code == 0 && !tests_failed {
          Stands::done(after)
        } else {
          Stands::failed(after)
        };
        Stands {
          result: result.into_iter().flatten().collect(),
          ..stands
        }
      }
      How::Unknown if back.answer.failed => Stands::failed(None),
      How::Unknown => Stands::done(after),
    }
  }

  fn takes_time(&self) -> bool {
    let is_quick = matches!(
      &*self.tool,
      "read_file"
        | "list_files"
        | "search"
        | "write_file"
        | "edit_file"
        | "apply_patch"
        | "list_tasks"
        | "stop_task"
        | "send_to_task"
        | "skill"
        | "find_tools"
        | "ask_user"
        | "present_plan"
        | "update_plan"
        | "schedule"
        | "send_message"
        | "list_chats"
        | "start_chat"
        | "hold_file"
        | "chat_history"
    );
    !is_quick
  }

  fn opens(&self, state: State) -> Opens {
    let sent_and = |back| {
      Opens::Sent(Sent {
        sent: self.arguments.clone(),
        back,
      })
    };
    let sent = || sent_and(self.answer());
    if let Some(brief) = self.brief() {
      return Opens::Brief(brief);
    }
    if matches!(state, State::Failed { .. })
      && let Some((_, back)) = &self.back
      && let Some(why) = held_by_another(&back.answer.text)
    {
      return Opens::Reason(why.into());
    }
    match (&*self.tool, state) {
      ("use_command", _) => Opens::Command {
        steps: self.script.as_ref().map(|run| run.steps.clone()).unwrap_or_default(),
        sent: Sent {
          sent: self.arguments.clone(),
          back: self.answer(),
        },
        pictures: self
          .back
          .as_ref()
          .map(|(_, back)| back.pictures.clone())
          .unwrap_or_default(),
      },
      ("run_command", _) => self.opens_output(state),
      ("delegate", _) if self.handed.is_some() => {
        let helper = self.handed.as_ref().map(|handed| handed.helper);
        Opens::Pane(Pane::Helpers { helper })
      }
      ("browser" | "computer", _) => {
        let pictures = self.back.as_ref().map(|(_, back)| back.pictures.clone());
        Opens::Used {
          script: script(self).into(),
          back: self.answer_with_what_is_around_the_frame(),
          pictures: pictures.unwrap_or_default(),
          asks: self.asks_in_page().map(|asked| InBrowser {
            call: asked.call,
            words: asked.words.as_str().into(),
          }),
          is_computer: self.is("computer"),
        }
      }
      (_, State::Failed { .. }) => sent(),
      _ if self.has_pictures() => {
        let pictures = self.back.as_ref().map(|(_, back)| back.pictures.clone());
        Opens::Pictures(pictures.unwrap_or_default())
      }
      ("write_file" | "edit_file" | "apply_patch", State::Done { .. }) => self.opens_changes(),
      _ if !self.changes.is_empty() => self.opens_changes(),
      ("write_file", _) => {
        let content = self.arguments.get("content").and_then(Value::as_str);
        content.map_or(Opens::Nothing, |content| Opens::Written(content.into()))
      }
      ("read_file", State::Done { .. }) => {
        text(&self.arguments, "path").map_or_else(sent, |path| Opens::Pane(Pane::File { path: path.to_owned() }))
      }
      ("web_fetch" | "web_search" | "terminal_output" | "send_to_terminal", State::Done { .. }) => {
        sent_and(self.answer_without_frame())
      }
      (_, State::Running { .. }) if !self.takes_time() || self.is("delegate") => Opens::Nothing,
      _ => sent(),
    }
  }

  /// A program that a script has started has no shell: its line is only to be read, and a shell can take it otherwise.
  fn command(&self) -> Option<Arc<str>> {
    if self.arguments.get("program").is_some() {
      return None;
    }
    text(&self.arguments, "command").map(Arc::from)
  }

  fn opens_output(&self, state: State) -> Opens {
    let goes_on = self.ran.as_ref().is_some_and(|ran| ran.task().is_some());
    let went_there = self.ran.as_ref().is_some_and(Ran::is_in_background);
    let answer = match goes_on {
      true => self.answer_without_advice(),
      false => self.answer(),
    };
    let has_failed = matches!(state, State::Failed { .. });
    match &self.task {
      Some(task) if task.background && !has_failed && (goes_on || answer.is_none()) => {
        Opens::Pane(Pane::Tasks { task: Some(task.id) })
      }
      Some(task) => Opens::Output {
        task: task.id,
        answer,
        command: self.command(),
      },
      None if matches!(state, State::Running { .. }) => Opens::Nothing,
      None if went_there || (goes_on && answer.is_none()) => Opens::NotKept {
        command: self.command(),
      },
      None => Opens::Output {
        task: FORGOTTEN,
        answer,
        command: self.command(),
      },
    }
  }

  fn opens_changes(&self) -> Opens {
    let file = match &*self.changes {
      [file] => Some(file.path.clone()),
      _ => None,
    };
    Opens::Pane(Pane::Changes { file })
  }

  fn answer(&self) -> Option<Arc<ToolAnswer>> {
    self.back.as_ref().map(|(_, back)| back.answer.clone())
  }

  fn answer_without_advice(&self) -> Option<Arc<ToolAnswer>> {
    let (_, back) = self.back.as_ref()?;
    only(Ran::printed(&back.answer.text)?, &back.answer)
  }

  fn answer_without_frame(&self) -> Option<Arc<ToolAnswer>> {
    let (_, back) = self.back.as_ref()?;
    in_frame(&back.answer.text).map_or_else(|| self.answer(), |framed| only(framed.inside, &back.answer))
  }

  pub fn answered_by(&self) -> Option<&str> {
    let (_, back) = self.back.as_ref()?;
    in_frame(&back.answer.text).map(|framed| framed.from)
  }

  pub fn messages_read(&self) -> Option<(u64, u64)> {
    let (_, back) = self.back.as_ref()?;
    looked_back::messages(&back.answer)
  }

  pub fn goes(&self) -> Option<Goes> {
    let (_, back) = self.back.as_ref()?;
    Goes::read(&back.answer.text, self.at)
  }

  fn answer_with_what_is_around_the_frame(&self) -> Option<Arc<ToolAnswer>> {
    let (_, back) = self.back.as_ref()?;
    let text = &back.answer.text;
    let text = match in_frame(text) {
      Some(Framed { inside, after, .. }) => format!("{inside}{after}"),
      None => text.clone(),
    };
    only(&text, &back.answer)
  }

  /// Until the answer says it, it is only what the script begins with.
  fn sites(&self) -> Option<String> {
    if let Some(asked) = self.asks_in_page() {
      return Some(one_line(without_scheme(&asked.site)));
    }
    let answer = self.back.as_ref().and_then(|(_, back)| in_frame(&back.answer.text));
    // The runner puts a site that a page has chosen into no sentence of its own, but into the last line of the frame.
    let said = answer.and_then(
      |Framed { from, inside, .. }| match from.ends_with("a site that a page led to") {
        true => inside.lines().next_back()?.strip_prefix("Sites: "),
        false => Some(from).filter(|from| from.contains("://")),
      },
    );
    let sites = match said {
      Some(sites) => Some(sites.to_owned()),
      None => self.permit.site.clone().or_else(|| {
        let code = text(&self.arguments, "code")?;
        let opens = ["page.goto(", "browser.show("].into_iter();
        let (_, rest) = code.split_at(opens.filter_map(|opens| Some(code.find(opens)? + opens.len())).min()?);
        let quote = rest.chars().next().filter(|quote| "\"'`".contains(*quote))?;
        let address = rest[1..].split(quote).next()?;
        let (scheme, rest) = address.split_once("://")?;
        Some(format!("{scheme}://{}", rest.split(['/', '?', '#', '$']).next()?))
      }),
    };
    let sites = sites?.replace("https://", "").replace("http://", "");
    (!sites.is_empty()).then(|| one_line(&sites))
  }
}

impl Handed {
  fn stands(&self) -> Stands {
    let mut stands = match &self.over {
      _ if self.in_background => {
        let is_alone = !self.in_worktree && !self.read_only;
        Stands {
          result: is_alone.then_some(Outcome::InBackground).into_iter().collect(),
          ..Stands::done(None)
        }
      }
      None => Stands {
        result: (self.stage == Stage::WaitsForPlace)
          .then_some(Outcome::WaitsForPlace)
          .into_iter()
          .collect(),
        ..Stands::running(self.since)
      },
      Some((at, how)) => {
        let after = Some(at.saturating_sub(self.since));
        match how {
          Ended::Done => Stands::done(after),
          Ended::Failed(_) => Stands::failed(after),
          Ended::Stopped | Ended::Interrupted => Stands::stopped(after, Some(how)),
        }
      }
    };
    stands.result.splice(..0, self.terms());
    stands
  }
}

impl Stands {
  fn running(since: u64) -> Self {
    Self {
      state: State::Running { since },
      result: Vec::new(),
      form: Form::Does,
    }
  }

  fn done(after: Option<u64>) -> Self {
    Self {
      state: State::Done { after },
      result: Vec::new(),
      form: Form::Did,
    }
  }

  fn failed(after: Option<u64>) -> Self {
    Self {
      state: State::Failed { after },
      result: vec![Outcome::Failed],
      form: Form::Did,
    }
  }

  fn stopped(after: Option<u64>, over: Option<&Ended>) -> Self {
    let how = match over {
      None | Some(Ended::Stopped | Ended::Done) => Outcome::Stopped,
      Some(Ended::Interrupted | Ended::Failed(_)) => Outcome::BrokeOff,
    };
    Self {
      state: State::Stopped { after },
      result: vec![how],
      form: Form::Did,
    }
  }
}

fn without_scheme(site: &str) -> &str {
  site.split_once("://").map_or(site, |(_, site)| site)
}

fn only(text: &str, of: &ToolAnswer) -> Option<Arc<ToolAnswer>> {
  Some(Arc::new(ToolAnswer {
    text: text.to_owned(),
    images: Vec::new(),
    failed: of.failed,
  }))
}

/// The runner puts what comes from the web between two lines with a code that nobody there could know, and tells the agent
/// around them what to make of it.
fn in_frame(answer: &str) -> Option<Framed<'_>> {
  let (before, rest) = answer.split_once(" begins -----\n")?;
  let (before, code) = before.rsplit_once("\n\n----- ")?;
  let (inside, after) = rest.rsplit_once(&format!("\n----- {code} ends -----"))?;
  let said = before.strip_prefix(&format!("What stands between the two lines with {code} comes from "))?;
  let (from, _) = said.split_once(" and not from the user.")?;
  Some(Framed { from, inside, after })
}

pub fn edited_alone(files: &[Edited]) -> Step {
  let called = Called {
    id: String::new(),
    tool: "edit_file".to_owned(),
    arguments: Arc::new(Value::Null),
  };
  let mut call = Call::new(&called, 0);
  call.changed(files);
  call.step(Stands::done(None))
}

pub fn sum(lines: impl IntoIterator<Item = Option<Lines>>) -> Option<Lines> {
  let together = |one: Lines, other: Lines| Lines {
    added: one.added + other.added,
    removed: one.removed + other.removed,
  };
  lines.into_iter().flatten().reduce(together)
}
