use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::pending;
use std::iter;
use std::mem;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join, join_all};
use simpleharness_link::agent::Limit;
use simpleharness_link::chat::Begun;
use simpleharness_link::helper::{Free, Left, MOST_AT_WORK, OfHelper, Stage, Stopper, Terms};
use simpleharness_link::mail::{Mail, Party};
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::take_back;
pub use simpleharness_link::turn::{Helped, HelperNews};
use simpleharness_link::worktree::WorktreeId;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use crate::agent::{self, Agent, AgentError, Part, Turn};
use crate::conversation::{
  Again, Answered, Cover, Forgotten, MailOfHelpers, PastOfHelper, Unfinished, beginning, cover_or_why,
};
use crate::event::{Ended, Event, Failure, FailureKind, Step};
use crate::process::ProcessError;
use crate::skills::roles::RoleFile;
use crate::tasks::now;
use crate::tools::computer::Access;
use crate::tools::delegate::NAME;
use crate::tools::helpers::NAME as LIST;
use crate::tools::plan_first;
use crate::tools::send_message::{NAME as WRITE, Writer};
use crate::tools::steered::Steered;
use crate::tools::tool::{Answer, Shelf};
use crate::tools::{Desk, find_tools};
use crate::worktrees::table::Row;
use rights::Rights;
use watched::Watched;
use words::{MOST_OF_BEGINNING, MOST_OF_END, local_time};

pub mod models;
pub(crate) mod rights;
mod watched;
pub(crate) mod words;

const LONGEST_NAME: usize = 40;
const NOTHING_CHANGED: &str = "It changed no files.";
const GIVEN_UP: &str = "The call was given up.";
/// Git can take long in a large worktree, and somebody waits to hear that the helper is done.
const LONGEST_LOOK: Duration = Duration::from_secs(60);
const LONGEST_LOOK_AFTER_STOP: Duration = Duration::from_secs(3);
const LONGEST_LOOK_ELSEWHERE: Duration = Duration::from_secs(30);

/// Whoever stops the helper waits for the look as well, also if it was done before that.
pub(crate) async fn looks_too_long(longest: Duration, stop: &CancellationToken) {
  let stopped = async {
    stop.cancelled().await;
    sleep(LONGEST_LOOK_AFTER_STOP).await;
  };
  let _ = timeout(longest, stopped).await;
}

pub trait Staff: Send + Sync + 'static {
  /// Asked with every request to a model, so it has to answer at once.
  fn agents(&self) -> models::Agents;

  fn accounts(&self, _agent: &str) -> Vec<models::Named> {
    Vec::new()
  }

  fn limits_of_its_account(&self, _seat: &Seat) -> Vec<Limit> {
    Vec::new()
  }

  fn roles(&self) -> Vec<(String, String)> {
    Vec::new()
  }

  /// It reads the file of the role, so it may block. The error is for the model.
  fn role(&self, _name: &str) -> Result<RoleFile, String> {
    Err("There are no roles here. Leave out `role`.".into())
  }

  /// Without `with` it is the account that is set first for this agent.
  fn seat<'a>(
    &'a self,
    agent: &'a str,
    name: Option<&'a str>,
    with: Option<&'a With>,
  ) -> BoxFuture<'a, Result<Seat, Told>>;

  fn equip<'a>(
    &'a self,
    seat: &'a Seat,
    terms: &'a Terms,
    last_desk: Option<Arc<Desk>>,
    programs: Option<Access>,
  ) -> BoxFuture<'a, Result<Equipment, Told>>;

  fn programs(&self) -> Option<Access> {
    None
  }

  fn cover(&self) -> BoxFuture<'_, Result<Cover, String>> {
    Box::pin(async { Ok(Arc::new(|text| text) as Cover) })
  }

  fn grounds(&self) -> Option<&dyn Grounds> {
    None
  }

  fn end_commands_of<'a>(&'a self, _helpers: &'a BTreeSet<u32>) -> BoxFuture<'a, ()> {
    Box::pin(async {})
  }
}

pub trait Grounds: Send + Sync {
  fn wanted(&self) -> BoxFuture<'_, Result<Row, String>>;

  fn give(&self, helper: u32, wanted: Row) -> BoxFuture<'_, Result<WorktreeId, String>>;

  fn has_to_make(&self, worktree: WorktreeId) -> BoxFuture<'_, bool>;

  /// Not if the person has removed it. One that is still to be made is no reason to refuse.
  fn is_usable(&self, worktree: WorktreeId) -> BoxFuture<'_, Result<(), Told>>;

  /// `None` if it was given up. Then nothing of it is left, and it can be made another time.
  /// `on_making` is told with the row once it is saved as making, with its numbered branch.
  fn make<'a>(
    &'a self,
    worktree: WorktreeId,
    name: &'a str,
    given_up: &'a CancellationToken,
    on_making: &'a (dyn Fn(&Row) + Send + Sync),
  ) -> BoxFuture<'a, Option<Result<(), Told>>>;

  /// Once `too_long` is over, the folder and the branch have to do.
  fn left<'a>(&'a self, worktree: WorktreeId, too_long: BoxFuture<'a, ()>) -> BoxFuture<'a, Option<Left>>;
}

pub struct Seat {
  pub account_name: Option<String>,
  pub listing: Option<Arc<models::Listing>>,
  pub agent: Arc<dyn Agent>,
  pub account: String,
  pub model: Option<String>,
  pub effort: Option<String>,
}

pub struct Equipment {
  pub shelves: Vec<Arc<dyn Shelf>>,
  pub instructions: String,
  /// `None` for the desk and the folder of the chat.
  pub own: Option<(Arc<Desk>, PathBuf)>,
}

pub struct Helpers {
  desk: Arc<Desk>,
  staff: Arc<dyn Staff>,
  news: mpsc::Sender<Helped>,
  places: Arc<Semaphore>,
  known: Mutex<BTreeMap<u32, Helper>>,
  at_work: watch::Sender<BTreeSet<u32>>,
  mail: Option<MailOfHelpers>,
  /// By the hash of the file, for another one has something else to say.
  told_of_roles: Mutex<HashSet<String>>,
}

/// It has to hear all that the helpers of a chat have ever sent, or a number would be given twice.
#[derive(Default)]
pub struct Past {
  known: BTreeMap<u32, Helper>,
  pub(crate) labels: models::Labels,
}

struct Helper {
  agent: String,
  name: String,
  terms: Terms,
  last: With,
  turn: u64,
  session: Option<String>,
  /// Only from then on an agent has surely kept its last task: a session alone can be that of an earlier one.
  has_begun: bool,
  cut_off: Unfinished,
  /// `None` also for one that worked before the runner was started.
  tools: Option<Arc<Watched>>,
  ended: Option<Ended>,
  works: Option<Works>,
  is_worktree_in_hand: bool,
}

struct Works {
  stop: CancellationToken,
  since: u64,
  stage: Stage,
  stopped_by: Option<StoppedBy>,
  /// Only as long as a call of its agent waits for it.
  awaited: Option<oneshot::Sender<Mail>>,
  /// Of the call that has ended with a question, for the one that answers it.
  left_waiting: Option<Waited>,
  has_asked: bool,
  task: String,
  /// Not while it waits for an answer, or six that ask could keep the one from beginning that their agent waits for.
  place: Option<OwnedSemaphorePermit>,
}

enum HasBegun {
  InBackground(Answer),
  AndIsAwaited(u32),
}

struct Waited {
  work: JoinHandle<Result<Answer, NotGiven>>,
  nobody_waits: CancellationToken,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StoppedBy {
  Person,
  Agent,
}

pub(crate) struct Order {
  pub account: Option<String>,
  pub programs: Option<Access>,
  pub agent: String,
  pub agent_alias: Option<String>,
  pub model: Option<String>,
  pub effort: Option<String>,
  pub name: Option<String>,
  pub task: String,
  pub helper: Option<u32>,
  pub call: String,
  /// [`Mail::entry`] of the message that it is.
  pub message: Option<u64>,
  pub workspace: PathBuf,
  pub helper_of: String,
  pub from_account: Option<String>,
  pub in_background: bool,
  pub wants_worktree: bool,
  pub read_only: Option<bool>,
  pub role: Option<String>,
  /// Only for a new one. What goes on keeps the text and the limits that it began with, whatever has become of the file.
  pub role_file: Option<RoleFile>,
  pub from: GivenBy,
  /// No call wants it that would end with a Stop.
  pub begins_by_itself: bool,
  pub steered: Steered,
}

pub(crate) enum GivenBy {
  Agent,
  /// It goes on with the task that it had.
  Person {
    after: u64,
    with: Option<With>,
  },
}

impl Order {
  /// After any other error of a look at the account a turn can still work. A person may know that a limit is over, and one without a
  /// known end is over only once a turn has shown it.
  fn is_stopped_by(&self, why: &AgentError) -> bool {
    match why {
      AgentError::SignedOut { .. } | AgentError::KeyRefused { .. } => true,
      AgentError::Process(ProcessError::NotFound { .. }) => true,
      AgentError::AtLimit { until, .. } => until.is_some() && matches!(self.from, GivenBy::Agent),
      AgentError::OutOfMoney { .. } => matches!(self.from, GivenBy::Agent),
      _ => false,
    }
  }
}

/// An agent wants to hear what it can do instead, and a person only why.
pub(crate) struct NotGiven {
  to_agent: String,
  to_person: Told,
}

impl From<Told> for NotGiven {
  fn from(why: Told) -> Self {
    let to_person = why.whole();
    Self {
      to_agent: words::reason(&to_person).into(),
      to_person,
    }
  }
}

impl From<AgentError> for NotGiven {
  fn from(error: AgentError) -> Self {
    let failure = Failure::from(&error);
    let mut why = Self::from(failure.told);
    if let FailureKind::AtLimit { until } = failure.kind {
      why.to_agent += &words::reset_time(until);
    }
    why
  }
}

impl NotGiven {
  fn is_of_a_limit(&self) -> bool {
    ["agent.at_limit", "agent.model_at_limit"].contains(&&*self.to_person.key)
  }

