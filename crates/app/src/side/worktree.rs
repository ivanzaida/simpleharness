use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::Now;
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Ask, Refusal, Shown};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{
  self as link, Beginning, Busy, Contents, Look, Obstacle, Stage, Stand, Worktree, WorktreeId,
};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::pane::Room;
use simpleharness_ui::signals::set;
use simpleharness_ui::words::split_path;
use simpleharness_ui::worktree::{Branch, Pick, Picks, Stands, branch_menu};

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Again, NotDone, OpenChat, lock};
use crate::place::{Dialog, Pane};
use crate::side::stops::{Stops, Work};

const LETTERS_OF_A_COMMIT: usize = 7;
const WORKTREES: &str = "/.simpleharness/worktrees/";

pub fn short(commit: &str) -> &str {
  commit.get(..LETTERS_OF_A_COMMIT).unwrap_or(commit)
}

pub fn whole(number: u64) -> usize {
  usize::try_from(number).unwrap_or(usize::MAX)
}

pub fn branch_or_commit(beginning: &Beginning) -> Option<Arc<str>> {
  let at = beginning.branch.as_deref().unwrap_or_else(|| short(&beginning.commit));
  (!at.is_empty()).then(|| at.into())
}

pub fn branch_and_commit(words: &Words, beginning: &Beginning) -> Option<Arc<str>> {
  let (branch, commit) = (beginning.branch.as_deref(), short(&beginning.commit));
  match (branch, commit) {
    (Some(branch), "") => Some(branch.into()),
    (Some(branch), commit) => Some(words.t_args("worktrees.began", [("branch", branch), ("commit", commit)])),
    (None, _) => branch_or_commit(beginning),
  }
}

/// The changes of a helper in its worktree have whole paths, whose beginning is the same for all of them.
pub fn folder_within(path: &str) -> Option<Arc<str>> {
  let slashed = path.replace('\\', "/");
  let (_, inside) = slashed.rsplit_once(WORKTREES)?;
  let (_, file) = inside.split_once('/')?;
  Some(split_path(file).1.into())
}

/// An agent can have gone to another branch than its own, or to none.
pub fn name(worktree: &Worktree, look: Option<&Look>) -> Arc<str> {
  let contents = look.and_then(|look| match &look.stand {
    Stand::There(contents) => Some(contents),
    _ => None,
  });
  match contents {
    Some(Contents {
      branch: Some(branch), ..
    }) => branch.as_str().into(),
    Some(Contents { commit, .. }) if !commit.is_empty() => short(commit).into(),
    _ => worktree.branch.as_str().into(),
  }
}

pub fn why_not(words: &Words, obstacle: &Obstacle) -> Arc<str> {
  match obstacle {
    Obstacle::GitNotInstalled => words.t("worktrees.obstacle.no_git"),
    Obstacle::NoRepository => words.t("worktrees.obstacle.no_repository"),
    Obstacle::NoCommit { .. } => words.t("worktrees.obstacle.no_commit"),
    Obstacle::Bare => words.t("worktrees.obstacle.bare"),
    Obstacle::OfSomebodyElse { folder } => {
      words.t_args("worktrees.obstacle.of_somebody_else", [("folder", written_out(folder))])
    }
    Obstacle::OnTheNetwork { file } => words.t_args("worktrees.obstacle.on_the_network", [("file", written_out(file))]),
    Obstacle::ImpossibleName { name } => {
      words.t_args("worktrees.obstacle.impossible_name", [("name", written_out(name))])
    }
    Obstacle::DoesNotAnswer => words.t("worktrees.obstacle.does_not_answer"),
    Obstacle::Fault { said } => words.t_args("worktrees.obstacle.fault", [("said", written_out(said.trim()))]),
  }
}

pub fn stands(words: &Words, worktree: &Worktree, look: Option<&Look>, is_over: bool) -> (Stands, Option<Arc<str>>) {
  match worktree.stage {
    Stage::Making => (Stands::BeingMade, None),
    Stage::Wanted => (Stands::NotKnown, None),
    Stage::Removed => (Stands::Removed, None),
    Stage::Made => look.map_or((Stands::NotKnown, None), |look| {
      stands_made(words, &look.stand, is_over)
    }),
  }
}

