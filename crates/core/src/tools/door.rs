use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use crate::tools::log::By;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use jiff::ZonedDateTime;
use serde_json::Value;
use simpleharness_link::scripts::{NotNamed, Script};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tokio_util::task::task_tracker::TaskTrackerToken;
use url::Url;

use super::approval::{Approval, Grant, Mode, Need, NotAllowed, Request, Verdict};
use super::change::{Changes, FileChange, Ready};
use super::changing::{Changing, door_of};
use super::in_worktrees::{self, AtWork};
use super::log::{About, Decided, NotDone, Record, ToolLog};
use super::path::{OwnData, Place, Workspace, holds_keys, plain, shortened};
use super::steered::Steered;
use super::tool::{Act, Actions, Answer, Call, Plan, Shelf, Tool, Work};
use super::written::{Writer, Written};
use super::{ToolAnswer, ToolCall, ToolDefinition, Toolbox, find_tools, plan_first};
use crate::conversation::WithMark;
use crate::hidden::{Hidden, MARK};
use crate::question::{Questions, Who};
use crate::scripts::uses::Uses;
use crate::scripts::{named, written};
use crate::secrets::Covers;
use crate::worktrees;

const LONGEST_PATH: usize = 4096;
const IS_BEING_DELETED: &str = "Somebody is just deleting the worktree in which this would work, or looks at what would be lost with it. \
                                Nothing was done. Try it again if you still need it: if it is gone by then, the answer says so.";
const NAMED_BY_A_SECRET: &str = "The name of the file has a secret of the user in it, and the chat would keep that name. Nothing was done; take \
                                 another name.";
const NAMED_AS_A_COVERED_ONE: &str = "The chat shows another file by this name already, for that one has a secret of the user in its own. Nothing was done; \
                                      take another name.";
const LOSES_A_SECRET: &str = "The file has a secret of the user in it, which you read as `[hidden]`, and this would write that word in its \
                              place. Nothing was done; change only the other parts of the file, with `edit_file`.";

pub struct Setup {
  pub workspace: PathBuf,
  pub trusted: Vec<PathBuf>,
  /// The runner's own data, which is never a part of the workspace.
  pub data: Option<OwnData>,
  pub mode: Mode,
  pub log: ToolLog,
  pub questions: Questions,
  /// Without a chat that takes note of a change here, nothing is changed.
  pub changes: Changes,
}

struct Worktree {
  top: PathBuf,
  mark: String,
}

type Changer = Arc<tokio::sync::Mutex<()>>;

pub struct Desk {
  workspace: Workspace,
  approval: Arc<Approval>,
  /// One for each agent of the chat. A question about a change keeps only that agent from the next one.
  changers: Arc<Mutex<Vec<Weak<tokio::sync::Mutex<()>>>>>,
  changing_folder: Changer,
  worktree: Mutex<Option<Worktree>>,
  /// Of all the agents of the chat. Always closed, so that it can be waited for at any time.
  working: TaskTracker,
  log: Arc<Mutex<ToolLog>>,
  pub(crate) changes: Changes,
  /// The secrets that a command of the chat has had. No agent reads one, wherever a command has left it.
  hidden: Hidden,
  covers: Arc<OnceLock<Arc<Covers>>>,
  covered_names: Arc<Mutex<CoveredNames>>,
  writer: Writer,
  held_by_others: Arc<OnceLock<Box<Holds>>>,
  steered: OnceLock<Steered>,
  view_context: Arc<AtomicU64>,
  is_of_a_helper: bool,
}

/// By these the chat tells the files apart that are named by a secret, both from one another and from a file that is really called
/// `[hidden].txt`. Nothing that is saved says which file it was, so after a new start it gets another one.
#[derive(Default)]
struct CoveredNames {
  by_file: HashMap<(String, PathBuf), String>,
  /// In small letters, as the next.
  covered: HashSet<String>,
  real: HashSet<String>,
}

impl CoveredNames {
  fn of(&mut self, covered: String, full: &Path, root: &Path) -> String {
    let file = (covered, full.to_owned());
    if let Some(name) = self.by_file.get(&file) {
      return name.clone();
    }
    let numbered = (2..).map(|number| format!("{} ({number})", file.0));
    let is_free = |name: &String| {
      let small = name.to_lowercase();
      let is_known = self.covered.contains(&small) || self.real.contains(&small);
      !is_known && root.join(name).symlink_metadata().is_err()
    };
    let name = [file.0.clone()].into_iter().chain(numbered).find(is_free);
    let name = name.expect("there is always a next number");
    self.covered.insert(name.to_lowercase());
    self.by_file.insert(file, name.clone());
    name
  }
}

/// The text is the refusal.
pub(crate) type Holds = dyn Fn(&Path) -> Option<String> + Send + Sync;

enum Allowed {
  ByAnswer(Option<Grant>),
  /// With something that the person has allowed while this question waited behind another one.
  Meanwhile,
}

impl Desk {
  pub fn open(setup: Setup) -> io::Result<Arc<Self>> {
    let working = TaskTracker::new();
    working.close();
    let workspace = Workspace::open(&setup.workspace, &setup.trusted, setup.data.as_ref())?;
    Ok(Arc::new(Self {
      changing_folder: door_of(workspace.root()),
      workspace,
      approval: Arc::new(Approval::new(setup.mode, setup.questions)),
      changers: Arc::default(),
      worktree: Mutex::default(),
      working,
      log: Arc::new(Mutex::new(setup.log)),
      changes: setup.changes,
      hidden: Hidden::default(),
      covers: Arc::default(),
      covered_names: Arc::default(),
      writer: Writer::default(),
      held_by_others: Arc::default(),
      steered: OnceLock::new(),
      view_context: Arc::default(),
      is_of_a_helper: false,
    }))
  }