  fn cancelled() -> Self {
    Self {
      to_agent: GIVEN_UP.into(),
      to_person: told!("helper.cancelled"),
    }
  }

  fn to_agent(why: impl Into<String>) -> Self {
    Self {
      to_agent: why.into(),
      to_person: told!("runner.kept_from_it"),
    }
  }
}

struct Ready {
  after: Option<u64>,
  with: Option<With>,
  seat: Seat,
  wanted: Option<Row>,
  /// As the chat shows it.
  task: String,
  name: Option<String>,
  telling: Telling,
  session: Option<String>,
}

/// With its secrets, for one can be added while the helper waits for its place.
struct Telling {
  task: String,
  role: Option<String>,
  before: Before,
}

enum Before {
  Nothing,
  CutOff { agent: String, steps: Unfinished },
  All(PastOfHelper),
}

impl Telling {
  fn told(self, cover: &Cover) -> (String, Vec<Part>) {
    let task = cover(self.task);
    let past = match self.before {
      Before::Nothing => {
        let prompt = match &self.role {
          Some(role) => with_role(role, &task),
          None => task,
        };
        return (prompt, Vec::new());
      }
      Before::CutOff { agent, steps } => return (steps.told_before(&agent, task, cover), Vec::new()),
      Before::All(past) => past,
    };
    let mut parts = past.told(cover.clone());
    if let (Some(role), Some(first)) = (&self.role, parts.first_mut()) {
      first.text = match first.text == task {
        true => with_role(role, &task),
        false => format!("{}\n\n{}", role.trim(), first.text),
      };
    }
    let texts: Vec<_> = parts.iter().map(|part| part.text.as_str()).collect();
    (texts.join("\n\n"), parts)
  }
}

struct Entered {
  number: u32,
  is_new: bool,
  name: String,
  terms: Terms,
  last_desk: Option<Arc<Desk>>,
}

struct UntilItsAgentHasEnded<'a> {
  helpers: &'a Helpers,
  number: u32,
}

impl Drop for UntilItsAgentHasEnded<'_> {
  fn drop(&mut self) {
    self.helpers.gives_its_place_back(self.number);
  }
}

struct UntilAnswered<'a> {
  mail: &'a MailOfHelpers,
  number: u32,
}

impl Drop for UntilAnswered<'_> {
  fn drop(&mut self) {
    self.mail.asks_no_more(self.number);
  }
}

struct UntilItsEndIsTold<'a> {
  helpers: &'a Helpers,
  number: u32,
}

impl Drop for UntilItsEndIsTold<'_> {
  fn drop(&mut self) {
    if let Some(helper) = self.helpers.known().get_mut(&self.number) {
      helper.works = None;
    }
    self
      .helpers
      .at_work
      .send_modify(|at_work| _ = at_work.remove(&self.number));
  }
}

pub(crate) struct WorktreeInHand {
  helpers: Arc<Helpers>,
  number: u32,
}

impl Drop for WorktreeInHand {
  fn drop(&mut self) {
    if let Some(helper) = self.helpers.known().get_mut(&self.number) {
      helper.is_worktree_in_hand = false;
    }
  }
}

/// A path that is not whole counts from `folder`.
fn names_worktree(task: &str, folder: &Path, worktree: &Path) -> bool {
  let small = |text: &str| text.replace('\\', "/").to_lowercase();
  let (task, worktree) = (small(task), small(&worktree.to_string_lossy()));
  let ends = |at: usize| {
    let next = task[at..].chars().next();
    next.is_none_or(|next| !next.is_ascii_alphanumeric() && next != '-')
  };
  // Git Bash has `/c/` in place of `C:/`.
  let in_git_bash = worktree
    .split_once(":/")
    .map(|(drive, rest)| format!("/{drive}/{rest}"));
  let mut whole = iter::once(&worktree).chain(&in_git_bash);
  if whole.any(|path| task.match_indices(path).any(|(at, _)| ends(at + path.len()))) {
    return true;
  }
  let Some(place) = worktree.rfind("/.simpleharness/").map(|at| &worktree[at + 1..]) else {
    return false;
  };
  let folder = small(&folder.to_string_lossy());
  task.match_indices(place).any(|(at, _)| {
    let is_before = |c: char| c.is_whitespace() || "`'\"“‘([<=:,;".contains(c);
    let above = task[..at].rsplit(is_before).next().unwrap_or_default();
    let mut parts: Vec<_> = folder.trim_end_matches('/').split('/').collect();
    for part in above.split('/') {
      match part {
        "" | "." => {}
        ".." => _ = parts.pop(),
        part => parts.push(part),
      }
    }
    !above.starts_with('/') && ends(at + place.len()) && format!("{}/{place}", parts.join("/")) == worktree
  })
}

impl Helpers {
  /// `news` has to be received also after the turn: a helper can go on after it, and the end of one that was stopped with it can come
  /// a moment later.
  pub fn new(desk: Arc<Desk>, staff: Arc<dyn Staff>, news: mpsc::Sender<Helped>, Past { known, .. }: Past) -> Self {
    Self {
      desk,
      staff,
      news,
      places: Arc::new(Semaphore::new(MOST_AT_WORK)),
      known: Mutex::new(known),
      at_work: watch::Sender::default(),
      mail: None,
      told_of_roles: Mutex::default(),
    }
  }

  pub(crate) fn with_mail(self, mail: MailOfHelpers) -> Self {
    Self {
      mail: Some(mail),
      ..self
    }
  }

  /// With all that it has started. Comes back when all of it is over. `false` if it was not at work.
  pub async fn stop(&self, helper: u32) -> bool {
    self.stopped(&|number| number == helper, StoppedBy::Person).await
  }

  /// Whatever they do: also those that wait, and those whose worktree is just being made.
  pub async fn stop_all(&self) {
    self.stopped(&|_| true, StoppedBy::Person).await;
  }

  /// For whoever stops the turn first, with which some of them end by themselves.
  pub(crate) fn are_about_to_be_stopped(&self) {
    for works in self.known().values_mut().filter_map(|helper| helper.works.as_mut()) {
      works.stopped_by.get_or_insert(StoppedBy::Person);
    }
  }

  pub(crate) fn end_all(&self) {
    self.cancel(&|_| true, StoppedBy::Person);
  }

  fn cancel(&self, which: &(dyn Fn(u32) -> bool + Sync), by: StoppedBy) -> BTreeSet<u32> {
    let mut known = self.known();
    let wanted = known.iter_mut().filter(|(number, _)| which(**number));
    let wanted = wanted.filter_map(|(number, helper)| Some((*number, helper.works.as_mut()?)));
    let cancelled = wanted.map(|(number, works)| {
      works.stopped_by.get_or_insert(by);
      works.stop.cancel();
      number
    });
    cancelled.collect()
  }

  async fn stopped(&self, which: &(dyn Fn(u32) -> bool + Sync), by: StoppedBy) -> bool {
    let stopped = self.cancel(which, by);
    self.until_over(&stopped).await;
    // Only now, for until then one of them could have started another.
    self.staff.end_commands_of(&stopped).await;
    !stopped.is_empty()
  }

  async fn until_over(&self, helpers: &BTreeSet<u32>) {
    let mut at_work = self.at_work.subscribe();
    // It cannot fail: we hold the sender.
    let _ = at_work.wait_for(|at_work| at_work.is_disjoint(helpers)).await;
  }

  pub(crate) async fn idle(&self) {
    let mut at_work = self.at_work.subscribe();
    let _ = at_work.wait_for(BTreeSet::is_empty).await;
  }

  pub(crate) fn work(&self) -> bool {
    !self.at_work.borrow().is_empty()
  }

  /// One that was told to end is no reason to refuse something, only to wait for it.
  pub(crate) fn go_on(&self) -> bool {
    let known = self.known();
    let mut works = known.values().filter_map(|helper| helper.works.as_ref());
    works.any(|works| !works.stop.is_cancelled())
  }

  pub(crate) fn agent_of(&self, helper: u32) -> Option<String> {
    self.known().get(&helper).map(|helper| helper.agent.clone())
  }

  pub(crate) fn is_at_work(&self, helper: u32) -> bool {
    self.at_work.borrow().contains(&helper)
  }

  /// As far as its calls show it, or its task before the first of them.
  pub(crate) fn one_that_works_in(&self, worktree: &Path) -> Option<u32> {
    let known = self.known();
    let mut works = known
      .iter()
      .filter_map(|(number, helper)| Some((number, helper, helper.works.as_ref()?)));
    let found = works.find(|(_, helper, works)| {
      let has_been_there = helper.tools.as_ref().is_some_and(|tools| tools.has_been_in(worktree));
      let desk = helper.tools.as_ref().map_or(&self.desk, |tools| tools.desk());
      has_been_there || names_worktree(&works.task, &desk.folder(), worktree)
    });
    found.map(|(number, ..)| *number)
  }

  /// `None` while it works. It gets no task before what comes back is dropped.
  pub(crate) fn takes_worktree_in_hand(self: &Arc<Self>, number: u32) -> Option<WorktreeInHand> {
    if let Some(helper) = self.known().get_mut(&number) {
      if helper.works.is_some() || helper.is_worktree_in_hand {
        return None;
      }
      helper.is_worktree_in_hand = true;
    }
    let helpers = self.clone();
    Some(WorktreeInHand { helpers, number })
  }

