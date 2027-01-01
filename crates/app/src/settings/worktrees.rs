mod lines;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::{ChatId, Now};
use simpleharness_link::messages::{Refusal, Shown};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{Found, InProject, Kept, MadeWithGit, Obstacle, WorktreeId};
use simpleharness_ui::controls::spinner;
use simpleharness_ui::dialog::{refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{heading, section};
use simpleharness_ui::rows::{card, folding, row};
use simpleharness_ui::theme::Space;
use tokio_util::task::AbortOnDropHandle;

use self::lines::{KeptLine, KeptLineProps, MadeLine, MadeLineProps};
use crate::apart::Apart;
use crate::desk::Desk;
use crate::known::{Again, Known, lock};
use crate::place::Dialog;
use crate::settings::lines::Lines;
use crate::side::worktree::why_not;

const ALL: Dimension = Dimension::Pct(100.0);
const FIRST: usize = 6;
/// Nobody tells of what somebody does with git.
const LOOKS_AGAIN: Duration = Duration::from_secs(10);
/// A window behind another one can still be seen, but each look is work for git.
const TIMES_LESS_OFTEN_BEHIND: u64 = 6;

#[derive(Clone, PartialEq)]
enum Line {
  Kept { kept: Kept, is_lost: bool },
  MadeWithGit(MadeWithGit),
}

#[derive(Clone, PartialEq)]
enum WhyNotAll {
  Refused(Refusal),
  Git(Obstacle),
}

impl WhyNotAll {
  /// Without a worktree in it, a project that can have none has nothing to say here.
  fn is_to_be_expected(&self) -> bool {
    match self {
      Self::Refused(refusal) => refusal.told.key == "project.folder_gone",
      Self::Git(obstacle) => matches!(
        obstacle,
        Obstacle::GitNotInstalled | Obstacle::NoRepository | Obstacle::NoCommit { .. } | Obstacle::Bare
      ),
    }
  }
}

#[derive(Clone, PartialEq)]
struct SectionProps {
  project: Arc<str>,
  name: String,
  lines: Vec<Line>,
  why_not_all: Option<WhyNotAll>,
}

struct Sections {
  shown: Vec<SectionProps>,
  are_all_known: bool,
}

/// Those that the project has not told of yet are the newest. Of what it has told, only its own list knows that one is gone.
fn in_order(kept: &[Kept], project: &str, told: Option<&InProject>) -> Vec<Line> {
  let mut own: HashMap<WorktreeId, &Kept> = HashMap::new();
  own.extend(
    kept
      .iter()
      .filter(|kept| kept.project == project)
      .map(|kept| (kept.worktree.id, kept)),
  );
  let (mut lost, mut others) = (Vec::new(), Vec::new());
  for found in told.iter().flat_map(|told| &told.all) {
    match found {
      Found::Kept { worktree, is_lost } => {
        let Some(kept) = own.remove(worktree) else { continue };
        let line = Line::Kept {
          kept: kept.clone(),
          is_lost: *is_lost,
        };
        if *is_lost { &mut lost } else { &mut others }.push(line);
      }
      Found::MadeWithGit(made) => others.push(Line::MadeWithGit(made.clone())),
    }
  }
  let new = kept.iter().filter(|kept| own.contains_key(&kept.worktree.id));
  let new = new.map(|kept| Line::Kept {
    kept: kept.clone(),
    is_lost: false,
  });
  lost.into_iter().chain(new.collect::<Vec<_>>()).chain(others).collect()
}

impl Sections {
  fn of(known: &Known) -> Self {
    let settings = known.settings().get();
    let apart = Apart::of(&settings.projects);
    let kept = known.all_worktrees().get();
    let mut are_all_known = kept.is_some();
    let kept = kept.unwrap_or_default();
    let mut shown = Vec::new();
    for project in &settings.projects {
      let (told, why_not_all) = match known.worktrees_in(&project.folder).get() {
        Some(Ok(told)) => {
          let why_not_all = told.why_not_all.clone().map(WhyNotAll::Git);
          (Some(told), why_not_all)
        }
        Some(Err(refusal)) => (None, Some(WhyNotAll::Refused(refusal))),
        None => {
          are_all_known = false;
          (None, None)
        }
      };
      let lines = in_order(&kept, &project.folder, told.as_deref());
      let why_not_all = why_not_all.filter(|why| !lines.is_empty() || !why.is_to_be_expected());
      if !lines.is_empty() || why_not_all.is_some() {
        shown.push(SectionProps {
          project: project.folder.as_str().into(),
          name: written_out(&apart.name(&project.folder)).into_owned(),
          lines,
          why_not_all,
        });
      }
    }
    Self { shown, are_all_known }
  }

  fn ids(&self) -> Vec<String> {
    let lines = self.shown.iter().flat_map(|section| &section.lines);
    let ids = lines.filter_map(|line| match line {
      Line::Kept { kept, .. } => Some(kept.worktree.id.to_string()),
      Line::MadeWithGit(_) => None,
    });
    ids.collect()
  }
}

#[derive(Clone)]
struct Beats(Signal<u64>);

impl Beats {
  fn provide(ctx: &mut Ctx, desk: &Desk) -> (Self, AbortOnDropHandle<()>) {
    let beats = Self(ctx.signal(0));
    ctx.provide(beats.clone());
    let (own, clock, is_in_front) = (beats.clone(), desk.clock.clone(), desk.places.in_front().clone());
    let beating = desk.runtime().spawn(async move {
      let mut waited = 0;
      loop {
        clock.after(LOOKS_AGAIN).await;
        waited += 1;
        if is_in_front.get_untracked() || waited >= TIMES_LESS_OFTEN_BEHIND {
          waited = 0;
          own.0.update(|beats| *beats += 1);
        }
      }
    });
    (beats, AbortOnDropHandle::new(beating))
  }

  fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the page with the worktrees provides them")
  }
}

