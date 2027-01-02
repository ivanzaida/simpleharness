pub mod accounts;
pub mod agents;
pub mod choice;
mod crash_reports;
pub mod devices;
mod follows;
pub mod general;
mod lines;
mod parts;
pub mod project;
mod scripts;
mod search_with;
pub mod secrets;
pub mod server_form;
pub mod servers;
mod start_with;
mod storage;
mod updates;
pub mod usage;
pub mod worktrees;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::ChatId;
use simpleharness_link::project::name_of;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::scroll;
use simpleharness_ui::dialog::says;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{ComeAndGo, come_and_go};
use simpleharness_ui::settings_sidebar::{self, Project};
use simpleharness_ui::theme::{NOT_NOW, Space};

use crate::apart::Apart;
use crate::computers::{Computers, names};
use crate::desk::Desk;
use crate::place::{Page, Place};
use crate::projects::all::id_of;
use crate::settings::agents::AgentsPage;
use crate::settings::devices::DevicesPage;
use crate::settings::general::GeneralPage;
use crate::settings::project::{ProjectPage, ProjectPageProps};
use crate::settings::servers::ServersPage;
use crate::settings::usage::UsagePage;
use crate::settings::worktrees::WorktreesPage;
use crate::way::{Computer, Stop};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 800.0;

fn or_none<'k>(rows: impl IntoIterator<Item = (&'k str, Element)>, none: &str) -> ComeAndGo {
  let mut rows = rows.into_iter().peekable();
  let none = rows.peek().is_none().then(|| {
    let around = Space::Lg.px() - Space::Xs.px();
    Column::new().padding(around).child(says(none))
  });
  come_and_go("rows").rows(rows).row_if("none", none)
}

pub struct SettingsSidebar {
  computers: Computers,
  on_open: Arc<dyn Fn(&settings_sidebar::Page) + Send + Sync>,
  on_back: Arc<dyn Fn() + Send + Sync>,
}

