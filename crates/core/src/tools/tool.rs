use std::mem::take;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use futures_util::future::BoxFuture;
use jiff::ZonedDateTime;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::approval::Need;
use super::change::FileChange;
use super::door::Asks;
use super::path::{Place, Workspace};
use super::steered::Steered;
use crate::hands::Did;
use crate::question::Who;
use crate::scripts::uses::Uses;

pub const SAYS_WHAT_IT_DOES: &str = "What it does, in five to ten words, for a user who does not read commands, in the language that \
  the user writes in. Begin with what it does: \"Checks the whole workspace for warnings\". Nothing like \"Runs a command\", which says nothing.";

pub trait Tool: Send + Sync + 'static {
  fn definition(&self) -> ToolDefinition;

  fn names_in_roles(&self) -> Vec<String> {
    vec![self.definition().name]
  }

  /// Not told to the model with every request, but found through `find_tools`.
  fn on_demand(&self) -> bool {
    false
  }

  /// Calls that may change files wait for each other, each with its question to the person.
  fn changes_files(&self) -> bool {
    false
  }

  /// Keys-holding files that a call names, also where its plan changes nothing there.
  fn named_keys(&self, _call: &Call) -> Vec<String> {
    Vec::new()
  }

  /// It changes nothing, may block, and is asked again once the person has allowed the call. Until then nothing may be
  /// told of what is outside the workspace: what a tool reads for the model, it reads in [`Act::Look`] or [`Act::Run`].
  fn plan(&self, call: &Call) -> Result<Plan, String>;
}

pub struct Call<'a> {
  /// It is the one in the steps of the turn, unless the agent's program did not tell us that one.
  pub id: &'a str,
  pub who: &'a Who,
  /// `None` where nobody has said whose agent calls.
  pub account: Option<&'a str>,
  pub arguments: &'a Value,
  pub workspace: &'a Workspace,
  pub actions: &'a Actions,
  pub(super) known: &'a dyn Fn(&Place) -> Option<String>,
  /// A plan that takes its time ends with it.
  pub given_up: &'a CancellationToken,
  /// For a plan that depends on the time: the one that is made after the yes finds what the first one has put here.
  pub asked_at: &'a OnceLock<ZonedDateTime>,
  /// Of a command in JavaScript, which gets [`Answer::value`]. It need not have read a file to change it, for the person has
  /// allowed it to do that.
  pub script: Option<&'a Arc<Uses>>,
  /// Of a helper and of a script nobody hears here: the person steers only the agent of the chat.
  pub steered: &'a Steered,
}

impl Call<'_> {
  /// The hash of the file as this agent last saw it.
  pub fn known(&self, place: &Place) -> Option<String> {
    (self.known)(place)
  }
}

/// The record of the call has what is noted here. It is written once the last clone is gone, so a tool that is stopped
/// can keep one until it knows what was still done.
#[derive(Clone, Default)]
pub struct Actions(Arc<Noted>);

#[derive(Default)]
struct Noted(Mutex<NotedContents>);

#[derive(Default)]
struct NotedContents {
  did: Vec<Did>,
  end: Option<End>,
}

type End = Box<dyn FnOnce(Vec<Did>) + Send>;

impl Actions {
  pub fn note(&self, did: Did) {
    self.0.lock().did.push(did);
  }

  pub(super) fn so_far(&self) -> Vec<Did> {
    self.0.lock().did.clone()
  }

  /// `end` must not hold a clone of this, or it never comes.
  pub(super) fn at_the_end(&self, end: impl FnOnce(Vec<Did>) + Send + 'static) {
    self.0.lock().end = Some(Box::new(end));
  }
}

impl Noted {
  fn lock(&self) -> MutexGuard<'_, NotedContents> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Drop for Noted {
  fn drop(&mut self) {
    let NotedContents { did, end } = take(&mut *self.lock());
    if let Some(end) = end {
      end(did);
    }
  }
}

pub struct Plan {
  /// Every file in [`Act::Change`] counts as changed without being named here.
  pub needs: Vec<Need>,
  pub act: Act,
}

/// For a thread that may block. The token is cancelled once nobody waits for the answer any more.
pub type Look = Box<dyn FnOnce(&CancellationToken) -> Result<Answer, String> + Send>;

pub enum Act {
  Look(Look),
  /// The door writes them, all or none.
  Change {
    /// Each file once.
    changes: Vec<FileChange>,
    answer: Answer,
  },
  /// Dropping it stops it.
  Run(Work),
  /// Of some work it shows only on the way what it needs. It asks for that itself, each time before it does it.
  Asking(Box<dyn FnOnce(Asks) -> Work + Send>),
}

pub type Work = BoxFuture<'static, Result<Answer, String>>;

impl Act {
  pub fn look(look: impl FnOnce(&CancellationToken) -> Result<Answer, String> + Send + 'static) -> Self {
    Self::Look(Box::new(look))
  }

  pub fn run(work: impl Future<Output = Result<Answer, String>> + Send + 'static) -> Self {
    Self::Run(Box::pin(work))
  }

  pub fn asking<W>(work: impl FnOnce(Asks) -> W + Send + 'static) -> Self
  where
    W: Future<Output = Result<Answer, String>> + Send + 'static,
  {
    Self::Asking(Box::new(|asks| Box::pin(work(asks))))
  }
}

#[derive(Default)]
pub struct Answer {
  pub text: String,
  pub images: Vec<super::Image>,
  /// For work that has more to show than why it failed. All others give the refusal alone.
  pub failed: bool,
  /// Only for a command in JavaScript, which would have to take the text apart again. `null` if there is too much of it, and then
  /// the text says so.
  pub value: Option<Value>,
  /// By [`Place::full`], with the hash of what the agent saw. It may change these from now on. Those in
  /// [`Act::Change`] need not be named.
  pub seen: Vec<(PathBuf, String)>,
}

impl Answer {
  pub fn too_much_for_a_script(why: String) -> Self {
    Self {
      text: why,
      failed: true,
      value: Some(Value::Null),
      ..Self::default()
    }
  }
}

impl From<String> for Answer {
  fn from(text: String) -> Self {
    Self {
      text,
      ..Self::default()
    }
  }
}

impl From<&str> for Answer {
  fn from(text: &str) -> Self {
    text.to_owned().into()
  }
}

/// The door looks at every call, for the tools can change: a server of the person's comes and goes.
pub trait Shelf: Send + Sync + 'static {
  fn tools(&self) -> Vec<Arc<dyn Tool>>;
}

impl Shelf for Vec<Arc<dyn Tool>> {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    self.clone()
  }
}