  /// For a helper with a folder of its own. The mode, what is allowed, the trusted folders and the log are those of the chat. It
  /// blocks.
  pub fn beside(&self, folder: &Path) -> io::Result<Arc<Self>> {
    let workspace = self.workspace.beside(folder)?;
    Ok(Arc::new(Self {
      changing_folder: door_of(workspace.root()),
      workspace,
      approval: self.approval.clone(),
      changers: self.changers.clone(),
      worktree: Mutex::default(),
      working: self.working.clone(),
      log: self.log.clone(),
      changes: self.changes.clone(),
      hidden: self.hidden.clone(),
      covers: self.covers.clone(),
      covered_names: self.covered_names.clone(),
      writer: self.writer.clone(),
      held_by_others: self.held_by_others.clone(),
      steered: OnceLock::new(),
      view_context: self.view_context.clone(),
      is_of_a_helper: true,
    }))
  }

  pub fn hears_steering(&self, steered: Steered) {
    let _ = self.steered.set(steered);
  }

  /// It may block.
  pub(crate) fn refuses_what_is_held(&self, holds: impl Fn(&Path) -> Option<String> + Send + Sync + 'static) {
    let _ = self.held_by_others.set(Box::new(holds));
  }

  fn held(&self, needs: &[Need]) -> Option<String> {
    let holds = self.held_by_others.get()?;
    needs.iter().find_map(|need| match need {
      Need::Change(place) => holds(&place.full),
      Need::ServerTool { arguments, .. } => self.named_in(arguments).iter().find_map(|file| holds(file)),
      _ => None,
    })
  }

  fn named_in(&self, arguments: &Value) -> Vec<PathBuf> {
    let (mut named, mut values) = (Vec::new(), vec![arguments]);
    while let Some(value) = values.pop() {
      match value {
        Value::Array(items) => values.extend(items),
        Value::Object(fields) => values.extend(fields.values()),
        Value::String(text) if text.len() <= LONGEST_PATH => {
          let address = Url::parse(text).ok().filter(|url| url.scheme() == "file");
          let path = address.and_then(|url| url.to_file_path().ok());
          let path = path.map_or(text.clone(), |path| path.to_string_lossy().into_owned());
          named.extend(self.workspace.find(&path).ok().map(|place| place.full));
        }
        _ => {}
      }
    }
    named
  }

  pub(crate) fn watches_what_is_written(&self) -> Arc<Written> {
    self.writer.watches()
  }

  pub(crate) fn folder(&self) -> PathBuf {
    plain(self.workspace.root()).into()
  }

  pub(crate) fn is_at(&self, folder: &Path) -> bool {
    plain(self.workspace.root()).to_lowercase() == plain(folder).to_lowercase()
  }

  pub fn approval(&self) -> &Approval {
    &self.approval
  }

  pub fn workspace(&self) -> &Workspace {
    &self.workspace
  }

  pub fn hidden(&self) -> &Hidden {
    &self.hidden
  }

  pub(crate) fn hides_with(&self, covers: Arc<Covers>) {
    let _ = self.covers.set(covers);
  }

  pub(crate) fn covers(&self) -> Option<Arc<Covers>> {
    self.covers.get().cloned()
  }

  fn whole_mask(&self) -> &Hidden {
    self.covers.get().map_or(&self.hidden, |covers| covers.whole())
  }

  /// Its folder with the file `.git`. Once that is gone git would take what is in there for a part of the project around it,
  /// and commit it to the branch of the project. So nothing is changed there any more.
  pub fn works_in_worktree(&self, top: PathBuf, mark: String) {
    *self.worktree.lock().unwrap_or_else(PoisonError::into_inner) = Some(Worktree { top, mark });
  }

  /// A call that was given up can still let go of what it holds, such as a key. It is over once its end is in the log.
  pub(crate) async fn at_rest(&self) {
    self.working.wait().await;
  }

  pub(crate) fn has_its_worktree(&self) -> Result<(), String> {
    let worktree = self.worktree.lock().unwrap_or_else(PoisonError::into_inner);
    match &*worktree {
      Some(Worktree { top, mark }) if !worktrees::is_still(top, mark) => Err(format!(
        "The worktree that you work in is gone: `{}`. Somebody has removed or moved it, so nothing was done. Tell the user: \
         they can restore it in the details of this chat.",
        top.display()
      )),
      _ => Ok(()),
    }
  }

  /// As with the one that an agent works in: git would take what is put there for a part of the project around it.
  fn has_what_it_made(&self, needs: &[Need]) -> Result<(), String> {
    let changing = needs.iter().filter(|need| !matches!(need, Need::Read(_)));
    let mut made = changing
      .filter_map(Need::path)
      .filter_map(|place| self.workspace.made_around(place));
    match made.find(|made| !worktrees::is_still(plain(&made.top).as_ref(), &made.mark)) {
      Some(gone) => Err(format!(
        "The worktree `{}` that this chat had made is no longer there, so nothing was done. Make a new one with `worktree_add` if \
         you still need one.",
        plain(&gone.top)
      )),
      None => Ok(()),
    }
  }

  fn changer(&self) -> Changer {
    let changer = Changer::default();
    let mut changers = self.changers();
    changers.retain(|changer| changer.strong_count() > 0);
    changers.push(Arc::downgrade(&changer));
    changer
  }

  fn changers(&self) -> MutexGuard<'_, Vec<Weak<tokio::sync::Mutex<()>>>> {
    self.changers.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// A call that was given up while it changed files goes on to its end.
  pub(crate) async fn unchanging(&self) {
    let changers: Vec<_> = self.changers().iter().filter_map(Weak::upgrade).collect();
    for changer in changers {
      drop(changer.lock().await);
    }
  }

