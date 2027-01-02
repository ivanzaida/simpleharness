use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Compacted, Entry, Goes, Next, Suggestion, Waiting, WaitingParts, What};
use simpleharness_link::goal::{Goal, State, Why};
use simpleharness_link::later::Planned;
use simpleharness_link::mail::NotRead;
use simpleharness_link::messages::Reply;
use simpleharness_link::project::Surroundings;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews};
use simpleharness_ui::signals::set;

use crate::chat::asking::holds_the_lines;
use crate::chat::step::has_any;
use crate::known::connection::No;
use crate::known::{OpenChat, Opening, WhoHelps};
use crate::story::{Line, Story, Told};

pub enum OfLook {
  Next(Next),
  Tasks(Vec<Task>),
  Files(Vec<Edited>),
  Lost(told::Told),
}

pub struct Stand {
  story: Story,
  tasks: Arc<[Arc<Task>]>,
  files: Arc<[Arc<Edited>]>,
  takes_messages: bool,
  waiting: Arc<[Arc<Waiting>]>,
  planned: Arc<[Arc<Planned>]>,
  goal: Option<Arc<Goal>>,
  suggestion: Option<Suggestion>,
  /// The window alone has these, until there is a runner again.
  go_back_later: Vec<Arc<Waiting>>,
  entered: BTreeMap<u64, u64>,
  look: Option<Look>,
  works: Works,
  told_end: u64,
  asked_around: AskedAround,
  view: View,
}

struct Look {
  /// What comes with another one belongs to an earlier opening and is passed over.
  number: u64,
  connection: u64,
  after: u64,
  until: Option<u64>,
  /// It can be told before the chat is said to be open.
  gone_behind: Option<u64>,
  has_heard: bool,
  has_heard_of_queue: bool,
  has_heard_of_tasks: bool,
  /// The answer that it is open can come before the list, and then those from before are still shown.
  shows_its_tasks: bool,
  parts: WaitingParts,
}

impl Look {
  fn hears(&mut self, next: &Next) {
    // The first time that it goes back before what was here says only that this is gone, not how far the chat goes now.
    if let Next::Back(to) = next
      && (self.has_heard || *to >= self.after)
    {
      self.gone_behind = Some(self.gone_behind.map_or(*to, |before| before.min(*to)));
    }
    self.has_heard = true;
  }

  fn caught_up_to(&self, last: u64) -> Option<u64> {
    // If the runner has lost what was here, it says first how far it goes back.
    let is_as_here = |until: &u64| self.after <= *until || self.has_heard;
    let until = self
      .until
      .map(|until| self.gone_behind.map_or(until, |to| until.min(to)));
    until.filter(|until| last >= *until).filter(is_as_here)
  }
}

#[derive(Default)]
struct Works {
  account: Option<String>,
  helper_accounts: HashMap<u32, String>,
  last_end: u64,
}

#[derive(Default)]
struct AskedAround {
  number: u64,
  of: Option<(String, u64)>,
}

#[derive(Clone)]
pub struct View {
  opening: Opening,
  told: Told,
  tasks: Arc<[Arc<Task>]>,
  tasks_told_in: Option<u64>,
  files: Arc<[Arc<Edited>]>,
  takes_messages: bool,
  waiting: Arc<[Arc<Waiting>]>,
  planned: Arc<[Arc<Planned>]>,
  goal: Option<Arc<Goal>>,
  suggestion: Option<Suggestion>,
  around: Option<Arc<Surroundings>>,
}

impl View {
  fn new(opening: Opening) -> Self {
    Self {
      opening,
      told: Told::default(),
      tasks: Arc::default(),
      tasks_told_in: None,
      files: Arc::default(),
      takes_messages: false,
      waiting: Arc::default(),
      planned: Arc::default(),
      goal: None,
      suggestion: None,
      around: None,
    }
  }

