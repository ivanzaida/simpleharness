use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_ui::settings_sidebar::{self, Project, SettingsSidebar};
use simpleharness_ui::sidebar::WIDTH;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("settings_sidebar", "Settings sidebar", draw);

const HEIGHT: f32 = 480.0;
const SOME: [&str; 3] = ["ferry-times", "photo-sorter", "notes-site"];
const LONG: [&str; 3] = [
  "timetables-of-the-harbour-office-and-of-its-northern-branch",
  "جداول-العبارات-الشتوية-لميناء-الشمال-كما-كتبها-مكتب-الميناء",
  "notes-site",
];

fn draw(ctx: &mut Ctx) -> Element {
  let mut stands = |id, open: settings_sidebar::Page, names: Vec<String>, are_pages_disabled| {
    let projects = names.into_iter().map(|name| Project {
      id: format!(r"E:\code\{name}").into(),
      folder: format!(r"E:\code\{name}").into(),
      differs_in: (id == "settings-same").then(|| "client-a".to_owned()),
      name,
    });
    let props = Begins {
      id,
      open,
      projects: projects.collect(),
      are_pages_disabled,
    };
    ctx.mount_keyed::<Stands>(id, props)
  };
  let named = |names: [&str; 3]| names.map(str::to_owned).to_vec();
  let hundred = (1..=100).map(|number| format!("ferry-times-{number}")).collect();
  let last = settings_sidebar::Page::Project(r"E:\code\ferry-times-80".into());
  let general = settings_sidebar::Page::General;
  let sidebars = component("settings_sidebar::SettingsSidebar")
    .on(Shade::Frame)
    .state(
      "Pages and projects",
      stands("settings-some", general.clone(), named(SOME), false),
    )
    .state("A hundred projects", stands("settings-hundred", last, hundred, false))
    .state(
      "Long names",
      stands("settings-long", settings_sidebar::Page::Agents, named(LONG), false),
    )
    .state(
      "Projects with the names of others",
      stands(
        "settings-same",
        general.clone(),
        named([SOME[0], LONG[0], LONG[1]]),
        false,
      ),
    )
    .state(
      "No projects yet",
      stands("settings-none", general.clone(), Vec::new(), false),
    )
    .state(
      "In a window that works with another computer",
      stands("settings-elsewhere", general.clone(), named(SOME), false),
    )
    .state("Nothing answers", stands("settings-away", general, named(SOME), true));
  all([sidebars])
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  open: settings_sidebar::Page,
  projects: Arc<[Project]>,
  are_pages_disabled: bool,
}

struct Stands {
  open: Signal<settings_sidebar::Page>,
  entry: ElementRef,
  on_open: Arc<dyn Fn(&settings_sidebar::Page) + Send + Sync>,
  on_back: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Stands {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Begins>().open.clone();
    let open = ctx.signal(begins);
    let opens = open.clone();
    Self {
      open,
      entry: ElementRef::new(),
      on_open: Arc::new(move |page| set(&opens, page.clone())),
      on_back: Arc::new(|| {}),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Begins {
      id,
      projects,
      are_pages_disabled,
      ..
    } = ctx.props::<Begins>().clone();
    Column::new().size(WIDTH, HEIGHT).child(SettingsSidebar {
      id: id.into(),
      open: self.open.get(),
      projects,
      has_devices: id != "settings-elsewhere",
      are_pages_disabled,
      open_entry: self.entry.clone(),
      on_open: self.on_open.clone(),
      on_back: self.on_back.clone(),
    })
  }
}
