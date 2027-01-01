use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::ui::ButtonSize;
use simpleharness_link::settings::Theme;
use simpleharness_ui::code::Stands;
use simpleharness_ui::controls::{Rename, field, icon_button, input, menu_button, quiet};
use simpleharness_ui::dialog::{choice, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice::failed;
use simpleharness_ui::output::{Output, Printed};
use simpleharness_ui::page::{setting, settings};
use simpleharness_ui::question::{Answer, answers};
use simpleharness_ui::rows::{ChatRow, Entry, card, row, sidebar_link};
use simpleharness_ui::theme::{Radius, Shade, Type};

use crate::support::Screen;

pub const THEMES: [Theme; 2] = [Theme::Dark, Theme::Light];
const SOME: &str = "Reads in the workspace. Asks before anything else.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Symbol {
  pub left: f32,
  pub top: f32,
  pub size: f32,
  pub color: Color,
  pub opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
  pub color: Color,
  pub corner: f32,
}

fn page(draws: impl Fn(&mut Ctx) -> Vec<Element> + Send + Sync + 'static) -> Screen {
  Screen::of((700, 1200), move |ctx| {
    Column::new()
      .width(400.0)
      .align_items(Alignment::Stretch)
      .with_children(draws(ctx))
      .into()
  })
}

#[track_caller]
pub fn inside(screen: &mut Screen, id: &str) -> Vec<Quad> {
  let bounds = screen.bounds(id);
  let is_in = |quad: &Quad| {
    let (x, y) = (quad.x + quad.width / 2.0, quad.y + quad.height / 2.0);
    (bounds.x..=bounds.x + bounds.width).contains(&x) && (bounds.y..=bounds.y + bounds.height).contains(&y)
  };
  let mut quads = screen.painted();
  quads.retain(is_in);
  for quad in &mut quads {
    quad.x -= bounds.x;
    quad.y -= bounds.y;
  }
  quads
}

/// They are letters of a font of their own, in the part of Unicode that is for no language.
fn is_symbol(text: &str) -> bool {
  text.chars().all(|letter| ('\u{E000}'..='\u{F8FF}').contains(&letter))
}

/// Without the logos, which are pictures.
#[track_caller]
pub fn symbols(screen: &mut Screen, id: &str) -> Vec<Symbol> {
  let mut symbols: Vec<Symbol> = inside(screen, id)
    .iter()
    .filter_map(|quad| match &quad.content {
      QuadContent::Text { text, style, .. } if is_symbol(text) => Some(Symbol {
        left: quad.x,
        top: quad.y,
        size: style.font_size,
        color: style.color,
        opacity: quad.opacity,
      }),
      _ => None,
    })
    .collect();
  symbols.sort_by(|one, other| one.left.total_cmp(&other.left));
  symbols
}

#[track_caller]
pub fn ground(screen: &mut Screen, id: &str) -> Option<Ground> {
  let bounds = screen.bounds(id);
  let quads = inside(screen, id).into_iter().rev();
  let mut topmost_first = quads.filter_map(|quad| match quad.content {
    QuadContent::Rect { color, .. } if (quad.width, quad.height) == (bounds.width, bounds.height) => {
      let corner = quad.border_radius.map_or(0.0, |corner| corner.top_left);
      (color.a() > 0).then_some(Ground { color, corner })
    }
    _ => None,
  });
  topmost_first.next()
}

#[track_caller]
fn letters(screen: &mut Screen, id: &str) -> (f32, f32) {
  let words = |quad: &Quad| match &quad.content {
    QuadContent::Text { text, .. } => !is_symbol(text),
    QuadContent::RichText { .. } | QuadContent::DecoratedInput { .. } => true,
    _ => false,
  };
  let quads = inside(screen, id);
  let first = quads.iter().find(|quad| words(quad)).unwrap();
  (first.x, first.y + first.height / 2.0)
}

fn high(screen: &mut Screen, id: &str) -> f32 {
  screen.bounds(id).height
}

