//! The door: every call of every tool goes through here. It is checked, asked about, run and logged, in this order.

use std::collections::HashMap;
use std::io;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::sync::OwnedMutexGuard;
use tokio_util::sync::CancellationToken;

use super::approval::{Approval, Grant, Mode, Need, Request, Verdict};
use super::change::{FileChange, Ready};
use super::log::{Decided, NotDone, Record, ToolLog};
use super::path::{Place, Workspace};
use super::tool::{Act, Answer, Call, Plan, Shelf, Tool};
use super::{ToolAnswer, ToolCall, ToolDefinition, Toolbox, find_tools};
use crate::question::{Questions, Who};

/// What a chat begins with.
pub struct Setup {
  pub workspace: PathBuf,
  /// Folders that count as part of the workspace.
  pub trusted: Vec<PathBuf>,
  pub mode: Mode,
  pub log: ToolLog,
  pub questions: Questions,
}

/// What all agents of one chat share: the workspace, what may run, and the log.
pub struct Desk {
  workspace: Workspace,
  approval: Approval,
  /// Held by a call that may change files until it is over.
  changing: Arc<tokio::sync::Mutex<()>>,
  log: Mutex<ToolLog>,
}

impl Desk {
  pub fn open(setup: Setup) -> io::Result<Arc<Self>> {
    Ok(Arc::new(Self {
      workspace: Workspace::open(&setup.workspace, &setup.trusted)?,
      approval: Approval::new(setup.mode, setup.questions),
      changing: Arc::default(),
      log: Mutex::new(setup.log),
    }))
  }

  pub fn approval(&self) -> &Approval {
    &self.approval
  }

  pub fn workspace(&self) -> &Workspace {
    &self.workspace
  }

  /// Asks the person about a call, and keeps what else they allow with it. The error is for the model.
  async fn ask(&self, who: &Who, request: &Request) -> Result<(), String> {
    match self.approval.ask(who, request).await? {
      Some(Grant::Folder(folder)) => self.workspace.trust(folder),
      Some(grant) => self.approval.keep(grant),
      None => {}
    }
    Ok(())
  }

  fn log(&self) -> MutexGuard<'_, ToolLog> {
    self.log.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// The tools as one agent gets them. A chat has one, whichever agent answers; each helper has its own.
pub struct Door(Arc<Inner>);

struct Inner {
  desk: Arc<Desk>,
  shelves: Vec<Arc<dyn Shelf>>,
  helper_of: Option<String>,
  /// For each agent, the files it has seen, by [`Place::full`], and their hash at that time.
  known: Mutex<HashMap<String, HashMap<PathBuf, String>>>,
}

impl Door {
  pub fn new(desk: Arc<Desk>, shelves: Vec<Arc<dyn Shelf>>) -> Self {
    Self::with(desk, shelves, None)
  }

  /// For an agent that works for another one. It asks and logs at the same desk, and has seen none of the files yet.
  pub fn for_helper(desk: Arc<Desk>, shelves: Vec<Arc<dyn Shelf>>, helper_of: &str) -> Self {
    Self::with(desk, shelves, Some(helper_of.into()))
  }

  fn with(desk: Arc<Desk>, shelves: Vec<Arc<dyn Shelf>>, helper_of: Option<String>) -> Self {
    Self(Arc::new(Inner {
      desk,
      shelves,
      helper_of,
      known: Mutex::default(),
    }))
  }
}

impl Toolbox for Door {
  fn definitions(&self) -> Vec<ToolDefinition> {
    let tools = self.0.tools();
    let offered = tools.iter().filter(|tool| !tool.on_demand());
    offered.map(|tool| tool.definition()).collect()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    let given_up = CancellationToken::new();
    let visit = Arc::new(Visit {
      door: self.0.clone(),
      who: Who {
        agent: agent.into(),
        helper_of: self.0.helper_of.clone(),
      },
      given_up: given_up.clone(),
    });
    Box::pin(async move {
      let _guard = given_up.drop_guard();
      visit.run(call).await
    })
  }
}

impl Inner {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    self.shelves.iter().flat_map(|shelf| shelf.tools()).collect()
  }

  fn find(&self, name: &str) -> Result<Arc<dyn Tool>, String> {
    let tools = self.tools();
    if let Some(tool) = tools.iter().find(|tool| tool.definition().name == name) {
      return Ok(tool.clone());
    }
    let offered = tools.iter().filter(|tool| !tool.on_demand());
    let names: Vec<_> = offered.map(|tool| format!("`{}`", tool.definition().name)).collect();
    Err(format!(
      "There is no tool `{name}`. The tools are {}.",
      names.join(", ")
    ))
  }

