//! Agents that work for another one.
//!
//! A helper belongs to a chat and has a number there. It works in a conversation and through a door of its own, but at the
//! chat's desk: what it wants to do is asked about and logged like everything else in the chat.

use std::collections::BTreeMap;
use std::mem;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use simpleharness_link::chat::Begun;
pub use simpleharness_link::turn::{Helped, HelperNews};
use simpleharness_link::visible::seen;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::agent::{self, Agent, Turn};
use crate::conversation::one_line;
use crate::event::{Ended, Event, Failure, FailureKind, Step};
use crate::tools::delegate::NAME;
use crate::tools::tool::{Answer, Shelf};
use crate::tools::{Desk, find_tools};
use watched::Watched;

mod watched;

/// The most that the model gets of a helper's answer, in bytes. Codex cuts at about 40,000 characters by itself.
const MOST_OF_BEGINNING: usize = 24 * 1024;
const MOST_OF_END: usize = 8 * 1024;
/// How long the name of a helper can be, in characters.
const LONGEST_NAME: usize = 40;

/// Where helpers come from. The runner knows the accounts, the tools and the instructions; nothing here does.
pub trait Staff: Send + Sync + 'static {
  /// The agents that can be given work, by the names the person knows and the agents themselves use: `Codex`. It is asked
  /// with every request to a model, so it has to answer at once.
  fn agents(&self) -> Vec<String>;

  /// All that one of them needs to begin. The error is a whole sentence for the model.
  fn equip<'a>(&'a self, agent: &'a str) -> BoxFuture<'a, Result<Equipment, String>>;
}

/// What a helper gets for one task.
pub struct Equipment {
  pub agent: Arc<dyn Agent>,
  /// The id of the account that it works with.
  pub account: String,
  /// The same as the chat's. `delegate` may be among them: a helper does not get it.
  pub shelves: Vec<Arc<dyn Shelf>>,
  pub instructions: String,
  /// Without one the agent takes its own default, and so for the effort.
  pub model: Option<String>,
  pub effort: Option<String>,
}

/// The helpers of one chat, which owns them. Whatever else has them holds them only while one works.
pub struct Helpers {
  desk: Arc<Desk>,
  staff: Arc<dyn Staff>,
  news: mpsc::Sender<Helped>,
  /// Held by the one that works, until it is gone.
  alone: Arc<tokio::sync::Mutex<()>>,
  known: Mutex<BTreeMap<u32, Helper>>,
}

struct Helper {
  agent: String,
  /// What the person knows it by.
  name: String,
  /// The newest that its agent named. Without one it cannot go on.
  session: Option<String>,
  /// `None` until it works, also for one that worked before the runner was started.
  tools: Option<Arc<Watched>>,
  /// Of its last task.
  stop: CancellationToken,
}

/// A call of `delegate` that was checked.
pub(crate) struct Order {
  pub agent: String,
  /// What a new helper is called. Without one it is the beginning of its task.
  pub name: Option<String>,
  pub task: String,
  /// Without one a new helper begins.
  pub helper: Option<u32>,
  /// The id of the call.
  pub call: String,
  pub workspace: PathBuf,
  /// The agent that gives the task away.
  pub helper_of: String,
}

/// A helper that has its place in the chat and gets a task.
struct Entered {
  number: u32,
  name: String,
  /// The conversation it goes on with.
  session: Option<String>,
  tools: Arc<Watched>,
}