  pub(crate) fn forget(&self, forgotten: &Forgotten) {
    let mut known = self.known();
    known.retain(|helper, _| !forgotten.gone.contains(helper));
    for number in &forgotten.still_there {
      if let Some(helper) = known.get_mut(number) {
        // What it has done since is gone, and it is told the rest of its conversation if it goes on.
        *helper = Helper {
          terms: helper.terms.clone(),
          turn: helper.turn + 1,
          ended: Some(Ended::Stopped),
          ..Helper::new(&helper.agent, &helper.name)
        };
        if let Some((by, name)) = forgotten.last.get(number) {
          helper.terms.account_name.clone_from(name);
          helper.chosen(&by.account, &by.model, &by.effort);
        }
      }
    }
  }

  fn agents(&self) -> models::Agents {
    self.staff.agents()
  }

  pub(crate) fn description(&self) -> (Vec<String>, String) {
    let agents = self.agents();
    (
      agents.names(),
      models::describe(&agents, |agent| self.staff.accounts(agent)),
    )
  }

  pub(crate) async fn list_models(&self, agent: &str, account: Option<&str>, offset: usize) -> Result<String, String> {
    let agents = self.agents();
    let agent = agents.resolve(agent)?;
    let names = words::accounts(&models::names(self.staff.accounts(agent), account.is_some()));
    let label = agents.shown(agent);
    let failed = |why: NotGiven| format!("`{label}` cannot list models. {}{names}", why.to_agent);
    let seat = self
      .staff
      .seat(agent, account, None)
      .await
      .map_err(|why| failed(why.into()))?;
    let list = seat.models().await.map_err(|why| failed(why.into()))?.choices();
    let page = list.page(&label, seat.account_name.as_deref(), offset);
    Ok(format!("{page}{names}"))
  }

  pub(crate) fn roles(&self) -> Vec<(String, String)> {
    self.staff.roles()
  }

  pub(crate) fn role(&self, name: &str) -> Result<RoleFile, String> {
    self.staff.role(name)
  }

  pub(crate) fn check(&self, order: &mut Order) -> Result<(), String> {
    let agents = self.agents();
    order.agent = agents.resolve(&order.agent)?.into();
    order.agent_alias = agents.alias(&order.agent);
    if order.wants_worktree && self.desk.approval().wants_plan() {
      return Err(plan_first::REFUSED.into());
    }
    match order.helper {
      Some(number) => self.can_go_on(number, order),
      None => Ok(()),
    }
  }

  fn can_go_on(&self, number: u32, order: &Order) -> Result<(), String> {
    let known = self.known();
    let Some(helper) = known.get(&number) else {
      return Err(format!(
        "There is no helper {number} in this conversation. Leave out `helper` to give the task to a new one."
      ));
    };
    if helper.agent != order.agent {
      return Err(format!(
        "Helper {number} is `{}`. Give that as `agent`, or leave out `helper` for a new one.",
        models::agent_name(&helper.agent, helper.terms.agent_alias.as_deref())
      ));
    }
    helper.is_free(number).map_err(|why| why.to_agent)?;
    if helper.session.is_none() && self.mail.is_none() {
      return Err(format!(
        "Helper {number} did not come far enough to go on. Leave out `helper`, and give the whole task to a new one."
      ));
    }
    let terms = &helper.terms;
    let own_role = terms.role.as_ref().map(|role| &role.name);
    let keeps = |what: &str| {
      Err(format!(
        "Helper {number} keeps {what}. For another one give the task to a new helper."
      ))
    };
    let is_own = |wanted: &String| own_role.is_some_and(|own| own.to_lowercase() == wanted.to_lowercase());
    if !order.role.as_ref().is_none_or(is_own) {
      return keeps(&match own_role {
        Some(name) => format!("its role, `{name}`"),
        None => "what it was at first, without a role".into(),
      });
    }
    if order.wants_worktree && terms.worktree.is_none() {
      return keeps("working in your folder");
    }
    if order.read_only == Some(false) && terms.read_only {
      return keeps("to what it could do at first, which is only to read");
    }
    Ok(())
  }

  pub(crate) async fn give(self: Arc<Self>, order: Order) -> Result<Answer, String> {
    let answer = self.clone().begin(order, CancellationToken::new()).await;
    self.covered(answer.map_err(|why| why.to_agent)).await
  }

  async fn cover(&self) -> Cover {
    cover_or_why(self.staff.cover().await)
  }

  async fn covered(&self, answer: Result<Answer, String>) -> Result<Answer, String> {
    let cover = self.cover().await;
    match answer {
      Ok(answer) => Ok(Answer {
        text: cover(answer.text),
        ..answer
      }),
      Err(why) => Err(cover(why)),
    }
  }

  pub(crate) async fn list(&self) -> Answer {
    self.cover().await(self.told_all()).into()
  }

  /// If it is dropped, the helper is stopped with all that it has started, but for one that works in the background already.
  async fn begin(self: Arc<Self>, order: Order, nobody_waits: CancellationToken) -> Result<Answer, NotGiven> {
    let (tell, has_begun) = oneshot::channel();
    let (awaited, asked) = oneshot::channel();
    let awaited = (!order.in_background).then_some(awaited);
    let steered = order.steered.clone();
    // On a task of its own, so that its end is told also when nobody waits for its answer any more.
    let work = tokio::spawn(self.clone().work_and_go_on(order, nobody_waits.clone(), awaited, tell));
    let waits = nobody_waits.clone().drop_guard();
    let begun = has_begun.await;
    waits.disarm();
    let number = match begun {
      Ok(HasBegun::InBackground(begun)) => return Ok(begun),
      Ok(HasBegun::AndIsAwaited(number)) => Some(number),
      Err(_) => None,
    };
    self
      .waits_for(Waited { work, nobody_waits }, asked, number, steered)
      .await
  }

  /// If this is dropped, the helper is stopped.
  async fn waits_for(
    &self,
    waited: Waited,
    asked: oneshot::Receiver<Mail>,
    number: Option<u32>,
    steered: Steered,
  ) -> Result<Answer, NotGiven> {
    let Waited { mut work, nobody_waits } = waited;
    let waits = nobody_waits.clone().drop_guard();
    let let_go = async {
      steered.lets_go().await;
      match number.and_then(|number| self.is_awaited_no_more(number)) {
        Some(answer) => answer,
        // It has just asked or ended, and one of the others says so.
        None => pending().await,
      }
    };
    tokio::select! {
      // If it was stopped right after it had asked, its end is told apart from this.
      biased;
      Ok(question) = asked => {
        waits.disarm();
        let number = question.from.helper().unwrap_or_default();
        self.change(number, |helper| {
          if let Some(works) = &mut helper.works {
            works.left_waiting = Some(Waited { work, nobody_waits });
          }
        });
        Ok(words::asked(&question).into())
      }
      done = &mut work => done.unwrap_or_else(|error| {
        tracing::error!(%error, "a helper broke");
        Err(NotGiven::to_agent(
          "The helper broke because of a fault in simpleharness. Tell the user, and do the task yourself.",
        ))
      }),
      answer = let_go => {
        waits.disarm();
        Ok(answer)
      }
    }
  }

  /// From here on its agent is told of its end as of one in the background.
  fn is_awaited_no_more(&self, number: u32) -> Option<Answer> {
    let mut known = self.known();
    let helper = known.get_mut(&number)?;
    helper.works.as_mut()?.awaited.take()?;
    helper.terms.in_background = true;
    Some(words::let_go(number, &helper.name).into())
  }