  fn known(&self) -> MutexGuard<'_, HashMap<String, HashMap<PathBuf, String>>> {
    self.known.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// One call, from its arrival to its answer.
struct Visit {
  door: Arc<Inner>,
  who: Who,
  /// Cancelled once nobody waits for the answer any more.
  given_up: CancellationToken,
}

type Changing = Option<OwnedMutexGuard<()>>;
/// What the person has said to a call that asked: yes to exactly this, or no, in a sentence for the model.
type Said = Result<Request, String>;

/// How far a call has come on its way.
enum Next {
  Answered(ToolAnswer),
  /// The person has to allow it.
  Ask(Request),
  /// It is logged as begun, and its end will be however this is dropped: the work first, then what logs it.
  Run(BoxFuture<'static, Result<Answer, String>>, Open),
}

impl Visit {
  async fn run(self: Arc<Self>, call: ToolCall) -> ToolAnswer {
    let (call, tool) = match find_tools::meant(call.clone()) {
      Ok(meant) => {
        let tool = self.door.find(&meant.tool);
        (Arc::new(meant), tool)
      }
      Err(refusal) => (Arc::new(call), Err(refusal)),
    };
    let mut changing = match &tool {
      Ok(tool) if tool.changes_files() => Some(self.door.desk.changing.clone().lock_owned().await),
      _ => None,
    };
    let mut said = None;
    let answer = loop {
      let next;
      (next, changing) = self.clone().begin(call.clone(), tool.clone(), said, changing).await;
      match next {
        Next::Answered(answer) => break answer,
        Next::Run(work, open) => break open.finish(work).await,
        Next::Ask(request) => said = Some(self.door.desk.ask(&self.who, &request).await.map(|()| request)),
      }
    };
    drop(changing);
    answer
  }

  /// Goes as far as it can without waiting for a person or for something slow. `changing` goes along, so that the next
  /// change waits for this one also when nobody waits for its answer any more.
  async fn begin(
    self: Arc<Self>,
    call: Arc<ToolCall>,
    tool: Result<Arc<dyn Tool>, String>,
    said: Option<Said>,
    changing: Changing,
  ) -> (Next, Changing) {
    // Work with files blocks. Here it also goes on to its end when this future is dropped, so that a change and its
    // record stay together.
    let work = tokio::task::spawn_blocking(move || (self.step(&call, tool, said), changing));
    work.await.unwrap_or_else(|error| {
      tracing::error!(%error, "a tool broke");
      (Next::Answered(broken()), None)
    })
  }

  fn step(self: &Arc<Self>, call: &Arc<ToolCall>, tool: Result<Arc<dyn Tool>, String>, said: Option<Said>) -> Next {
    // After a stop, nothing that was still waiting begins.
    if self.given_up.is_cancelled() {
      return Next::Answered(ToolAnswer::failed("The call was given up."));
    }
    let allowed = match said.transpose() {
      Ok(allowed) => allowed,
      Err(no) => return Next::Answered(self.refuse(call, no, Some(Decided::Refused))),
    };
    let known = |place: &Place| self.door.known().get(&self.who.agent)?.get(&place.full).cloned();
    let plan = tool.and_then(|tool| {
      tool.plan(&Call {
        id: &call.id,
        who: &self.who,
        arguments: &call.arguments,
        workspace: &self.door.desk.workspace,
        known: &known,
      })
    });
    let Plan { mut needs, act } = match plan {
      Ok(plan) => plan,
      Err(refusal) => return Next::Answered(self.refuse(call, refusal, None)),
    };
    let (act, changes) = match act {
      Act::Change { changes, answer } => (Err(answer), changes),
      act => (Ok(act), Vec::new()),
    };
    needs.extend(changes.iter().map(|change| Need::Change(change.place.clone())));
    let changes = Arc::new(changes);
    let decided = match allowed {
      // The person has allowed what they were shown, and nothing else.
      Some(shown) if shown.needs == needs && shown.changes == changes => Decided::Person,
      Some(_) => {
        let refusal = "What this call would do has changed while the user was asked about it. Nothing was done; call the \
                       tool again.";
        return Next::Answered(self.refuse(call, refusal.into(), None));
      }
      None => match self.door.desk.approval.verdict(&self.door.desk.workspace, call, &needs) {
        Verdict::Runs(decided) => decided,
        Verdict::Asks(offers) => {
          return Next::Ask(Request {
            call: ToolCall::clone(call),
            needs,
            changes,
            offers,
          });
        }
      },
    };
    match act {
      Err(answer) => Next::Answered(self.change(call, &changes, answer, decided)),
      Ok(Act::Look(look)) => Next::Answered(match look(&self.given_up) {
        Ok(answer) => self.answer(call, answer, decided),
        Err(refusal) => self.refuse(call, refusal, Some(decided)),
      }),
      Ok(Act::Run(work)) => {
        let begun = Record::begun(&self.who, call, decided);
        match self.door.desk.log().append(&begun, || Ok(())) {
          Err(NotDone::Record(error)) => Next::Answered(not_logged(&error)),
          _ => {
            let open = Open {
              visit: self.clone(),
              call: call.clone(),
              decided,
              answer: Some(ToolAnswer::failed("The call was stopped before it was over.")),
            };
            Next::Run(work, open)
          }
        }
      }
      Ok(Act::Change { .. }) => unreachable!("taken apart above"),
    }
  }

