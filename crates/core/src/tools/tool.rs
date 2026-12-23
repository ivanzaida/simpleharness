//! What one tool is, seen from the [`Door`](super::Door).
//!
//! A tool says what a call would do, and the door does it. So no tool can forget to ask or to leave a record, and the
//! person sees exactly what will happen.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::approval::Need;
use super::change::FileChange;
use super::path::{Place, Workspace};
use crate::question::Who;

/// One tool. Only the door calls it.
pub trait Tool: Send + Sync + 'static {
  fn definition(&self) -> ToolDefinition;

  /// A tool that is not told to the model with every request, but found through `find_tools`.
  fn on_demand(&self) -> bool {
    false
  }

  /// Calls that may change files wait for each other, each with its question to the person: the second one has to see
  /// what the first one did.
  fn changes_files(&self) -> bool {
    false
  }

  /// Checks the arguments and works out what the call would do, without doing any of it. It may block, and it may be
  /// asked twice for the same call: again once the person has allowed it. The error is for the model, and says what to do
  /// instead.
  ///
  /// The person may still say no. So what a tool reads for the model, it reads in [`Act::Look`] or [`Act::Run`], and a
  /// refusal in here tells nothing about what is outside the workspace.
  fn plan(&self, call: &Call) -> Result<Plan, String>;
}

/// A call on its way through the door.
pub struct Call<'a> {
  /// Of the call. It is the one in the steps of the turn, unless the agent's program did not tell us that one.
  pub id: &'a str,
  pub who: &'a Who,
  pub arguments: &'a Value,
  pub workspace: &'a Workspace,
  /// Looks up the hash of a file as this agent last saw it.
  pub(super) known: &'a dyn Fn(&Place) -> Option<String>,
}

impl Call<'_> {
  /// The hash of the file as this agent last saw it, `None` if it never did.
  pub fn known(&self, place: &Place) -> Option<String> {
    (self.known)(place)
  }
}

/// What a call would do.
pub struct Plan {
  /// What it takes beside what the door sees for itself: every file in [`Act::Change`] counts as changed without being
  /// named here. A tool that needs nothing of the person's, like a list of steps, names nothing.
  pub needs: Vec<Need>,
  pub act: Act,
}

/// Work for a thread that may block. The token is cancelled once nobody waits for the answer any more.
pub type Look = Box<dyn FnOnce(&CancellationToken) -> Result<Answer, String> + Send>;

pub enum Act {
  /// Reads, and changes nothing.
  Look(Look),
  /// Changes files, all of them or none. The door writes them.
  Change {
    /// Each file once.
    changes: Vec<FileChange>,
    answer: Answer,
  },
  /// Whatever takes its time: a command, a page, a question to the person, a helper. It is logged when it begins and when
  /// it ends. Dropping it stops it. The error is for the model; a command that fails is one.
  Run(BoxFuture<'static, Result<Answer, String>>),
}

impl Act {
  pub fn look(look: impl FnOnce(&CancellationToken) -> Result<Answer, String> + Send + 'static) -> Self {
    Self::Look(Box::new(look))
  }

  pub fn run(work: impl Future<Output = Result<Answer, String>> + Send + 'static) -> Self {
    Self::Run(Box::pin(work))
  }
}

/// What the model is told when it worked.
#[derive(Default)]
pub struct Answer {
  pub text: String,
  pub images: Vec<super::Image>,
  /// Files that the agent has seen with this, by [`Place::full`], each with the hash of what it saw. It may change them
  /// from now on. Those in [`Act::Change`] need not be named.
  pub seen: Vec<(PathBuf, String)>,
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

/// Where the door finds tools. It looks at every call, for they can change: a server of the person's comes and goes.
pub trait Shelf: Send + Sync + 'static {
  fn tools(&self) -> Vec<Arc<dyn Tool>>;
}

impl Shelf for Vec<Arc<dyn Tool>> {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    self.clone()
  }
}