pub fn stands_made(words: &Words, stand: &Stand, is_over: bool) -> (Stands, Option<Arc<str>>) {
  let lost = |key, can_be_restored| Stands::Lost {
    why: words.t(key),
    can_be_restored,
  };
  match stand {
    Stand::NotMade => (Stands::NotKnown, None),
    Stand::Gone => (lost("worktrees.gone", true), None),
    Stand::Replaced => (lost("worktrees.replaced", true), None),
    Stand::Forgotten { unseen: None } => (lost("worktrees.forgotten", true), None),
    Stand::Forgotten { unseen: Some(_) } => {
      let why = words.t("worktrees.lost_its_repository");
      (lost("worktrees.forgotten", false), Some(why))
    }
    Stand::Unseen { why, .. } | Stand::Unknown(why) => (lost("worktrees.unseen", false), Some(why_not(words, why))),
    Stand::There(contents) => (holds(contents, is_over), None),
  }
}

fn holds(contents: &Contents, is_over: bool) -> Stands {
  match (contents.unmerged, contents.commits) {
    (0, 0) => Stands::Unchanged,
    (0, _) => Stands::Merged,
    _ if is_over => Stands::NotMerged,
    (commits, _) => Stands::Commits(whole(commits)),
  }
}

pub fn busy(words: &Words, busy: Busy) -> Arc<str> {
  match busy {
    Busy::Making => words.t("worktrees.busy.making"),
    Busy::Working => words.t("search.menu.still_working"),
    Busy::WaitsForPerson => words.t("search.menu.waits_for_you"),
    Busy::Commands(_) => words.t("search.menu.command_runs"),
  }
}

#[derive(Clone)]
pub struct Restoring {
  desk: Desk,
  chat: OpenChat,
  errand: Errand,
}

impl Restoring {
  fn restores(&self, id: WorktreeId) {
    let (known, chat) = (self.desk.known.clone(), self.chat.clone());
    let restores = async move {
      let restored: Result<_, Refusal> = known.ask(Ask::RestoreWorktree(id)).await;
      if let Err(refusal) = &restored {
        chat.refused.set(Some(refusal.clone().into()));
      }
      known.looks_at_worktree(id, Again::AtOnce);
      Ok(())
    };
    self.errand.run(&self.desk, restores, |()| {});
  }
}

fn looks_when(
  ctx: &mut Ctx,
  desk: &Desk,
  id: &Memo<Option<WorktreeId>>,
  is: impl Fn() -> bool + Send + Sync + 'static,
) {
  let (desk, id, is) = (desk.clone(), id.clone(), ctx.memo(is));
  let before = Mutex::new(None);
  ctx.on_effect(move || {
    let now = is.get();
    let was = lock(&before).replace(now);
    let comes = now && was == Some(false);
    if let Some(id) = id.get().filter(|_| comes) {
      desk.known.looks_at_worktree(id, Again::AtOnce);
    }
  });
}

pub struct OfWorktree {
  desk: Desk,
  chat: OpenChat,
  id: Memo<Option<WorktreeId>>,
  look: Signal<Option<Arc<Look>>>,
  restoring: Restoring,
  menu: Handle,
  on_restore: Arc<dyn Fn() + Send + Sync>,
}

