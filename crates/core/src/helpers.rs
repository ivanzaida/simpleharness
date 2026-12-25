use std::collections::BTreeMap;
use std::mem;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use simpleharness_link::chat::Begun;
use simpleharness_link::told;
use simpleharness_link::turn::take_back;
pub use simpleharness_link::turn::{Helped, HelperNews};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::agent::{self, Agent, Turn};
use crate::conversation::{CutOff, Forgotten, MailOfHelpers, beginning};
use crate::event::{Ended, Event, Failure, FailureKind, Step};
use crate::tools::delegate::NAME;
use crate::tools::tool::{Answer, Shelf};
use crate::tools::{Desk, find_tools};
use watched::Watched;

mod watched;

/// Together below the about 40,000 characters at which Codex cuts by itself.
const MOST_OF_BEGINNING: usize = 24 * 1024;
const MOST_OF_END: usize = 8 * 1024;
const LONGEST_NAME: usize = 40;

pub trait Staff: Send + Sync + 'static {
  /// Asked with every request to a model, so it has to answer at once.
  fn agents(&self) -> Vec<String>;

  /// The error is a whole sentence for the model.
  fn equip<'a>(&'a self, agent: &'a str) -> BoxFuture<'a, Result<Equipment, String>>;
}

pub struct Equipment {
  pub agent: Arc<dyn Agent>,
  pub account: String,
  pub shelves: Vec<Arc<dyn Shelf>>,
  pub instructions: String,
  pub model: Option<String>,
  pub effort: Option<String>,
}

pub struct Helpers {
  desk: Arc<Desk>,
  staff: Arc<dyn Staff>,
  news: mpsc::Sender<Helped>,
  alone: Arc<tokio::sync::Mutex<()>>,
  known: Mutex<BTreeMap<u32, Helper>>,
  /// `None` where no chat has anything for them.
  mail: Option<MailOfHelpers>,
}

/// It has to hear all that the helpers of a chat have ever sent, or a number would be given twice.
#[derive(Default)]
pub struct Past(BTreeMap<u32, Helper>);

struct Helper {
  agent: String,
  name: String,
  session: Option<String>,
  cut_off: CutOff,
  /// `None` also for one that worked before the runner was started.
  tools: Option<Arc<Watched>>,
  stop: CancellationToken,
}

pub(crate) struct Order {
  pub agent: String,
  pub name: Option<String>,
  pub task: String,
  pub helper: Option<u32>,
  pub call: String,
  pub workspace: PathBuf,
  pub helper_of: String,
}

struct Entered {
  number: u32,
  name: String,
  session: Option<String>,
  cut_off: CutOff,
  tools: Arc<Watched>,
}

impl Helpers {
  /// `news` has to be received also after the turn: the end of a helper stopped with it can come a moment later.
  pub fn new(desk: Arc<Desk>, staff: Arc<dyn Staff>, news: mpsc::Sender<Helped>, Past(known): Past) -> Self {
    Self {
      desk,
      staff,
      news,
      alone: Arc::default(),
      known: Mutex::new(known),
      mail: None,
    }
  }

  pub(crate) fn with_mail(self, mail: MailOfHelpers) -> Self {
    Self {
      mail: Some(mail),
      ..self
    }
  }

  pub fn stop(&self, helper: u32) {
    if let Some(helper) = self.known().get(&helper) {
      helper.stop.cancel();
    }
  }

  pub(crate) async fn idle(&self) {
    drop(self.alone.lock().await);
  }

  pub(crate) fn forget(&self, forgotten: &Forgotten) {
    let mut known = self.known();
    known.retain(|helper, _| !forgotten.gone.contains(helper));
    for number in &forgotten.still_there {
      if let Some(helper) = known.get_mut(number) {
        *helper = Helper::new(&helper.agent, &helper.name);
      }
    }
  }

  pub(crate) fn agents(&self) -> Vec<String> {
    self.staff.agents()
  }

