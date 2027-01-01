use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::motion::unfolds;
use simpleharness_ui::rows::{ChatRow, Mark, ProjectRow, button, sidebar_link};
use simpleharness_ui::sidebar::{Pressed, Shows, Sidebar, WIDTH};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::update::{Line, Stands as Update};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("sidebar", "Sidebar", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const HEIGHT: f32 = 600.0;
const LOW: f32 = 300.0;
const FIRST: usize = 10;
const CHOOSING_TAKES: Duration = Duration::from_secs(1);

type Chat = (&'static str, Option<Mark>, &'static str);

#[derive(PartialEq)]
struct Project {
  name: &'static str,
  chats: &'static [Chat],
}

static PROJECTS: [Project; 3] = [
  Project {
    name: "ferry-times",
    chats: &[
      ("Last CSV row missing", Some(Mark::Works), "now"),
      ("Winter timetable parser", Some(Mark::Needs), "4m"),
      ("Speed up route search", Some(Mark::New), "2h"),
      ("Crossings after midnight", None, "1d"),
      ("Tell when a ferry is late", None, "2d"),
      ("Two harbours with one name", None, "2d"),
      ("Read the tables of the northern line", None, "4d"),
      ("Why the tests are slow", None, "6d"),
      ("Holidays that move", None, "1w"),
      ("Show how long one waits", None, "1w"),
      ("Print a timetable", None, "2w"),
      ("Move to the new parser", None, "3w"),
      ("Shorter names for the harbours", None, "5w"),
    ],
  },
  Project {
    name: "photo-sorter",
    chats: &[
      ("Read HEIC photo dates", None, "1d"),
      (
        "Skip duplicate imports from two cameras and say so in the log",
        None,
        "3d",
      ),
    ],
  },
  Project {
    name: "notes-site",
    chats: &[
      ("Broken links on mobile", Some(Mark::New), "5d"),
      ("Darker headings", None, "1w"),
    ],
  },
];

static ANOTHER: Project = Project {
  name: "harbour-map",
  chats: &[],
};

static LONG: [Project; 2] = [
  Project {
    name: "timetables-of-the-harbour-office-and-of-its-northern-branch",
    chats: &[
      (
        "Read the winter timetable again, compare it with the one that the harbour office has sent last week, and write down each crossing that has moved by more than five minutes or that is gone",
        Some(Mark::Needs),
        "4m",
      ),
      (
        "جداول العبارات الشتوية لميناء الشمال كما كتبها مكتب الميناء",
        None,
        "2h",
      ),
    ],
  },
  Project {
    name: "מפת-הנמל",
    chats: &[("קישורים שבורים בטלפון", None, "1d")],
  },
];

static OLD: [Project; 2] = [
  Project {
    name: "ferry-times",
    chats: &[
      ("Summer timetable of 2024", None, "3w"),
      ("First try at a map", None, "2mo"),
    ],
  },
  Project {
    name: "notes-site",
    chats: &[("Try another font", None, "7w")],
  },
];

fn draw(ctx: &mut Ctx) -> Element {
  all([sidebars(ctx)])
}

fn sidebars(ctx: &mut Ctx) -> Shown {
  let nothing = ctx.mount::<Nothing>(());
  let mut stands = |id, begins: &dyn Fn(&mut Begins)| {
    let mut props = Begins {
      id,
      projects: &PROJECTS,
      archived: &OLD,
      is_archive: false,
      update: None,
      height: HEIGHT,
    };
    begins(&mut props);
    let height = props.height;
    tall(height, ctx.mount_keyed::<Stands>(id, props))
  };
  let updates = [
    ("There is a newer version", Update::Offered),
    ("It is on its way", Update::Downloading),
    ("It waits until nobody works any more", Update::WhenDone),
    ("It could not be installed", Update::NotInstalled),
  ];
  let shown = component("sidebar::Sidebar")
    .on(Shade::Frame)
    .state("Chats, with the filter and the plus", stands("sidebar-chats", &|_| {}))
    .state(
      "Those that are archived",
      stands("sidebar-archive", &|begins| begins.is_archive = true),
    )
    .state(
      "Little room and long names",
      stands("sidebar-low", &|begins| {
        begins.projects = &LONG;
        begins.height = LOW;
      }),
    )
    .state(
      "None is archived",
      stands("sidebar-none", &|begins| {
        begins.archived = &[];
        begins.is_archive = true;
        begins.height = LOW;
      }),
    )
    .state(
      "No projects yet",
      stands("sidebar-first", &|begins| {
        begins.projects = &[];
        begins.height = LOW;
      }),
    )
    .state("Nothing runs yet that knows of a chat", tall(LOW, nothing));
  updates.into_iter().fold(shown, |shown, (word, update)| {
    let id = match update {
      Update::Offered => "sidebar-offered",
      Update::Downloading => "sidebar-downloading",
      Update::WhenDone => "sidebar-when-done",
      Update::NotInstalled => "sidebar-not-installed",
    };
    let sidebar = stands(id, &|begins| {
      begins.projects = &PROJECTS[1..];
      begins.update = Some(update);
      begins.height = LOW;
    });
    shown.state(word, sidebar)
  })
}

fn tall(height: f32, sidebar: impl Into<Element>) -> Column {
  Column::new().size(WIDTH, height).child(sidebar)
}

struct Nothing {
  filter: Handle,
}

impl Component for Nothing {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      filter: Handle::new(ctx),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Sidebar {
      id: "sidebar-nothing".into(),
      shows: Shows::NothingKnown,
      is_new_chat: false,
      new_chat: ElementRef::new(),
      filter: self.filter.clone(),
      adds: None,
      is_adding: false,
      refused: None,
      update: None,
      rows: Vec::new(),
      on_press: Arc::new(|_| {}),
    }
  }
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  projects: &'static [Project],
  archived: &'static [Project],
  is_archive: bool,
  update: Option<Update>,
  height: f32,
}

