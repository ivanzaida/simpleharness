use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Text};
use lurq::core::{ElementRef, RectObserver, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::Styled;
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::accounts::Becomes;
use crate::clock::Clock;
use crate::controls::{ON, icon_button_in_list};
use crate::details::helps;
use crate::dialog::{refused, says};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::menu::{Handle, Menu, item, menu, note};
use crate::pane::{Room, begin, from_the_left, in_one_line, name_in_one_line};
use crate::rows::{card, folding, folding_away, row};
use crate::sight::InPlace;
use crate::signals::set;
use crate::theme::{Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);
const MENU: f32 = 240.0;
const FIRST: usize = 3;
const MOST_OF_A_BRANCH: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
  NotKnown,
  BeingMade,
  Unchanged,
  Commits(usize),
  Merged,
  NotMerged,
  /// By the person. Its menu restores it.
  Removed,
  Lost {
    why: Arc<str>,
    can_be_restored: bool,
  },
}

#[derive(Clone)]
pub struct Branch {
  pub id: Arc<str>,
  pub name: Arc<str>,
  pub from: Option<Arc<str>>,
  pub from_with_commit: Option<Arc<str>>,
  pub stands: Stands,
  pub files_not_committed: usize,
  pub lines: Option<Lines>,
  pub room: Room,
  pub is_beside: bool,
  /// The menu stands beside the row, with whoever shows it.
  pub menu: Option<Handle>,
  pub is_restoring: bool,
  /// Made once, in `create`.
  pub on_restore: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Branch {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.name) == (&other.id, &other.name)
      && (&self.from, &self.from_with_commit) == (&other.from, &other.from_with_commit)
      && (&self.stands, self.lines, self.room) == (&other.stands, other.lines, other.room)
      && (&self.menu, self.is_restoring) == (&other.menu, other.is_restoring)
      && (self.files_not_committed, self.is_beside) == (other.files_not_committed, other.is_beside)
      && Arc::ptr_eq(&self.on_restore, &other.on_restore)
  }
}

impl From<Branch> for Element {
  fn from(branch: Branch) -> Self {
    Element::component_keyed::<Line>(branch.id.clone(), branch)
  }
}

impl Stands {
  fn says(&self, words: &Words) -> Option<Arc<str>> {
    Some(match self {
      Self::NotKnown | Self::Unchanged | Self::Lost { .. } => return None,
      Self::BeingMade => words.t("worktree.being_made"),
      Self::Commits(many) => words.t_count("worktree.commits", *many),
      Self::Merged => words.t("worktree.merged"),
      Self::NotMerged => words.t("worktree.not_merged"),
      Self::Removed => words.t("worktree.removed"),
    })
  }
}

fn lines(says: [Option<&str>; 3]) -> String {
  let says: Vec<_> = says.into_iter().flatten().collect();
  says.join("\n")
}

struct Line {
  keys: Keys,
  row: ElementRef,
  in_place: InPlace,
  wide: Signal<f32>,
  _watching: RectObserver,
  restore: Becomes<()>,
}

impl Line {
  /// The name goes before the number of commits, and what would be lost with the folder before both.
  fn has_room_for(&self, ctx: &mut Ctx, name: &str, lines: Option<Lines>, note: &str) -> bool {
    let words = Words::of(ctx);
    let label = ctx.theme().typography_style(Type::Label);
    let wide = |text: &str| ctx.app_ref().measure_text(text, &label).width + Space::Sm.px();
    let lines = lines.map_or(0.0, |lines| {
      let many = |many| words.number(usize::try_from(many).unwrap_or(usize::MAX));
      wide(&format!("+{}", many(lines.added))) + wide(&format!("−{}", many(lines.removed)))
    });
    let symbols = 2.0 * (Space::Lg.px() + Space::Sm.px());
    2.0 * Space::Sm.px() + symbols + wide(name) + lines + wide(note) <= self.wide.get()
  }
}

impl Component for Line {
  type Props = Branch;