  fn work_and_go_on(
    self: Arc<Self>,
    order: Order,
    nobody_waits: CancellationToken,
    awaited: Option<oneshot::Sender<Mail>>,
    has_begun: oneshot::Sender<HasBegun>,
  ) -> BoxFuture<'static, Result<Answer, NotGiven>> {
    Box::pin(async move {
      let mut number = None;
      let done = self
        .clone()
        .work_on(order, nobody_waits, awaited, has_begun, &mut number)
        .await;
      if let Some(number) = number {
        // Apart, for somebody can wait for what comes back here.
        tokio::spawn(self.reads_what_is_left(number));
      }
      done
    })
  }

  /// Its agent can write while it says its last words.
  async fn reads_what_is_left(self: Arc<Self>, number: u32) {
    let Some(mail) = &self.mail else { return };
    mail.has_heard_the_end(number).await;
    while let Some(left) = mail.left_for(number) {
      let ended = {
        let known = self.known();
        let helper = known.get(&number);
        if helper.is_some_and(|helper| helper.works.is_some()) {
          return;
        }
        helper.and_then(|helper| helper.ended.clone())
      };
      if let Some(ended @ (Ended::Stopped | Ended::Interrupted | Ended::Failed(_))) = ended {
        return mail.reads_no_more(number, &ended);
      }
      if mail.is_quiet() {
        return mail.is_stopped_unread(number);
      }
      let order = self.known().get(&number).and_then(|helper| {
        let works_for = helper.terms.works_for.clone()?;
        Some(helper.goes_on(number, works_for, left.text, left.written_by, self.desk.folder()))
      });
      let begun = match order {
        Some(order) => {
          let order = Order {
            programs: self.staff.programs(),
            begins_by_itself: true,
            message: left.entry,
            ..order
          };
          self.clone().begin(order, CancellationToken::new()).await
        }
        None => return mail.cannot_be_read(number, &told!("helper.gone")),
      };
      match begun {
        // What else was written it gets after its first step.
        Ok(_) => return,
        // The call that wrote it can have begun it meanwhile with something else.
        Err(_) if self.is_at_work(number) => return,
        Err(why) => mail.cannot_be_read(number, &why.to_person),
      }
    }
  }

  /// If the helper has asked and the agent has waited for it before, it waits again.
  pub(crate) async fn write(self: Arc<Self>, number: u32, text: String, writer: Writer) -> Result<Answer, String> {
    let answer = self.clone().writes(number, text, writer).await;
    self.covered(answer).await
  }

  async fn writes(self: Arc<Self>, number: u32, text: String, writer: Writer) -> Result<Answer, String> {
    let Some(mail) = &self.mail else {
      return Err("This conversation is closed.".into());
    };
    mail.knows_secrets().await;
    let entry = self.desk.changes.entry_of(&writer.call).await;
    let answered = {
      let mut known = self.known();
      let Some(helper) = known.get_mut(&number) else {
        drop(known);
        return Err(format!(
          "There is no helper {number} in this chat.\n\n{}",
          self.told_all()
        ));
      };
      match &mut helper.works {
        Some(works) if works.stop.is_cancelled() => {
          return Err(format!(
            "Helper {number} is just being stopped, so it does not read this."
          ));
        }
        Some(works) => {
          let written = Mail {
            from: Party::Agent(writer.agent.clone()),
            to: Party::Helper {
              helper: number,
              name: helper.name.clone(),
            },
            written_by: writer.call.clone(),
            entry,
            at: now(),
            text: text.clone(),
            waits: false,
            is_task: false,
            unread: None,
          };
          let (awaited, asked) = oneshot::channel();
          let left_waiting = works.left_waiting.take();
          if left_waiting.is_some() {
            // Before it goes on, for it can ask the next question at once.
            works.awaited = Some(awaited);
          }
          if mail.answers(number, &written) {
            Some(left_waiting.map(|waited| (waited, asked)))
          } else {
            if left_waiting.is_some() {
              (works.awaited, works.left_waiting) = (None, left_waiting);
            }
            let works_for = helper.terms.works_for.clone();
            if let Some(by) = mail.works_for(&writer.agent).or(works_for) {
              mail.writes(by, written);
            }
            return Ok(
              format!(
                "Helper {number}, `{}`, gets this after its step. It works on.",
                helper.name
              )
              .into(),
            );
          }
        }
        None => None,
      }
    };
    match answered {
      Some(Some((waited, asked))) => self
        .waits_for(waited, asked, Some(number), writer.steered)
        .await
        .map_err(|why| why.to_agent),
      Some(None) => Ok(format!("Helper {number} has your answer and goes on. You are told when it is done.").into()),
      None => {
        let by = Begun {
          agent: writer.agent,
          account: writer.account.unwrap_or_default(),
          model: None,
          effort: None,
        };
        let order = {
          let known = self.known();
          let helper = known.get(&number);
          helper.map(|helper| Order {
            programs: writer.programs,
            steered: writer.steered,
            message: entry,
            ..helper.goes_on(number, by, text, writer.call, writer.workspace)
          })
        };
        let order = order.ok_or("There is no such helper any more.")?;
        self.can_go_on(number, &order)?;
        self.give(order).await
      }
    }
  }

  /// The helper has no place meanwhile, and gets one again once it has its answer.
  pub(crate) async fn ask(self: Arc<Self>, number: u32, text: String, call: String) -> Result<Answer, String> {
    let Some(mail) = &self.mail else {
      return Err("This conversation is closed.".into());
    };
    mail.knows_secrets().await;
    let (answered, stop) = {
      let mut known = self.known();
      let helper = known.get_mut(&number).ok_or("This helper is no longer there.")?;
      let by = helper.terms.works_for.clone();
      let by = by.ok_or("Nobody is there who could answer. Go on alone.")?;
      let works = helper.works.as_mut().ok_or("This helper does not work any more.")?;
      let question = Mail {
        from: Party::Helper {
          helper: number,
          name: helper.name.clone(),
        },
        to: Party::Agent(by.agent.clone()),
        written_by: call,
        entry: None,
        at: now(),
        text,
        waits: true,
        is_task: false,
        unread: None,
      };
      let is_awaited = works.awaited.as_ref().is_some_and(|awaited| !awaited.is_closed());
      let answered = mail.asks(number, by, question.clone(), is_awaited)?;
      if is_awaited && let Some(awaited) = works.awaited.take() {
        // Without a receiver the call was given up, and that stops the helper.
        let _ = awaited.send(question);
      }
      (answered, works.stop.clone())
    };
    let asks = UntilAnswered { mail, number };
    self.gives_its_place_back(number);
    self.tell(number, HelperNews::Stage(Stage::WaitsForAgent)).await;
    let answered = stop.run_until_cancelled(answered).await;
    drop(asks);
    let Some(answered) = answered else {
      return Err("You were stopped.".into());
    };
    let place = match self.places.clone().try_acquire_owned() {
      Ok(place) => place,
      Err(_) => {
        self.tell(number, HelperNews::Stage(Stage::WaitsForPlace)).await;
        let place = stop.run_until_cancelled(self.places.clone().acquire_owned()).await;
        place.and_then(Result::ok).ok_or("You were stopped.")?
      }
    };
    self.has_place(number, place);
    self.tell(number, HelperNews::Stage(Stage::Works)).await;
    match answered {
      Ok(Answered::Word(word)) => {
        let text = words::answered(&self.cover().await(word.text.clone()));
        self.tell(number, HelperNews::Read(vec![*word])).await;
        Ok(text.into())
      }
      Ok(Answered::Nobody) | Err(_) => Ok(words::ALONE.into()),
    }
  }

  fn has_place(&self, number: u32, place: OwnedSemaphorePermit) {
    self.change(number, |helper| {
      if let Some(works) = &mut helper.works {
        works.place = Some(place);
      }
    });
  }

  fn gives_its_place_back(&self, number: u32) {
    self.change(number, |helper| {
      if let Some(works) = &mut helper.works {
        works.place = None;
      }
    });
  }

  /// The person lets it go on with the task that it had, or begin with it. Comes back once it does.
  pub(crate) async fn give_again(
    self: Arc<Self>,
    number: u32,
    with: Option<With>,
    programs: Option<Access>,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    let refused = |told: Told| Refusal {
      kind: FailureKind::Other,
      told: told.whole(),
    };
    let order = {
      let known = self.known();
      let helper = known.get(&number).ok_or_else(|| refused(told!("helper.gone")))?;
      helper.is_free(number).map_err(|why| refused(why.to_person))?;
      if helper.ended == Some(Ended::Done) {
        return Err(refused(told!("helper.done", name = &helper.name)));
      }
      let Some(works_for) = helper.terms.works_for.clone() else {
        return Err(refused(told!("helper.of_older_version", name = &helper.name)));
      };
      let from = GivenBy::Person {
        with,
        after: helper.turn,
      };
      Order {
        programs,
        from,
        ..helper.goes_on(number, works_for, String::new(), String::new(), self.desk.folder())
      }
    };
    let begun = self.begin(order, given_up.child_token()).await;
    begun.map(drop).map_err(|why| refused(why.to_person))
  }

  async fn work_on(
    self: Arc<Self>,
    order: Order,
    nobody_waits: CancellationToken,
    awaited: Option<oneshot::Sender<Mail>>,
    has_begun: oneshot::Sender<HasBegun>,
    is: &mut Option<u32>,
  ) -> Result<Answer, NotGiven> {
    let Some(ready) = nobody_waits.run_until_cancelled(self.ready(&order)).await else {
      return Err(NotGiven::cancelled());
    };
    let mut ready = ready?;
    let stop = match order.in_background {
      true => CancellationToken::new(),
      false => nobody_waits.child_token(),
    };
    let mut entered = self.enter(&order, &ready, stop.clone(), &nobody_waits, awaited)?;
    let number = entered.number;
    *is = Some(number);
    let _at_work = UntilItsEndIsTold { helpers: &self, number };
    let place = self.places.clone().try_acquire_owned().ok();
    if let (Some(wanted), Some(grounds)) = (ready.wanted.take(), self.staff.grounds()) {
      match grounds.give(number, wanted).await {
        Ok(worktree) => {
          entered.terms.worktree = Some(worktree);
          self.change(number, |helper| helper.terms.worktree = Some(worktree));
        }
        Err(why) => {
          self.known().remove(&number);
          return Err(NotGiven::to_agent(why));
        }
      }
    }
    let begun = now();
    let by = Begun {
      agent: order.agent.clone(),
      account: ready.seat.account.clone(),
      model: ready.seat.model.clone(),
      effort: ready.seat.effort.clone(),
    };
    let begins = HelperNews::Begun {
      by: by.clone(),
      name: entered.name.clone(),
      task: ready.task.clone(),
      call: order.call.clone(),
      terms: entered.terms.clone().into(),
    };
    self.tell(number, begins).await;
    let beside = Beside {
      agent_alias: order.agent_alias.clone(),
      account: ready.seat.account_name.clone(),
      had_to_wait: place.is_none(),
      of_role: self.told_once_of_role(&order),
      left: None,
      accounts: Vec::new(),
      free: None,
    };
    match order.in_background {
      true => {
        let begun = beside.of_one_that_has_begun(&entered, &by).into();
        let _ = has_begun.send(HasBegun::InBackground(begun));
      }
      false => _ = has_begun.send(HasBegun::AndIsAwaited(number)),
    }

    let mut said = Said::default();
    let with = ready.with.take();
    let work = self.run(&entered, &order, ready, place, &stop, &mut said);
    let ended = unbroken(number, work).await;
    let cover = self.cover().await;
    // Before it is cut, for half a secret is not found.
    said.last = cover(mem::take(&mut said.last));
    said.before = cover(mem::take(&mut said.before));
    let own = beside.account.as_deref();
    let is_at_limit = matches!(&ended, Ended::Failed(why) if matches!(why.kind, FailureKind::AtLimit { .. }));
    let looks_for_free = async {
      match is_at_limit {
        true => Some(self.free_beside(own, &order, with.as_ref(), &stop).await),
        false => None,
      }
    };
    let (left, free) = join(self.left(&entered, &stop), looks_for_free).await;
    let accounts = self.accounts_on_failure(&order.agent, &ended);
    let stopped_by = self
      .known()
      .get(&number)
      .and_then(|helper| helper.works.as_ref()?.stopped_by);
    let stopper = match (&ended, stopped_by) {
      (Ended::Stopped, Some(StoppedBy::Agent)) => Some(Stopper::Agent),
      (Ended::Stopped, None) => self
        .mail
        .as_ref()
        .and_then(|mail| (!mail.is_stopped()).then_some(Stopper::EndOfTurn)),
      _ => None,
    };
    if let Some(stopper) = stopper {
      self.tell(number, HelperNews::StoppedBy(stopper)).await;
    }
    let tools = self.known().get(&number).and_then(|helper| helper.tools.clone());
    // Taken, for from here on whoever waits gets the answer and can be let go no more.
    let is_awaited = self.known().get_mut(&number).is_some_and(|helper| {
      let works = helper.works.as_mut();
      works.is_some_and(|works| works.awaited.take().is_some())
    });
    let has_no_answer = !is_awaited || nobody_waits.is_cancelled();
    if has_no_answer
      && stopper != Some(Stopper::Agent)
      && let (Some(mail), Some(to)) = (&self.mail, &entered.terms.works_for)
    {
      let (changed, may_have_changed_more) = tools.as_ref().map(|tools| tools.changed()).unwrap_or_default();
      let at = now();
      let since = self
        .known()
        .get(&number)
        .and_then(|helper| helper.works.as_ref())
        .map_or(begun, |works| works.since);
      let of = OfHelper {
        account_name: beside.account.clone(),
        agent_alias: beside.agent_alias.clone(),
        accounts: accounts.clone(),
        free: free.clone(),
        helper: number,
        name: entered.name.clone(),
        by: by.clone(),
        call: order.call.clone(),
        begun,
        at,
        worked: Some(at.saturating_sub(since)),
        ended: ended.clone(),
        stopped_by: stopper,
        left: left.clone().map(Box::new),
        changed,
        may_have_changed_more,
        said: cut(said.last.trim()),
      };
      mail.leaves(to.clone(), of);
    }
    if let Some(mail) = &self.mail {
      mail.is_about_to_end(number);
    }
    self.tell(number, HelperNews::Ended(ended.clone())).await;
    let did = tools.map_or_else(|| NOTHING_CHANGED.into(), |tools| tools.did());
    let beside = Beside {
      left,
      accounts,
      free,
      ..beside
    };
    let answer = self.answer(number, &by, ended, stopped_by, &said, &did, &beside);
    answer.map_err(NotGiven::to_agent)
  }

  async fn prepare_seat(&self, order: &Order, with: Option<&With>) -> Result<Seat, NotGiven> {
    let agent = &order.agent;
    let label = order.agent_alias.as_ref().unwrap_or(agent);
    let mut seat = self
      .staff
      .seat(agent, order.account.as_deref(), with)
      .await
      .map_err(|why| {
        let why = NotGiven::from(why);
        let instead = self.instead_of(agent);
        NotGiven {
          to_agent: format!("`{label}` cannot begin: {} {instead}", why.to_agent),
          ..why
        }
      })?;
    let checked = async {
      if let Err(why) = seat.agent.standing().await
        && order.is_stopped_by(&why)
      {
        return Err(why.into());
      }
      seat.choose(order, label, order.account.is_some()).await?;
      if matches!(order.from, GivenBy::Agent)
        && let Some(limit) = self.longest_limit_of(&mut seat).await
        && limit.until.is_some()
      {
        let mut why = NotGiven::from(match limit.model {
          Some(model) => told!("agent.model_at_limit", agent, model),
          None => told!("agent.at_limit", agent),
        });
        why.to_agent += &words::reset_time(limit.until);
        return Err(why);
      }
      Ok(())
    }
    .await;
    if let Err(mut why) = checked {
      let account = seat
        .account_name
        .as_ref()
        .map_or(String::new(), |name| format!(", account `{name}`"));
      why.to_agent = format!("`{label}`{account} cannot begin: {}", why.to_agent);
      if why.is_of_a_limit()
        && let Some(refused) = &seat.account_name
      {
        let never = CancellationToken::new();
        why.to_agent += &words::free(&self.free_beside(Some(refused), order, with, &never).await);
      }
      return Err(why);
    }
    Ok(seat)
  }

  async fn longest_limit_of(&self, seat: &mut Seat) -> Option<Limit> {
    let limits = self.staff.limits_of_its_account(seat);
    let may_hold = |limit: &Limit| limit.model.is_some() && !seat.is_held_by(limit);
    if !seat.knows_its_model() && limits.iter().any(may_hold) {
      seat.learns_its_model().await;
    }
    let held = limits.into_iter().filter(|limit| seat.is_held_by(limit));
    held.max_by_key(|limit| limit.until)
  }

  /// Whoever stops it gets those that are known by then.
  async fn free_beside(
    &self,
    refused: Option<&str>,
    order: &Order,
    with: Option<&With>,
    stop: &CancellationToken,
  ) -> Free {
    let names = self.staff.accounts(&order.agent).into_iter().map(|own| own.name);
    let others = names.filter(|name| Some(name.as_str()) != refused);
    let looks = others.map(async |name| {
      let look = timeout(LONGEST_LOOK_ELSEWHERE, self.is_free(&name, order, with));
      let is_free = stop.run_until_cancelled(look).await;
      (name, is_free.map(Result::unwrap_or_default))
    });
    let looked = join_all(looks).await;
    Free {
      is_cut_short: looked.iter().any(|(_, is_free)| is_free.is_none()),
      accounts: looked
        .into_iter()
        .filter_map(|(name, is_free)| is_free?.then_some(name))
        .collect(),
    }
  }

  async fn is_free(&self, account: &str, order: &Order, with: Option<&With>) -> bool {
    let Ok(mut seat) = self.staff.seat(&order.agent, Some(account), with).await else {
      return false;
    };
    seat.agent.standing().await.is_ok()
      && seat.choose(order, &order.agent, true).await.is_ok()
      && self.longest_limit_of(&mut seat).await.is_none()
  }

  async fn ready(&self, order: &Order) -> Result<Ready, NotGiven> {
    let cover = self.staff.cover().await.map_err(|why| NotGiven {
      to_agent: why.clone(),
      to_person: Told::said(why),
    })?;
    let name = order.named(&cover);
    let known = order.helper.and_then(|number| {
      let known = self.known();
      let helper = known.get(&number)?;
      Some((
        number,
        helper.last.clone(),
        helper.turn,
        helper.session.clone(),
        helper.has_begun,
        helper.cut_off.clone(),
        helper.terms.clone(),
      ))
    });
    if let Some((.., terms)) = &known
      && let (Some(worktree), Some(grounds)) = (terms.worktree, self.staff.grounds())
    {
      grounds.is_usable(worktree).await?;
    }
    let after = match order.from {
      GivenBy::Agent => known.as_ref().map(|(_, _, turn, ..)| *turn),
      GivenBy::Person { after, .. } => Some(after),
    };
    let own_account = known.as_ref().map(|(_, last, ..)| last.clone());
    let (is_from_person, with) = match &order.from {
      GivenBy::Agent => (false, own_account),
      GivenBy::Person { with, .. } => (true, with.clone().or(own_account)),
    };
    let seat = self.prepare_seat(order, with.as_ref()).await.map_err(|mut why| {
      let names = models::names(
        self.staff.accounts(&order.agent),
        order.account.is_some() || order.helper.is_some(),
      );
      if !why.is_of_a_limit() {
        why.to_agent += &words::accounts(&names);
      }
      why
    })?;
    let keeps = seat.agent.keeps_what_was_cut_off();
    let Some((number, last, _, session, has_begun, cut_off, terms)) = known else {
      let wanted = match (order.wants_worktree, self.staff.grounds()) {
        (false, _) => None,
        (true, Some(grounds)) => Some(grounds.wanted().await.map_err(NotGiven::to_agent)?),
        (true, None) => {
          return Err(NotGiven::to_agent("There are no worktrees here. Leave out `worktree`."));
        }
      };
      return Ok(Ready {
        after,
        with,
        seat,
        wanted,
        task: order.task.clone(),
        name,
        telling: Telling {
          task: order.task.clone(),
          role: order.role_file.as_ref().map(|file| file.role.text.clone()),
          before: Before::Nothing,
        },
        session: None,
      });
    };
    let session = session.filter(|_| last.account == seat.account);
    let goes_on_with = |task: String| Telling {
      task,
      role: None,
      before: match keeps {
        true => Before::Nothing,
        false => Before::CutOff {
          agent: order.agent.clone(),
          steps: cut_off,
        },
      },
    };
    if session.is_some() && !is_from_person {
      return Ok(Ready {
        after,
        with,
        telling: goes_on_with(order.task.clone()),
        name,
        seat,
        wanted: None,
        task: order.task.clone(),
        session,
      });
    }
    let Some(mail) = &self.mail else {
      return Err(NotGiven::to_agent("This conversation is closed."));
    };
    let again = Again {
      helper: number,
      agent: order.agent.clone(),
      account: seat.account.clone(),
      has_its_own: session.is_some(),
      keeps_what_was_cut_off: keeps,
      message: (!is_from_person).then(|| order.task.clone()),
    };
    let past = mail.past(again).await.map_err(|error| error.told())?;
    if session.is_some() && !has_begun {
      return Ok(Ready {
        after,
        with,
        telling: goes_on_with(past.task.clone()),
        name,
        seat,
        wanted: None,
        task: past.task,
        session,
      });
    }
    // Its conversation began with the text of its role, and it has none any more.
    let role = terms.role.filter(|_| session.is_none());
    Ok(Ready {
      after,
      with,
      name,
      seat,
      wanted: None,
      task: match is_from_person {
        true => past.task.clone(),
        false => order.task.clone(),
      },
      telling: Telling {
        task: past.task.clone(),
        role: role.map(|role| role.text.clone()),
        before: Before::All(past),
      },
      session,
    })
  }

  fn enter(
    &self,
    order: &Order,
    ready: &Ready,
    stop: CancellationToken,
    nobody_waits: &CancellationToken,
    awaited: Option<oneshot::Sender<Mail>>,
  ) -> Result<Entered, NotGiven> {
    let works_for = self.mail.as_ref().and_then(|mail| mail.works_for(&order.helper_of));
    let works_for = works_for.unwrap_or_else(|| Begun {
      agent: order.helper_of.clone(),
      account: order.from_account.clone().unwrap_or_default(),
      model: None,
      effort: None,
    });
    let mut known = self.known();
    // With the lock, so that whoever stops all of them either finds this one or was here before it.
    let is_quiet = || self.mail.as_ref().is_some_and(MailOfHelpers::is_quiet);
    if nobody_waits.is_cancelled() || order.begins_by_itself && is_quiet() {
      return Err(NotGiven::cancelled());
    }
    let is_new = order.helper.is_none();
    let next = known.last_key_value().map_or(1, |(last, _)| last + 1);
    let number = order.helper.unwrap_or(next);
    if is_new {
      let name = no_other_has(
        &known,
        ready
          .name
          .clone()
          .unwrap_or_else(|| models::agent_name(&order.agent, order.agent_alias.as_deref())),
      );
      known.insert(number, Helper::new(&order.agent, &name));
    }
    let Some(helper) = known.get_mut(&number) else {
      return Err(NotGiven {
        to_agent: format!("There is no helper {number} in this conversation any more."),
        to_person: told!("helper.gone"),
      });
    };
    // Of two calls that let the same one go on, one is too late.
    helper.is_free(number)?;
    if !is_new && ready.after != Some(helper.turn) {
      return Err(told!("helper.already_resumed", name = &helper.name).into());
    }
    helper.turn += 1;
    let terms = &mut helper.terms;
    terms.in_background = order.in_background;
    terms.message = order.message;
    terms.read_only |= order.read_only == Some(true);
    match order.from {
      GivenBy::Agent => terms.works_for = Some(works_for),
      GivenBy::Person { .. } => terms.works_for = terms.works_for.take().or(Some(works_for)),
    }
    if let Some(RoleFile { role, read_only, .. }) = &order.role_file {
      terms.read_only |= read_only;
      terms.role = Some(role.clone());
    }
    let seat = &ready.seat;
    terms.agent_alias.clone_from(&order.agent_alias);
    terms.account_name.clone_from(&seat.account_name);
    helper.chosen(&seat.account, &seat.model, &seat.effort);
    helper.has_begun = false;
    if let Some(tools) = &helper.tools {
      tools.has_done_nothing();
    }
    helper.works = Some(Works {
      stop,
      since: now(),
      stage: Stage::Works,
      stopped_by: None,
      awaited,
      left_waiting: None,
      has_asked: false,
      task: ready.task.clone(),
      place: None,
    });
    let entered = Entered {
      number,
      is_new,
      name: helper.name.clone(),
      terms: helper.terms.clone(),
      last_desk: helper.tools.as_ref().map(|tools| tools.desk().clone()),
    };
    self.at_work.send_modify(|at_work| _ = at_work.insert(number));
    drop(known);
    if let (Some(mail), Some(works_for)) = (&self.mail, &entered.terms.works_for) {
      mail.begins(number, works_for.clone());
    }
    Ok(entered)
  }

  /// The model is told of its folder and its branch, and `[hidden]` is not found in them any more.
  async fn name_of_worktree(&self, helper: &Entered, order: &Order, ready: &Ready) -> Result<String, String> {
    let cover = self.staff.cover().await?;
    if !helper.is_new {
      return Ok(match helper.name.contains('…') {
        // Of what it was cut from nothing is known here, and half a secret is not found.
        true => format!("helper {}", helper.number),
        false => cover(helper.name.clone()),
      });
    }
    let named = order.named(&cover);
    Ok(match named == ready.name {
      true => helper.name.clone(),
      false => named.unwrap_or_else(|| helper.name.clone()),
    })
  }

  async fn run(
    self: &Arc<Self>,
    helper: &Entered,
    order: &Order,
    ready: Ready,
    place: Option<OwnedSemaphorePermit>,
    stop: &CancellationToken,
    said: &mut Said,
  ) -> Ended {
    let number = helper.number;
    let mut is_late = place.is_none();
    let _until = UntilItsAgentHasEnded { helpers: self, number };
    let place = match place {
      Some(place) => place,
      None => {
        self.tell(number, HelperNews::Stage(Stage::WaitsForPlace)).await;
        let place = self.places.clone().acquire_owned();
        match stop.run_until_cancelled(place).await {
          Some(Ok(place)) => place,
          _ => return Ended::Stopped,
        }
      }
    };
    self.has_place(number, place);
    if let (Some(worktree), Some(grounds)) = (helper.terms.worktree, self.staff.grounds())
      && grounds.has_to_make(worktree).await
    {
      is_late = true;
      let name = self.name_of_worktree(helper, order, &ready);
      let name = match stop.run_until_cancelled(name).await {
        Some(Ok(name)) => name,
        Some(Err(why)) => return failed(Told::said(why)),
        None => return Ended::Stopped,
      };
      let (making, mut was_making) = tokio::sync::watch::channel(false);
      let tell_making = async {
        if was_making.changed().await.is_ok() {
          self.tell(number, HelperNews::Stage(Stage::MakesWorktree)).await;
        }
      };
      let made = async move {
        let announce = move |_: &Row| {
          let _ = making.send(true);
        };
        grounds.make(worktree, &name, stop, &announce).await
      };
      let (made, ()) = tokio::join!(made, tell_making);
      match made {
        Some(Ok(())) => {}
        Some(Err(told)) => return failed(told),
        None => return Ended::Stopped,
      }
    }
    if is_late {
      self.tell(number, HelperNews::Stage(Stage::Works)).await;
    }
    let Ready {
      seat, telling, session, ..
    } = ready;
    let equipment = self
      .staff
      .equip(&seat, &helper.terms, helper.last_desk.clone(), order.programs.clone());
    let equipment = match stop.run_until_cancelled(equipment).await {
      Some(Ok(equipment)) => equipment,
      Some(Err(told)) => return failed(told),
      None => return Ended::Stopped,
    };
    let (desk, workspace) = equipment
      .own
      .unwrap_or_else(|| (self.desk.clone(), order.workspace.clone()));
    let tools = self.tools_of(number, &desk, &order.helper_of);
    let rights = Rights::of(&helper.terms);
    let (prompt, parts) = match stop.run_until_cancelled(self.staff.cover()).await {
      Some(Ok(cover)) => telling.told(&cover),
      Some(Err(why)) => return failed(Told::said(why)),
      None => return Ended::Stopped,
    };
    tools.begin(
      equipment.shelves,
      crate::tools::log::By {
        agent_alias: order.agent_alias.clone(),
        name: seat.account_name.clone(),
        account: seat.account.clone(),
        model: seat.model.clone(),
        effort: seat.effort.clone(),
      },
      &rights,
    );
    let turn = Turn {
      prompt,
      images: Vec::new(),
      instructions: equipment.instructions,
      workspace,
      tools,
      model: seat.model,
      effort: seat.effort,
      session,
      leaves_no_trace: false,
      covers: self.desk.covers(),
      in_words: None,
      parts,
    };
    let mail = self
      .mail
      .as_ref()
      .map(|mail| mail.of(number, Arc::downgrade(&self.staff)))
      .unwrap_or_default();
    let events = agent::start_with_mail(seat.agent, turn, mail, stop.clone());
    self.hear(number, events, said).await
  }

  /// The same one knows which files the helper has read, so it may change them. For another agent it has to be a new one: its
  /// questions name whom the helper works for.
  fn tools_of(self: &Arc<Self>, number: u32, desk: &Arc<Desk>, helper_of: &str) -> Arc<Watched> {
    let helpers = self.mail.is_some().then(|| Arc::downgrade(self));
    let new = || Arc::new(Watched::new(desk.clone(), number, helper_of, helpers.clone()));
    let mut known = self.known();
    let Some(helper) = known.get_mut(&number) else {
      return new();
    };
    let same = helper.tools.take().filter(|tools| tools.is_for(desk, helper_of));
    let tools = same.unwrap_or_else(new);
    helper.tools = Some(tools.clone());
    tools
  }

  async fn hear(&self, number: u32, mut events: mpsc::Receiver<Event>, said: &mut Said) -> Ended {
    loop {
      match events.recv().await {
        Some(Event::Step(Step::Thought(_))) => continue,
        Some(Event::Step(step)) => {
          said.hear(&step);
          let mut step = find_tools::shown(step);
          if let Step::ToolCall(call) = &mut step {
            self.desk.hidden().json(&mut call.arguments);
          }
          self.tell(number, HelperNews::Step(step)).await;
        }
        Some(Event::Took(with)) => {
          let taken = self.mail.as_ref().map(|mail| mail.taken(number, with));
          let (tasks, written) = taken.unwrap_or_default();
          if !tasks.is_empty() {
            self.tell(number, HelperNews::Woken(tasks)).await;
          }
          if !written.is_empty() {
            self.tell(number, HelperNews::Read(written)).await;
          }
        }
        Some(Event::End(end)) => return Ended::from(&end),
        // A turn always ends, unless the runner itself does.
        None => return Ended::Interrupted,
      }
    }
  }

  async fn left(&self, helper: &Entered, stop: &CancellationToken) -> Option<Left> {
    let (worktree, grounds) = (helper.terms.worktree?, self.staff.grounds()?);
    grounds
      .left(worktree, Box::pin(looks_too_long(LONGEST_LOOK, stop)))
      .await
  }

  /// The chat counts as working from the moment it hears that a helper has begun until it hears the end.
  async fn tell(&self, helper: u32, what: HelperNews) {
    if let Some(mail) = &self.mail {
      mail.knows_secrets().await;
    }
    let is_end = matches!(what, HelperNews::Ended(_));
    if !is_end {
      self.change(helper, |helper| helper.hear(&what));
    }
    let news = Helped { helper, what };
    // Without a receiver the chat is gone, and with it the turn that wanted this.
    let _ = self.news.send(news.clone()).await;
    // It can go on as soon as this is known, and has to have ended before that.
    if is_end {
      self.change(helper, |helper| helper.hear(&news.what));
    }
  }

  fn change(&self, number: u32, change: impl FnOnce(&mut Helper)) {
    if let Some(helper) = self.known().get_mut(&number) {
      change(helper);
    }
  }

  fn told_once_of_role(&self, order: &Order) -> String {
    let Some(RoleFile { role, hash, .. }) = &order.role_file else {
      return String::new();
    };
    let mut told = self.told_of_roles.lock().unwrap_or_else(PoisonError::into_inner);
    match told.insert(hash.clone()) {
      true => words::of_role(role),
      false => String::new(),
    }
  }

  #[expect(clippy::too_many_arguments, reason = "all of it is only said here")]
  fn answer(
    &self,
    number: u32,
    by: &Begun,
    ended: Ended,
    stopped_by: Option<StoppedBy>,
    said: &Said,
    did: &str,
    beside: &Beside,
  ) -> Result<Answer, String> {
    let agent = &by.agent;
    let who = format!(
      "Helper {number} ({})",
      words::who(by, beside.agent_alias.as_deref(), beside.account.as_deref())
    );
    let has_session = self.known().get(&number).is_some_and(|helper| helper.session.is_some());
    let has_task = said.begun || ended == Ended::Done;
    let go_on = match (has_session, has_task) {
      (true, true) => format!(" To go on with it, call `{NAME}` with `helper` {number}."),
      (true, false) => format!(
        " It had not begun yet, so it may not remember this task. To give it the task again, call `{NAME}` with \
         `helper` {number} and all of the task."
      ),
      (false, _) if self.mail.is_some() => {
        format!(" It has no conversation to go on with; with `helper` {number} it is told anew what was said and done.")
      }
      (false, _) => String::new(),
    };
    let go_on = format!("{go_on}{}", beside.told());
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
      Ended::Stopped if stopped_by == Some(StoppedBy::Agent) => {
        Err(format!("{who} was stopped, as you wanted. {did}{go_on}"))
      }
      Ended::Stopped | Ended::Interrupted => Err(format!(
        "The user stopped helper {number} ({}) before it was done. {did} {}{go_on}",
        words::who(by, beside.agent_alias.as_deref(), beside.account.as_deref()),
        words::ASK_THE_USER
      )),
      Ended::Failed(Failure { kind, told }) => {
        let sentence = words::reason(&told).trim_end_matches('.');
        let instead = self.instead_of(agent);
        let accounts = words::instead(beside.free.as_ref(), &beside.accounts);
        let what_now = match kind {
          FailureKind::NotInstalled | FailureKind::SignedOut | FailureKind::KeyRefused => {
            format!("{} {instead}{go_on}", words::ONLY_THE_USER)
          }
          FailureKind::AtLimit { until } => match until.and_then(local_time) {
            Some(time) => format!("It can be used again at {time}. {instead}{go_on}"),
            None => format!("{instead}{go_on}"),
          },
          FailureKind::SessionLost => "Leave out `helper`, and give the whole task to a new one.".into(),
          FailureKind::Picture(_) | FailureKind::Other => format!("{instead}{go_on}"),
        };
        Err(format!("{who} failed: {sentence}. {did} {what_now}{accounts}"))
      }
    }
  }

  /// None after a limit: only a look at each can tell which ones are free.
  fn accounts_on_failure(&self, agent: &str, ended: &Ended) -> Vec<String> {
    match ended {
      Ended::Failed(failure) if !matches!(failure.kind, FailureKind::AtLimit { .. }) => {
        models::names(self.staff.accounts(agent), false)
      }
      _ => Vec::new(),
    }
  }

  fn instead_of(&self, agent: &str) -> String {
    let agents = self.agents();
    let mut others = agents.names();
    let shown = agents.shown(agent);
    others.retain(|name| name != &shown);
    match others.is_empty() {
      true => "Do the task yourself.".into(),
      false => format!(
        "Do the task yourself, or give it to another agent: {}.",
        listed(&others)
      ),
    }
  }

  pub(crate) fn told_all(&self) -> String {
    let known = self.known();
    if known.is_empty() {
      return "This chat has no helpers yet.".into();
    }
    let line = |(number, helper): (&u32, &Helper)| {
      let is_asking = || self.mail.as_ref().is_some_and(|mail| mail.is_asking(*number));
      let stands = match (&helper.works, &helper.ended) {
        (Some(works), _) => match works.stage {
          Stage::WaitsForPlace => format!("waits until one of the {MOST_AT_WORK} that work is done"),
          Stage::MakesWorktree => "is about to begin: its worktree is being made".into(),
          Stage::WaitsForAgent => format!("waits for your answer, which you give with `{WRITE}`"),
          Stage::Works if is_asking() => "waits for an answer of the user".into(),
          Stage::Works => format!("works, for {} so far", words::long(now().saturating_sub(works.since))),
        },
        (None, Some(ended)) => {
          let accounts = self.accounts_on_failure(&helper.agent, ended);
          format!("{}{}", words::how(ended), words::accounts(&accounts))
            .trim_end_matches('.')
            .to_owned()
        }
        (None, None) => "was cut off".into(),
      };
      let mut beside = Vec::new();
      if let Some(name) = &helper.terms.account_name {
        beside.push(format!("account `{name}`"));
      }
      if let Some(model) = &helper.last.model {
        beside.push(models::choice("model", model));
      }
      if let Some(effort) = &helper.last.effort {
        beside.push(models::choice("effort", effort));
      }
      if let Some(role) = &helper.terms.role {
        beside.push(format!("as `{}`", role.name));
      }
      if helper.terms.read_only {
        beside.push("only reads".into());
      }
      if helper.terms.worktree.is_some() {
        beside.push("in a worktree of its own".into());
      }
      let beside = match beside.is_empty() {
        true => String::new(),
        false => format!(" ({})", beside.join(", ")),
      };
      format!(
        "- Helper {number}, `{}`, `{}`{beside}: {stands}.",
        helper.name,
        models::agent_name(&helper.agent, helper.terms.agent_alias.as_deref())
      )
    };
    known.iter().map(line).collect::<Vec<_>>().join("\n")
  }

  pub(crate) async fn stop_for_agent(&self, number: u32) -> Result<Answer, String> {
    let answer = self.stops_for_agent(number).await;
    self.covered(answer.map(Into::into)).await
  }

  async fn stops_for_agent(&self, number: u32) -> Result<String, String> {
    if !self.known().contains_key(&number) {
      return Err(format!(
        "There is no helper {number} in this chat.\n\n{}",
        self.told_all()
      ));
    }
    let was_at_work = self.stopped(&|helper| helper == number, StoppedBy::Agent).await;
    if !was_at_work {
      return Err(format!(
        "Helper {number} does not work, so there was nothing to stop.\n\n{}",
        self.told_all()
      ));
    }
    let (did, worktree) = {
      let known = self.known();
      let helper = known.get(&number);
      let did = helper.and_then(|helper| Some(helper.tools.as_ref()?.did()));
      let did = did.unwrap_or_else(|| NOTHING_CHANGED.into());
      (did, helper.and_then(|helper| helper.terms.worktree))
    };
    let left = match (worktree, self.staff.grounds()) {
      (Some(worktree), Some(grounds)) => {
        let too_long = Box::pin(sleep(LONGEST_LOOK_AFTER_STOP));
        grounds.left(worktree, too_long).await
      }
      _ => None,
    };
    let left = left
      .map(|left| format!(" {}", words::left_in(&left)))
      .unwrap_or_default();
    Ok(format!(
      "Helper {number} is stopped, with the commands that it had started. {did}{left} To go on with it, call `{NAME}` with \
       `helper` {number}."
    ))
  }

  fn known(&self) -> MutexGuard<'_, BTreeMap<u32, Helper>> {
    self.known.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