  async fn ask(self: &Arc<Self>, who: &Who, request: &Request) -> Result<Allowed, NotAllowed> {
    if who.script.is_some() {
      if let Some(grant @ Grant::Secrets(_)) = self.approval.ask(who, request).await? {
        self.approval.keep(grant, &self.workspace);
      }
      return Ok(Allowed::ByAnswer(None));
    }
    // Before anything is looked at, so that nothing is missed.
    let (mut grants, mut trusting) = (self.approval.granting(), self.workspace.trusting());
    let mut answer = pin!(self.approval.ask(who, request));
    let granted = loop {
      if self.is_allowed_by_now(request).await {
        return Ok(Allowed::Meanwhile);
      }
      tokio::select! {
        answer = &mut answer => break answer?,
        Ok(()) = grants.changed() => {}
        Ok(()) = trusting.changed() => {}
      }
    };
    match granted.clone() {
      Some(Grant::Folder(folder)) => self.workspace.trust(folder),
      Some(Grant::WithItsAnswer | Grant::AllBetween) | None => {}
      Some(grant) => self.approval.keep(grant, &self.workspace),
    }
    Ok(Allowed::ByAnswer(granted))
  }

  async fn is_allowed_by_now(self: &Arc<Self>, request: &Request) -> bool {
    let (desk, request) = (self.clone(), request.clone());
    let looked = move || {
      let needs: Vec<_> = request
        .needs
        .iter()
        .map(|need| need.seen_from(&desk.workspace))
        .collect();
      desk.approval.is_granted(&desk.workspace, &request.call, &needs)
    };
    tokio::task::spawn_blocking(looked).await.unwrap_or(false)
  }

  /// In the list of the chat a path from another folder would be taken for that of its own.
  fn named_for_the_chat(&self, changes: &Arc<Vec<FileChange>>) -> Arc<Vec<FileChange>> {
    let mask = self.whole_mask();
    let has_secret = |change: &FileChange| {
      let texts = change.before.iter().chain(&change.after).map(|text| &text.whole);
      let mut texts = texts.map(|text| mask.finds_something(text));
      mask.path(&change.place.shown).is_some() || texts.any(|has| has)
    };
    if !self.is_of_a_helper && !changes.iter().any(has_secret) {
      return changes.clone();
    }
    let named = changes.iter().map(|change| FileChange {
      place: Place {
        shown: self.shown_in_the_chat(&change.place),
        ..change.place.clone()
      },
      has_secret: has_secret(change),
      ..change.clone()
    });
    Arc::new(named.collect())
  }

  fn shown_in_the_chat(&self, place: &Place) -> String {
    let covered = self.whole_mask().path(&place.shown);
    let shown = |inside: Option<&str>| match (self.is_of_a_helper, inside) {
      (true, Some(inside)) => plain(&self.workspace.root().join(inside)),
      (true, None) => plain(&place.full),
      (false, inside) => inside.unwrap_or(&place.shown).to_owned(),
    };
    match &covered {
      Some(covered) => self
        .covered_names()
        .of(shown(Some(covered)), &place.full, self.workspace.root()),
      None => shown(None),
    }
  }

  fn covered_names(&self) -> MutexGuard<'_, CoveredNames> {
    self.covered_names.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// What the chat has in its changes from before this runner, or from before it was closed.
  pub(crate) fn knows_covered_names(&self, names: WithMark) {
    let mut known = self.covered_names();
    known.real.extend(names.real.iter().map(|name| name.to_lowercase()));
    known
      .covered
      .extend(names.covered.iter().map(|name| name.to_lowercase()));
  }

  pub(crate) fn record_picture(&self, record: &Record) -> bool {
    self.write_down(record.clone(), || Ok(())).is_ok()
  }

  fn write_down(&self, record: Record, act: impl FnOnce() -> Result<(), String>) -> Result<(), NotDone> {
    let record = record.covered(self.whole_mask());
    let mut log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
    log.append(&record, act)
  }
}

pub struct Door {
  inner: Arc<Inner>,
  with: Option<By>,
}

struct Inner {
  desk: Arc<Desk>,
  shelves: Vec<Arc<dyn Shelf>>,
  helper: Option<Helper>,
  changing: Changer,
  script: Option<(Script, Arc<Uses>)>,
  /// By agent and [`Place::full`], the hash of the file as the agent last saw it.
  known: Mutex<HashMap<String, HashMap<PathBuf, String>>>,
  know_how_commands_are_made: Mutex<HashSet<String>>,
}

struct Helper {
  number: u32,
  of: String,
  only_reads: AtomicBool,
}

impl Door {
  pub fn new(desk: Arc<Desk>, shelves: Vec<Arc<dyn Shelf>>) -> Self {
    Self::with(desk, shelves, None, None)
  }

  pub fn for_helper(desk: Arc<Desk>, shelves: Vec<Arc<dyn Shelf>>, number: u32, of: &str) -> Self {
    let helper = Helper {
      number,
      of: of.into(),
      only_reads: AtomicBool::new(false),
    };
    Self::with(desk, shelves, Some(helper), None)
  }

  /// Only what `uses` names goes through this one, whatever the tools could do.
  pub fn for_script(desk: Arc<Desk>, shelves: Vec<Arc<dyn Shelf>>, script: Script, uses: Arc<Uses>) -> Self {
    Self::with(desk, shelves, None, Some((script, uses)))
  }

  fn with(
    desk: Arc<Desk>,
    shelves: Vec<Arc<dyn Shelf>>,
    helper: Option<Helper>,
    script: Option<(Script, Arc<Uses>)>,
  ) -> Self {
    Self {
      inner: Arc::new(Inner {
        changing: desk.changer(),
        desk,
        shelves,
        helper,
        script,
        known: Mutex::default(),
        know_how_commands_are_made: Mutex::default(),
      }),
      with: None,
    }
  }

  pub fn used_by(&self, account: &str) -> Self {
    Self {
      inner: self.inner.clone(),
      with: Some(By {
        agent_alias: None,
        name: None,
        account: account.into(),
        model: None,
        effort: None,
      }),
    }
  }