  pub fn show(self, chat: &OpenChat) {
    // In between, one that an agent has got would be neither among the lines nor among those that wait.
    let is_moved_to_the_lines = chat.waiting.with_untracked(|waiting| *waiting != self.waiting)
      || chat.mail.with_untracked(|mail| *mail != self.told.mail);
    let comes_back = self.told.work.is_some() && chat.work.with_untracked(Option::is_none);
    let is_as_open = chat.opening.with_untracked(|opening| *opening == self.opening);
    let told = self.told;
    let stays = holds_the_lines(chat, &told.asked);
    if stays && comes_back && is_as_open {
      if is_moved_to_the_lines {
        set(&chat.lines, with_steps_kept(&chat.lines.get_untracked(), &told));
      }
    } else {
      crate::chat::step::keep_open(chat, &told);
      crate::chat::transcript::makes_room(chat, &told);
      // Before the lines, which look there for a thought that has just gone into the line at work.
      set(&chat.work, told.work);
      set(&chat.lines, told.lines);
      set(&chat.thinking, told.thinking);
      set(&chat.held, told.held);
    }
    // Before what is asked, for a pane goes on from the one to the other.
    set(&chat.decided, told.decided);
    set(&chat.turn, told.turn);
    set(&chat.asked, told.asked);
    set(&chat.who_helps, told.helpers.iter().map(WhoHelps::of).collect());
    set(&chat.helpers, told.helpers);
    set(&chat.context, told.context);
    set(&chat.answers, told.answers);
    set(&chat.takes_messages, self.takes_messages);
    // Right after the lines, for one that an agent has got goes over to those.
    set(&chat.waiting, self.waiting);
    set(&chat.mail, told.mail);
    set(&chat.planned, self.planned);
    set(&chat.goal, self.goal);
    set(&chat.suggestion, self.suggestion);
    set(&chat.tasks, self.tasks);
    // After them, for whoever reads it takes them for those of this connection.
    set(&chat.tasks_told_in, self.tasks_told_in);
    set(&chat.files, self.files);
    set(&chat.surroundings, self.around);
    set(&chat.opening, self.opening);
  }
}

/// The steps that go into the line at work stay where they are among the lines until that is shown.
fn with_steps_kept(shown: &[Arc<Line>], told: &Told) -> Arc<[Arc<Line>]> {
  let is_told: HashSet<_> = told.lines.iter().map(|line| line.key).collect();
  let at_work = told.work.as_ref().map_or(&[][..], |work| &work.made.lines);
  let mut kept_behind = HashMap::<_, Vec<_>>::new();
  let mut behind = None;
  for line in shown {
    if is_told.contains(&line.key) {
      behind = Some(line.key);
    } else if has_any(at_work, line) {
      kept_behind.entry(behind).or_default().push(line.clone());
    }
  }
  let mut lines = kept_behind.remove(&None).unwrap_or_default();
  for line in told.lines.iter() {
    lines.push(line.clone());
    lines.extend(kept_behind.remove(&Some(line.key)).unwrap_or_default());
  }
  lines.into()
}

pub struct BrokeOff {
  pub account: String,
  pub at: u64,
}

#[derive(Default)]
pub struct Happened {
  pub has_ended: bool,
  pub broke_off: Vec<BrokeOff>,
}

impl Stand {
  pub fn new(opening: Opening) -> Self {
    Self {
      story: Story::default(),
      tasks: Arc::default(),
      files: Arc::default(),
      takes_messages: false,
      waiting: Arc::default(),
      planned: Arc::default(),
      goal: None,
      suggestion: None,
      go_back_later: Vec::new(),
      entered: BTreeMap::new(),
      look: None,
      works: Works::default(),
      told_end: 0,
      asked_around: AskedAround::default(),
      view: View::new(opening),
    }
  }

  pub fn sending(&mut self, since: Option<u64>) {
    self.story.sending(since);
    let told = self.story.told();
    (self.view.told.work, self.view.told.thinking) = (told.work, told.thinking);
  }

  pub fn says(&self) -> View {
    let look = self.look.as_ref().filter(|look| look.shows_its_tasks);
    View {
      tasks_told_in: look.map(|look| look.connection),
      ..self.view.clone()
    }
  }

