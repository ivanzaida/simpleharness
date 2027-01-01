use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::ElementRef;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::visible::written_out;

use crate::controls::{Beside, scroll};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::sidebar_link;
use crate::sidebar::{ROWS, column, heading, scrolls, way_back};
use crate::theme::NOT_NOW;

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
  General,
  Agents,
  Usage,
  Servers,
  Worktrees,
  Devices,
  /// By the id of the project, for two can have the same name.
  Project(Arc<str>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
  /// Its folder, and with it the computer if that is another one.
  pub id: Arc<str>,
  pub folder: Arc<str>,
  pub name: String,
  pub differs_in: Option<String>,
}

#[derive(Clone)]
pub struct SettingsSidebar {
  pub id: Arc<str>,
  pub open: Page,
  pub projects: Arc<[Project]>,
  /// Not in a window that works with another computer: they are those of this one.
  pub has_devices: bool,
  pub are_pages_disabled: bool,
  pub open_entry: ElementRef,
  /// Made once, in `create`, as the other one.
  pub on_open: Arc<dyn Fn(&Page) + Send + Sync>,
  pub on_back: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for SettingsSidebar {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.open, &self.projects, self.are_pages_disabled)
      == (&other.id, &other.open, &other.projects, other.are_pages_disabled)
      && self.has_devices == other.has_devices
      && Arc::ptr_eq(&self.on_open, &other.on_open)
      && Arc::ptr_eq(&self.on_back, &other.on_back)
  }
}

impl From<SettingsSidebar> for Element {
  fn from(sidebar: SettingsSidebar) -> Self {
    Element::component_keyed::<Drawn>(sidebar.id.clone(), sidebar)
  }
}

struct Drawn {
  beside: Beside,
  shown: Mutex<Option<Page>>,
}

impl Component for Drawn {
  type Props = SettingsSidebar;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      beside: Beside::provide(ctx),
      shown: Mutex::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<SettingsSidebar>().clone();
    let before = self
      .shown
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .replace(shown.open.clone());
    if before.as_ref() != Some(&shown.open) {
      // The page of a project is also opened from elsewhere, and its row can be the last of many.
      ctx.scroll_into_view(&shown.open_entry);
    }
    let words = Words::of(ctx);
    let link = |symbol, label: &str, project: Option<&Project>, id: String, page: Page| {
      let is_open = page == shown.open;
      let props = Leads {
        id,
        symbol,
        label: label.to_owned(),
        folder: project.map(|project| project.folder.clone()),
        differs_in: project.and_then(|project| project.differs_in.clone()),
        page,
        is_open,
        is_disabled: shown.are_pages_disabled,
        on_open: shown.on_open.clone(),
      };
      let row = Column::new().width(ALL).child(Element::component::<Link>(props));
      match is_open {
        true => row.ref_element(shown.open_entry.clone()),
        false => row,
      }
    };
    let id = |name: &str| format!("{}-{name}", shown.id);
    let on_back = shown.on_back.clone();
    let back = sidebar_link("arrow-left", &words.t("settings_sidebar.back"))
      .id(id("back"))
      .on_click(Keys::of(ctx).presses().once(&id("back"), move || on_back()));
    let heading = |says: &str| heading(&words.t(says)).opacity(if shown.are_pages_disabled { NOT_NOW } else { 1.0 });
    let devices = shown.has_devices.then(|| {
      let label = words.t("settings_sidebar.devices");
      link("monitor-smartphone", &label, None, id("devices"), Page::Devices)
    });
    let projects = shown.projects.iter().map(|project| {
      let page = Page::Project(project.id.clone());
      link("folder", &project.name, Some(project), id(&project.id), page).key(project.id.clone())
    });
    column(&shown.id)
      .ref_element(self.beside.frame())
      .child(way_back(back))
      .child(heading("settings_sidebar.settings"))
      .child(link(
        "settings-2",
        &words.t("settings_sidebar.general"),
        None,
        id("general"),
        Page::General,
      ))
      .child(link(
        "bot",
        &words.t("settings_sidebar.agents"),
        None,
        id("agents"),
        Page::Agents,
      ))
      .child(link("gauge", &words.t("common.usage"), None, id("usage"), Page::Usage))
      .child(link(
        "plug",
        &words.t("common.mcp_servers"),
        None,
        id("servers"),
        Page::Servers,
      ))
      .child(link(
        "git-branch",
        &words.t("common.worktrees"),
        None,
        id("worktrees"),
        Page::Worktrees,
      ))
      .with_children(devices)
      .with_children((!shown.projects.is_empty()).then(|| heading("settings_sidebar.projects")))
      .child(scrolls(ctx, scroll(Column::new().width(ROWS).with_children(projects))))
  }
}

#[derive(Clone)]
struct Leads {
  id: String,
  symbol: &'static str,
  label: String,
  folder: Option<Arc<str>>,
  differs_in: Option<String>,
  page: Page,
  is_open: bool,
  is_disabled: bool,
  on_open: Arc<dyn Fn(&Page) + Send + Sync>,
}

impl PartialEq for Leads {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.symbol, &self.page) == (&other.id, other.symbol, &other.page)
      && (&self.label, &self.folder, &self.differs_in) == (&other.label, &other.folder, &other.differs_in)
      && (self.is_open, self.is_disabled) == (other.is_open, other.is_disabled)
      && Arc::ptr_eq(&self.on_open, &other.on_open)
  }
}

struct Link;

impl Component for Link {
  type Props = Leads;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Leads {
      id,
      symbol,
      label,
      folder,
      differs_in,
      page,
      is_open,
      is_disabled,
      on_open,
    } = ctx.props::<Leads>().clone();
    let link = match folder {
      Some(folder) => sidebar_link(symbol, &label).whole(written_out(&folder)),
      None => sidebar_link(symbol, &label),
    };
    let link = match differs_in {
      Some(folder) => link.detail(folder),
      None => link,
    };
    let opens = Keys::of(ctx).presses().once(&id, move || on_open(&page));
    link.id(id).selected(is_open).disabled(is_disabled).on_click(opens)
  }
}