  pub(crate) fn for_helper_turn(&self, with: Option<By>) -> Self {
    Self {
      inner: self.inner.clone(),
      with,
    }
  }

  /// Nothing is asked about what it may not do.
  pub(crate) fn only_reads(&self, only_reads: bool) {
    if let Some(helper) = &self.inner.helper {
      helper.only_reads.store(only_reads, Ordering::SeqCst);
    }
  }

  pub(crate) fn forget_what_was_read(&self) {
    self.context_changed();
    self.inner.known().clear();
    self.inner.know_how_commands_are_made().clear();
  }
}

impl Toolbox for Door {
  fn context_changed(&self) {
    self.inner.desk.view_context.fetch_add(1, Ordering::Relaxed);
  }

  fn definitions(&self) -> Vec<ToolDefinition> {
    let tools = self.inner.tools();
    let offered = tools.iter().filter(|tool| !tool.on_demand());
    offered.map(|tool| tool.definition()).collect()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(self.visit(agent, call, Arc::default(), None))
  }
}

#[derive(Debug, Default)]
pub struct Aside {
  pub value: Option<Value>,
  pub why_not: Option<WhyNot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhyNot {
  NotNamed(NotNamed),
  /// By the person, or because they wait for a plan.
  Denied(String),
}

impl Door {
  /// Of one that is [for a script](Self::for_script).
  pub async fn call_with_aside(&self, call: ToolCall) -> (ToolAnswer, Aside) {
    self.call_for(call, None).await
  }

  pub(crate) async fn call_for(&self, call: ToolCall, caller: Option<&Who>) -> (ToolAnswer, Aside) {
    let name = self
      .inner
      .script
      .as_ref()
      .map(|(script, _)| format!("/{}", script.name));
    self.answered(&name.unwrap_or_default(), call, caller).await
  }

  pub async fn call_as(&self, agent: &str, call: ToolCall) -> (ToolAnswer, Aside) {
    self.answered(agent, call, None).await
  }

  async fn answered(&self, agent: &str, call: ToolCall, caller: Option<&Who>) -> (ToolAnswer, Aside) {
    let aside = Arc::<Mutex<Aside>>::default();
    let answer = self.visit(agent, call, aside.clone(), caller).await;
    let aside = std::mem::take(&mut *aside.lock().unwrap_or_else(PoisonError::into_inner));
    (answer, aside)
  }

  fn visit(
    &self,
    agent: &str,
    call: ToolCall,
    aside: Arc<Mutex<Aside>>,
    caller: Option<&Who>,
  ) -> impl Future<Output = ToolAnswer> + Send + 'static {
    let given_up = CancellationToken::new();
    let helper = self.inner.helper.as_ref();
    let visit = Arc::new(Visit {
      door: self.inner.clone(),
      with: self.with.clone(),
      who: Who {
        agent: caller.map_or_else(|| agent.into(), |who| who.agent.clone()),
        helper_of: caller
          .and_then(|who| who.helper_of.clone())
          .or_else(|| helper.map(|helper| helper.of.clone())),
        helper: caller
          .and_then(|who| who.helper)
          .or_else(|| helper.map(|helper| helper.number)),
        script: self.inner.script.as_ref().map(|(script, _)| script.clone()),
      },
      aside,
      from_agent: caller.is_some(),
      called: call.tool.clone(),
      given_up: given_up.clone(),
      asked_at: OnceLock::new(),
    });
    async move {
      let _guard = given_up.drop_guard();
      visit.run(call).await
    }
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
    if let Some(why) = self.shelves.iter().find_map(|shelf| shelf.why_not(name)) {
      return Err(why);
    }
    let offered = tools.iter().filter(|tool| !tool.on_demand());
    let names: Vec<_> = offered.map(|tool| format!("`{}`", tool.definition().name)).collect();
    Err(format!(
      "There is no tool `{}`. The tools are {}.",
      shortened(name),
      names.join(", ")
    ))
  }

  fn known(&self) -> MutexGuard<'_, HashMap<String, HashMap<PathBuf, String>>> {
    self.known.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn know_how_commands_are_made(&self) -> MutexGuard<'_, HashSet<String>> {
    self
      .know_how_commands_are_made
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
  }
}

struct Visit {
  door: Arc<Inner>,
  with: Option<By>,
  from_agent: bool,
  who: Who,
  called: String,
  given_up: CancellationToken,
  asked_at: OnceLock<ZonedDateTime>,
  aside: Arc<Mutex<Aside>>,
}

type Answered = (Request, Result<(), String>);