  /// `None` if it is open already.
  pub fn look(&mut self, connection: u64, next: impl FnOnce() -> u64) -> Option<(u64, u64)> {
    if self.look.as_ref().is_some_and(|look| look.connection == connection) {
      return None;
    }
    self.story.breaks_off(None);
    let (number, after) = (next(), self.story.last());
    self.look = Some(Look {
      number,
      connection,
      after,
      until: None,
      gone_behind: None,
      has_heard: false,
      has_heard_of_queue: false,
      has_heard_of_tasks: false,
      shows_its_tasks: false,
      parts: WaitingParts::default(),
    });
    Some((number, after))
  }

  pub fn breaks_off(&mut self, at: u64) {
    if self.view.opening == Opening::Reading {
      return;
    }
    self.story.breaks_off(Some(at));
    self.view.told = self.story.told();
    let tasks = self.tasks.iter().map(|task| match task.state.is_over() {
      true => task.clone(),
      false => Arc::new(Task {
        state: TaskState::Stopped { at },
        ..Task::clone(task)
      }),
    });
    self.view.tasks = tasks.collect();
    self.view.takes_messages = false;
    self.view.goal = self.goal.as_deref().map(as_broken_off);
    self.waiting = self.waiting.iter().map(not_sent).collect();
    self.view.waiting = with(&self.waiting, &self.go_back_later);
  }

  /// It may go on there, so what is shown stays as it was last seen, and nothing waiting there has come back.
  pub fn is_out_of_reach(&mut self, at: u64) {
    if self.view.opening == Opening::Reading {
      return;
    }
    self.story.is_out_of_reach(at);
    self.view.told = self.story.told();
    self.view.takes_messages = false;
    self.view.goal = self.goal.as_deref().map(|goal| as_last_seen(goal, at));
  }

  pub fn is_not_read_there(&mut self, all: Vec<NotRead>) {
    if self.story.is_not_read_there(all) && self.view.opening == Opening::There {
      self.view.told = self.story.told();
    }
  }

  pub fn has_entered(&self, number: u64) -> bool {
    self.entered.contains_key(&number)
  }

  /// The runner can have put it back, and an agent have got it, without an answer that has come here.
  pub fn goes_back_later(&mut self, row: &Arc<Waiting>) {
    if self.has_entered(row.number) {
      return;
    }
    self.go_back_later.push(not_sent(row));
    self.view.waiting = with(&self.view.waiting, &self.go_back_later);
  }

  pub fn went_back(&mut self, number: u64, answer: &Result<Reply, No>) {
    let is_it = |row: &mut Arc<Waiting>| row.number == number;
    let own: Vec<_> = self.go_back_later.extract_if(.., is_it).collect();
    let knows_what_waits = self.look.as_ref().is_some_and(|look| look.has_heard_of_queue);
    match answer {
      // Somebody else has taken it since then, or it would have been told.
      Ok(Reply::WentBackBefore) if knows_what_waits => self.view.waiting = without(&self.view.waiting, &own),
      // The runner can tell of it later than it answers.
      Ok(_) => self.waiting = with(&self.waiting, &own),
      Err(_) => self.view.waiting = without(&self.view.waiting, &own),
    }
  }

  pub fn leave(&mut self) -> Option<u64> {
    self.look.take().map(|look| look.number)
  }

  pub fn opened(&mut self, number: u64, opened: Result<Reply, No>) -> bool {
    let Some(look) = self.look.as_mut().filter(|look| look.number == number) else {
      return false;
    };
    match opened {
      Ok(Reply::Opened(until)) => {
        look.until = Some(until);
        self.catch_up()
      }
      Ok(_) | Err(No::Lost(_)) => false,
      Err(no) => {
        self.look = None;
        self.view.opening = Opening::Lost { why: no.refusal().told };
        false
      }
    }
  }