impl OfWorktree {
  /// `id` may change: the first message makes the worktree. `says_more` is read in an effect, and each change in it is a reason
  /// for a new look.
  pub fn new<T: PartialEq + Clone + Send + Sync + 'static>(
    ctx: &mut Ctx,
    desk: &Desk,
    chat: &OpenChat,
    id: impl Fn() -> Option<WorktreeId> + Send + Sync + 'static,
    says_more: impl Fn() -> T + Send + Sync + 'static,
  ) -> Self {
    let own = Self::looked_at_with_all(ctx, desk, chat, id);
    let (id, says_more) = (own.id.clone(), ctx.memo(says_more));
    ctx.on_effect({
      let (desk, id, before) = (desk.clone(), id.clone(), Mutex::new(None));
      move || {
        says_more.with(|_| ());
        let changed = desk.known.worktrees_changed().get();
        let hurries = lock(&before).replace(changed).is_some_and(|before| before != changed);
        if let Some(id) = id.get().filter(|_| desk.known.is_there()) {
          let again = if hurries { Again::AtOnce } else { Again::AfterARest };
          desk.known.looks_at_worktree(id, again);
        }
      }
    });
    let in_front = desk.places.in_front().clone();
    looks_when(ctx, desk, &id, move || in_front.get());
    own
  }

  /// Whoever shows it has to call [`follows_all_of`]: by itself it looks only when its menu opens.
  fn looked_at_with_all(
    ctx: &mut Ctx,
    desk: &Desk,
    chat: &OpenChat,
    id: impl Fn() -> Option<WorktreeId> + Send + Sync + 'static,
  ) -> Self {
    let (id, menu) = (ctx.memo(id), Handle::new(ctx));
    // No memo, for which signal is read depends on `id`.
    let look = ctx.signal(None);
    ctx.on_effect({
      let (known, id, look) = (desk.known.clone(), id.clone(), look.clone());
      move || {
        let now = id.get().and_then(|id| known.worktree(id).get());
        set(&look, now);
      }
    });
    let is_open = menu.clone();
    looks_when(ctx, desk, &id, move || is_open.is_open());
    let restoring = Restoring {
      desk: desk.clone(),
      chat: chat.clone(),
      errand: Errand::default(),
    };
    let on_restore = {
      let (restoring, id) = (restoring.clone(), id.clone());
      Arc::new(move || {
        if let Some(id) = id.get() {
          restoring.restores(id);
        }
      })
    };
    Self {
      desk: desk.clone(),
      chat: chat.clone(),
      id,
      look,
      restoring,
      menu,
      on_restore,
    }
  }

  pub fn drawn(&self, words: &Words, of: &Of) -> (Branch, Option<Element>) {
    let look = self.look.get();
    let look = look.as_deref().filter(|look| Some(look.worktree.id) == self.id.get());
    // What the list of chats says of it can be newer, and is there at once.
    let worktree = of.worktree.as_ref().or(look.map(|look| &look.worktree));
    let (stands, why) = match worktree {
      Some(worktree) => stands(words, worktree, look, of.is_over),
      None => (Stands::NotKnown, None),
    };
    let is_removed = stands == Stands::Removed;
    let there = look.filter(|_| !is_removed).and_then(|look| match &look.stand {
      Stand::There(contents) => Some(contents),
      _ => None,
    });
    let name = worktree
      .map(|worktree| name(worktree, look))
      .filter(|name| !name.is_empty())
      .unwrap_or_else(|| of.name.clone());
    let can_be_restored = matches!(
      stands,
      Stands::Lost {
        can_be_restored: true,
        ..
      }
    );
    let is_made = matches!(worktree, Some(worktree) if worktree.stage == Stage::Made);
    let has_menu = is_removed || is_made && !can_be_restored;
    let menu = has_menu.then(|| {
      let picks = self.menu.is_open().then(|| Picks {
        is_removed,
        has_changes: of.helper.map(|helper| self.first_change(helper).is_some()),
        why_unseen: why,
        why_not_removed: of.busy.or(look.and_then(|look| look.busy)).map(|own| busy(words, own)),
        is_elsewhere: self.desk.known.elsewhere().is_some(),
      });
      let folder = worktree.map(|worktree| worktree.folder.clone());
      self.menu(words, &of.id, picks.as_ref(), of.helper, folder)
    });
    let branch = Branch {
      id: of.id.clone(),
      name,
      from: worktree.and_then(|worktree| branch_or_commit(&worktree.from)),
      from_with_commit: worktree.and_then(|worktree| branch_and_commit(words, &worktree.from)),
      stands,
      files_not_committed: there.map_or(0, |contents| whole(contents.uncommitted.count)),
      lines: there
        .and_then(|contents| contents.lines)
        .filter(|_| of.helper.is_some()),
      room: if of.helper.is_some() { Room::Pane } else { Room::Card },
      is_beside: of.is_beside,
      menu: has_menu.then(|| self.menu.clone()),
      is_restoring: self.restoring.errand.is_busy(),
      on_restore: self.on_restore.clone(),
    };
    (branch, menu)
  }

  fn first_change(&self, helper: u32) -> Option<String> {
    first_change(&self.chat.files.get(), helper)
  }

  fn menu(
    &self,
    words: &Words,
    id: &str,
    picks: Option<&Picks>,
    helper: Option<u32>,
    folder: Option<String>,
  ) -> Element {
    let (desk, chat, own) = (self.desk.clone(), self.chat.clone(), self.id.clone());
    let (files, on_restore) = (self.chat.files.clone(), self.on_restore.clone());
    let on_select = move |pick| match pick {
      Pick::Restore => on_restore(),
      Pick::ShowChanges => {
        let file = helper.and_then(|helper| first_change(&files.get_untracked(), helper));
        desk.side.open(Pane::Changes { file });
      }
      Pick::OpenFolder => {
        if let Some(folder) = &folder {
          desk.outside.open_folder(folder);
        }
      }
      Pick::CopyPath => {
        if let Some(folder) = &folder {
          desk.window.copy_to_clipboard(folder);
        }
      }
      Pick::Remove => {
        if let (Some(worktree), Some(chat)) = (own.get(), chat.number.get_untracked()) {
          desk.dialogs.open(Dialog::RemoveWorktree { worktree, chat });
        }
      }
    };
    branch_menu(words, &self.menu, id, picks, on_select).into()
  }
}