struct Stands {
  filter: Handle,
  is_archive: Signal<bool>,
  is_adding: Signal<bool>,
  has_another: Signal<bool>,
  is_refused: Signal<bool>,
  open: Signal<Option<&'static str>>,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl Component for Stands {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Begins>().clone();
    let is_archive = ctx.signal(begins.is_archive);
    let (is_adding, has_another, is_refused) = (ctx.signal(false), ctx.signal(false), ctx.signal(false));
    let open = ctx.signal(begins.projects.first().map(|project| project.chats[0].0));
    let taken = {
      let (is_adding, has_another, is_refused) = (is_adding.clone(), has_another.clone(), is_refused.clone());
      ctx.create_timeout(CHOOSING_TAKES, move || {
        set(&is_adding, false);
        set(&is_refused, has_another.get_untracked());
        set(&has_another, true);
      })
    };
    let on_press: Arc<dyn Fn(Pressed) + Send + Sync> = {
      let (is_archive, is_adding, is_refused) = (is_archive.clone(), is_adding.clone(), is_refused.clone());
      let open = open.clone();
      Arc::new(move |pressed| match pressed {
        Pressed::NewChat => set(&open, None),
        Pressed::BackToChats => set(&is_archive, false),
        Pressed::AddProject => {
          set(&is_adding, true);
          set(&is_refused, false);
          taken.start();
        }
        Pressed::Search | Pressed::Settings | Pressed::Update => {}
      })
    };
    Self {
      filter: Handle::new(ctx),
      is_archive,
      is_adding,
      has_another,
      is_refused,
      open,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Begins {
      id,
      projects,
      archived,
      update,
      ..
    } = ctx.props::<Begins>().clone();
    let is_archive = self.is_archive.get();
    let another = self.has_another.get().then_some(&ANOTHER);
    let shown: Vec<&'static Project> = match is_archive {
      true => archived.iter().collect(),
      false => projects.iter().chain(another).collect(),
    };
    let shows = match shown.is_empty() {
      _ if is_archive => Shows::Archived {
        mark_of_chats: Some(Mark::Needs),
      },
      true => Shows::NoProjects,
      false => Shows::Chats,
    };
    let rows = shown.iter().map(|project| {
      let props = Shelf {
        list: id,
        project,
        is_archive,
        open: self.open.clone(),
      };
      Element::component_keyed::<OfProject>(format!("{}-{is_archive}", project.name), props)
    });
    let chooses = |archive: bool| {
      let is_archive = self.is_archive.clone();
      move || set(&is_archive, archive)
    };
    let filter = menu(&self.filter)
      .width(200.0)
      .item(item("Chats").checked(!is_archive).on_select(chooses(false)))
      .item(
        item("Archived chats")
          .id(format!("{id}-archived"))
          .checked(is_archive)
          .on_select(chooses(true)),
      );
    let sidebar = Sidebar {
      id: id.into(),
      shows,
      is_new_chat: self.open.get().is_none() && !shown.is_empty(),
      new_chat: ElementRef::new(),
      filter: self.filter.clone(),
      adds: None,
      is_adding: self.is_adding.get(),
      refused: self
        .is_refused
        .get()
        .then(|| r"E:\code\harbour-map is a project already.".into()),
      update: update.map(|stands| Line {
        version: "1.1.0".into(),
        stands,
      }),
      rows: rows.collect(),
      on_press: self.on_press.clone(),
    };
    Column::new().size(WIDTH, ALL).child(sidebar).child(filter)
  }
}