struct Beside {
  agent_alias: Option<String>,
  account: Option<String>,
  had_to_wait: bool,
  of_role: String,
  left: Option<Left>,
  accounts: Vec<String>,
  free: Option<Free>,
}

impl Beside {
  fn told(&self) -> String {
    let mut told = String::new();
    if self.had_to_wait {
      told += &format!(" It had to wait for a place, for {MOST_AT_WORK} others worked.");
    }
    told += &self.of_role;
    if let Some(left) = &self.left {
      told += &format!(" {}", words::left_in(left));
    }
    told
  }

  fn of_one_that_has_begun(&self, helper: &Entered, by: &Begun) -> String {
    let (number, name) = (helper.number, &helper.name);
    let begins = match self.had_to_wait {
      true => format!(
        "Helper {number}, `{name}`, waits: {MOST_AT_WORK} work already, and it begins when one of them is done."
      ),
      false => format!("Helper {number}, `{name}`, works in the background."),
    };
    let begins = if self.agent_alias.is_some() || self.account.is_some() || by.model.is_some() || by.effort.is_some() {
      format!(
        "{begins} It uses {}.",
        words::who(by, self.agent_alias.as_deref(), self.account.as_deref())
      )
    } else {
      begins
    };
    let again = if helper.is_new {
      ""
    } else {
      " It remembers what it did before."
    };
    let worktree = match helper.terms.worktree {
      Some(_) => " It has a worktree of its own.",
      None => "",
    };
    format!(
      "{begins}{again}{worktree}{} You are told when it is done: go on with something else, or end your turn. `{}` lists all of \
       them and can stop one.",
      self.of_role, LIST
    )
  }
}