fn first_change(files: &[Arc<Edited>], helper: u32) -> Option<String> {
  let own = files.iter().find(|file| file.who.helper == Some(helper));
  own.map(|file| file.path.clone())
}

pub struct Of {
  pub id: Arc<str>,
  pub worktree: Option<Worktree>,
  /// For as long as nobody has looked at it.
  pub name: Arc<str>,
  pub helper: Option<u32>,
  pub is_beside: bool,
  pub is_over: bool,
  pub busy: Option<link::Busy>,
}

pub fn of_chat(now: Now, commands: u32) -> Option<Busy> {
  match now {
    Now::Working => Some(Busy::Working),
    Now::Waiting => Some(Busy::WaitsForPerson),
    Now::Idle => (commands > 0).then_some(Busy::Commands(commands)),
  }
}

#[derive(Clone, PartialEq)]
pub struct BranchOfHelperProps {
  pub chat: OpenChat,
  pub helper: u32,
  pub worktree: WorktreeId,
}

#[derive(Clone, PartialEq)]
struct OwnHelper {
  name: Arc<str>,
  is_over: bool,
  busy: Option<Busy>,
}

pub struct BranchOfHelper {
  of: OfWorktree,
  own: Memo<Option<OwnHelper>>,
}

impl Component for BranchOfHelper {
  type Props = BranchOfHelperProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let BranchOfHelperProps { chat, helper, worktree } = ctx.props::<BranchOfHelperProps>().clone();
    let own = {
      let chat = chat.clone();
      ctx.memo(move || {
        let (helpers, asked) = (chat.helpers.get(), chat.asked.get());
        let own = helpers.iter().find(|own| own.number == helper)?;
        let waits = asked.iter().any(|asked| asked.who.helper == Some(helper));
        let busy = if waits { Busy::WaitsForPerson } else { Busy::Working };
        Some(OwnHelper {
          name: own.name.as_str().into(),
          is_over: own.is_over(),
          busy: own.works().then_some(busy),
        })
      })
    };
    let says_more = {
      let chat = chat.clone();
      move || {
        let (helpers, stops) = (chat.helpers.get(), Stops::of(&chat).get());
        let own = helpers.iter().find(|own| own.number == helper)?;
        // It can be refused since the folder has just gone, and then "Restore" has to be there.
        let refused = stops.refused(Work::LetHelperGoOn(helper), Some(own.begun));
        Some((own.lines.len(), own.changed, own.is_at.clone(), refused))
      }
    };
    Self {
      of: OfWorktree::new(ctx, &desk, &chat, move || Some(worktree), says_more),
      own,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let helper = ctx.props::<BranchOfHelperProps>().helper;
    let own = self.own.get();
    let of = Of {
      id: format!("branch-of-{helper}").into(),
      worktree: None,
      name: own.as_ref().map(|own| own.name.clone()).unwrap_or_default(),
      helper: Some(helper),
      is_beside: false,
      is_over: own.as_ref().is_none_or(|own| own.is_over),
      busy: own.and_then(|own| own.busy),
    };
    let (branch, menu) = self.of.drawn(&Words::of(ctx), &of);
    Column::new()
      .width(Dimension::Pct(100.0))
      .child(branch)
      .with_children(menu)
  }
}

