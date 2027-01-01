use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use lurq::app::theme::ShadowStyle;
use lurq::components::{Column, Row, Text};
use lurq::layout::quad::QuadContent;
use simpleharness_handbook::frame::Book;
use simpleharness_handbook::pages::{self, PAGES, Page};
use simpleharness_handbook::show::{all, component, group};
use simpleharness_handbook::start::{LEAST, SIZE};
use simpleharness_ui::screen::{Backstage, Screen};
use simpleharness_ui::theme::{self, Shade, Space};

use crate::support::{handbook, listed, make_light, turn_to};

const TITLE_BAR: f32 = 44.0;
const BELOW: f32 = 8.0;

/// Each page has tests of its own, for all pages in one would say nothing for so long that they are taken for stuck.
macro_rules! of_each_page {
  ($($page:ident)*) => {
    const TESTED: &[&str] = &[$(stringify!($page)),*];

    mod handbook_pages_fit_into_the_window {
      $(#[test]
      fn $page() {
        super::fits(stringify!($page));
      })*
    }

    mod handbook_pages_show_shadows_whole {
      $(#[test]
      fn $page() {
        super::shows_shadows_whole(stringify!($page));
      })*
    }

    mod handbook_pages_have_their_pictures {
      $(#[test]
      fn $page() {
        super::has_pictures(stringify!($page));
      })*
    }

    mod handbook_pages_show_what_can_be_pressed {
      $(#[test]
      fn $page() {
        crate::cursors::show_what_can_be_pressed(stringify!($page));
      })*
    }
  };
}

of_each_page! {
  colours typography spacing symbols motion
  controls
  rows menus time_list agent_menu
  dialogs folders settings accounts servers imports name_value
  code
  replies chat questions proposed_plan pictures message_box send_later waiting woken mail goal file_menu command_menu under_box approval
  details pane worktree browser terminal helper_task marks
  title_bar sidebar settings_sidebar search update
}

fn filled(name: &str) -> Option<&'static Page> {
  listed().find(|page| page.name == name)
}

fn fits(name: &str) {
  let Some(page) = filled(name) else { return };
  for size in [SIZE, (900, 600), LEAST] {
    let mut screen = handbook(size);
    for is_light in [false, true] {
      if is_light {
        make_light(&mut screen);
      }
      turn_to(&mut screen, page.name);
      let shown = screen.text("page");
      assert!(shown.starts_with(page.title), "{name} begins with {shown}");
      for part in ["page", "list"] {
        let out = screen.sticks_out_of(part);
        assert!(out.is_empty(), "{name} at {size:?}, light {is_light}: {out:#?}");
      }
    }
  }
}

#[test]
fn handbook_gives_a_component_the_width_it_is_shown_in() {
  let backstage = Arc::new(Backstage::new());
  let mut screen = Screen::new(&backstage, (900, 600));
  let around = Book::new(backstage.clock.clone()).around;
  screen.show_part(
    around,
    |_| {},
    |_| {
      let narrow = |id: &str| Row::new().id(id).child(Text::new("Short"));
      let shown = component("menu::note")
        .within(280.0, "", narrow("within"))
        .wide("", narrow("wide"))
        .on(Shade::Raised)
        .within(280.0, "", narrow("within-on-a-ground"))
        .wide("", narrow("wide-on-a-ground"));
      shown.into()
    },
  );
  let grounded = 2.0 * Space::Sm.px();
  for (id, width) in [
    ("within", 280.0),
    ("wide", 900.0),
    ("within-on-a-ground", 280.0 - grounded),
    ("wide-on-a-ground", 900.0 - grounded),
  ] {
    assert_eq!(screen.bounds(id).width, width, "{id}");
  }
}

/// Farther out than its blur nobody sees a shadow.
fn whole_and_cut_shadows(screen: &Screen) -> (usize, Vec<String>) {
  let quads = screen.painted();
  let shadows = quads.iter().filter_map(|quad| match &quad.content {
    QuadContent::BoxShadow(shadow) if !shadow.inset => Some((quad, shadow)),
    _ => None,
  });
  let (cut, whole): (Vec<_>, Vec<_>) = shadows.partition(|(quad, shadow)| {
    let reach = shadow.blur + shadow.spread;
    let (left, top) = (quad.x + shadow.offset_x - reach, quad.y + shadow.offset_y - reach);
    let (right, bottom) = (left + quad.width + 2.0 * reach, top + quad.height + 2.0 * reach);
    !(quad.clip.contains(left, top) && quad.clip.contains(right, bottom))
  });
  let cut = cut
    .into_iter()
    .map(|(quad, _)| format!("{:?} in {:?}", (quad.x, quad.y), quad.clip));
  (whole.len(), cut.collect())
}