enum Next {
  Answered(ToolAnswer),
  Ask(Request),
  /// It would change something, or say what is on the disk, while somebody else changes files there.
  Wait,
  /// Dropped in this order: the work first, then what logs its end.
  Run(Work, Open),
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
    let desk = &self.door.desk;
    let mut changing = match &tool {
      Ok(tool) if tool.changes_files() => Some(Changing::begin(&self.door.changing, &desk.changing_folder).await),
      _ => None,
    };
    let mut said = None;
    let answer = loop {
      // A question before this can have waited for hours.
      if let Some(covers) = desk.covers() {
        covers.renew().await;
      }
      let next;
      (next, changing) = self.clone().begin(call.clone(), tool.clone(), said, changing).await;
      match next {
        Next::Answered(answer) => break answer,
        Next::Run(work, open) => break open.finish(work).await,
        Next::Wait => {
          if let Some(changing) = &mut changing {
            changing.waits(&desk.changing_folder).await;
          }
          said = None;
        }
        Next::Ask(request) => {
          changing.iter_mut().for_each(Changing::lets_others);
          let answer = desk.ask(&self.who, &request).await;
          if let Some(changing) = &mut changing {
            changing.waits(&desk.changing_folder).await;
          }
          said = match answer {
            // It runs because of the other answer, and is looked at anew for that.
            Ok(Allowed::Meanwhile) => None,
            Ok(Allowed::ByAnswer(_)) => Some((request, Ok(()))),
            Err(no) => {
              if matches!(no, NotAllowed::Denied(_)) {
                self.aside().why_not = Some(WhyNot::Denied("You have said no to this step.".into()));
              }
              Some((request, Err(no.to_string())))
            }
          };
        }
      }
    };
    drop(changing);
    answer
  }

  /// `changing` goes along, so that the next change waits for this one also when nobody waits for its answer any more.
  async fn begin(
    self: Arc<Self>,
    call: Arc<ToolCall>,
    tool: Result<Arc<dyn Tool>, String>,
    said: Option<Answered>,
    changing: Option<Changing>,
  ) -> (Next, Option<Changing>) {
    // Here it also goes on to its end when this future is dropped, so that a change and its record stay together.
    let can_change = changing.as_ref().is_none_or(Changing::can_change);
    let work = tokio::task::spawn_blocking(move || (self.step(&call, tool, said, can_change), changing));
    work.await.unwrap_or_else(|error| {
      tracing::error!(%error, "a tool broke");
      (Next::Answered(broken()), None)
    })
  }

  fn step(
    self: &Arc<Self>,
    call: &Arc<ToolCall>,
    tool: Result<Arc<dyn Tool>, String>,
    said: Option<Answered>,
    can_change: bool,
  ) -> Next {
    if self.given_up.is_cancelled() {
      return Next::Answered(given_up());
    }
    let mut about = About {
      with: self.with.clone(),
      call: call.clone(),
      through_call_tool: self.called != call.tool,
      decided: None,
      keys: said
        .iter()
        .flat_map(|(asked, _)| with_keys(&asked.needs).chain(asked.keys.iter().cloned()))
        .collect(),
      actions: Actions::default(),
    };
    let allowed = match said {
      Some((_, Err(no))) => {
        about.decided = Some(Decided::Refused);
        return Next::Answered(self.refuse(&about, no));
      }
      Some((asked, Ok(()))) => Some(asked),
      None => None,
    };
    let uses = self.door.script.as_ref().map(|(_, uses)| uses);
    if let Some(uses) = uses
      && let Err(not_named) = named::before(uses, &self.door.desk.workspace, call)
    {
      return Next::Answered(self.refuse_not_named(&about, not_named));
    }
    let known = |place: &Place| self.door.known().get(&self.who.agent)?.get(&place.full).cloned();
    let changes_files = tool.as_ref().is_ok_and(|tool| tool.changes_files());
    let told_of = uses.and_then(|uses| self.place_told_of(uses, call, changes_files));
    let workspace = &self.door.desk.workspace;
    let mut named_keys = BTreeSet::new();
    let is_of_the_agent = self.who.helper.is_none() && self.who.script.is_none();
    let steered = self.door.desk.steered.get().filter(|_| is_of_the_agent);
    let steered = steered.cloned().unwrap_or_default();
    let plan = tool.and_then(|tool| {
      if tool.changes_files() {
        self.door.desk.has_its_worktree()?;
      }
      let tool_call = Call {
        id: &call.id,
        who: &self.who,
        account: self.with.as_ref().map(|with| with.account.as_str()),
        arguments: &call.arguments,
        workspace,
        actions: &about.actions,
        known: &known,
        given_up: &self.given_up,
        asked_at: &self.asked_at,
        script: uses,
        steered: &steered,
      };
      let plan = tool.plan(&tool_call)?;
      if matches!(&plan.act, Act::Change { .. }) {
        named_keys.extend(tool.named_keys(&tool_call));
      }
      Ok(plan)
    });
    let Plan { mut needs, act } = match plan {
      Ok(plan) => plan,
      Err(_) if !can_change => return Next::Wait,
      Err(refusal) => {
        about.keys.extend(self.mentioned_with_keys(&call.arguments));
        if !told_of.as_ref().is_some_and(|place| workspace.is_newly_trusted(place)) {
          return Next::Answered(self.refuse(&about, refusal));
        }
        Plan {
          needs: Vec::new(),
          act: Act::look(|_| Err(refusal)),
        }
      }
    };
    about.keys.extend(named_keys);
    let (act, changes) = match act {
      Act::Change { changes, answer } => {
        if changes.is_empty() {
          // A write that changes nothing lists no `Need::Change`, so only its path names the file it was about.
          about.keys.extend(self.path_with_keys(&call.arguments));
        }
        (Err(answer), changes)
      }
      act => (Ok(act), Vec::new()),
    };
    needs.extend(changes.iter().map(|change| Need::Change(change.place.clone())));
    about.keys.extend(with_keys(&needs));
    let only_reads = self.door.helper.as_ref().map(|helper| &helper.only_reads);
    if only_reads.is_some_and(|only_reads| only_reads.load(Ordering::SeqCst)) && !plan_first::only_reads(call, &needs) {
      return Next::Answered(self.refuse(&about, plan_first::ONLY_READS.into()));
    }
    if let Some(uses) = uses {
      if let Err(not_named) = named::with(uses, call, &needs) {
        return Next::Answered(self.refuse_not_named(&about, not_named));
      }
      // Even that nothing is to be done tells what is there, and so does the reason why something cannot be done.
      if needs.is_empty() {
        needs.extend(told_of.map(Need::Read));
        about.keys.extend(with_keys(&needs));
      }
      needs
        .iter_mut()
        .for_each(|need| need.newly_trusted_is_outside(workspace));
    }
    if changes.iter().any(|change| self.is_named_by_a_secret(change)) {
      return Next::Answered(self.refuse(&about, NAMED_BY_A_SECRET.into()));
    }
    if changes.iter().any(|change| self.is_named_as_a_covered_one(change)) {
      return Next::Answered(self.refuse(&about, NAMED_AS_A_COVERED_ONE.into()));
    }
    if self.door.script.is_none() && changes.iter().any(|change| self.would_lose_a_secret(change)) {
      return Next::Answered(self.refuse(&about, LOSES_A_SECRET.into()));
    }
    if let Some(held) = self.door.desk.held(&needs) {
      return Next::Answered(self.refuse(&about, held));
    }
    if let Err(gone) = self.door.desk.has_what_it_made(&needs) {
      return Next::Answered(self.refuse(&about, gone));
    }
    let Some(in_worktrees) = in_worktrees::begins(needs.iter().filter_map(Need::path)) else {
      return Next::Answered(self.refuse(&about, IS_BEING_DELETED.into()));
    };
    let changes = Arc::new(changes);
    let is_all_allowed = |shown: &[Need]| {
      let mut each = needs.iter().zip(shown);
      needs.len() == shown.len() && each.all(|(need, shown)| need.is_allowed_with(shown))
    };
    about.decided = match allowed {
      Some(shown) if is_all_allowed(&shown.needs) && shown.changes == changes => Some(Decided::Person),
      Some(_) => {
        let refusal = "What this call would do has changed while the user was asked about it. Nothing was done; call the \
                       tool again.";
        return Next::Answered(self.refuse(&about, refusal.into()));
      }
      None => match self.verdict(call, &needs) {
        Verdict::Runs(_) if !can_change => return Next::Wait,
        Verdict::Runs(decided) => Some(decided),
        Verdict::Asks(offers) => {
          return Next::Ask(
            Request::new(ToolCall::clone(call), needs, changes, offers, workspace.root())
              .with_keys(about.keys.clone())
              .with_hidden(self.door.desk.hidden.clone()),
          );
        }
        Verdict::Refuses(why) => {
          self.aside().why_not = Some(WhyNot::Denied(why.into()));
          return Next::Answered(self.refuse(&about, why.into()));
        }
      },
    };
    match act {
      Err(answer) => Next::Answered(self.change(&about, &changes, answer)),
      Ok(Act::Look(look)) => Next::Answered(match look(&self.given_up) {
        Ok(answer) => self.answer(&about, answer),
        Err(refusal) => self.refuse(&about, refusal),
      }),
      Ok(act) => {
        let begun = Record::begun(&self.who, &about);
        match self.door.desk.write_down(begun, || Ok(())) {
          Err(NotDone::Record(error)) => Next::Answered(not_logged(&error)),
          _ => {
            let files_with_keys = Arc::default();
            let asks = Asks {
              visit: self.clone(),
              call: call.clone(),
              said_yes: matches!(about.decided, Some(Decided::Person)),
              files_with_keys: Arc::clone(&files_with_keys),
            };
            let work = match act {
              Act::Run(work) => work,
              Act::Asking(work) => work(asks),
              Act::Look(_) | Act::Change { .. } => unreachable!("taken apart above"),
            };
            let open = Open {
              check_files: needs.iter().any(|need| {
                matches!(
                  need,
                  Need::Command { .. } | Need::Program { .. } | Need::ServerTool { .. }
                )
              }),
              visit: self.clone(),
              about,
              files_with_keys,
              answer: Some(ToolAnswer::failed("The call was stopped before it was over.")),
              works: self.door.desk.working.token(),
              _in_worktrees: in_worktrees,
            };
            Next::Run(work, open)
          }
        }
      }
    }
  }

  /// `None` for a search in what the manifest does not name, or in a link that leads out: that finds nothing, whatever is there.
  fn place_told_of(&self, uses: &Uses, call: &ToolCall, changes_files: bool) -> Option<Place> {
    let place = self.door.desk.workspace.find(call.arguments["path"].as_str()?).ok()?;
    (!place.outside && (changes_files || uses.may_read(&place.shown))).then_some(place)
  }

  /// An agent may change one that is there already: a command has named it, and the chat keeps that name covered.
  fn is_named_by_a_secret(&self, change: &FileChange) -> bool {
    let mask = self.door.desk.whole_mask();
    (change.is_newly_named() || self.door.script.is_some()) && mask.path(&change.place.shown).is_some()
  }

  fn is_named_as_a_covered_one(&self, change: &FileChange) -> bool {
    let desk = &self.door.desk;
    let is_marked = change.is_newly_named() && change.place.shown.contains(MARK);
    is_marked && {
      let shown = desk.shown_in_the_chat(&change.place).to_lowercase();
      desk.covered_names().covered.contains(&shown)
    }
  }

  /// An agent that writes a whole file writes what it has read.
  fn would_lose_a_secret(&self, change: &FileChange) -> bool {
    let (Some(before), Some(after)) = (&change.before, &change.after) else {
      return false;
    };
    let marks = |text: &str| text.matches(MARK).count();
    marks(&after.whole) > marks(&before.whole) && self.door.desk.whole_mask().finds_something(&before.whole)
  }

  fn of_commands(&self, changes: &[FileChange]) -> String {
    if self.door.script.is_some() {
      return String::new();
    }
    let files = changes.iter().filter(|change| change.after.is_some());
    let files: Vec<_> = files.map(|change| change.place.full.as_path()).collect();
    let told = written::told(&files, || {
      self.door.know_how_commands_are_made().insert(self.who.agent.clone())
    });
    told.map(|told| format!("\n\n{told}")).unwrap_or_default()
  }

  fn verdict(&self, call: &ToolCall, needs: &[Need]) -> Verdict {
    let Desk {
      workspace, approval, ..
    } = &*self.door.desk;
    match &self.door.script {
      Some((_, uses)) if self.from_agent => approval.verdict_of_called_script(call, needs, uses),
      Some((_, uses)) => approval.verdict_of_script(call, needs, uses),
      None => approval.verdict(workspace, call, needs),
    }
  }

  fn refuse_not_named(&self, about: &About, not_named: NotNamed) -> ToolAnswer {
    let not_named = named::covered(not_named, self.door.desk.whole_mask());
    let refusal = named::in_words(&not_named);
    self.aside().why_not = Some(WhyNot::NotNamed(not_named));
    self.refuse(about, refusal)
  }

  fn aside(&self) -> MutexGuard<'_, Aside> {
    self.aside.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn change(&self, about: &About, changes: &Arc<Vec<FileChange>>, answer: Answer) -> ToolAnswer {
    if changes.is_empty() {
      return self.answer(about, answer);
    }
    let changes = &self.door.desk.named_for_the_chat(changes);
    // Before anything is on the disk: by the note the next runner finds what a crash has left.
    let mut noted = match self.door.desk.changes.note(&self.who, &about.call.id, changes) {
      Ok(noted) => noted,
      Err(refusal) => return self.refuse(about, refusal),
    };
    // The note can take seconds while another program holds the database.
    if self.given_up.is_cancelled() {
      noted.refused();
      return given_up();
    }
    let told = ToolAnswer::ok(self.door.desk.hidden.text(answer.text.clone()));
    // Before the record is written, so that after it only the last step can still fail.
    let ready = Ready::make(&mut noted).map_err(NotDone::Act);
    let done = ready.and_then(|ready| {
      let records = changes.iter().map(FileChange::record).collect();
      let record = Record::new(&self.who, about, &told, records);
      let writes = || self.door.desk.writer.writes(changes);
      writes();
      let done = self.door.desk.write_down(record, || ready.put());
      writes();
      done
    });
    match done {
      Ok(()) => {
        self.has_seen(&answer);
        self.has_changed(changes);
        // In here, so that it also happens when nobody waits for the answer any more.
        noted.made();
        ToolAnswer {
          images: answer.images,
          text: told.text + &self.of_commands(changes),
          ..told
        }
      }
      Err(why) => {
        noted.refused();
        match why {
          NotDone::Record(error) => not_logged(&error),
          NotDone::Act(refusal) => self.refuse(about, refusal),
        }
      }
    }
  }

  fn answer(&self, about: &About, answer: Answer) -> ToolAnswer {
    let told = ToolAnswer {
      text: answer.text.clone(),
      images: answer.images.clone(),
      failed: answer.failed,
    };
    let told = self.logged(about, told);
    if !told.failed {
      self.has_seen(&answer);
    }
    self.aside().value = answer.value;
    told
  }

  fn refuse(&self, about: &About, refusal: String) -> ToolAnswer {
    self.logged(about, ToolAnswer::failed(refusal))
  }

  fn path_with_keys(&self, arguments: &Value) -> Option<String> {
    let path = arguments["path"].as_str()?;
    let place = self.door.desk.workspace.find(path).ok()?;
    place.holds_keys().then_some(place.shown)
  }

  /// Its tool has not said which files it means, so every word in its texts that could name one counts.
  fn mentioned_with_keys(&self, arguments: &Value) -> BTreeSet<String> {
    let mut found = BTreeSet::from_iter(self.path_with_keys(arguments));
    let mut values = vec![arguments];
    while let Some(value) = values.pop() {
      match value {
        Value::Array(items) => values.extend(items),
        Value::Object(fields) => values.extend(fields.values()),
        Value::String(text) => {
          let words = text.split(|char: char| char.is_whitespace() || "\"'`,;:=()[]{}<>|*".contains(char));
          for word in words.map(Path::new) {
            let names = word.iter().map(Path::new).filter(|name| holds_keys(name));
            let names: Vec<_> = names.map(|name| name.to_string_lossy().into_owned()).collect();
            // Of some the folder says it, such as `.ssh/config`.
            let whole = (names.is_empty() && holds_keys(word)).then(|| word.to_string_lossy().into_owned());
            found.extend(names.into_iter().chain(whole));
          }
        }
        _ => {}
      }
    }
    found
  }

  fn logged(&self, about: &About, answer: ToolAnswer) -> ToolAnswer {
    let answer = self.covered(answer);
    let record = Record::new(&self.who, about, &answer, Vec::new());
    match self.door.desk.write_down(record, || Ok(())) {
      Err(NotDone::Record(error)) => not_logged(&error),
      _ => answer,
    }
  }

  fn covered(&self, answer: ToolAnswer) -> ToolAnswer {
    ToolAnswer {
      text: self.door.desk.hidden.text(answer.text),
      ..answer
    }
  }

  fn has_seen(&self, answer: &Answer) {
    let mut known = self.door.known();
    known
      .entry(self.who.agent.clone())
      .or_default()
      .extend(answer.seen.iter().cloned());
  }

  fn has_changed(&self, changes: &[FileChange]) {
    let mut known = self.door.known();
    let known = known.entry(self.who.agent.clone()).or_default();
    for change in changes {
      match &change.after {
        Some(after) => known.insert(change.place.full.clone(), after.hash.clone()),
        None => known.remove(&change.place.full),
      };
    }
  }
}