#[derive(Clone, PartialEq)]
struct Reasons<T> {
  changed: u64,
  beats: u64,
  is_in_front: bool,
  more: T,
}

/// As soon as the runner is there, and again for each reason that there is something new. `more` is read in an effect.
fn looks_anew<T: PartialEq + Send + Sync + 'static>(
  ctx: &mut Ctx,
  desk: &Desk,
  beats: Beats,
  more: impl Fn() -> T + Send + Sync + 'static,
  looks: impl Fn(&Known, Again) + Send + Sync + 'static,
) {
  let (desk, before) = (desk.clone(), Mutex::new(None));
  ctx.on_effect(move || {
    let now = Reasons {
      changed: desk.known.worktrees_changed().get(),
      beats: beats.0.get(),
      is_in_front: desk.places.in_front().get(),
      more: more(),
    };
    let is_there = desk.known.is_there();
    let again = {
      let mut before = lock(&before);
      let again = before
        .as_ref()
        .map_or(Some(Again::AtOnce), |before| again(before, &now));
      *before = is_there.then_some(now);
      again
    };
    if let Some(again) = again.filter(|_| is_there) {
      looks(&desk.known, again);
    }
  });
}

fn again<T: PartialEq>(before: &Reasons<T>, now: &Reasons<T>) -> Option<Again> {
  let comes_to_front = now.is_in_front && !before.is_in_front;
  if comes_to_front || now.changed != before.changed {
    return Some(Again::AtOnce);
  }
  (now.beats != before.beats || now.more != before.more).then_some(Again::AfterARest)
}

type Stir = Vec<(ChatId, Now, u32, Option<WorktreeId>)>;

/// With each of these something can have changed in a worktree of the chat.
fn stir(chats: &[Arc<Shown>], is_one: impl Fn(&Shown) -> bool) -> Stir {
  let chats = chats.iter().filter(|shown| is_one(shown));
  let stir = chats.map(|shown| {
    let worktree = shown.chat.worktree.as_ref().map(|worktree| worktree.id);
    (shown.chat.id, shown.chat.now, shown.commands, worktree)
  });
  stir.collect()
}

fn stirs_in(ctx: &mut Ctx, desk: &Desk, project: Arc<str>) -> Memo<Stir> {
  let chats = desk.known.chats().clone();
  ctx.memo(move || chats.with(|chats| stir(chats, |shown| shown.chat.project == *project)))
}

pub struct WorktreesPage {
  desk: Desk,
  lines: Lines,
  projects: Memo<Vec<Arc<str>>>,
  _leads_on: Effect,
  _beating: AbortOnDropHandle<()>,
}

