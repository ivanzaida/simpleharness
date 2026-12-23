use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::thread;

use lurq::app::App;
use lurq::app::theme::{IconSvg, IconTint};
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::images::{ImageSizeCap, ImageSource, decode_image};
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::symbol;
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::screen::{self, Backstage};
use simpleharness_ui::theme;
use simpleharness_ui::window::Around;

use crate::support::Screen;

const WHITE: [u8; 3] = [0xFF; 3];
const BLACK: [u8; 3] = [0; 3];

#[test]
fn look_is_changed_by_the_window_itself() {
  let mut screen = Screen::of((300, 200), |_| Column::new().into());
  assert!(!screen.is_light());
  let theme = screen.theme.clone();
  thread::spawn(move || theme.set(Theme::Light)).join().unwrap();
  assert!(
    !screen.is_light(),
    "nobody else changes what the window may be drawing with"
  );
  screen.turn();
  assert!(screen.is_light());
}

const SIDE: usize = 260;
const ROOM: usize = 10;

struct Dot {
  x: usize,
  y: usize,
  colour: [u8; 3],
  is_solid: bool,
}

fn painted(logo: &IconSvg) -> Vec<Dot> {
  let file = ImageSource::Bytes(Arc::from(logo.source().as_bytes()));
  let picture = decode_image(&file, Some(ImageSizeCap::new(SIDE as u32, SIDE as u32))).unwrap();
  assert_eq!((picture.width(), picture.height()), (SIDE as u32, SIDE as u32));
  let dots = picture.data().chunks_exact(4).enumerate();
  let visible = dots.filter(|(_, dot)| dot[3] > 0);
  visible
    .map(|(at, dot)| Dot {
      x: at % SIDE,
      y: at / SIDE,
      colour: [dot[0], dot[1], dot[2]],
      is_solid: dot[3] == 255,
    })
    .collect()
}

fn colours(logo: &IconSvg) -> BTreeSet<[u8; 3]> {
  let dots = painted(logo).into_iter();
  dots.filter(|dot| dot.is_solid).map(|dot| dot.colour).collect()
}

// Of a file that it cannot read lurq draws nothing, and says nothing.
#[test]
fn look_logos_keep_their_colours_and_are_as_large_as_other_symbols() {
  let mut app = App::new();
  theme::install(&mut app);
  for (theme, codex) in [(Theme::Dark, WHITE), (Theme::Light, BLACK)] {
    theme::show(app.theme(), theme);
    for (name, colour) in [
      ("claude", [0xD9, 0x77, 0x57]),
      ("codex", codex),
      ("deepseek", [0x4D, 0x6B, 0xFE]),
    ] {
      let logo = app.theme().icon_svg(name);
      let logo = logo.unwrap_or_else(|| panic!("{name} is no logo"));
      assert_eq!(logo.tint(), IconTint::None, "{name}");
      assert!(logo.data().is_some(), "{name} is not read as an SVG");
      assert_eq!(colours(&logo), BTreeSet::from([colour]), "{name}, {theme:?}");
      let dots = painted(&logo);
      let across = (dots.iter().map(|dot| dot.x).min(), dots.iter().map(|dot| dot.x).max());
      let (first, last) = (ROOM, SIDE - ROOM - 1);
      assert_eq!(across, (Some(first), Some(last)), "{name}");
      let is_inside = dots.iter().all(|dot| (first..=last).contains(&dot.y));
      assert!(is_inside, "{name} is higher than it is wide");
    }
  }
}

#[test]
fn look_codex_is_white_in_the_dark_and_black_in_the_light() {
  for (begins, other) in [(Theme::Dark, Theme::Light), (Theme::Light, Theme::Dark)] {
    let (theme, drawn) = (Signal::new(begins), Arc::new(Mutex::new(None)));
    let backstage = Arc::new(Backstage::new());
    let dialogs = Dialogs::<Own>::default();
    let around = Around {
      clock: backstage.clock.clone(),
      keys: Keys::new(dialogs.clone(), Signal::new(true)),
      dialogs,
      theme: Memo::new({
        let theme = theme.clone();
        move || theme.get()
      }),
    };
    let mut screen = screen::Screen::new(&backstage, (300, 200));
    let draws = drawn.clone();
    screen.show_part(
      around,
      |_| {},
      move |ctx| {
        *draws.lock().unwrap() = ctx.app_ref().theme().icon_svg("codex");
        symbol("codex").into()
      },
    );
    let is_right = |shown: Theme, when: &str| {
      let expected = match shown {
        Theme::Dark => WHITE,
        Theme::Light => BLACK,
      };
      let logo = drawn.lock().unwrap().clone().unwrap();
      assert_eq!(colours(&logo), BTreeSet::from([expected]), "{when}, {shown:?}");
    };
    is_right(begins, "at first");
    for shown in [other, begins] {
      theme.set(shown);
      screen.turn();
      is_right(shown, "after a change");
    }
  }
}