#[derive(Clone, PartialEq)]
pub struct BranchBesideProps {
  pub chat: OpenChat,
  pub worktree: WorktreeId,
}

pub struct BranchBeside {
  of: OfWorktree,
  busy: Memo<Option<Busy>>,
}

impl Component for BranchBeside {
  type Props = BranchBesideProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let BranchBesideProps { chat, worktree } = ctx.props::<BranchBesideProps>().clone();
    let busy = {
      let listed = chat.listed.clone();
      // Its commands can run elsewhere, and only the runner knows where.
      ctx.memo(move || listed.with(|listed| of_chat(listed.as_ref()?.chat.now, 0)))
    };
    Self {
      of: OfWorktree::looked_at_with_all(ctx, &desk, &chat, move || Some(worktree)),
      busy,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, worktree) = (Words::of(ctx), ctx.props::<BranchBesideProps>().worktree);
    let of = Of {
      id: format!("worktree-{worktree}").into(),
      worktree: None,
      name: words.t("worktrees.new"),
      helper: None,
      is_beside: true,
      is_over: false,
      busy: self.busy.get(),
    };
    let (branch, menu) = self.of.drawn(&words, &of);
    Column::new()
      .width(Dimension::Pct(100.0))
      .child(branch)
      .with_children(menu)
  }
}

#[derive(Clone, PartialEq)]
struct Reasons {
  told_anew: u64,
  changed: u64,
  is_in_front: bool,
  listed: Option<Arc<Shown>>,
  says_more: Option<(usize, Option<NotDone>)>,
}

pub fn follows_all_of(ctx: &mut Ctx, desk: &Desk, chat: &OpenChat) {
  let (desk, chat) = (desk.clone(), chat.clone());
  // No memo, for which signal is read depends on the chat.
  let has_made = ctx.signal(false);
  ctx.on_effect({
    let (desk, chat, has_made) = (desk.clone(), chat.clone(), has_made.clone());
    move || {
      let all = all_of(&desk, &chat).unwrap_or_default();
      set(&has_made, all.iter().any(|of| of.made_by_chat));
    }
  });
  let lines = ctx.memo({
    let lines = chat.lines.clone();
    move || lines.with(|lines| lines.len())
  });
  let before = Mutex::new(None);
  ctx.on_effect(move || {
    let now = Reasons {
      told_anew: chat.told_anew.get(),
      changed: desk.known.worktrees_changed().get(),
      is_in_front: desk.places.in_front().get(),
      listed: chat.listed.get(),
      says_more: has_made.get().then(|| (lines.get(), chat.refused.get())),
    };
    let Some(id) = chat.number.get().filter(|_| desk.known.is_there()) else {
      lock(&before).take();
      return;
    };
    let before: Option<Reasons> = lock(&before).replace(now.clone());
    let has_only_found_the_first = before.as_ref().is_some_and(|before| {
      let says_more = now.says_more.clone().filter(|_| before.says_more.is_none());
      says_more.is_some()
        && now
          == Reasons {
            says_more,
            ..before.clone()
          }
    });
    if has_only_found_the_first {
      return;
    }
    let hurries = before.is_none_or(|before| {
      let is_told = (before.told_anew, before.changed) != (now.told_anew, now.changed);
      is_told || now.is_in_front && !before.is_in_front
    });
    let again = if hurries { Again::AtOnce } else { Again::AfterARest };
    desk.known.looks_at_all_of(id, again);
  });
}