#[test]
fn drawn_every_line_of_text_is_whole_pixels_high() {
  let mut screen = page(|_| {
    let texts = Type::ALL.into_iter().enumerate().flat_map(|(at, of)| {
      [
        Text::new("Ag").variant(of).id(format!("one-{at}")).into(),
        Text::new("Ag\nAg\nAg")
          .variant(of.wrapped())
          .id(format!("three-{at}"))
          .into(),
      ]
    });
    texts.collect()
  });
  for (at, of) in Type::ALL.into_iter().enumerate() {
    let (one, wrapped) = match (of, of.size()) {
      (Type::Code, _) => (16.0, 18.0),
      (_, 10.0) => (12.0, 15.0),
      (_, 12.0) => (15.0, 18.0),
      (_, 13.0) => (16.0, 20.0),
      (_, 14.0) => (17.0, 21.0),
      (_, 16.0) => (19.0, 24.0),
      (_, 22.0) => (27.0, 33.0),
      (_, size) => panic!("nobody has drawn a text of {size}"),
    };
    assert_eq!(high(&mut screen, &format!("one-{at}")), one, "{of:?}");
    assert_eq!(high(&mut screen, &format!("three-{at}")), 3.0 * wrapped, "{of:?}");
  }
}

#[test]
fn drawn_what_holds_a_text_is_as_high_as_drawn() {
  let mut screen = page(|ctx| {
    let text = Signal::new("https://a.example".to_owned());
    let answer = |said: &str| Answer {
      question: "Which cases should the tests cover?".to_owned(),
      said: Some(said.to_owned()),
    };
    let answered = ["One blank line", "Only spaces\nand tabs", "All"].map(answer);
    let again = [quiet("Try again")];
    vec![
      Row::new().child(quiet("Reconnect").id("button")).into(),
      field("Address", input("Address", &text).id("field")).into(),
      Column::new()
        .id("notice")
        .child(failed(ctx, "DeepSeek does not accept the key.", again))
        .into(),
      Column::new()
        .id("answers")
        .child(answers(&Words::of(ctx), &answered))
        .into(),
    ]
  });
  for (id, drawn) in [("button", 32.0), ("field", 36.0), ("notice", 44.0), ("answers", 186.0)] {
    assert_eq!(high(&mut screen, id), drawn, "{id}");
  }
}

#[test]
fn drawn_settings_fill_their_card_and_a_line_parts_them() {
  let mut screen = page(|_| {
    let same = || menu_button("Same as General");
    vec![
      settings([
        setting("Theme", "", same()).id("first"),
        setting("Mode", "Now Workspace write", same()).id("second"),
        setting("Mode", "Now Workspace write", same()).id("third"),
      ])
      .id("settings")
      .into(),
      card().id("card").child(row("csv.rs").id("row")).into(),
    ]
  });
  let whole = screen.bounds("settings");
  let first = screen.bounds("first");
  assert_eq!((first.x, first.y, first.width), (whole.x, whole.y, whole.width));
  assert_eq!(whole.height, 56.0 + 63.0 + 63.0);
  assert_eq!(letters(&mut screen, "first").0, 16.0);
  let lines: Vec<_> = inside(&mut screen, "settings")
    .iter()
    .filter_map(|quad| Some((quad.y, quad.border?.top?, quad.border?.bottom)))
    .map(|(top, line, below)| (top, line.width, line.color, below))
    .collect();
  let line = Shade::Line.value(Theme::Dark);
  assert_eq!(lines, [(56.0, 1.0, line, None), (119.0, 1.0, line, None)]);

  let (card, row) = (screen.bounds("card"), screen.bounds("row"));
  assert_eq!((row.x - card.x, row.y - card.y, card.height), (4.0, 4.0, 36.0));
}

#[test]
fn drawn_what_a_dialog_says_is_quiet() {
  let mut screen = page(|_| vec![says(&SOME.repeat(2)).id("says").into()]);
  assert_eq!(high(&mut screen, "says"), 40.0);
  let quads = inside(&mut screen, "says");
  let styles: Vec<_> = quads
    .iter()
    .filter_map(|quad| match &quad.content {
      QuadContent::Text { style, .. } => Some((style.font_size, style.color)),
      _ => None,
    })
    .collect();
  assert_eq!(styles, [(13.0, Shade::Soft.value(Theme::Dark))]);
}