impl Helpers {
  /// `news` gets what helpers do, while they do it. The end of a helper that was stopped together with the turn that wanted
  /// it can come a moment after the end of that turn, so whoever receives has to go on receiving.
  ///
  /// `past` is what was sent there before the runner was started, in its order. With it the helpers can go on, and no number
  /// is given twice.
  pub fn new<'a>(
    desk: Arc<Desk>,
    staff: Arc<dyn Staff>,
    news: mpsc::Sender<Helped>,
    past: impl IntoIterator<Item = &'a Helped>,
  ) -> Self {
    let mut known = BTreeMap::new();
    for Helped { helper, what } in past {
      match what {
        HelperNews::Begun { by, name, .. } => {
          known.entry(*helper).or_insert_with(|| Helper::new(&by.agent, name));
        }
        HelperNews::Step(Step::Session(session)) => {
          if let Some(helper) = known.get_mut(helper) {
            helper.session = Some(session.clone());
          }
        }
        HelperNews::Step(_) | HelperNews::Ended(_) => {}
      }
    }
    Self {
      desk,
      staff,
      news,
      alone: Arc::default(),
      known: Mutex::new(known),
    }
  }

  /// For the person: ends what this one is doing, and nothing else. Whoever gave it the task is told so.
  pub fn stop(&self, helper: u32) {
    if let Some(helper) = self.known().get(&helper) {
      helper.stop.cancel();
    }
  }

  /// Waits until the one that works, if there is one, is gone with all it started.
  pub(crate) async fn idle(&self) {
    drop(self.alone.lock().await);
  }

  /// For the model's description of `delegate`.
  pub(crate) fn agents(&self) -> Vec<String> {
    self.staff.agents()
  }

  /// Whether this agent can be given work, as a new helper or as the one with this number. The error is for the model.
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

  /// Lets a helper do it, once no other one works, and waits for its answer. Dropping the future stops it with all it
  /// started. The error is for the model.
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
      tools,
    } = self.enter(&order, shelves, stop.clone());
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
    self.tell(number, begun).await;

    let turn = Turn {
      prompt: order.task,
      images: Vec::new(),
      instructions,
      workspace: order.workspace,
      tools: tools.clone(),
      model,
      effort,
      session,
    };
    let mut events = agent::start(agent, turn, stop);
    let mut said = Said::default();
    let ended = loop {
      match events.recv().await {
        Some(Event::Step(step)) => {
          said.hear(&step);
          if let Step::Session(session) = &step {
            self.remember(number, session);
          }
          self.tell(number, HelperNews::Step(find_tools::shown(step))).await;
        }
        Some(Event::End(end)) => break Ended::from(&end),
        // A turn always ends, unless the runner itself does.
        None => break Ended::Interrupted,
      }
    };
    self.tell(number, HelperNews::Ended(ended.clone())).await;
    self.answer(number, &order.agent, ended, &said, &tools.did())
  }

  /// The helper that gets the task: a new one, or the one that goes on.
  fn enter(&self, order: &Order, shelves: Vec<Arc<dyn Shelf>>, stop: CancellationToken) -> Entered {
    let mut known = self.known();
    let next = known.last_key_value().map_or(1, |(last, _)| last + 1);
    let number = order.helper.unwrap_or(next);
    let helper = known.entry(number).or_insert_with(|| {
      let name = order.name.as_deref().and_then(short).or_else(|| short(&order.task));
      Helper::new(&order.agent, name.as_deref().unwrap_or(&order.agent))
    });
    helper.stop = stop;
    // The same as before, so that it may change what it has read. A question of it names the agent it works for, and that
    // can be another one than last time.
    let same = helper.tools.take().filter(|tools| tools.helper_of() == order.helper_of);
    let tools = same.unwrap_or_else(|| Arc::new(Watched::new(self.desk.clone(), number, &order.helper_of)));
    tools.begin(shelves);
    helper.tools = Some(tools.clone());
    Entered {
      number,
      name: helper.name.clone(),
      session: helper.session.clone(),
      tools,
    }
  }

  fn remember(&self, number: u32, session: &str) {
    if let Some(helper) = self.known().get_mut(&number) {
      helper.session = Some(session.into());
    }
  }

  async fn tell(&self, helper: u32, what: HelperNews) {
    // Without a receiver the chat is gone, and with it the turn that wanted this.
    let _ = self.news.send(Helped { helper, what }).await;
  }

  /// What the model is told that gave the task. `did` says what became of the files.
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
      Ended::Failed(Failure { kind, sentence }) => {
        let sentence = sentence.trim_end_matches('.');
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
          FailureKind::Other => format!("{instead}{go_on}"),
        };
        Err(format!("{who} failed: {sentence}. {did} {what_now}"))
      }
    }
  }

  /// What can be done without this agent.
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

impl Helper {
  fn new(agent: &str, name: &str) -> Self {
    Self {
      agent: agent.into(),
      name: name.into(),
      session: None,
      tools: None,
      stop: CancellationToken::new(),
    }
  }
}

/// What a helper said in its turn.
#[derive(Default)]
struct Said {
  /// Since its last tool call. At the end this is its answer.
  last: String,
  /// The last words before that.
  before: String,
  /// It has said or done something. An agent keeps what it is told for sure only from then on, and a session can be there
  /// from an earlier task.
  begun: bool,
}

impl Said {
  fn hear(&mut self, step: &Step) {
    self.begun |= !matches!(
      step,
      Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::Retry { .. }
    );
    match step {
      Step::Text(piece) => self.last.push_str(piece),
      Step::ToolCall(_) => {
        let said = mem::take(&mut self.last);
        if !said.trim().is_empty() {
          self.before = said;
        }
      }
      Step::ToolResult { .. } | Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::Retry { .. } => {}
    }
  }
}

/// The beginning of a text as a name, in whole words. Like the title of a chat it is made of what can be seen, and `None`
/// if that is nothing.
fn short(text: &str) -> Option<String> {
  let line = text.lines().map(one_line).find(|line| !line.is_empty())?;
  let Some((end, next)) = line.char_indices().nth(LONGEST_NAME) else {
    return Some(line);
  };
  // Together with the next letter, for that tells whether a word ends there.
  let words = line[..end + next.len_utf8()].rsplit_once(char::is_whitespace);
  let cut = words.map_or(&line[..end], |(words, _)| words);
  // Once more: an emoji of several can be cut in the middle.
  Some(seen(cut).chain(['…']).collect())
}

/// Agents often begin with the result and end with what is left to do, so both are kept.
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

/// Milliseconds since 1970 as the person's clock shows them.
fn local_time(milliseconds: u64) -> Option<String> {
  let time = Timestamp::from_millisecond(milliseconds.try_into().ok()?).ok()?;
  let time = time.to_zoned_datetime(TimeZone::system());
  Some(time.strftime("%H:%M on %Y-%m-%d").to_string())
}