impl Component for SettingsSidebar {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let computers = Computers::of_window(ctx);
    let (opens, leaves) = (computers.clone(), computers.clone());
    Self {
      computers,
      on_open: Arc::new(move |page| match page {
        settings_sidebar::Page::Project(id) => opens_project(&opens, id),
        page => opens.here().places.go(Place::Settings(opened(page))),
      }),
      on_back: Arc::new(move || {
        let before = leaves.way().before_the_settings();
        let desk = before.and_then(|stop| leaves.of_untracked(stop.at));
        back_to_chats(desk.as_ref().unwrap_or(leaves.here()));
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, desks, here) = (Words::of(ctx), self.computers.all(), self.computers.here());
    let Stop { at, place } = self.computers.way().stop().get();
    let open = match place {
      Place::Settings(Page::Project(folder)) => {
        let desk = desks.iter().find(|desk| desk.computer == at);
        settings_sidebar::Page::Project(id_of(desk.unwrap_or(here), &folder))
      }
      Place::Settings(page) => shown(&page),
      Place::NewChat { .. } | Place::Chat(_) => settings_sidebar::Page::General,
    };
    settings_sidebar::SettingsSidebar {
      id: Arc::from("settings"),
      open,
      projects: desks.iter().flat_map(|desk| listed(&words, desk)).collect(),
      has_devices: here.devices.is_some(),
      are_pages_disabled: here.known.is_away(),
      open_entry: here.places.entry_of_settings().clone(),
      on_open: self.on_open.clone(),
      on_back: self.on_back.clone(),
    }
  }
}

fn opens_project(computers: &Computers, id: &str) {
  for desk in computers.all() {
    let settings = desk.known.settings().get_untracked();
    let mut projects = settings.projects.iter();
    if let Some(project) = projects.find(|project| *id_of(&desk, &project.folder) == *id) {
      let page = Page::Project(project.folder.clone());
      return desk.places.go(Place::Settings(page));
    }
  }
}

fn listed(words: &Words, desk: &Desk) -> Vec<Project> {
  let folders = desk.folders.get();
  let apart = Apart::among(folders.iter().map(String::as_str));
  let listed = folders.iter().map(|folder| {
    let differs_in = apart.differs_in(folder);
    let differs_in = differs_in.map(|folder| written_out(folder).into_owned());
    Project {
      id: id_of(desk, folder),
      folder: folder.as_str().into(),
      name: written_out(name_of(folder)).into_owned(),
      differs_in: match desk.computer {
        Computer::THIS => differs_in,
        _ => {
          let computer = names::name(words, desk).to_string();
          Some(differs_in.map_or_else(|| computer.clone(), |folder| format!("{folder} · {computer}")))
        }
      },
    }
  });
  listed.collect()
}

fn opened(page: &settings_sidebar::Page) -> Page {
  match page {
    settings_sidebar::Page::General => Page::General,
    settings_sidebar::Page::Agents => Page::Agents,
    settings_sidebar::Page::Usage => Page::Usage,
    settings_sidebar::Page::Servers => Page::Servers,
    settings_sidebar::Page::Worktrees => Page::Worktrees,
    settings_sidebar::Page::Devices => Page::Devices,
    settings_sidebar::Page::Project(_) => unreachable!("that of a project names its computer"),
  }
}

fn shown(page: &Page) -> settings_sidebar::Page {
  match page {
    Page::General => settings_sidebar::Page::General,
    Page::Agents => settings_sidebar::Page::Agents,
    Page::Usage => settings_sidebar::Page::Usage,
    Page::Servers => settings_sidebar::Page::Servers,
    Page::Worktrees => settings_sidebar::Page::Worktrees,
    Page::Devices => settings_sidebar::Page::Devices,
    Page::Project(_) => unreachable!("that of a project names its computer"),
  }
}

fn back_to_chats(desk: &Desk) {
  let known = &desk.known;
  let last = known.shown().get_untracked();
  let settings = known.settings().get_untracked();
  let first = || settings.projects.first().map(|first| first.folder.clone());
  let is_listed = |chat: &ChatId| {
    known
      .chats()
      .with_untracked(|chats| chats.iter().any(|shown| shown.chat.id == *chat))
  };
  // The chats of a project that was removed are still listed.
  let project = last.project.get_untracked();
  let project = project.filter(|folder| settings.project(folder).is_some());
  let chat = last.number.get_untracked().filter(|_| project.is_some());
  desk.places.go(match chat.filter(is_listed) {
    Some(chat) => Place::Chat(chat),
    None => Place::NewChat {
      project: project.or_else(first),
    },
  });
}

#[derive(Clone, PartialEq)]
pub struct SettingsProps {
  pub page: Page,
}

pub struct Settings {
  desk: Desk,
  computers: Computers,
}

impl Component for Settings {
  type Props = SettingsProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      computers: Computers::of_window(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let SettingsProps { page } = ctx.props::<SettingsProps>().clone();
    let (key, page) = match &page {
      Page::General => ("general", ctx.mount_keyed::<GeneralPage>("general", ())),
      Page::Agents => ("agents", ctx.mount_keyed::<AgentsPage>("agents", ())),
      Page::Usage => ("usage", ctx.mount_keyed::<UsagePage>("usage", ())),
      Page::Servers => ("servers", ctx.mount_keyed::<ServersPage>("servers", ())),
      Page::Worktrees => ("worktrees", ctx.mount_keyed::<WorktreesPage>("worktrees", ())),
      Page::Devices => ("devices", ctx.mount_keyed::<DevicesPage>("devices", ())),
      Page::Project(folder) => {
        let props = ProjectPageProps { folder: folder.clone() };
        (folder.as_str(), ctx.mount_keyed::<ProjectPage>(folder, props))
      }
    };
    // Of several computers each has its own part there, or the page is dimmed for one that is there.
    let has_parts = ["agents", "usage", "servers", "worktrees"].contains(&key) && self.computers.all().len() > 1;
    let is_away = !has_parts && self.desk.known.is_away();
    let page = Column::new()
      .id("settings-page")
      .width(ALL)
      .max_width(WIDEST)
      .child(page);
    let content = Column::new()
      .width(ALL)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Xl)
      .padding_vertical(Space::Section)
      .inert(is_away)
      .opacity(if is_away { NOT_NOW } else { 1.0 })
      .child(page);
    // With a key of its own each page begins at its top.
    let scrolls = scroll(content).key(key).height(ALL);
    Column::new().flex(1.0).min_width(0.0).height(ALL).child(scrolls)
  }
}