  pub(crate) fn check(&self, agent: &str, helper: Option<u32>) -> Result<(), String> {
    let agents = self.agents();
    if agents.is_empty() {
      return Err("No agent can be given work now. Do the task yourself.".into());
    }
    if !agents.iter().any(|name| name == agent) {
      return Err(format!(
        "There is no such agent. `agent` has to be one of {}.",
        listed(&agents)
      ));
    }
    if let Some(number) = helper {
      let known = self.known();
      let Some(helper) = known.get(&number) else {
        return Err(format!(
          "There is no helper {number} in this conversation. Leave out `helper` to give the task to a new one."
        ));
      };
      if helper.agent != agent {
        return Err(format!(
          "Helper {number} is `{}`. Give that as `agent`, or leave out `helper` for a new one.",
          helper.agent
        ));
      }
      if helper.session.is_none() {
        return Err(format!(
          "Helper {number} did not come far enough to go on. Leave out `helper`, and give the whole task to a new one."
        ));
      }
    }
    Ok(())
  }

  /// Dropping the future stops the helper with all it started.
  pub(crate) async fn give(self: Arc<Self>, order: Order) -> Result<Answer, String> {
    let alone = self.alone.clone().lock_owned().await;
    let stop = CancellationToken::new();
    let _stopped_with_this = stop.clone().drop_guard();
    // On a task of its own, so that its end is told also when nobody waits for its answer any more, and the next one
    // begins only after that.
    let work = tokio::spawn(async move {
      let answer = self.work(order, stop).await;
      drop(alone);
      answer
    });
    work.await.unwrap_or_else(|error| {
      tracing::error!(%error, "a helper broke");
      Err("The helper broke because of a fault in simpleharness. Tell the user, and do the task yourself.".into())
    })
  }

  async fn work(&self, order: Order, stop: CancellationToken) -> Result<Answer, String> {
    let equipment = tokio::select! {
      biased;
      () = stop.cancelled() => return Err("The call was given up.".into()),
      equipment = self.staff.equip(&order.agent) => equipment,
    };
    let Equipment {
      agent,
      account,
      shelves,
      instructions,
      model,
      effort,
    } = equipment.map_err(|why| {
      format!(
        "`{}` cannot begin: {why} {}",
        order.agent,
        self.instead_of(&order.agent)
      )
    })?;
    let Entered {
      number,
      name,
      session,
      cut_off,
      tools,
    } = self.enter(&order, shelves, &account, stop.clone());
    let begun = HelperNews::Begun {
      by: Begun {
        agent: order.agent.clone(),
        account,
        model: model.clone(),
        effort: effort.clone(),
      },
      name,
      task: order.task.clone(),
      call: order.call,
    };
    tell(&self.news, number, begun).await;

    let prompt = match agent.keeps_what_was_cut_off() {
      true => order.task,
      false => cut_off.told_before(order.task),
    };
    let turn = Turn {
      prompt,
      images: Vec::new(),
      instructions,
      workspace: order.workspace,
      tools: tools.clone(),
      model,
      effort,
      session,
      in_words: None,
      parts: Vec::new(),
    };
    let mut said = Said::default();
    let mail = self.mail.as_ref().map(|mail| mail.of(number)).unwrap_or_default();
    let work = self.hear(number, agent::start_with_mail(agent, turn, mail, stop), &mut said);
    let ended = to_its_end(&self.news, number, work).await;
    self.remember(number, &HelperNews::Ended(ended.clone()));
    self.answer(number, &order.agent, ended, &said, &tools.did())
  }

  async fn hear(&self, number: u32, mut events: mpsc::Receiver<Event>, said: &mut Said) -> Ended {
    loop {
      match events.recv().await {
        Some(Event::Step(step)) => {
          said.hear(&step);
          let news = HelperNews::Step(find_tools::shown(step));
          self.remember(number, &news);
          tell(&self.news, number, news).await;
        }
        Some(Event::Took(with)) => {
          let all = self.mail.as_ref().map(|mail| mail.taken(number, with));
          tell(&self.news, number, HelperNews::Woken(all.unwrap_or_default())).await;
        }
        Some(Event::End(end)) => return Ended::from(&end),
        // A turn always ends, unless the runner itself does.
        None => return Ended::Interrupted,
      }
    }
  }