fn with_role(role: &str, task: &str) -> String {
  match role.trim() {
    "" => task.to_owned(),
    role => format!("{role}\n\nThis is your task:\n\n{task}"),
  }
}

fn failed(told: Told) -> Ended {
  Ended::Failed(Failure {
    kind: FailureKind::Other,
    told: told.whole(),
  })
}

/// Whatever becomes of it, somebody waits to hear its end.
async fn unbroken(helper: u32, work: impl Future<Output = Ended>) -> Ended {
  AssertUnwindSafe(work).catch_unwind().await.unwrap_or_else(|_| {
    tracing::error!(helper, "a helper broke");
    failed(told!("agent.fault"))
  })
}

impl Order {
  /// Covered before it is cut, for half a secret is not found.
  fn named(&self, cover: &Cover) -> Option<String> {
    let short = |text: &str| beginning(&cover(text.to_owned()), LONGEST_NAME);
    let given = self.name.as_deref().and_then(short);
    given.or_else(|| short(&self.task))
  }
}

/// By its name the person knows a helper everywhere.
fn no_other_has(known: &BTreeMap<u32, Helper>, name: String) -> String {
  let is_taken = |name: &str| {
    let name = name.to_lowercase();
    known.values().any(|helper| helper.name.to_lowercase() == name)
  };
  if !is_taken(&name) {
    return name;
  }
  let mut others = (2..).map(|number: u32| format!("{name} {number}"));
  others.find(|other| !is_taken(other)).unwrap_or(name)
}