  pub fn hear(&mut self, chat: &OpenChat, number: u64, news: Vec<OfLook>) -> Option<Happened> {
    self.look.as_ref().filter(|look| look.number == number)?;
    let mut happened = Happened::default();
    for news in news {
      match news {
        OfLook::Next(next) => {
          let Some(mut next) = self.look.as_mut()?.parts.join(next) else {
            continue;
          };
          match &next {
            Next::Entries(entries) | Next::Waiting { entries, .. } => {
              entries.iter().for_each(|entry| self.works.hear(entry, &mut happened))
            }
            Next::Back(to) => {
              self.works.last_end = self.works.last_end.min(*to);
              self.entered.retain(|_, entry| *entry <= *to);
            }
          }
          self.look.as_mut()?.hears(&next);
          if let Next::Waiting {
            waiting,
            planned,
            entered,
            takes_messages,
            goal,
            suggestion,
            ..
          } = &mut next
          {
            if let Some(look) = &mut self.look {
              look.has_heard_of_queue = true;
            }
            chat.read_messages(entered);
            self.entered.extend(entered.iter().copied());
            self.takes_messages = *takes_messages;
            if !waiting.is_empty() {
              self.story.sending(None);
            }
            self.goal = goal.take().map(|goal| Arc::new(*goal));
            self.suggestion = suggestion.take();
            self.planned = as_before(&self.planned, std::mem::take(planned));
            self.waiting = as_before(&self.waiting, std::mem::take(waiting));
            let is_told = |row: &Arc<Waiting>| self.waiting.iter().any(|told| told.number == row.number);
            let has_entered = |row: &Arc<Waiting>| self.entered.contains_key(&row.number);
            self.go_back_later.retain(|row| !is_told(row) && !has_entered(row));
          }
          self.story.take(next);
        }
        OfLook::Tasks(tasks) => {
          self.story.tasks(&tasks);
          self.tasks = as_before(&self.tasks, tasks);
          self.look.as_mut()?.has_heard_of_tasks = true;
        }
        OfLook::Files(files) => self.files = as_before(&self.files, files),
        OfLook::Lost(why) => {
          self.catch_up();
          self.look = None;
          self.view.opening = Opening::Lost { why };
          return Some(happened);
        }
      }
    }
    happened.has_ended = self.catch_up();
    Some(happened)
  }

  /// Until all is there that the runner had when it was asked, what was here before stays as it is. Tells whether a turn has
  /// ended after that.
  fn catch_up(&mut self) -> bool {
    let last = self.story.last();
    let Some(until) = self.look.as_ref().and_then(|look| look.caught_up_to(last)) else {
      return false;
    };
    if let Some(look) = &mut self.look {
      look.shows_its_tasks = look.has_heard_of_tasks;
    }
    self.view.opening = Opening::There;
    self.view.told = self.story.told();
    self.view.tasks = self.tasks.clone();
    self.view.files = self.files.clone();
    self.view.waiting = with(&self.waiting, &self.go_back_later);
    self.view.takes_messages = self.takes_messages;
    self.view.planned = self.planned.clone();
    self.view.goal = self.goal.clone();
    self.view.suggestion = self.suggestion.clone();
    let has_ended = self.works.last_end > until.max(self.told_end);
    self.told_end = self.told_end.max(self.works.last_end);
    has_ended
  }

  pub fn has_asked_around(&self, project: Option<String>, connection: Option<u64>) -> bool {
    self.asked_around.of == project.zip(connection)
  }

  pub fn has_asked_elsewhere(&self, folder: &str) -> bool {
    self
      .asked_around
      .of
      .as_ref()
      .is_some_and(|(before, _)| before != folder)
  }

  pub fn ask_around(&mut self, project: &str, connection: u64) -> u64 {
    let is_same = |(before, _): &(String, u64)| before == project;
    if !self.asked_around.of.as_ref().is_some_and(is_same) {
      self.view.around = None;
    }
    self.asked_around.of = Some((project.to_owned(), connection));
    self.asked_around.number += 1;
    self.asked_around.number
  }