pub(crate) enum Yes {
  NotAsked,
  OfThePerson(Option<Grant>),
}

#[derive(Clone)]
pub struct Asks {
  visit: Arc<Visit>,
  call: Arc<ToolCall>,
  said_yes: bool,
  files_with_keys: Arc<Mutex<BTreeSet<String>>>,
}

impl Asks {
  pub(crate) fn view_context(&self) -> u64 {
    self.visit.door.desk.view_context.load(Ordering::Relaxed)
  }

  pub fn who(&self) -> &Who {
    &self.visit.who
  }

  pub fn call(&self) -> &str {
    &self.call.id
  }

  pub fn workspace(&self) -> &Workspace {
    &self.visit.door.desk.workspace
  }

  /// The person, to the needs of the plan. `false` if they were not asked.
  pub fn has_said_yes(&self) -> bool {
    self.said_yes
  }

  pub(super) fn hidden(&self) -> &Hidden {
    &self.visit.door.desk.hidden
  }

  /// What these files with keys hold can be in the answer too, from an earlier call.
  pub fn may_show(&self, files: impl Iterator<Item = String>) {
    self.files_with_keys().extend(files);
  }

  /// An error is the no, or the reason why nobody could be asked.
  pub async fn allow(&self, need: Need) -> Result<(), String> {
    self.permission(need).await.map(drop).map_err(|error| error.to_string())
  }