impl Component for WorktreesPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, lines) = (Desk::of(ctx), Lines::provide(ctx));
    let (beats, beating) = Beats::provide(ctx, &desk);
    let whose = {
      let chats = desk.known.chats().clone();
      ctx.memo(move || {
        // Also those without one of their own: with a chat that is deleted, what it has made can go over to its copy.
        let own = |shown: &Arc<Shown>| (shown.chat.id, shown.chat.worktree.as_ref().map(|worktree| worktree.id));
        chats.with(|chats| chats.iter().map(own).collect::<Vec<_>>())
      })
    };
    looks_anew(ctx, &desk, beats, move || whose.get(), Known::looks_for_all_worktrees);
    let leads_on = {
      let known = desk.known.clone();
      let ids = move || Sections::of(&known).ids();
      lines.leads_on_after_removal(&desk, ids, |dialog| match dialog {
        Dialog::RemoveWorktree { worktree, .. } => Some(worktree.to_string()),
        _ => None,
      })
    };
    let settings = desk.known.settings().clone();
    let projects = ctx.memo(move || {
      let folder = |project: &simpleharness_link::settings::Project| project.folder.as_str().into();
      settings.with(|settings| settings.projects.iter().map(folder).collect())
    });
    Self {
      desk,
      lines,
      projects,
      _leads_on: leads_on,
      _beating: beating,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let Sections { shown, are_all_known } = Sections::of(&self.desk.known);
    let none = shown.is_empty().then(|| match are_all_known {
      true => {
        let around = Space::Lg.px() - Space::Xs.px();
        let says = says(&words.t("worktrees.page.none"));
        card()
          .id("no-worktrees")
          .child(Column::new().padding(around).child(says))
      }
      false => card()
        .width(ALL)
        .child(row(&words.t("worktrees.page.looks")).leading(spinner())),
    });
    let looks = self.projects.get().into_iter().map(|project| {
      let key = format!("looks-{project}");
      Element::component_keyed::<LooksThrough>(key, LooksThroughProps { project })
    });
    let sections = shown
      .into_iter()
      .map(|props| Element::component_keyed::<Section>(props.project.clone(), props));
    let title = heading(&words.t("common.worktrees"), &words.t("worktrees.page.note"), None);
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .ref_element(self.lines.adds().clone())
      .tab_index(-1)
      .child(Column::new().child(title).with_children(looks))
      .with_children(sections)
      .with_children(none)
  }
}

#[derive(Clone, PartialEq)]
struct LooksThroughProps {
  project: Arc<str>,
}

/// It shows nothing: a project is looked through also as long as there is no section of it.
struct LooksThrough;

impl Component for LooksThrough {
  type Props = LooksThroughProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let project = ctx.props::<LooksThroughProps>().project.clone();
    let (stirs, beats) = (stirs_in(ctx, &desk, project.clone()), Beats::of(ctx));
    looks_anew(
      ctx,
      &desk,
      beats,
      move || stirs.get(),
      move |known, again| known.looks_through_project(&project, again),
    );
    Self
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

struct Section {
  has_all: Signal<bool>,
}

impl Component for Section {
  type Props = SectionProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      has_all: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let SectionProps {
      project,
      name,
      lines,
      why_not_all,
    } = ctx.props::<SectionProps>().clone();
    let words = Words::of(ctx);
    let lines: Vec<Element> = lines
      .into_iter()
      .map(|line| match line {
        Line::Kept { kept, is_lost } => {
          // With another chat its title, and where it leads, are others.
          let key = format!("{}-of-{}", kept.worktree.id, kept.chat);
          Element::component_keyed::<KeptLine>(key, KeptLineProps { kept, is_lost })
        }
        Line::MadeWithGit(made) => {
          let (key, project) = (made.folder.clone(), project.clone());
          Element::component_keyed::<MadeLine>(key, MadeLineProps { project, made })
        }
      })
      .collect();
    let why_not_all = why_not_all.map(|why| {
      refused(&match why {
        WhyNotAll::Refused(refusal) => words.told(&refusal.told),
        WhyNotAll::Git(obstacle) => why_not(&words, &obstacle),
      })
    });
    let id = format!("more-in-{project}");
    let card = match lines.is_empty() {
      true => Column::new(),
      false => card().child(folding(ctx, &id, &self.has_all, FIRST, lines)),
    };
    section(&name, None, card)
      .with_children(why_not_all)
      .id(format!("worktrees-in-{project}"))
  }
}