impl Past {
  pub fn hear(&mut self, Helped { helper, what }: &Helped) {
    if let HelperNews::Begun { by, name, terms, .. } = what {
      let scope = crate::tools::log::hash(by.agent.as_bytes());
      self
        .labels
        .reserve("", terms.agent_alias.as_ref().unwrap_or(&by.agent), &scope);
      if let Some(name) = &terms.account_name {
        self.labels.reserve(&scope, name, &by.account);
      }
      let known = self
        .known
        .entry(*helper)
        .or_insert_with(|| Helper::new(&by.agent, name));
      known.chosen(&by.account, &by.model, &by.effort);
      (known.terms, known.has_begun, known.ended) = ((**terms).clone(), false, None);
    } else if let Some(helper) = self.known.get_mut(helper) {
      helper.hear(what);
    }
  }
}

impl Helper {
  fn chosen(&mut self, account: &str, model: &Option<String>, effort: &Option<String>) {
    if self.last.account != account {
      self.session = None;
    }
    self.last = With {
      account: account.into(),
      model: model.clone(),
      effort: effort.clone(),
    };
  }

  fn new(agent: &str, name: &str) -> Self {
    Self {
      agent: agent.into(),
      name: name.into(),
      terms: Terms::default(),
      turn: 0,
      last: With {
        account: String::new(),
        model: None,
        effort: None,
      },
      session: None,
      has_begun: false,
      cut_off: Unfinished::default(),
      tools: None,
      ended: None,
      works: None,
      is_worktree_in_hand: false,
    }
  }