fn chat(id: &str, is_selected: bool, renaming: Option<Element>) -> ChatRow {
  ChatRow {
    id: id.into(),
    name: "Winter timetable parser".to_owned(),
    mark: None,
    agent: None,
    next_message: None,
    elsewhere: None,
    age: String::new(),
    is_selected,
    menu: None,
    renaming,
    on_click: Arc::new(|| {}),
    on_menu: Arc::new(|_| {}),
  }
}

#[test]
fn drawn_the_letters_of_a_name_stay_where_they_are_when_it_is_changed() {
  let mut screen = page(|_| {
    let rename = Rename {
      id: "field".into(),
      label: "Name of the chat".into(),
      name: "Winter timetable parser".into(),
      width: 220.0,
      refused: None,
      beside: false,
      save: Arc::new(|_| {}),
      cancel: Arc::new(|| {}),
    };
    let named = |id: &str, chat: ChatRow| Column::new().id(id).child(chat).into();
    vec![
      named("before", chat("chat", false, None)),
      named("changing", chat("renaming", false, Some(rename.into()))),
    ]
  });
  let (row, field) = (screen.bounds("changing"), screen.bounds("field"));
  assert_eq!((row.height, field.y - row.y, field.height), (32.0, 4.0, 24.0));
  assert_eq!(letters(&mut screen, "before"), letters(&mut screen, "changing"));
}

#[test]
fn drawn_a_copy_button_stands_beside_the_heading() {
  let mut screen = page(|_| {
    let of = |id: &str, stands| {
      let output = Output {
        id: id.into(),
        label: "Sent".into(),
        heading: Some("Sent".into()),
        printed: Signal::new(Printed {
          pieces: vec!["{}".into()],
          is_there: true,
          is_over: true,
          ..Printed::default()
        }),
        stands,
      };
      Column::new().id(format!("{id}-box")).height(120.0).child(output).into()
    };
    vec![of("chat", Stands::InChat), of("pane", Stands::InPane)]
  });
  screen.settle();
  for (id, beside) in [("chat", 12.0), ("pane", 16.0)] {
    let whole = format!("{id}-box");
    let (left, middle) = letters(&mut screen, &whole);
    assert_eq!((left, middle), (beside, 15.5), "{id}");
    let copies = symbols(&mut screen, &whole)[0];
    assert_eq!(copies.size, 14.0, "{id}");
    assert_eq!(copies.top + 7.0, middle, "{id}");
    assert_eq!(400.0 - copies.left - 14.0, beside, "{id}");
    assert_eq!(copies.color, Shade::Soft.value(Theme::Dark), "{id}");
    let button = screen.bounds(&format!("{id}-copy"));
    assert_eq!((button.width, button.height), (24.0, 24.0), "{id}");
  }
}

#[test]
fn drawn_a_row_under_the_pointer_is_weaker_than_the_chosen_one() {
  let mut screen = page(|_| {
    let both = |id: &str, row: fn() -> Entry| {
      let pressed = |entry: Entry| entry.on_click(|_| {});
      let chosen = pressed(row()).selected(true).id(format!("{id}-chosen"));
      [pressed(row()).id(id).into(), chosen.into()]
    };
    let chats = [chat("chat", false, None).into(), chat("chat-chosen", true, None).into()];
    let on_card = card().child(row("csv.rs").on_click(|_| {}).id("card"));
    let folder = card().child(row("src").tall().on_click(|_| {}).id("folder"));
    [
      both("pane", || row("csv.rs").in_pane()),
      both("link", || sidebar_link("plug", "MCP servers")),
      chats,
      [on_card.into(), folder.into()],
    ]
    .into_iter()
    .flatten()
    .collect()
  });
  for theme in THEMES {
    screen.theme.set(theme);
    screen.turn();
    let raised = Shade::Raised.value(theme);
    for (id, height, pointed) in [
      ("pane", 36.0, raised.with_alpha(0x80)),
      ("link", 32.0, Shade::Panel.value(theme)),
      ("chat", 32.0, Shade::Panel.value(theme)),
    ] {
      let chosen = format!("{id}-chosen");
      let corner = Radius::Lg.px();
      let of_chosen = Some(Ground { color: raised, corner });
      assert_eq!((high(&mut screen, id), ground(&mut screen, id)), (height, None), "{id}");
      assert_eq!(ground(&mut screen, &chosen), of_chosen, "{id}");
      screen.hover(id);
      screen.settle();
      let of_pointed = Some(Ground { color: pointed, corner });
      assert_eq!(ground(&mut screen, id), of_pointed, "{id}, {theme:?}");
      screen.hover(&chosen);
      screen.settle();
      assert_eq!(ground(&mut screen, &chosen), of_chosen, "{id}, {theme:?}");
    }
    for (id, corner) in [("card", Radius::Md), ("folder", Radius::Lg)] {
      screen.hover(id);
      screen.settle();
      let on_card = Ground {
        color: Shade::Raised2.value(theme),
        corner: corner.px(),
      };
      assert_eq!(ground(&mut screen, id), Some(on_card), "{id}, {theme:?}");
    }
    screen.leave();
    screen.settle();
  }
}