  pub fn is_around(&mut self, number: u64, around: Surroundings) {
    if self.asked_around.number == number {
      self.view.around = Some(Arc::new(around));
    }
  }

  pub fn begin_anew(&mut self) {
    let around = self.view.around.take();
    let asked_around = std::mem::take(&mut self.asked_around);
    *self = Self::new(Opening::There);
    self.view.around = around;
    self.asked_around = asked_around;
  }
}

impl Works {
  fn hear(&mut self, entry: &Entry, happened: &mut Happened) {
    let failure = |ended: &Ended| match ended {
      Ended::Failed(failure) => Some(failure.clone()),
      _ => None,
    };
    let (account, failure): (_, Option<Failure>) = match &entry.what {
      What::Begun(begun) | What::Compacts { by: begun, .. } => {
        self.account = Some(begun.account.clone());
        return;
      }
      What::Helped(Helped {
        helper,
        what: HelperNews::Begun { by, .. },
      }) => {
        self.helper_accounts.insert(*helper, by.account.clone());
        return;
      }
      What::Ended(ended) => {
        self.last_end = entry.number;
        (self.account.as_ref(), failure(ended))
      }
      What::Compacted(Compacted::Failed(failure)) => (self.account.as_ref(), Some(failure.clone())),
      What::Helped(Helped {
        helper,
        what: HelperNews::Ended(ended),
      }) => (self.helper_accounts.get(helper), failure(ended)),
      _ => return,
    };
    if let (Some(account), Some(failure)) = (account, failure)
      && matches!(
        failure.kind,
        FailureKind::SignedOut | FailureKind::KeyRefused | FailureKind::NotInstalled
      )
    {
      happened.broke_off.push(BrokeOff {
        account: account.clone(),
        at: entry.at,
      });
    }
  }
}

fn not_sent(row: &Arc<Waiting>) -> Arc<Waiting> {
  match row.goes {
    Goes::NotSent(_) => row.clone(),
    Goes::Now | Goes::Unread | Goes::AfterStep | Goes::AfterTurn(_) => Arc::new(Waiting {
      goes: Goes::NotSent(None),
      ..Waiting::clone(row)
    }),
  }
}

/// A runner that begins anew puts them where their numbers say as well.
fn with(rows: &[Arc<Waiting>], others: &[Arc<Waiting>]) -> Arc<[Arc<Waiting>]> {
  let mut all = rows.to_vec();
  for other in others {
    if all.iter().all(|row| row.number != other.number) {
      let behind = all.iter().position(|row| row.number > other.number);
      all.insert(behind.unwrap_or(all.len()), other.clone());
    }
  }
  all.into()
}

fn without(rows: &[Arc<Waiting>], others: &[Arc<Waiting>]) -> Arc<[Arc<Waiting>]> {
  let stays = |row: &&Arc<Waiting>| others.iter().all(|other| other.number != row.number);
  rows.iter().filter(stays).cloned().collect()
}

fn as_before<T: PartialEq>(before: &Arc<[Arc<T>]>, now: Vec<T>) -> Arc<[Arc<T>]> {
  let now = now.into_iter().enumerate().map(|(at, new)| {
    let same = before.get(at).filter(|same| ***same == new);
    let same = same.or_else(|| before.iter().find(|same| ***same == new));
    same.cloned().unwrap_or_else(|| Arc::new(new))
  });
  now.collect()
}

/// The runner says the same of it once it is there again.
fn as_last_seen(goal: &Goal, at: u64) -> Arc<Goal> {
  let since = goal.since.map_or(0, |since| at.saturating_sub(since));
  Arc::new(Goal {
    worked: goal.worked + since,
    since: None,
    ..goal.clone()
  })
}

fn as_broken_off(goal: &Goal) -> Arc<Goal> {
  let state = match goal.state.is_at_work() {
    true => State::StandsStill(Why::Interrupted),
    false => goal.state.clone(),
  };
  Arc::new(Goal { state, ..goal.clone() })
}
