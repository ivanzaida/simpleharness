use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::theme::MotionDuration;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::keys::{Listening, on_page};
use simpleharness_ui::menu::{Handle, WIDTH, item, menu};

use super::sight::{Panel, Sight};
use super::{Heard, Opens, Pages, Place, Said};

const SECOND: f32 = 160.0;
const WAYS: [&str; 3] = ["button", "pointer", "second"];

struct Menus {
  handle: Handle,
  second: Handle,
  heard: Heard,
  _hears: Listening,
}

impl Component for Menus {
  type Props = Said;

  fn create(ctx: &mut Ctx) -> Self {
    let heard = ctx.props::<Said>().0.clone();
    let hears = heard.hears("the page");
    Self {
      handle: Handle::new(ctx),
      second: Handle::new(ctx),
      heard,
      _hears: on_page(ctx, "Ctrl+Enter", move || {
        hears();
        true
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (handle, behind) = (self.handle.clone(), self.heard.hears("behind"));
    let efforts = ["Low", "Medium"].map(|effort| item(effort).id(effort));
    let second = menu(&self.second).id("second").width(SECOND).items(efforts);
    let menu = menu(&self.handle)
      .id("menu")
      .item(item("Rename").id("rename").on_select(self.heard.hears("rename")))
      .items(["Archive", "Share"].map(item))
      .opens(item("Effort").id("effort"), second);
    Column::new()
      .size(600.0, 500.0)
      .padding(40.0)
      .spacing(40.0)
      .on_mouse_click(MouseButton::Right, move |event: MouseEvent| {
        handle.open_at((event.x, event.y));
      })
      .child(self.handle.on(menu_button("Opens")).id("opens").mount(ctx))
      .child(quiet("Behind").id("behind").on_click(move |_| behind()))
      .child(menu)
  }
}

fn menus() -> (Sight, Heard) {
  let heard = Heard::default();
  let said = Said(heard.clone(), 0.0);
  (Sight::of(move |ctx| ctx.mount::<Menus>(said.clone())), heard)
}

fn open(sight: &mut Sight, way: &str) {
  match way {
    "button" => sight.press("opens", MouseButton::Left),
    "pointer" => sight.press_at((300.0, 300.0), MouseButton::Right),
    _ => {
      sight.press("opens", MouseButton::Left);
      sight.rest();
      sight.press("effort", MouseButton::Left);
    }
  }
}

fn whole(width: f32) -> Panel {
  Panel {
    width,
    seen: 1.0,
    scale: 1.0,
  }
}

#[test]
fn menus_fade_in_as_they_grow_and_fade_out_sooner() {
  for way in WAYS {
    let (mut sight, _) = menus();
    let (base, fast) = (sight.lasts(MotionDuration::Base), sight.lasts(MotionDuration::Fast));
    assert!(fast < base);
    open(&mut sight, way);
    let (id, width) = if way == "second" {
      ("second", SECOND)
    } else {
      ("menu", WIDTH)
    };
    let topmost = |sight: &Sight| sight.panels().into_iter().rfind(|panel| panel.width == width);
    assert!(topmost(&sight).is_none_or(|panel| panel.seen == 0.0), "{way}");
    let mut before = Panel {
      width,
      seen: 0.0,
      scale: 0.97,
    };
    for _ in 0..3 {
      sight.after(base / 4);
      let panel = topmost(&sight).unwrap();
      assert!(before.seen < panel.seen && panel.seen < 1.0, "{way}: {panel:?}");
      assert!(before.scale < panel.scale && panel.scale < 1.0, "{way}: {panel:?}");
      before = panel;
    }
    sight.after(base / 4);
    assert_eq!(topmost(&sight), Some(whole(width)), "{way}");
    if way == "second" {
      assert_eq!(sight.panels()[0], whole(WIDTH), "the one below stands still");
    }

    sight.key("Esc");
    assert!(!sight.is_there(id), "{way}");
    sight.after(fast / 2);
    let panel = topmost(&sight).unwrap();
    assert!(0.0 < panel.seen && panel.seen < 1.0, "{way}: {panel:?}");
    assert_eq!(panel.scale, 1.0, "{way}");
    sight.after(fast / 2);
    assert_eq!(topmost(&sight), None, "{way}");
  }
}

#[test]
fn menus_are_there_and_gone_at_once_with_reduced_motion() {
  for way in WAYS {
    let (mut sight, _) = menus();
    sight.reduce_motion();
    open(&mut sight, way);
    let all = sight.panels();
    assert!(all.iter().all(|panel| *panel == whole(panel.width)), "{way}: {all:?}");
    assert_eq!(all.len(), if way == "second" { 2 } else { 1 }, "{way}");
    sight.key("Esc");
    assert_eq!(sight.panels().len(), all.len() - 1, "{way}");
  }
}

#[test]
fn menus_wait_for_no_movement() {
  let (mut sight, heard) = menus();
  let half = sight.lasts(MotionDuration::Fast) / 2;
  open(&mut sight, "button");
  assert_eq!(sight.focus().as_deref(), Some("rename"));
  sight.key("Enter");
  assert_eq!(heard.take(), ["rename"], "it is chosen from before one sees it");

  open(&mut sight, "button");
  sight.rest();
  sight.key("Esc");
  sight.after(half);
  assert_eq!(sight.panels().len(), 1, "it is still on its way out");
  assert_eq!(sight.focus().as_deref(), Some("opens"));
  sight.key("Ctrl+Enter");
  assert_eq!(heard.take(), ["the page"]);
  sight.press("behind", MouseButton::Left);
  assert_eq!(heard.take(), ["behind"]);

  sight.press("opens", MouseButton::Left);
  assert_eq!(sight.focus().as_deref(), Some("rename"));
  sight.rest();
  assert_eq!(sight.panels(), [whole(WIDTH)], "it is the only one");
  sight.key("Enter");
  assert_eq!(heard.take(), ["rename"]);
}

#[test]
fn menus_opened_again_on_their_way_out_begin_anew() {
  let pages = Pages::new();
  let place = Place {
    left: 40.0,
    top: 40.0,
    fills: Arc::new(pages.fills()),
    behind: Heard::default(),
  };
  let mut sight = Sight::of(move |ctx| ctx.mount::<Opens>(place.clone()));
  let half = sight.lasts(MotionDuration::Fast) / 2;
  let again = |sight: &mut Sight| {
    sight.key("Esc");
    sight.after(half);
    assert_eq!(sight.panels().len(), 1);
    sight.key("Enter");
    sight.after(Duration::ZERO);
    assert_eq!(sight.focus().as_deref(), Some("find"));
    assert_eq!(sight.value("find"), "");
    assert!(sight.is_there("Fable 5.2"));
  };
  sight.press("opens", MouseButton::Left);
  sight.rest();
  sight.write("5.6");
  assert!(!sight.is_there("Fable 5.2"));
  again(&mut sight);

  sight.press("Codex", MouseButton::Left);
  sight.rest();
  assert!(!sight.is_there("find"));
  assert_eq!(sight.panels(), [whole(WIDTH)], "another page is no other menu");
  again(&mut sight);
}