  fn enter(&self, order: &Order, shelves: Vec<Arc<dyn Shelf>>, account: &str, stop: CancellationToken) -> Entered {
    let mut known = self.known();
    let next = known.last_key_value().map_or(1, |(last, _)| last + 1);
    let number = order.helper.unwrap_or(next);
    let helper = known.entry(number).or_insert_with(|| {
      let short = |text: &str| beginning(text, LONGEST_NAME);
      let name = order.name.as_deref().and_then(short).or_else(|| short(&order.task));
      Helper::new(&order.agent, name.as_deref().unwrap_or(&order.agent))
    });
    helper.stop = stop;
    // The same one knows which files the helper has read, so it may change them. For another agent it has to be a new
    // one: its questions name whom the helper works for.
    let same = helper.tools.take().filter(|tools| tools.helper_of() == order.helper_of);
    let tools = same.unwrap_or_else(|| Arc::new(Watched::new(self.desk.clone(), number, &order.helper_of)));
    tools.begin(shelves, account);
    helper.tools = Some(tools.clone());
    Entered {
      number,
      name: helper.name.clone(),
      session: helper.session.clone(),
      cut_off: helper.cut_off.clone(),
      tools,
    }
  }

  fn remember(&self, number: u32, news: &HelperNews) {
    if let Some(helper) = self.known().get_mut(&number) {
      helper.hear(news);
    }
  }

  fn answer(&self, number: u32, agent: &str, ended: Ended, said: &Said, did: &str) -> Result<Answer, String> {
    let who = format!("Helper {number} (`{agent}`)");
    let goes_on = self.known().get(&number).is_some_and(|helper| helper.session.is_some());
    let has_task = said.begun || ended == Ended::Done;
    let go_on = match (goes_on, has_task) {
      (true, true) => format!(" To go on with it, call `{NAME}` with `helper` {number}."),
      (true, false) => format!(
        " It had not begun yet, so it may not remember this task. To give it the task again, call `{NAME}` with \
         `helper` {number} and all of the task."
      ),
      (false, _) => String::new(),
    };
    match ended {
      Ended::Done if !said.last.trim().is_empty() => {
        Ok(format!("{who} is done.{go_on} It says:\n\n{}", cut(said.last.trim())).into())
      }
      Ended::Done => {
        let mut text = format!("{who} is done, and ended without a word. {did}{go_on}");
        if !said.before.is_empty() {
          text += &format!("\n\nBefore its last step it had said:\n\n{}", cut(said.before.trim()));
        }
        Ok(text.into())
      }
      Ended::Stopped | Ended::Interrupted => Err(format!(
        "The user stopped helper {number} (`{agent}`) before it was done. {did} Do not give the task away again by \
         yourself; ask the user how to go on.{go_on}"
      )),
      Ended::Failed(Failure { kind, told }) => {
        let sentence = told.sentence.trim_end_matches('.');
        let instead = self.instead_of(agent);
        let what_now = match kind {
          FailureKind::NotInstalled | FailureKind::SignedOut | FailureKind::KeyRefused => {
            format!("Only the user can put that right. {instead}{go_on}")
          }
          FailureKind::AtLimit { until } => match until.and_then(local_time) {
            Some(time) => format!("It can be used again at {time}. {instead}{go_on}"),
            None => format!("{instead}{go_on}"),
          },
          FailureKind::SessionLost => "Leave out `helper`, and give the whole task to a new one.".into(),
          FailureKind::Picture(_) | FailureKind::Other => format!("{instead}{go_on}"),
        };
        Err(format!("{who} failed: {sentence}. {did} {what_now}"))
      }
    }
  }

  fn instead_of(&self, agent: &str) -> String {
    let mut others = self.agents();
    others.retain(|name| name != agent);
    match others.is_empty() {
      true => "Do the task yourself.".into(),
      false => format!(
        "Do the task yourself, or give it to another agent: {}.",
        listed(&others)
      ),
    }
  }