/// Not that in which the chat works itself, nor those of its helpers. The first of them come first.
pub fn beside(desk: &Desk, chat: &OpenChat) -> Vec<WorktreeId> {
  let all = all_of(desk, chat).unwrap_or_default();
  let own = chat.worktree().map(|own| own.id);
  let made = all.iter().filter(|of| of.made_by_chat);
  let ids = made.map(|of| of.look.worktree.id).filter(|id| Some(*id) != own);
  let is_lost = |id| {
    desk.known.worktree(id).with(|look| {
      let look = look.as_ref().filter(|look| look.worktree.stage == Stage::Made);
      look.is_some_and(|look| matches!(look.stand, Stand::Gone | Stand::Replaced | Stand::Forgotten { .. }))
    })
  };
  let mut ids: Vec<_> = ids.map(|id| (!is_lost(id), Reverse(id))).collect();
  ids.sort_unstable();
  ids.into_iter().map(|(_, Reverse(id))| id).collect()
}

/// Of each helper that has one its branch, which is empty until that is known.
pub fn branches_of_helpers(ctx: &mut Ctx, desk: &Desk, chat: &OpenChat) -> Signal<BTreeMap<u32, Arc<str>>> {
  let branches = ctx.signal(BTreeMap::new());
  ctx.on_effect({
    let (desk, chat, branches) = (desk.clone(), chat.clone(), branches.clone());
    move || set(&branches, branches_now(&desk, &chat))
  });
  let (desk, chat) = (desk.clone(), chat.clone());
  ctx.on_effect(move || looks_at_those_not_listed(&desk, &chat));
  branches
}

fn branches_now(desk: &Desk, chat: &OpenChat) -> BTreeMap<u32, Arc<str>> {
  let all = all_of(desk, chat).unwrap_or_default();
  let helpers = chat.who_helps.get();
  let branch = |id| match listed(&all, id) {
    Some(look) => Some(name(&look.worktree, Some(look))),
    None => desk.known.worktree(id).with(|look| match look.as_deref() {
      Some(look) if look.worktree.stage == Stage::Removed => None,
      Some(look) => Some(name(&look.worktree, Some(look))),
      None => Some(Arc::default()),
    }),
  };
  helpers
    .iter()
    .filter_map(|own| Some((own.number, branch(own.worktree?)?)))
    .collect()
}

/// The list leaves out both what was removed and what is not made yet, and can be older than the helper.
fn looks_at_those_not_listed(desk: &Desk, chat: &OpenChat) {
  let (all, helpers) = (all_of(desk, chat), chat.who_helps.get());
  let Some(all) = all.filter(|_| desk.known.is_there()) else {
    return;
  };
  let is_removed = |id| {
    desk.known.worktree(id).with_untracked(|look| {
      let look = look.as_ref();
      look.is_some_and(|look| look.worktree.stage == Stage::Removed)
    })
  };
  let ids = helpers.iter().filter_map(|own| own.worktree);
  for id in ids.filter(|id| listed(&all, *id).is_none() && !is_removed(*id)) {
    desk.known.looks_at_worktree(id, Again::AtOnce);
  }
}

fn all_of(desk: &Desk, chat: &OpenChat) -> Option<Arc<[WorktreeOfChat]>> {
  desk.known.all_worktrees_of(chat.number.get()?).get()
}

fn listed(all: &[WorktreeOfChat], id: WorktreeId) -> Option<&Look> {
  all.iter().map(|of| &of.look).find(|look| look.worktree.id == id)
}
