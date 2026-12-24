use std::sync::Mutex;

use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_ui::agent_menu::{accounts, accounts_on_top};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::menu::{Handle, Menu, item};
use simpleharness_ui::screen::{now, time, zone};
use simpleharness_ui::theme::Shade;
use simpleharness_ui::under_box::{Opens, SettingsRow};
use simpleharness_ui::usage::Allowance;

use super::{WEEK, balance, dollars, extra, limit, money, says};
use crate::controls::both;
use crate::support::Screen;
use crate::words::english;

const RIGHT_TO_LEFT: &str = "\u{202e}חשבון של המשרד בנמל הצפוני שמשלם על הכול";
const LONG_PROJECT: &str = "harbour-office-winter-timetable-import-and-everything-that-belongs-to-it";

fn names() -> [String; 3] {
  ["Work".into(), "Harbour office ".repeat(14), RIGHT_TO_LEFT.into()]
}

fn said() -> Vec<String> {
  let words = english();
  let of = |allowance: Allowance| words.used_or_left(&allowance).to_string();
  let back = |at| words.back(time(at), now(), &zone()).to_string();
  vec![
    of(Allowance::Limit(limit(WEEK, 100))),
    of(extra(320, 2000)),
    of(balance(money(-1_234_560_000, "CNY"))),
    of(balance(dollars(1_204_550))),
    back("2026-03-12 16:00"),
    back("2026-03-18 01:00"),
  ]
}

#[track_caller]
fn is_whole_in(screen: &mut Screen, id: &str, part: &str) {
  let room = screen.bounds(id);
  let quads = screen.painted();
  let is_it = |quad: &&Quad| matches!(&quad.content, QuadContent::Text { text, .. } if text.ends_with(part));
  let quad = quads
    .iter()
    .find(is_it)
    .unwrap_or_else(|| panic!("{part} is not there"));
  let (ends, room_ends) = (quad.x + quad.width, room.x + room.width);
  assert!(
    quad.x >= room.x && ends <= room_ends + 0.5,
    "{part} goes from {} to {ends} of {} to {room_ends}",
    quad.x,
    room.x
  );
}

#[test]
fn usage_in_a_menu_is_never_cut() {
  let under = |handle: &Handle| accounts(handle, Opens::Below);
  for makes in [under as fn(&Handle) -> Menu, accounts_on_top] {
    for name in names() {
      for says in said() {
        let own = (name.clone(), says.clone());
        let kept: Mutex<Option<Handle>> = Mutex::default();
        let mut screen = Screen::of((900, 400), move |ctx| {
          let handle = kept.lock().unwrap().get_or_insert_with(|| Handle::new(ctx)).clone();
          let line = item(&own.0).id("account").detail(&own.1).checked(true);
          let menu = makes(&handle).id("menu").item(line);
          let button = handle.on(quiet("Opens it")).id("button").mount(ctx);
          let across = Row::new().padding_start(400.0);
          across.child(button).child(menu).into()
        });
        screen.reduce_motion();
        screen.click("button");
        screen.settle();
        is_whole_in(&mut screen, "account", &says);
        assert_eq!(screen.sticks_out_of("menu"), [""; 0], "{name}: {says}");
      }
    }
  }
}

fn under_the_box(ctx: &mut Ctx, project: &str, name: &str, says: &str) -> Element {
  SettingsRow {
    id: "row".into(),
    project: project.into(),
    project_menu: None,
    account: Some(name.into()),
    account_trouble: Some(says.into()),
    account_menu: Some(Handle::new(ctx)),
    mode: Mode::Write,
    mode_menu: None,
    tools_on: 45,
    tools_menu: None,
  }
  .into()
}

#[test]
fn usage_under_the_box_is_orange_and_never_cut() {
  let of = |theme| names().map(|name| (theme, name));
  for (theme, name) in both().into_iter().flat_map(of) {
    for (said, width) in said()
      .into_iter()
      .flat_map(|said| [400, 508, 656].map(|width| (said.clone(), width)))
    {
      for project in ["ferry-times", LONG_PROJECT] {
        let own = (name.clone(), said.clone());
        let mut screen = Screen::in_theme(theme, (width, 100), move |ctx| {
          under_the_box(ctx, project, &own.0, &own.1)
        });
        screen.settle();
        assert!(says(&screen, "row-account").ends_with(&format!("· {said}")));
        is_whole_in(&mut screen, "row-account", &said);
        let what = format!("{project}, {name}: {said} at {width}");
        assert_eq!(screen.sticks_out_of("row"), [""; 0], "{what}");
        let color = screen.painted().iter().find_map(|quad| match &quad.content {
          QuadContent::Text { text, style, .. } if text.ends_with(&said) => Some(style.color),
          _ => None,
        });
        assert_eq!(color, Some(Shade::Attention.value(theme)), "{what}");
      }
    }
  }
}
