use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::Styled;
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::accounts::Becomes;
use crate::details::helps;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::menu::{Handle, Menu, item, menu, note};
use crate::pane::{Room, in_one_line};
use crate::rows::{card, folding_away, row};
use crate::theme::{Shade, Space};

const ALL: Dimension = Dimension::Pct(100.0);
const MENU: f32 = 240.0;
const FIRST: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
  NotKnown,
  BeingMade,
  Unchanged,
  Commits(usize),
  Merged,
  NotMerged,
  NotCommitted(usize),
  /// Such as "folder is gone".
  Lost {
    says: Arc<str>,
    can_be_restored: bool,
  },
}

#[derive(Clone)]
pub struct Branch {
  pub id: Arc<str>,
  pub name: Arc<str>,
  /// Where it began, such as "main".
  pub from: Option<Arc<str>>,
  /// The same with its commit, such as "main at 326f4f7".
  pub began: Option<Arc<str>>,
  pub stands: Stands,
  pub lines: Option<Lines>,
  pub room: Room,
  /// The menu stands beside the row, with whoever shows it.
  pub menu: Option<Handle>,
  pub is_restoring: bool,
  /// Made once, in `create`.
  pub on_restore: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Branch {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.name, &self.from, &self.began) == (&other.id, &other.name, &other.from, &other.began)
      && (&self.stands, self.lines, self.room) == (&other.stands, other.lines, other.room)
      && (&self.menu, self.is_restoring) == (&other.menu, other.is_restoring)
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
      Self::NotCommitted(many) => words.t_count("worktree.not_committed", *many),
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
  restore: Becomes<()>,
}

impl Component for Line {
  type Props = Branch;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      keys: Keys::of(ctx),
      row: ElementRef::new(),
      restore: Becomes::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let branch = ctx.props::<Branch>().clone();
    let words = Words::of(ctx);
    let name = in_one_line(&branch.name);
    let from = branch.from.as_deref().map(written_out);
    let from = from.map(|from| words.t_args("under_box.from", [("branch", from)]));
    let says = branch.stands.says(&words);
    let lost = match &branch.stands {
      Stands::Lost { says, .. } => Some(says.clone()),
      _ => None,
    };
    let detail = lost.clone().or(from.clone().filter(|_| branch.room == Room::Pane));
    let read_as = [Some(&*name), from.as_deref(), lost.as_deref(), says.as_deref()];
    let read_as: Vec<&str> = read_as.into_iter().flatten().collect();
    let read_as = words.t_args("worktree.read_as", [("branch", read_as.join(", "))]);
    let began = branch.began.as_deref().map(written_out);
    let began = began.map(|began| words.t_args("under_box.from", [("branch", began)]));
    let mut shown = row(&name)
      .id(branch.id.clone())
      .symbol("git-branch")
      .read_as(read_as)
      .running(branch.stands == Stands::BeingMade)
      .lines(branch.lines.filter(|lines| lines.added + lines.removed > 0));
    if let Some(detail) = detail {
      shown = shown.detail(in_one_line(&detail));
    }
    if let Some(lost) = &lost {
      // It says why nobody can go on there, so the name gives way for it.
      shown = shown.with_one_gap_before_its_note();
      shown = shown.whole(lines([Some(&name), began.as_deref(), Some(lost)]));
    } else if began.is_some() {
      shown = shown.whole(lines([Some(&name), began.as_deref(), None]));
    }
    if let Some(says) = says {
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
      menu.on_row(&branch.id, shown.opens()).into()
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
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
  /// Only of a helper. `Some(false)` if there are none to be shown.
  pub changes: Option<bool>,
  pub has_folder: bool,
  /// Why nobody can say what is in it.
  pub says: Option<Arc<str>>,
  /// Such as "still working".
  pub not_to_be_removed: Option<Arc<str>>,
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
  let changes = picks.changes.map(|has_changes| {
    let line = line("changes", "worktree.show_changes", Pick::ShowChanges);
    match has_changes {
      true => line,
      false => line.unavailable(&words.t("worktree.no_changes")),
    }
  });
  let remove = line("remove", "worktree.remove", Pick::Remove);
  let menu = match &picks.says {
    Some(says) => menu.child(note(says)).separator(),
    None => menu,
  };
  menu
    .items(changes)
    .item(line("open", "worktree.open_folder", Pick::OpenFolder).disabled(!picks.has_folder))
    .item(line("copy", "worktree.copy_path", Pick::CopyPath))
    .separator()
    .item(match &picks.not_to_be_removed {
      Some(why) => remove.unavailable(why),
      None => remove,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct LostFiles {
  pub id: Arc<str>,
  pub files: Arc<[String]>,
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
    let LostFiles { id, files, count } = ctx.props::<LostFiles>().clone();
    let words = Words::of(ctx);
    let rows = files.iter().enumerate().map(|(at, file)| {
      let row = row(&in_one_line(file)).symbol("file").id(format!("{id}-{at}"));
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
      .child(crate::dialog::refused(&words.t_count("worktree.will_be_lost", count)))
      .child(card().child(rows))
  }
}