#[test]
fn drawn_a_button_in_a_row_keeps_its_ground_under_the_pointer() {
  let mut screen = page(|_| {
    let task = |id: &str| {
      let stop = quiet("Stop").size(ButtonSize::Sm).id(format!("stop-{id}"));
      row("cargo run").in_pane().on_click(|_| {}).control(stop).id(id)
    };
    vec![task("pane").into(), task("chosen").selected(true).into()]
  });
  for theme in THEMES {
    screen.theme.set(theme);
    for id in ["pane", "chosen"] {
      screen.hover(id);
      screen.settle();
      let of_row = ground(&mut screen, id).unwrap().color;
      let button = ground(&mut screen, &format!("stop-{id}")).unwrap().color;
      let seen_through = f32::from(of_row.a()) / 255.0;
      let below = f32::from(Shade::Panel.value(theme).r());
      let row = f32::from(of_row.r()) * seen_through + below * (1.0 - seen_through);
      let differs = (f32::from(button.r()) - row).abs();
      assert!(button.a() == 255 && differs >= 10.0, "{differs}, {id}, {theme:?}");
    }
  }
}

#[test]
fn drawn_a_choice_on_a_card_has_its_tick_at_the_top() {
  let mut screen = page(|_| {
    let mode = |id: &str, is_chosen| choice(id, "eye", "Workspace read", SOME, is_chosen, || {});
    vec![card().child(mode("chosen", true)).child(mode("other", false)).into()]
  });
  let row = screen.bounds("chosen");
  assert_eq!(row.height, 56.0);
  let tick = *symbols(&mut screen, "chosen").last().unwrap();
  assert_eq!(
    (tick.top, row.width - tick.left - tick.size, tick.size),
    (8.0, 8.0, 14.0)
  );
  for theme in THEMES {
    screen.theme.set(theme);
    screen.hover("other");
    screen.settle();
    let pointed = Ground {
      color: Shade::Raised2.value(theme),
      corner: Radius::Md.px(),
    };
    assert_eq!(ground(&mut screen, "other"), Some(pointed), "{theme:?}");
  }
}

#[test]
fn drawn_the_cross_of_a_row_ends_where_the_rows_end() {
  let mut screen = page(|ctx| {
    let remove = icon_button("x", "Remove").id("remove");
    let folder = row(r"E:\code\ferry-data").symbol("folder").tall().cross(ctx, remove);
    vec![folder.id("folder").into(), row("csv.rs").opens().id("other").into()]
  });
  let cross = *symbols(&mut screen, "folder").last().unwrap();
  assert_eq!((cross.size, cross.top, 400.0 - cross.left), (14.0, 11.0, 15.0 + 7.0));
  let other = *symbols(&mut screen, "other").last().unwrap();
  assert_eq!(cross.left + cross.size, other.left + other.size);
  let button = screen.bounds("remove");
  assert_eq!((button.width, button.height), (28.0, 28.0));
}
