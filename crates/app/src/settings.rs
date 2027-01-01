pub mod accounts;
pub mod agents;
pub mod choice;
mod crash_reports;
pub mod devices;
pub mod general;
mod lines;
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
use lurq::core::Memo;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::ChatId;
use simpleharness_link::settings;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::scroll;
use simpleharness_ui::dialog::says;
use simpleharness_ui::motion::{ComeAndGo, come_and_go};
use simpleharness_ui::settings_sidebar::{self, Project};
use simpleharness_ui::theme::{NOT_NOW, Space};

use crate::apart::Apart;
use crate::desk::Desk;
use crate::place::{Page, Place};
use crate::settings::agents::AgentsPage;
use crate::settings::devices::DevicesPage;
use crate::settings::general::GeneralPage;
use crate::settings::project::{ProjectPage, ProjectPageProps};
use crate::settings::servers::ServersPage;
use crate::settings::usage::UsagePage;
use crate::settings::worktrees::WorktreesPage;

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
  desk: Desk,
  projects: Memo<Arc<[Project]>>,
  on_open: Arc<dyn Fn(&settings_sidebar::Page) + Send + Sync>,
  on_back: Arc<dyn Fn() + Send + Sync>,
}

impl Component for SettingsSidebar {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    let (opens, leaves) = (desk.clone(), desk.clone());
    Self {
      desk,
      projects: ctx.memo(move || settings.with(|settings| listed(&settings.projects))),
      on_open: Arc::new(move |page| opens.places.go(Place::Settings(opened(page)))),
      on_back: Arc::new(move || back_to_chats(&leaves)),
    }
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    let open = match self.desk.places.now().get() {
      Place::Settings(page) => shown(page),
      Place::NewChat { .. } | Place::Chat(_) => settings_sidebar::Page::General,
    };
    settings_sidebar::SettingsSidebar {
      id: Arc::from("settings"),
      open,
      projects: self.projects.get(),
      has_devices: self.desk.devices.is_some(),
      are_pages_disabled: self.desk.known.is_away(),
      open_entry: self.desk.places.entry_of_settings().clone(),
      on_open: self.on_open.clone(),
      on_back: self.on_back.clone(),
    }
  }
}

fn listed(projects: &[settings::Project]) -> Arc<[Project]> {
  let apart = Apart::of(projects);
  let listed = projects.iter().map(|project| Project {
    folder: project.folder.as_str().into(),
    name: written_out(project.name()).into_owned(),
    differs_in: apart
      .differs_in(&project.folder)
      .map(|folder| written_out(folder).into_owned()),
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
    settings_sidebar::Page::Project(folder) => Page::Project(folder.to_string()),
  }
}

fn shown(page: Page) -> settings_sidebar::Page {
  match page {
    Page::General => settings_sidebar::Page::General,
    Page::Agents => settings_sidebar::Page::Agents,
    Page::Usage => settings_sidebar::Page::Usage,
    Page::Servers => settings_sidebar::Page::Servers,
    Page::Worktrees => settings_sidebar::Page::Worktrees,
    Page::Devices => settings_sidebar::Page::Devices,
    Page::Project(folder) => settings_sidebar::Page::Project(folder.into()),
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
}

impl Component for Settings {
  type Props = SettingsProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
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
    let is_away = self.desk.known.is_away();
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