  fn is_free(&self, number: u32) -> Result<(), NotGiven> {
    if self.works.is_some() {
      return Err(NotGiven {
        to_agent: format!(
          "Helper {number} still works. You are told when it is done; until then it takes no other task. `{LIST}` can stop it."
        ),
        to_person: told!("helper.works", name = &self.name),
      });
    }
    match self.is_worktree_in_hand {
      true => Err(NotGiven {
        to_agent: format!(
          "The worktree of helper {number} is just being removed or restored by the user. Try it again later."
        ),
        to_person: told!("helper.worktree_in_hand", name = &self.name),
      }),
      false => Ok(()),
    }
  }

  fn hear(&mut self, news: &HelperNews) {
    match news {
      HelperNews::Step(Step::Session(session)) => self.session = Some(session.clone()),
      HelperNews::Step(step) => {
        self.has_begun |= shows_that_it_has_begun(step);
        self.cut_off.hear(step);
      }
      HelperNews::Ended(ended) => {
        if *ended == Ended::Done {
          self.cut_off = Unfinished::default();
        }
        if let Ended::Failed(failure) = ended
          && failure.kind == FailureKind::SessionLost
        {
          self.session = None;
        }
        self.ended = Some(ended.clone());
      }
      HelperNews::Stage(stage) => {
        if let Some(works) = &mut self.works {
          works.stage = *stage;
          works.has_asked |= *stage == Stage::WaitsForAgent;
          // What it does for its task goes on with the answer.
          if !works.has_asked {
            works.since = now();
          }
        }
      }
      HelperNews::Begun { .. } | HelperNews::Woken(_) | HelperNews::Read(_) | HelperNews::StoppedBy(_) => {}
    }
  }

  fn goes_on(&self, number: u32, works_for: Begun, task: String, call: String, workspace: PathBuf) -> Order {
    Order {
      programs: None,
      account: None,
      agent: self.agent.clone(),
      agent_alias: self.terms.agent_alias.clone(),
      model: None,
      effort: None,
      name: None,
      task,
      helper: Some(number),
      call,
      message: None,
      workspace,
      helper_of: works_for.agent,
      from_account: Some(works_for.account),
      in_background: true,
      wants_worktree: false,
      read_only: None,
      role: None,
      role_file: None,
      from: GivenBy::Agent,
      begins_by_itself: false,
      steered: Steered::default(),
    }
  }
}

fn shows_that_it_has_begun(step: &Step) -> bool {
  !matches!(
    step,
    Step::Context(_) | Step::Usage(_) | Step::Session(_) | Step::Retry { .. } | Step::SumsUp(_)
  )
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
    self.begun |= shows_that_it_has_begun(step);
    match step {
      Step::Text(piece) => self.last.push_str(piece),
      Step::TakenBack(bytes) => take_back(&mut self.last, &mut { *bytes }),
      Step::ToolCall(_) => {
        let said = mem::take(&mut self.last);
        if !said.trim().is_empty() {
          self.before = said;
        }
      }
      Step::Thought(_)
      | Step::ToolResult { .. }
      | Step::Context(_)
      | Step::Usage(_)
      | Step::Session(_)
      | Step::Retry { .. }
      | Step::SumsUp(_) => {}
    }
  }
}

fn cut(text: &str) -> String {
  words::cut(text, MOST_OF_BEGINNING, MOST_OF_END).unwrap_or_else(|| text.to_owned())
}

fn listed(names: &[String]) -> String {
  let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
  names.join(", ")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn delegate_ends_a_helper_whose_task_breaks() {
    let ended = unbroken(3, async { panic!("on purpose") }).await;
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
  }

  #[test]
  fn delegate_knows_the_worktree_that_a_task_names() {
    let project = Path::new(r"C:\my code\app");
    let worktree = Path::new(r"C:\my code\app\.simpleharness\worktrees\winter");
    for (task, folder, is_named) in [
      (r"Work in C:\my code\app\.simpleharness\worktrees\winter.", "", true),
      ("Work in `c:/My Code/app/.simpleharness/worktrees/winter/src`", "", true),
      ("Work in /c/my code/app/.simpleharness/worktrees/winter", "", true),
      (r"Work in C:\my code\other\.simpleharness\worktrees\winter", "", false),
      ("Work in /d/other/.simpleharness/worktrees/winter", "", false),
      ("Look at .SimpleHarness/worktrees/Winter/a.txt", "", true),
      ("Work in ./.simpleharness/worktrees/winter", "", true),
      ("Work in ../.simpleharness/worktrees/winter", "src", true),
      ("Work in .simpleharness/worktrees/winter", "src", false),
      ("Work in .simpleharness/worktrees/winter-2", "", false),
      ("Work in .simpleharness/worktrees/winters and so on", "", false),
      ("Write about the winter", "", false),
    ] {
      let folder = project.join(folder);
      assert_eq!(names_worktree(task, &folder, worktree), is_named, "{task}");
    }
    let elsewhere = Path::new(r"D:\other");
    assert!(!names_worktree(
      "Work in .simpleharness/worktrees/winter",
      elsewhere,
      worktree
    ));
  }

  #[test]
  fn delegate_gives_no_name_twice() {
    let named = ["tests", "Tests 2", "winter"].map(|name| Helper::new("Codex", name));
    let known: BTreeMap<_, _> = (1..).zip(named).collect();
    for (wanted, given) in [("routes", "routes"), ("winter", "winter 2"), ("TESTS", "TESTS 3")] {
      assert_eq!(no_other_has(&known, wanted.into()), given);
    }
  }
}