  fn change(&self, call: &ToolCall, changes: &[FileChange], answer: Answer, decided: Decided) -> ToolAnswer {
    // Before the record is written, so that after it only the last step can still fail.
    let ready = match Ready::make(changes) {
      Ok(ready) => ready,
      Err(refusal) => return self.refuse(call, refusal, Some(decided)),
    };
    let told = ToolAnswer::ok(answer.text.clone());
    let records = changes.iter().map(FileChange::record).collect();
    let record = Record::new(&self.who, call, &told, records, Some(decided));
    let done = self.door.desk.log().append(&record, || ready.put());
    match done {
      Ok(()) => {
        self.has_seen(&answer);
        let mut known = self.door.known();
        let known = known.entry(self.who.agent.clone()).or_default();
        for change in changes {
          match &change.after {
            Some(after) => known.insert(change.place.full.clone(), after.hash.clone()),
            None => known.remove(&change.place.full),
          };
        }
        ToolAnswer {
          images: answer.images,
          ..told
        }
      }
      Err(NotDone::Record(error)) => not_logged(&error),
      Err(NotDone::Act(refusal)) => self.refuse(call, refusal, Some(decided)),
    }
  }

  fn answer(&self, call: &ToolCall, answer: Answer, decided: Decided) -> ToolAnswer {
    let told = ToolAnswer {
      text: answer.text.clone(),
      images: answer.images.clone(),
      failed: false,
    };
    let told = self.logged(call, told, Some(decided));
    if !told.failed {
      self.has_seen(&answer);
    }
    told
  }

  fn refuse(&self, call: &ToolCall, refusal: String, decided: Option<Decided>) -> ToolAnswer {
    self.logged(call, ToolAnswer::failed(refusal), decided)
  }

  /// The answer to a call that changed nothing. Without a record there is no answer either.
  fn logged(&self, call: &ToolCall, answer: ToolAnswer, decided: Option<Decided>) -> ToolAnswer {
    let record = Record::new(&self.who, call, &answer, Vec::new(), decided);
    match self.door.desk.log().append(&record, || Ok(())) {
      Err(NotDone::Record(error)) => not_logged(&error),
      _ => answer,
    }
  }

  fn has_seen(&self, answer: &Answer) {
    let mut known = self.door.known();
    known
      .entry(self.who.agent.clone())
      .or_default()
      .extend(answer.seen.iter().cloned());
  }
}

/// A call that is logged as begun. Dropping it logs its end.
struct Open {
  visit: Arc<Visit>,
  call: Arc<ToolCall>,
  decided: Decided,
  answer: Option<ToolAnswer>,
}

impl Open {
  /// Waits for the work.
  async fn finish(mut self, work: BoxFuture<'static, Result<Answer, String>>) -> ToolAnswer {
    // This owns the work, so that it is gone before `self` is, also when the whole is dropped here.
    let done = AssertUnwindSafe(work).catch_unwind().await;
    let answer = match done {
      Ok(Ok(answer)) => {
        self.visit.has_seen(&answer);
        ToolAnswer {
          text: answer.text,
          images: answer.images,
          failed: false,
        }
      }
      Ok(Err(refusal)) => ToolAnswer::failed(refusal),
      Err(_) => broken(),
    };
    self.answer = Some(answer.clone());
    // On a thread where it may block. If that broke, the record is written all the same when `self` is dropped there.
    let _ = tokio::task::spawn_blocking(move || drop(self)).await;
    answer
  }
}

impl Drop for Open {
  fn drop(&mut self) {
    let Some(answer) = self.answer.take() else { return };
    let record = Record::new(&self.visit.who, &self.call, &answer, Vec::new(), Some(self.decided));
    // It happened, and that it began is in the log. So the agent gets its answer whatever becomes of this record.
    if let Err(NotDone::Record(error)) = self.visit.door.desk.log().append(&record, || Ok(())) {
      tracing::error!(%error, tool = self.call.tool, "the end of a call could not be logged");
    }
  }
}

fn broken() -> ToolAnswer {
  ToolAnswer::failed("The tool broke because of a fault in simpleharness. Tell the user.")
}

fn not_logged(error: &io::Error) -> ToolAnswer {
  ToolAnswer::failed(format!(
    "The tool log cannot be written: {error}. So nothing was done. Tell the user."
  ))
}