#[derive(Clone)]
struct Shelf {
  list: &'static str,
  project: &'static Project,
  is_archive: bool,
  open: Signal<Option<&'static str>>,
}

impl PartialEq for Shelf {
  fn eq(&self, other: &Self) -> bool {
    self.project == other.project && self.is_archive == other.is_archive && self.open.id() == other.open.id()
  }
}

struct OfProject {
  is_folded: Signal<bool>,
  has_all: Signal<bool>,
}

impl Component for OfProject {
  type Props = Shelf;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_folded: ctx.signal(false),
      has_all: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shelf {
      list,
      project,
      is_archive,
      open,
    } = ctx.props::<Shelf>().clone();
    let (is_folded, has_all) = (self.is_folded.get(), self.has_all.get());
    let urgent = project.chats.iter().filter_map(|(_, mark, _)| *mark).min();
    let folds = self.is_folded.clone();
    let mut buttons = vec![button(ctx, "ellipsis", "More").mount(ctx)];
    if !is_archive {
      buttons.push(button(ctx, "square-pen", "New chat").mount(ctx));
    }
    let heading = ProjectRow {
      id: format!("{list}-{}", project.name).into(),
      folder: format!(r"E:\code\{}", project.name),
      differs_in: None,
      name: None,
      elsewhere: None,
      folded: is_folded.then_some((project.chats.len(), urgent)),
      is_selected: is_folded && project.chats.iter().any(|(name, ..)| open.get() == Some(*name)),
      buttons,
      on_click: Arc::new(move || set(&folds, !is_folded)),
    };
    let many = match has_all {
      true => project.chats.len(),
      false => project.chats.len().min(FIRST),
    };
    let chats: Vec<Element> = project.chats[..many]
      .iter()
      .map(|(name, mark, age)| {
        let opens = open.clone();
        ChatRow {
          id: format!("{list}-{name}").into(),
          name: (*name).to_owned(),
          mark: *mark,
          agent: Some("Claude Code".into()),
          next_message: None,
          elsewhere: None,
          age: (*age).to_owned(),
          is_selected: open.get() == Some(*name),
          menu: Some(button(ctx, "ellipsis", "More").mount(ctx)),
          renaming: None,
          on_click: Arc::new(move || set(&opens, Some(*name))),
          on_menu: Arc::new(|_| {}),
        }
        .into()
      })
      .collect();
    let hidden = project.chats.len() - many;
    let more = (hidden > 0).then(|| {
      let opens = self.has_all.clone();
      sidebar_link("chevron-down", "Show more")
        .detail(hidden.to_string())
        .id(format!("{list}-{}-more", project.name))
        .on_click(move |_| set(&opens, true))
    });
    let inside = Column::new().width(ALL).with_children(chats).with_children(more);
    Column::new()
      .width(ALL)
      .child(heading)
      .child(unfolds("unfolds", (!is_folded).then(|| inside.into())))
  }
}