#[test]
fn handbook_cuts_no_shadow_of_a_component() {
  let backstage = Arc::new(Backstage::new());
  let mut screen = Screen::new(&backstage, (900, 1200));
  let around = Book::new(backstage.clock.clone()).around;
  screen.show_part(
    around,
    |_| {},
    |_| {
      let floats = || Row::new().size(80.0, 40.0).box_shadow(ShadowStyle::Md);
      let shown = || {
        component("menu::note")
          .state("", floats())
          .within(280.0, "", floats())
          .wide("", floats())
          .on(Shade::Raised)
          .state("", floats())
          .within(280.0, "", floats())
          .wide("", floats())
      };
      let page = Column::new().padding(Space::Section);
      page.child(all([shown()])).child(group("", [shown()])).into()
    },
  );
  assert_eq!(whole_and_cut_shadows(&screen), (12, Vec::new()));
}

pub fn as_high_as_its_page(screen: &mut Screen, width: u32) {
  // A long question takes half of the window, so its page grows with it.
  for _ in 0..2 {
    let list = screen.bounds("list").height;
    let whole = screen.bounds("page").height.max(list) + TITLE_BAR + BELOW;
    screen.resize(width, whole.ceil() as u32);
    screen.settle();
  }
}

fn shows_shadows_whole(name: &str) {
  let Some(page) = filled(name) else { return };
  let mut screen = handbook((SIZE.0, 600));
  turn_to(&mut screen, page.name);
  as_high_as_its_page(&mut screen, SIZE.0);
  let (_, cut) = whole_and_cut_shadows(&screen);
  assert!(cut.is_empty(), "{cut:#?}");
}

/// Of a higher window no picture can be taken, so of a longer page it has only the beginning.
const HIGHEST: u32 = 8192;

fn has_pictures(name: &str) {
  let Some(page) = filled(name) else { return };
  for (width, picture) in [(SIZE.0, "handbook"), (LEAST.0, "handbook-narrow")] {
    let mut screen = handbook((width, 600));
    turn_to(&mut screen, page.name);
    as_high_as_its_page(&mut screen, width);
    if screen.bounds("page").height > HIGHEST as f32 {
      screen.resize(width, HIGHEST);
      screen.settle();
    }
    screen.picture(&format!("{picture}-{name}"));
  }
}

#[test]
fn handbook_lists_what_there_is() {
  let screen = handbook((1200, 900));
  let expected: Vec<String> = listed().map(|page| format!("page-{}", page.name)).collect();
  assert_eq!(screen.ids("page-"), expected);
  let shown = screen.text("list");
  for (heading, pages) in &PAGES {
    let is_filled = pages.iter().any(|page| !page.is_empty());
    let is_shown = pages::filled().any(|(shown, _)| shown == *heading);
    assert_eq!(is_shown, is_filled, "{heading}");
    assert!(!is_filled || shown.contains(heading), "{heading} is not in {shown}");
  }
}

#[test]
fn handbook_shows_every_colour_and_symbol() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "colours");
  let shown = screen.text("page");
  let words: BTreeSet<&str> = shown.split_whitespace().collect();
  for shade in Shade::ALL {
    assert!(words.contains(&*format!("Shade::{shade:?}")), "{shade:?}");
  }
  turn_to(&mut screen, "symbols");
  let shown = screen.text("page");
  let words: BTreeSet<&str> = shown.split_whitespace().collect();
  for name in theme::symbols() {
    assert!(words.contains(name), "{name}");
  }
}

#[test]
fn handbook_names_every_page_once() {
  let named: Vec<&str> = PAGES
    .iter()
    .flat_map(|(_, pages)| pages.iter())
    .map(|page| page.name)
    .collect();
  assert_eq!(TESTED, named);
  let once: BTreeSet<&str> = named.iter().copied().collect();
  assert_eq!(named.len(), once.len(), "{named:?}");
  let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages");
  let files: Vec<String> = fs::read_dir(folder)
    .unwrap()
    .map(|file| file.unwrap().path().file_stem().unwrap().to_str().unwrap().to_owned())
    .collect();
  let files: BTreeSet<&str> = files.iter().map(String::as_str).collect();
  assert_eq!(files, once);
}