  pub(crate) async fn permission(&self, need: Need) -> Result<Yes, NotAllowed> {
    let asks = self.clone();
    let looked = tokio::task::spawn_blocking(move || {
      asks.files_with_keys().extend(with_keys(std::slice::from_ref(&need)));
      let needs = vec![need];
      match asks.visit.verdict(&asks.call, &needs) {
        Verdict::Runs(decided) => asks.decided(&needs[0], decided).map(|()| None),
        Verdict::Asks(offers) => {
          let call = ToolCall::clone(&asks.call);
          let request = Request::new(call, needs, Arc::default(), offers, asks.workspace().root());
          Ok(Some(request.with_hidden(asks.hidden().clone())))
        }
        Verdict::Refuses(why) => Err(NotAllowed::Rule(why)),
      }
    });
    let Some(request) = looked.await.map_err(|error| NotAllowed::Failed(broke(&error)))?? else {
      return Ok(Yes::NotAsked);
    };
    let answer = self.visit.door.desk.ask(&self.visit.who, &request).await;
    let (asks, decided) = match &answer {
      Ok(Allowed::ByAnswer(_)) => (self.clone(), Decided::Person),
      Ok(Allowed::Meanwhile) => (self.clone(), Decided::Earlier),
      Err(_) => (self.clone(), Decided::Refused),
    };
    let noted = tokio::task::spawn_blocking(move || asks.decided(&request.needs[0], decided));
    let noted = noted
      .await
      .unwrap_or_else(|error| Err(NotAllowed::Failed(broke(&error))));
    let allowed = answer?;
    noted.map(|()| match allowed {
      Allowed::ByAnswer(grant) => Yes::OfThePerson(grant),
      Allowed::Meanwhile => Yes::NotAsked,
    })
  }

