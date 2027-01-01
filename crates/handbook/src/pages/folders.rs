use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::folders::{Places, Subfolder};
use simpleharness_ui::folders::{Folders, Opened, WIDTH};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::pages::Page;
use crate::show::{all, component, note};

pub const PAGE: Page = Page::of("folders", "Folders", draw);

const MANY: usize = 5000;

fn draw(ctx: &mut Ctx) -> Element {
  let mut shows = |id, of| ctx.mount_keyed::<Shows>(id, Begins { id, of });
  all([component("folders::Folders")
    .within(WIDTH, "One is chosen", shows("folders-some", Of::Some))
    .within(WIDTH, "A new one gets its name", shows("folders-new", Of::New))
    .within(WIDTH, "More than are shown, on a Mac", shows("folders-many", Of::Many))
    .within(WIDTH, "Long names, and a link", shows("folders-long", Of::Long))
    .within(WIDTH, "There are none", shows("folders-none", Of::None))
    .within(WIDTH, "It cannot be opened", shows("folders-trouble", Of::Trouble))
    .within(WIDTH, "Nothing is known yet", shows("folders-opening", Of::Opening))])
}

#[derive(Clone, Copy, PartialEq)]
enum Of {
  Some,
  New,
  Many,
  Long,
  None,
  Trouble,
  Opening,
}

fn folder(name: &str, has_git: bool, is_project: bool) -> Subfolder {
  Subfolder {
    name: name.to_owned(),
    has_git,
    is_project,
    is_link: false,
  }
}

fn some() -> Vec<Subfolder> {
  vec![
    folder("backup-scripts", true, false),
    folder("ferry-times", true, true),
    folder("harbour-cams", true, false),
    folder("home-server", true, false),
    folder("notes-site", true, false),
    folder("photo-sorter", true, false),
    folder("timetable-data", false, false),
    folder("weather-station", true, false),
  ]
}

impl Of {
  fn opened(self) -> Option<Opened> {
    let all = match self {
      Self::Opening => return None,
      Self::Some | Self::New => some(),
      Self::Many => (1..=MANY)
        .map(|at| folder(&format!("tide-{at:04}"), at % 3 == 0, false))
        .collect(),
      Self::Long => vec![
        folder(
          "timetables-of-the-harbour-office-and-of-its-northern-branch-in-winter-and-in-summer",
          true,
          true,
        ),
        folder("מפת-הנמל", false, false),
        Subfolder {
          is_link: true,
          ..folder("shared-maps", false, false)
        },
      ],
      Self::None | Self::Trouble => Vec::new(),
    };
    let on_a_mac = Places {
      home: Some("/Users/kim".into()),
      own: vec!["/Users/kim/Desktop".into(), "/Users/kim/Documents".into()],
      drives: vec!["/".into(), "/Volumes/Backup".into()],
    };
    let on_windows = Places {
      home: Some(r"C:\Users\kim".into()),
      own: vec![r"C:\Users\kim\Desktop".into(), r"C:\Users\kim\Documents".into()],
      drives: vec![r"C:\".into(), r"D:\".into()],
    };
    let (path, above, places) = match self {
      Self::Many => ("/Users/kim/Documents/tides", "/Users/kim/Documents", on_a_mac),
      Self::Trouble => (r"D:\backup", r"D:\", on_windows),
      _ => (r"D:\code", r"D:\", on_windows),
    };
    Some(Opened {
      path: path.to_owned(),
      above: Some(above.to_owned()),
      places,
      all: Arc::new(all),
      left_out: if self == Self::Many { 1200 } else { 0 },
      trouble: (self == Self::Trouble).then(|| r"Windows doesn't let kim open D:\backup: Access is denied.".into()),
    })
  }
}

#[derive(Clone, Copy, PartialEq)]
struct Begins {
  id: &'static str,
  of: Of,
}

struct Shows {
  /// As with [`from_the_start`](crate::show::from_the_start).
  is_made: Signal<bool>,
  folders: Folders,
  opened: Signal<String>,
}

impl Component for Shows {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let Begins { id, of } = *ctx.props::<Begins>();
    let shown = of.opened().map(Arc::new);
    let path = shown.as_ref().map(|opened| opened.path.clone());
    let chosen = match of {
      Of::Some => Some("home-server".into()),
      Of::Many => Some("tide-2500".into()),
      _ => None,
    };
    let opened = Signal::new(String::new());
    let says = opened.clone();
    let is_made = ctx.signal(false);
    let makes = is_made.clone();
    ctx.create_timeout(Duration::ZERO, move || set(&makes, true)).start();
    Self {
      is_made,
      folders: Folders {
        id: id.into(),
        path: Signal::new(path.unwrap_or_default()),
        opened: Signal::new(shown),
        is_opening: Signal::new(of == Of::Opening),
        chosen: Signal::new(chosen),
        is_making: Signal::new(of == Of::New),
        new_name: Signal::new(if of == Of::New { "tide-alerts" } else { "" }.to_owned()),
        on_open: Arc::new(move |path: &str| set(&says, format!("Opens {path}"))),
      },
      opened,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let opened = self.opened.get();
    Column::new()
      .width(Dimension::Pct(100.0))
      .spacing(Space::Sm)
      .inert(!self.is_made.get())
      .child(self.folders.clone())
      .with_children((!opened.is_empty()).then(|| note(&opened)))
  }
}
