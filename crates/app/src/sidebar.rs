mod chat;
mod filed;
mod here;
mod onward;
mod project;

use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::sidebar::{self, Pressed, Shows, WIDTH};
use simpleharness_ui::signals::set;
use simpleharness_ui::update::Line;

use self::filed::{Filed, Files};
use self::here::Here;
use self::onward::Onward;
use self::project::{ListedProject, ProjectProps};
use crate::computers::Computers;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::{Dialog, Page, Place};
use crate::projects::WhereToAdd;
use crate::{projects, updates};

const ALL: Dimension = Dimension::Pct(100.0);
const FILTER_WIDTH: f32 = 200.0;

pub struct Sidebar {
  computers: Computers,
  filter: Handle,
  add_menu: Handle,
  adds: Arc<dyn Fn(&Desk) + Send + Sync>,
  is_archive: Signal<bool>,
  adding: Errand,
  stands: Memo<Stands>,
  is_new_chat: Memo<bool>,
  update: Memo<Option<Line>>,
  new_chat: ElementRef,
  onward: Onward,
  is_pointed: Signal<bool>,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

#[derive(Clone, PartialEq)]
struct Stands {
  shows: Shows,
  projects: Vec<ProjectProps>,
}

impl Component for Sidebar {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let computers = Computers::of_window(ctx);
    let is_pointed = Signal::new(false);
    let files = Files::new(Arc::default());
    // No memo: that would follow only the computers that were there at first.
    ctx.on_effect({
      let (computers, files, is_pointed) = (computers.clone(), files.clone(), is_pointed.clone());
      move || {
        let (is_pointed, stop) = (is_pointed.get(), computers.way().stop().get());
        let projects = computers.projects().get();
        let now = Filed::of(&projects, &computers.all());
        let now = match is_pointed {
          true => now.with_the_places_of(&files.get_untracked(), &stop),
          false => now,
        };
        set(&files, Arc::new(now));
      }
    });
    ctx.provide(files.clone());
    let is_archive = Signal::new(false);
    // Nobody would see it: a project that has just come mostly has no archived chats.
    ctx.on_effect({
      let (settings, is_archive) = (desk.known.settings().clone(), is_archive.clone());
      let before = Ref::new(BTreeSet::new());
      move || {
        let folders = settings.with(|settings| settings.projects.iter().map(|own| own.folder.clone()).collect());
        if !before.with(|before| BTreeSet::is_subset(&folders, before)) {
          set(&is_archive, false);
        }
        before.set(folders);
      }
    });
    let here = Here::follow(ctx, &computers, &files, &is_archive);
    let new_chat = ElementRef::new();
    let onward = Onward::new(ctx, &computers, &files, &here, &is_archive, &new_chat);
    ctx.provide(here);
    ctx.provide(onward.clone());
    let stands = {
      let (known, is_archive) = (desk.known.clone(), is_archive.clone());
      ctx.memo(move || {
        let (has_begun, is_archive) = (known.has_begun().get(), is_archive.get());
        files.with(|files| {
          let chats = files.projects.iter().flat_map(|own| &*own.chats);
          let mark_of_chats = files.most_urgent(chats.copied().filter(|_| is_archive));
          let shows = match is_archive {
            _ if !has_begun && files.projects.is_empty() => Shows::NothingKnown,
            _ if files.projects.is_empty() => Shows::NoProjects,
            true => Shows::Archived { mark_of_chats },
            false => Shows::Chats,
          };
          let shown = files
            .projects
            .iter()
            .filter(|own| !is_archive || !own.archived.is_empty());
          Stands {
            shows,
            projects: shown
              .map(|own| ProjectProps {
                project: own.project.clone(),
                is_archive,
              })
              .collect(),
          }
        })
      })
    };
    let is_new_chat = {
      let (now, projects) = (computers.way().now().clone(), computers.projects().clone());
      let was_removed = computers.was_removed().clone();
      ctx.memo(move || {
        let was_removed = was_removed.get();
        let has_projects = projects.with(|projects| !projects.is_empty());
        now.with(|now| matches!(now, Place::NewChat { .. })) && has_projects && !was_removed
      })
    };
    let update = {
      let update = desk.known.update().clone();
      ctx.memo(move || update.with(|now| updates::line(now)))
    };
    let adding = Errand::default();
    let adds: Arc<dyn Fn(&Desk) + Send + Sync> = {
      let (is_archive, adding) = (is_archive.clone(), adding.clone());
      Arc::new(move |desk| {
        adding.forget();
        // A folder that is a project already does not come anew, and is to be seen as well.
        set(&is_archive, false);
        projects::add(desk, &adding);
      })
    };
    let on_press = {
      let (is_archive, adding, adds) = (is_archive.clone(), adding.clone(), adds.clone());
      let front = computers.front().clone();
      Arc::new(move |pressed| {
        adding.forget();
        match pressed {
          Pressed::NewChat => front.get_untracked().new_chat(),
          Pressed::Search => desk.dialogs.open(Dialog::Search),
          Pressed::AddProject => adds(&desk),
          Pressed::BackToChats => set(&is_archive, false),
          Pressed::Settings => desk.places.go(Place::Settings(Page::General)),
          Pressed::Update => updates::open(&desk),
        }
      })
    };
    Self {
      filter: Handle::new(ctx),
      add_menu: Handle::new(ctx),
      adds,
      computers,
      is_archive,
      adding,
      stands,
      is_new_chat,
      update,
      new_chat,
      onward,
      is_pointed,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let Stands { shows, projects } = self.stands.get();
    let is_archive = matches!(shows, Shows::Archived { .. });
    let rows = projects.into_iter().map(|project| {
      let key = format!("{}-{}", project.project.id, project.is_archive);
      Element::component_keyed::<ListedProject>(key, project)
    });
    let rows: Vec<_> = rows.collect();
    let rows = (!rows.is_empty()).then(|| {
      let pointed = IsPointed(self.is_pointed.clone());
      Element::component_with::<Pointed>(pointed, rows).key("projects")
    });
    let has_others = self.computers.others().with(|others| !others.is_empty());
    let shown = sidebar::Sidebar {
      id: Arc::from("sidebar"),
      shows,
      is_new_chat: self.is_new_chat.get(),
      new_chat: self.new_chat.clone(),
      filter: self.filter.clone(),
      adds: has_others.then(|| self.add_menu.clone()),
      is_adding: self.adding.is_busy(),
      refused: self.adding.refused().map(|refusal| words.told(&refusal.told)),
      update: self.update.get(),
      rows: rows.into_iter().collect(),
      on_press: self.on_press.clone(),
    };
    let choice = |label: &str, id: &str, archive: bool| {
      let chosen = self.is_archive.clone();
      item(&words.t(label))
        .id(id)
        .checked(is_archive == archive)
        .on_select(move || set(&chosen, archive))
    };
    let filter = menu(&self.filter)
      .id("sidebar-filter-menu")
      .width(FILTER_WIDTH)
      .item(choice("sidebar.chats", "sidebar-show-chats", false))
      .item(choice("sidebar.archived_chats", "sidebar-show-archived", true));
    let add = has_others.then(|| WhereToAdd {
      id: "sidebar-add-menu",
      handle: self.add_menu.clone(),
      adds: self.adds.clone(),
    });
    Column::new()
      .size(WIDTH, ALL)
      .child(shown)
      .child(filter)
      .with_children(add)
  }

  fn after_layout(&self) {
    self.onward.after_layout();
  }
}

#[derive(Clone)]
struct IsPointed(Signal<bool>);

impl PartialEq for IsPointed {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct Pointed(Signal<bool>);

impl Component for Pointed {
  type Props = IsPointed;

  fn create(ctx: &mut Ctx) -> Self {
    Self(ctx.props::<IsPointed>().0.clone())
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (comes, leaves) = (self.0.clone(), self.0.clone());
    Column::new()
      .width(ALL)
      .on_mouse_enter(move || set(&comes, true))
      .on_mouse_leave(move || set(&leaves, false))
      .with_children(ctx.children().to_vec())
  }

  fn on_unmounted(&self) {
    set(&self.0, false);
  }
}