  fn files_with_keys(&self) -> MutexGuard<'_, BTreeSet<String>> {
    self.files_with_keys.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Before it is done, as with every other call.
  fn decided(&self, need: &Need, decided: Decided) -> Result<(), NotAllowed> {
    let about = About {
      with: self.visit.with.clone(),
      call: self.call.clone(),
      through_call_tool: self.visit.called != self.call.tool,
      decided: Some(decided),
      keys: BTreeSet::new(),
      actions: Actions::default(),
    };
    let record = Record::on_the_way(&self.visit.who, &about, need.logged());
    match self.visit.door.desk.write_down(record, || Ok(())) {
      Err(NotDone::Record(error)) => Err(NotAllowed::Failed(not_logged(&error).text)),
      _ => Ok(()),
    }
  }
}

fn broke(error: &tokio::task::JoinError) -> String {
  tracing::error!(%error, "what a call needs could not be looked at");
  broken().text
}

struct Open {
  check_files: bool,
  visit: Arc<Visit>,
  about: About,
  files_with_keys: Arc<Mutex<BTreeSet<String>>>,
  answer: Option<ToolAnswer>,
  _in_worktrees: AtWork,
  /// The last to be dropped: whoever waits for it deletes the worktree then.
  works: TaskTrackerToken,
}

impl Open {
  async fn finish(mut self, work: Work) -> ToolAnswer {
    // This owns the work, so that it is gone before `self` is, also when the whole is dropped here.
    let done = AssertUnwindSafe(work).catch_unwind().await;
    let answer = match done {
      Ok(Ok(answer)) => {
        self.visit.has_seen(&answer);
        self.visit.aside().value = answer.value;
        ToolAnswer {
          text: answer.text,
          images: answer.images,
          failed: answer.failed,
        }
      }
      Ok(Err(refusal)) => ToolAnswer::failed(refusal),
      Err(_) => broken(),
    };
    let answer = self.visit.covered(answer);
    self.answer = Some(answer.clone());
    // Its drop writes to the log, so it belongs on a thread that may block.
    let _ = tokio::task::spawn_blocking(move || drop(self)).await;
    answer
  }
}

impl Drop for Open {
  fn drop(&mut self) {
    if self.check_files {
      self.visit.door.desk.changes.refresh.notify_one();
    }
    let Some(answer) = self.answer.take() else { return };
    let files = std::mem::take(&mut *self.files_with_keys.lock().unwrap_or_else(PoisonError::into_inner));
    self.about.keys.extend(files);
    let mut record = Record::new(&self.visit.who, &self.about, &answer, Vec::new());
    let (desk, works) = (self.visit.door.desk.clone(), self.works.clone());
    self.about.actions.at_the_end(move |actions| {
      record.actions = actions;
      // The call has happened, so the agent gets its answer whatever becomes of this record.
      let tool = record.tool.clone();
      if let Err(NotDone::Record(error)) = desk.write_down(record, || Ok(())) {
        tracing::error!(%error, tool, "the end of a call could not be logged");
      }
      drop(works);
    });
  }
}

fn with_keys(needs: &[Need]) -> impl Iterator<Item = String> {
  let places = needs.iter().filter_map(Need::place);
  places
    .filter(|place| place.holds_keys())
    .map(|place| place.shown.clone())
}

/// It has done nothing, so it is not in the log.
fn given_up() -> ToolAnswer {
  ToolAnswer::failed("The call was given up.")
}

fn broken() -> ToolAnswer {
  ToolAnswer::failed("The tool broke because of a fault in simpleharness. Tell the user.")
}

fn not_logged(error: &io::Error) -> ToolAnswer {
  ToolAnswer::failed(format!(
    "The tool log cannot be written: {error}. So nothing was done. Tell the user."
  ))
}