  fn known(&self) -> MutexGuard<'_, BTreeMap<u32, Helper>> {
    self.known.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

async fn tell(news: &mpsc::Sender<Helped>, helper: u32, what: HelperNews) {
  // Without a receiver the chat is gone, and with it the turn that wanted this.
  let _ = news.send(Helped { helper, what }).await;
}

/// The chat counts as working from the moment it hears that a helper has begun until it hears the end. So that is told also
/// when `work` panics.
async fn to_its_end(news: &mpsc::Sender<Helped>, helper: u32, work: impl Future<Output = Ended>) -> Ended {
  let ended = AssertUnwindSafe(work).catch_unwind().await.unwrap_or_else(|_| {
    tracing::error!(helper, "a helper broke");
    Ended::Failed(Failure {
      kind: FailureKind::Other,
      told: told!("agent.fault"),
    })
  });
  tell(news, helper, HelperNews::Ended(ended.clone())).await;
  ended
}

impl Past {
  pub fn hear(&mut self, Helped { helper, what }: &Helped) {
    if let HelperNews::Begun { by, name, .. } = what {
      self.0.entry(*helper).or_insert_with(|| Helper::new(&by.agent, name));
    } else if let Some(helper) = self.0.get_mut(helper) {
      helper.hear(what);
    }
  }
}

impl Helper {
  fn new(agent: &str, name: &str) -> Self {
    Self {
      agent: agent.into(),
      name: name.into(),
      session: None,
      cut_off: CutOff::default(),
      tools: None,
      stop: CancellationToken::new(),
    }
  }

  fn hear(&mut self, news: &HelperNews) {
    match news {
      HelperNews::Step(Step::Session(session)) => self.session = Some(session.clone()),
      HelperNews::Step(step) => self.cut_off.hear(&self.agent, step),
      HelperNews::Ended(Ended::Done) => self.cut_off = CutOff::default(),
      HelperNews::Begun { .. } | HelperNews::Woken(_) | HelperNews::Ended(_) => {}
    }
  }
}

#[derive(Default)]
struct Said {
  last: String,
  before: String,
  /// Only from then on an agent has surely kept its task: a session alone can be that of an earlier one.
  begun: bool,
}

impl Said {
  fn hear(&mut self, step: &Step) {
    self.begun |= !matches!(
      step,
      Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::Retry { .. } | Step::SumsUp(_)
    );
    match step {
      Step::Text(piece) => self.last.push_str(piece),
      Step::TakenBack(bytes) => take_back(&mut self.last, &mut { *bytes }),
      Step::ToolCall(_) => {
        let said = mem::take(&mut self.last);
        if !said.trim().is_empty() {
          self.before = said;
        }
      }
      Step::ToolResult { .. }
      | Step::Context(_)
      | Step::Usage(_)
      | Step::Session(_)
      | Step::Retry { .. }
      | Step::SumsUp(_) => {}
    }
  }
}

fn cut(text: &str) -> String {
  if text.len() <= MOST_OF_BEGINNING + MOST_OF_END {
    return text.into();
  }
  let beginning = text.floor_char_boundary(MOST_OF_BEGINNING);
  let end = text.ceil_char_boundary(text.len() - MOST_OF_END);
  format!(
    "{}\n\n[{} KB in the middle are left out here. Ask the helper for what you miss.]\n\n{}",
    &text[..beginning],
    (end - beginning).div_ceil(1024),
    &text[end..]
  )
}

fn listed(names: &[String]) -> String {
  let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
  names.join(", ")
}

fn local_time(milliseconds: u64) -> Option<String> {
  let time = Timestamp::from_millisecond(milliseconds.try_into().ok()?).ok()?;
  let time = time.to_zoned_datetime(TimeZone::system());
  Some(time.strftime("%H:%M on %Y-%m-%d").to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn delegate_ends_a_helper_whose_task_breaks() {
    let (news, mut told) = mpsc::channel(1);
    let ended = to_its_end(&news, 3, async { panic!("on purpose") }).await;
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
    let helped = told.recv().await.unwrap();
    assert_eq!((helped.helper, helped.what), (3, HelperNews::Ended(ended)));
  }
}