  fn create(ctx: &mut Ctx) -> Self {
    let (row, in_place, wide) = (ElementRef::new(), InPlace::new(Clock::of(ctx)), Signal::new(0.0));
    InPlace::follow(ctx, &row, [&in_place]);
    let watching = {
      let wide = wide.clone();
      row.add_rect_observer_before_paint(move |row| set(&wide, row.width))
    };
    Self {
      keys: Keys::of(ctx),
      row,
      in_place,
      wide,
      _watching: watching,
      restore: Becomes::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let branch = ctx.props::<Branch>().clone();
    let words = Words::of(ctx);
    let is_menu_open = branch.menu.as_ref().is_some_and(Handle::is_open);
    let name = name_in_one_line(&branch.name);
    let from = branch.from.as_deref().map(written_out);
    let from = from.map(|from| words.t_args("under_box.from", [("branch", from)]));
    let many = branch.files_not_committed;
    let files = |key| (many > 0).then(|| words.t_count(key, many));
    let shown_lines = branch.lines.filter(|lines| lines.added + lines.removed > 0);
    let stands = branch.stands.says(&words);
    let with = |files: &Option<Arc<str>>| match (&stands, files) {
      (Some(stands), Some(files)) => {
        Some(words.t_args("worktree.and_not_committed", [("stands", stands), ("files", files)]))
      }
      _ => None,
    };
    let files_in_full = files("worktree.not_committed");
    let both_in_full = with(&files_in_full);
    let (files, both) = match branch.is_beside {
      true => {
        let files = files("worktree.files");
        (files.clone(), with(&files))
      }
      false => (files_in_full.clone(), both_in_full.clone()),
    };
    let says = both.clone().or(files.clone()).or_else(|| stands.clone());
    let says_in_full = both_in_full
      .clone()
      .or(files_in_full.clone())
      .or_else(|| stands.clone());
    let lost = match &branch.stands {
      Stands::Lost { why, .. } => Some(why.clone()),
      _ => None,
    };
    let detail = lost.clone().or_else(|| match (branch.room, branch.is_beside) {
      (Room::Pane, _) => from.clone(),
      (Room::Card, true) => Some(words.t("details.worktree")),
      (Room::Card, false) => None,
    });
    let read_as = [Some(&*name), from.as_deref(), lost.as_deref(), says_in_full.as_deref()];
    let read_as: Vec<&str> = read_as.into_iter().flatten().collect();
    let read_as = words.t_args("worktree.read_as", [("branch", read_as.join(", "))]);
    let in_full = branch.from_with_commit.as_deref().map(written_out);
    let in_full = in_full.map(|from| words.t_args("under_box.from", [("branch", from)]));
    let mut shown = row(&name)
      .id(branch.id.clone())
      .symbol("git-branch")
      .read_as(read_as)
      .running(branch.stands == Stands::BeingMade || branch.stands == Stands::Removed && branch.is_restoring)
      .lines(shown_lines)
      .tip_disabled(is_menu_open);
    if let Some(detail) = &detail {
      shown = shown.detail(in_one_line(detail));
    }
    let not_said = both_in_full.or(files_in_full.filter(|_| branch.is_beside));
    if let Some(lost) = &lost {
      // It says why nobody can go on there, so the name gives way for it.
      shown = shown.with_one_gap_before_its_note();
      shown = shown.whole(lines([Some(&name), in_full.as_deref(), Some(lost)]));
    } else if in_full.is_some() || not_said.is_some() {
      shown = shown.whole(lines([Some(&name), in_full.as_deref(), not_said.as_deref()]));
    }
    let in_front = match &detail {
      Some(detail) if branch.is_beside => format!("{name} · {detail}"),
      _ => name.clone(),
    };
    let is_too_long = both.is_some_and(|both| !self.has_room_for(ctx, &in_front, shown_lines, &both));
    if let Some(says) = if is_too_long { files } else { says } {
      shown = shown.note(&*says);
    }
    let can_be_restored = matches!(
      branch.stands,
      Stands::Lost {
        can_be_restored: true,
        ..
      }
    );
    let shown = if can_be_restored {
      let (own, on_restore) = (format!("restore-{}", branch.id), branch.on_restore.clone());
      let restore = helps(&words.t("worktree.restore"), Shade::Attention)
        .id(&*own)
        .ref_element(self.restore.at.clone())
        .describe("a11y_name", words.t_args("worktree.restore_it", [("branch", &*name)]))
        .loading(branch.is_restoring)
        .on_click(self.keys.presses().once(&own, move || on_restore()));
      shown.help(restore).into()
    } else if let Some(menu) = &branch.menu {
      menu.on_row(&branch.id, shown.opens(), &self.in_place).into()
    } else {
      Element::from(shown)
    };
    self
      .restore
      .hands_on_the_focus(ctx, can_be_restored.then_some(()), &self.row);
    Column::new().width(ALL).ref_element(self.row.clone()).child(shown)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
  ShowChanges,
  OpenFolder,
  CopyPath,
  Remove,
  Restore,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
  /// Then there is nothing else to be done with it than to restore it.
  pub is_removed: bool,
  /// `None` for the worktree of a chat, whose changes have a card of their own.
  pub has_changes: Option<bool>,
  pub why_unseen: Option<Arc<str>>,
  pub why_not_removed: Option<Arc<str>>,
  /// Its folder is on another computer, and no program here can show it.
  pub is_elsewhere: bool,
}

/// Without `picks` it is one that is closed.
pub fn branch_menu(
  words: &Words,
  handle: &Handle,
  id: &str,
  picks: Option<&Picks>,
  on_select: impl Fn(Pick) + Clone + Send + Sync + 'static,
) -> Menu {
  let menu = menu(handle)
    .id(format!("{id}-menu"))
    .width(MENU)
    .placement(Placement::BottomEnd)
    .offset(0.0, Space::Xs.px());
  let Some(picks) = picks else { return menu };
  let line = |name: &str, key, pick| {
    let on_select = on_select.clone();
    item(&words.t(key))
      .id(format!("{id}-{name}"))
      .on_select(move || on_select(pick))
  };
  if picks.is_removed {
    return menu.item(line("restore", "worktree.restore", Pick::Restore));
  }
  let changes = picks.has_changes.map(|has_changes| {
    let line = line("changes", "worktree.show_changes", Pick::ShowChanges);
    match has_changes {
      true => line,
      false => line.unavailable(&words.t("worktree.no_changes")),
    }
  });
  let remove = line("remove", "worktree.remove", Pick::Remove);
  let menu = match &picks.why_unseen {
    Some(why) => menu.child(note(why)).separator(),
    None => menu,
  };
  menu
    .items(changes)
    .items((!picks.is_elsewhere).then(|| line("open", "worktree.open_folder", Pick::OpenFolder)))
    .item(line("copy", "worktree.copy_path", Pick::CopyPath))
    .separator()
    .item(match &picks.why_not_removed {
      Some(why) => remove.unavailable(why),
      None => remove,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickOfListed {
  OpenChat,
  OpenFolder,
  CopyPath,
  Restore,
  Remove,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedPicks {
  /// Then no chat leads to it, and the app neither restores nor removes it.
  pub is_made_with_git: bool,
  pub has_folder: bool,
  /// Not where its folder is on another computer, for no program here can show it.
  pub can_open_folder: bool,
  pub why_unseen: Option<Arc<str>>,
  pub why_not_removed: Option<Arc<str>>,
}

#[derive(Clone)]
pub struct Listed {
  pub id: Arc<str>,
  pub name: Arc<str>,
  pub whose: Arc<str>,
  pub stands: Stands,
  pub files_not_committed: usize,
  /// Said instead of what is in it, for that is another thing in a moment.
  pub busy: Option<Arc<str>>,
  pub is_running: bool,
  pub is_restoring: bool,
  pub refused: Option<Arc<str>>,
  pub picks: ListedPicks,
  pub menu: Handle,
  /// Made once, in `create`.
  pub on_pick: Arc<dyn Fn(PickOfListed) + Send + Sync>,
}

impl PartialEq for Listed {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.name, &self.whose) == (&other.id, &other.name, &other.whose)
      && (&self.stands, self.files_not_committed) == (&other.stands, other.files_not_committed)
      && (&self.busy, self.is_running, self.is_restoring) == (&other.busy, other.is_running, other.is_restoring)
      && (&self.refused, &self.picks, &self.menu) == (&other.refused, &other.picks, &other.menu)
      && Arc::ptr_eq(&self.on_pick, &other.on_pick)
  }
}

impl From<Listed> for Element {
  fn from(listed: Listed) -> Self {
    Element::component_keyed::<ListedLine>(listed.id.clone(), listed)
  }
}

impl Listed {
  fn can_be_restored(&self) -> bool {
    let can_be_restored = matches!(
      self.stands,
      Stands::Lost {
        can_be_restored: true,
        ..
      }
    );
    can_be_restored && !self.picks.is_made_with_git
  }

  fn note(&self, words: &Words) -> Option<Arc<str>> {
    if let Stands::Lost { why, .. } = &self.stands {
      return Some(why.clone());
    }
    let many = self.files_not_committed;
    let files = (many > 0).then(|| words.t_count("worktree.not_committed", many));
    self.busy.clone().or_else(|| match (self.stands.says(words), files) {
      (Some(stands), Some(files)) => {
        Some(words.t_args("worktree.and_not_committed", [("stands", stands), ("files", files)]))
      }
      (stands, files) => stands.or(files),
    })
  }

  fn menu(&self, words: &Words) -> Menu {
    let menu = menu(&self.menu)
      .id(format!("{}-menu", self.id))
      .width(MENU)
      .placement(Placement::BottomEnd)
      .offset(0.0, Space::Xs.px());
    if !self.menu.is_open() {
      return menu;
    }
    let line = |name: &str, key, pick| {
      let on_pick = self.on_pick.clone();
      item(&words.t(key))
        .id(format!("{}-{name}", self.id))
        .on_select(move || on_pick(pick))
    };
    let picks = &self.picks;
    let menu = match &picks.why_unseen {
      Some(why) => menu.child(note(why)).separator(),
      None => menu,
    };
    let chat = (!picks.is_made_with_git).then(|| line("chat", "worktree.open_chat", PickOfListed::OpenChat));
    let menu = menu.items(chat);
    let menu = if self.can_be_restored() {
      let restore = line("restore", "worktree.restore", PickOfListed::Restore);
      menu.item(restore.disabled(self.is_restoring))
    } else {
      menu
        .items(
          picks
            .can_open_folder
            .then(|| line("open", "worktree.open_folder", PickOfListed::OpenFolder)),
        )
        .items(
          picks
            .has_folder
            .then(|| line("copy", "worktree.copy_path", PickOfListed::CopyPath)),
        )
    };
    if picks.is_made_with_git {
      return menu;
    }
    let remove = line("remove", "worktree.remove", PickOfListed::Remove);
    menu.separator().item(match &picks.why_not_removed {
      Some(why) => remove.unavailable(why),
      None => remove,
    })
  }
}

struct ListedLine {
  keys: Keys,
  restore: Becomes<()>,
}

impl Component for ListedLine {
  type Props = Listed;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      keys: Keys::of(ctx),
      restore: Becomes::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let listed = ctx.props::<Listed>().clone();
    let words = Words::of(ctx);
    let (name, whose) = (name_in_one_line(&listed.name), in_one_line(&listed.whose));
    let note = listed.note(&words);
    let read_as = [Some(&*name), Some(&*whose), note.as_deref()];
    let read_as: Vec<&str> = read_as.into_iter().flatten().collect();
    let mut shown = row(&name)
      .id(listed.id.clone())
      .symbol("git-branch")
      .tall()
      .shares_with_its_detail()
      .detail(from_the_left(whose.clone()))
      .read_as(words.t_args("worktree.read_as", [("branch", read_as.join(", "))]))
      .running(listed.is_running);
    if let Some(note) = &note {
      shown = shown.note(&**note);
    }
    let can_be_restored = listed.can_be_restored();
    if can_be_restored {
      let (own, on_pick) = (format!("restore-{}", listed.id), listed.on_pick.clone());
      let restore = helps(&words.t("worktree.restore"), Shade::Attention)
        .id(&*own)
        .ref_element(self.restore.at.clone())
        .describe("a11y_name", words.t_args("worktree.restore_it", [("branch", &*name)]))
        .loading(listed.is_restoring)
        .on_click(self.keys.presses().once(&own, move || on_pick(PickOfListed::Restore)));
      shown = shown.control(restore);
    }
    let options = icon_button_in_list("ellipsis", &words.t("worktree.more"))
      .describe("a11y_name", words.t_args("common.of.more", [("name", &*name)]))
      .state(ON, listed.menu.is_open());
    let options = listed.menu.on(options).id(format!("options-{}", listed.id)).mount(ctx);
    self
      .restore
      .hands_on_the_focus(ctx, can_be_restored.then_some(()), listed.menu.button());
    let refused = listed.refused.as_deref().map(|why| {
      let below_the_name = 2.0 * Space::Sm.px() + Space::Lg.px();
      Column::new()
        .padding_left(below_the_name)
        .padding_right(Space::Sm)
        .padding_bottom(Space::Sm)
        .child(refused(why))
    });
    Column::new()
      .width(ALL)
      .child(shown.help(options))
      .child(listed.menu(&words))
      .with_children(refused)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
  NotCommitted,
  Ignored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostFile {
  pub branch: Option<Arc<str>>,
  pub path: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostFiles {
  pub id: Arc<str>,
  pub why: Why,
  pub files: Arc<[LostFile]>,
  /// Can be more than there are in `files`.
  pub count: usize,
}

impl From<LostFiles> for Element {
  fn from(lost: LostFiles) -> Self {
    Element::component_keyed::<Files>(lost.id.clone(), lost)
  }
}

struct Files {
  has_all: Signal<bool>,
}

impl Component for Files {
  type Props = LostFiles;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      has_all: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LostFiles { id, why, files, count } = ctx.props::<LostFiles>().clone();
    let words = Words::of(ctx);
    let rows = files.iter().enumerate().map(|(at, LostFile { branch, path })| {
      let path = name_in_one_line(path);
      let mut row = row(&path).symbol("file").id(format!("{id}-{at}"));
      if let Some(branch) = branch {
        let in_full = name_in_one_line(branch);
        let both = words.t_args("worktree.file_of", [("branch", &in_full), ("file", &path)]);
        let between = words
          .t_parts("worktree.file_of")
          .into_iter()
          .find_map(|part| match part {
            Part::Text(text) => Some(text),
            _ => None,
          });
        row = row.behind(begin(branch, MOST_OF_A_BRANCH), between.unwrap_or_default());
        row = row.read_as(both.clone());
        if branch.chars().count() > MOST_OF_A_BRANCH {
          row = row.whole(both);
        }
      }
      Element::from(row)
    });
    let not_named = count.saturating_sub(files.len());
    let more = (not_named > 0).then(|| {
      let says = words.t_count("worktree.more_files", not_named);
      row(&says).symbol("file").id(format!("{id}-others")).into()
    });
    let rows = folding_away(
      ctx,
      &format!("{id}-more"),
      &self.has_all,
      (FIRST, count.saturating_sub(FIRST)),
      rows.chain(more).collect(),
    );
    Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .describe("a11y_role", "group")
      .child(match why {
        Why::NotCommitted => refused(&words.t_count("worktree.will_be_lost", count)),
        Why::Ignored => says(&words.t_count("worktree.ignored_goes_too", count)),
      })
      .child(card().child(rows))
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deleted {
  pub branch: Arc<str>,
  pub detail: Option<Arc<str>>,
  pub note: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedToo {
  pub id: Arc<str>,
  pub worktrees: Arc<[Deleted]>,
}

impl From<DeletedToo> for Element {
  fn from(deleted: DeletedToo) -> Self {
    Element::component_keyed::<Worktrees>(deleted.id.clone(), deleted)
  }
}

struct Worktrees {
  has_all: Signal<bool>,
}

impl Component for Worktrees {
  type Props = DeletedToo;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      has_all: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let DeletedToo { id, worktrees } = ctx.props::<DeletedToo>().clone();
    let rows = worktrees.iter().enumerate().map(|(at, own)| {
      let mut row = row(&name_in_one_line(&own.branch))
        .symbol("git-branch")
        .id(format!("{id}-{at}"));
      if let Some(detail) = &own.detail {
        row = row.detail(from_the_left(in_one_line(detail)));
      }
      if let Some(note) = &own.note {
        row = row.note(&**note);
      }
      Element::from(row)
    });
    let rows = folding(ctx, &format!("{id}-more"), &self.has_all, FIRST, rows.collect());
    let says = Words::of(ctx).t_count("worktree.deleted_too", worktrees.len());
    Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .describe("a11y_role", "group")
      .child(Text::new(&says).variant(Type::Label.wrapped()))
      .child(card().child(rows))
  }
}
