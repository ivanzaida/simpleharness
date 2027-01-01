use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::layout::quad::QuadContent;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::controls::symbol;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{heading, section, setting, settings};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::rows::{
  ChatRow, Mark, ProjectRow, button, card, card_heading, cut, folding, row, show_more, sidebar_link,
};
use simpleharness_ui::theme::{Shade, Type};
use simpleharness_ui::words::split_path;

use super::sight::Sight;
use super::{Heard, LONG, REST, RIGHT_TO_LEFT, right};
use crate::support::Screen;

const SIDEBAR: f32 = 260.0;

fn drawn(draws: impl Fn(&mut Ctx) -> Vec<Element> + Send + Sync + 'static) -> Screen {
  Screen::of((700, 700), move |ctx| {
    Column::new()
      .width(SIDEBAR)
      .background(Shade::Frame)
      .with_children(draws(ctx))
      .into()
  })
}

fn chat(id: &str, name: &str, heard: &Heard) -> ChatRow {
  let (click, menu) = (
    heard.hears(&format!("{id} is opened")),
    heard.hears(&format!("menu of {id}")),
  );
  ChatRow {
    id: id.into(),
    name: name.to_owned(),
    elsewhere: None,
    mark: None,
    agent: None,
    next_message: None,
    age: "4m".to_owned(),
    is_selected: false,
    menu: None,
    renaming: None,
    on_click: Arc::new(click),
    on_menu: Arc::new(move |_| menu()),
  }
}

fn project(id: &str, name: &str, heard: &Heard, ctx: &mut Ctx) -> ProjectRow {
  let more = heard.hears(&format!("more of {id}"));
  let more = button(ctx, "ellipsis", "More")
    .id(format!("{id}-more"))
    .on_click(move |_| more());
  let new = heard.hears(&format!("new in {id}"));
  let new = button(ctx, "square-pen", "New chat")
    .id(format!("{id}-new"))
    .on_click(move |_| new());
  ProjectRow {
    id: id.into(),
    name: None,
    folder: format!(r"E:\code\{name}"),
    differs_in: None,
    elsewhere: None,
    folded: None,
    is_selected: false,
    buttons: vec![more.mount(ctx), new.mount(ctx)],
    on_click: Arc::new(heard.hears(&format!("{id} is pressed"))),
  }
}

#[test]
fn menus_rows_are_as_high_as_they_are_drawn() {
  let mut screen = drawn(|ctx| {
    let heard = Heard::default();
    vec![
      row("csv.rs").id("row").into(),
      row("csv.rs").tall().id("tall").into(),
      show_more(&Words::of(ctx), "more", Some(4), || {}),
      card_heading("Changes").opens().id("heading").into(),
      sidebar_link("square-pen", "New chat").id("link").into(),
      project("project", "ferry-times", &heard, ctx).into(),
      chat("chat", "Winter timetable parser", &heard).into(),
    ]
  });
  let high = [
    ("row", 28.0),
    ("tall", 36.0),
    ("more", 28.0),
    ("heading", 28.0),
    ("link", 32.0),
    ("project", 32.0),
    ("chat", 32.0),
  ];
  for (id, high) in high {
    let bounds = screen.bounds(id);
    assert_eq!((bounds.width, bounds.height), (SIDEBAR, high), "{id}");
  }
  // At x 212 and 236 of 260 there is a symbol of 16.
  for (id, left) in [("project-more", 208.0), ("project-new", 232.0)] {
    let button = screen.bounds(id);
    assert_eq!((button.x, button.width, button.height), (left, 24.0, 24.0), "{id}");
  }
}

#[test]
fn menus_rows_cut_a_long_name_that_is_whole_under_the_pointer() {
  let path = format!(r"E:\shared\{}", r"northwind-ferries\timetables\".repeat(9));
  let name = "Skip duplicate imports ".repeat(9);
  let texts = [LONG.to_owned(), RIGHT_TO_LEFT.repeat(3), path, name.trim().to_owned()];
  for text in texts {
    for (kind, id) in [
      ("row", "row"),
      ("chat", "chat"),
      ("project", "project"),
      ("cut", "alone"),
    ] {
      let says = text.clone();
      let mut screen = drawn(move |ctx| {
        let heard = Heard::default();
        let element: Element = match kind {
          "row" => row(&says).id("row").note("back at 16:00").on_click(|_| {}).into(),
          "chat" => chat("chat", &says, &heard).into(),
          "project" => project("project", &says, &heard, ctx).into(),
          _ => cut(&says, Type::Label).into(),
        };
        vec![Column::new().id("alone").child(element).into()]
      });
      assert_eq!(screen.sticks_out_of("alone"), [""; 0], "{kind}: {text}");
      assert_eq!(
        right(&mut screen, id).min(SIDEBAR),
        right(&mut screen, id),
        "{kind}: {text}"
      );
      let folder = format!(r"E:\code\{text}");
      let (name, whole, times) = match kind {
        "project" => (split_path(&folder).0, &folder, 1),
        _ => (&*text, &text, 2),
      };
      assert_eq!(screen.texts().matches(name).count(), 1, "{kind}: {text}");
      screen.hover(id);
      screen.wait(REST);
      assert_eq!(screen.texts().matches(whole).count(), times, "{kind}: {text}");
    }
  }
}

#[test]
fn menus_rows_say_nothing_more_of_a_name_that_is_whole() {
  let mut screen = drawn(|_| vec![row("csv.rs of the ferry times").id("row").into()]);
  screen.hover("row");
  screen.wait(REST);
  assert_eq!(screen.texts().matches("csv.rs").count(), 1);
}

#[test]
fn menus_rows_cut_the_name_before_the_folder_but_leave_something_of_it() {
  let folder = "src/import/timetables/winter/checked-by-hand";
  let mut screen = drawn(move |_| {
    let lines = Lines { added: 23, removed: 1 };
    let as_drawn = Column::new()
      .width(432.0)
      .child(row(LONG).id("name").detail("photo-sorter").note("1 command"));
    vec![
      as_drawn.into(),
      row("csv.rs").id("folder").detail(folder).lines(Some(lines)).into(),
      row(LONG).id("both").detail(folder).note("1 command").into(),
    ]
  });
  for (id, cut) in [("name", LONG), ("folder", folder), ("both", folder)] {
    assert_eq!(screen.sticks_out_of(id), [""; 0]);
    let before = screen.texts().matches(cut).count();
    screen.hover(id);
    screen.wait(REST);
    assert_eq!(screen.texts().matches(cut).count(), before + 1, "{id}");
    screen.leave();
    screen.wait(REST);
  }
}

#[test]
fn menus_rows_have_a_dot_between_the_name_and_the_detail_whichever_way_they_are_read() {
  let hebrew = ("קישורים שבורים", "מפת-הנמל");
  for (name, detail) in [
    ("csv.rs", "src/import"),
    ("csv.rs", hebrew.1),
    (hebrew.0, "src/import"),
    hebrew,
  ] {
    let screen = drawn(move |_| vec![row(name).detail(detail).into()]);
    let texts = screen.painted().into_iter().filter_map(|quad| match quad.content {
      QuadContent::Text { text, .. } => Some((quad.x, text)),
      _ => None,
    });
    let mut texts: Vec<_> = texts.collect();
    texts.sort_by(|one, other| one.0.total_cmp(&other.0));
    let says: Vec<_> = texts.iter().map(|(_, text)| &**text).collect();
    assert_eq!(says, [name, "·", detail]);
  }
}

#[test]
fn menus_rows_fold_what_is_more_than_the_first_few() {
  let is_open = Signal::new(false);
  let mut screen = drawn({
    let is_open = is_open.clone();
    move |ctx| {
      let rows = (0..100).map(|number| row(&format!("File {number}")).id(format!("file-{number}")).into());
      vec![folding(ctx, "fold", &is_open, 3, rows.collect()).into()]
    }
  });
  assert!(screen.is_there("file-2") && !screen.is_there("file-3"));
  assert_eq!(screen.label("fold"), "Show more");
  assert!(screen.text("fold").ends_with("· 97"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("fold"));
  screen.key("Enter");
  assert!(screen.is_there("file-99"));
  assert_eq!(screen.label("fold"), "Show less");
  assert_eq!(screen.focus().as_deref(), Some("fold"));
  screen.key("Space");
  assert!(!screen.is_there("file-3"));

  is_open.set(true);
  let mut short = drawn(move |ctx| vec![folding(ctx, "fold", &is_open, 3, vec![row("One").into()]).into()]);
  assert!(!short.shows("Show"), "there is nothing to fold");
}

#[test]
fn menus_rows_do_not_unfold_with_the_press_that_brought_them() {
  let (is_there, is_open) = (Signal::new(true), Signal::new(false));
  let mut screen = drawn({
    let (is_there, is_open) = (is_there.clone(), is_open.clone());
    move |ctx| {
      let rows = ["One", "Two"].map(|name| row(name).into());
      let rows = folding(ctx, "fold", &is_open, 1, rows.into());
      is_there.get().then(|| rows.into()).into_iter().collect()
    }
  });
  let (x, y) = screen.bounds("fold").center();
  is_there.set(false);
  screen.settle();
  screen.click_at(x, y, MouseButton::Left, 1);
  is_there.set(true);
  screen.wait(DOUBLE / 2);
  screen.click("fold");
  assert!(!is_open.get_untracked());

  screen.wait(DOUBLE);
  screen.click("fold");
  assert!(is_open.get_untracked());
}

#[test]
fn menus_rows_of_a_chat_say_how_it_is() {
  let heard = Heard::default();
  let mut screen = drawn({
    let heard = heard.clone();
    move |ctx| {
      let marks = [
        ("read", None),
        ("works", Some(Mark::Works)),
        ("needs", Some(Mark::Needs)),
        ("new", Some(Mark::New)),
      ];
      let chats = marks.map(|(id, mark)| {
        let more = heard.hears(&format!("more of {id}"));
        let more = button(ctx, "ellipsis", "More")
          .id(format!("{id}-more"))
          .on_click(move |_| more());
        let chat = ChatRow {
          mark,
          is_selected: id == "new",
          menu: Some(more.mount(ctx)),
          ..chat(id, "Last CSV row missing", &heard)
        };
        Element::from(chat)
      });
      chats.into()
    }
  });
  let ages: Vec<f32> = ["read", "works", "needs", "new"]
    .map(|id| screen.bounds(id).height)
    .into();
  screen.picture("menus-chats");
  screen.hover("read");
  screen.picture("menus-chats-pointed");
  for id in ["read", "works", "needs", "new"] {
    assert_eq!(screen.label(id), "Last CSV row missing");
    assert_eq!(
      screen.said(id, "a11y_selected").is_some(),
      id == "new",
      "only the one that is open"
    );
    screen.click(id);
    screen.right_click(id);
    screen.click(&format!("{id}-more"));
    let heard = heard.take();
    assert_eq!(
      heard,
      [
        format!("{id} is opened"),
        format!("menu of {id}"),
        format!("more of {id}")
      ]
    );
  }
  screen.leave();
  for id in ["read", "works", "needs", "new"] {
    screen.key("Tab");
    let (row, more) = (screen.focus(), format!("{id}-more"));
    screen.key("Tab");
    assert_eq!((row.as_deref(), screen.focus()), (Some(id), Some(more)));
  }
  screen.picture("menus-chats-by-key");
  assert_eq!(
    ages,
    ["read", "works", "needs", "new"].map(|id| screen.bounds(id).height)
  );
}

#[test]
fn menus_rows_of_a_project_say_how_many_chats_are_folded() {
  let heard = Heard::default();
  let mut screen = drawn({
    let heard = heard.clone();
    move |ctx| {
      let folded = ProjectRow {
        folded: Some((1204, Some(Mark::New))),
        ..project("folded", "photo-sorter", &heard, ctx)
      };
      vec![folded.into(), project("open", "ferry-times", &heard, ctx).into()]
    }
  });
  screen.picture("menus-projects");
  for id in ["open", "folded"] {
    screen.hover(id);
    screen.picture(&format!("menus-projects-{id}-pointed"));
  }
  assert!(screen.text("folded").contains("photo-sorter · 1,204"));
  assert_eq!(screen.said("folded", "a11y_expanded").as_deref(), Some("false"));
  assert_eq!(screen.said("open", "a11y_expanded").as_deref(), Some("true"));
  assert!(!screen.text("open").contains('·'));
  for id in ["open", "open-new", "open-more"] {
    screen.click(id);
  }
  assert_eq!(heard.take(), ["open is pressed", "new in open", "more of open"]);
}

#[test]
fn menus_rows_of_projects_with_the_same_name_say_their_folder() {
  let mut screen = drawn(|ctx| {
    let heard = Heard::default();
    let old = ProjectRow {
      name: None,
      folder: r"D:\old\ferry-times".to_owned(),
      differs_in: None,
      elsewhere: None,
      ..project("old", "", &heard, ctx)
    };
    vec![project("new", "ferry-times", &heard, ctx).into(), old.into()]
  });
  for (id, folder) in [("new", r"E:\code\ferry-times"), ("old", r"D:\old\ferry-times")] {
    assert_eq!(screen.said(id, "a11y_name").as_deref(), Some("ferry-times"));
    assert_eq!(screen.said(id, "a11y_description").as_deref(), Some(folder));
    let row = screen.bounds(id);
    screen.hover_at(row.x + 60.0, row.center().1);
    screen.wait(REST);
    assert!(screen.shows(folder), "{id}");
    screen.picture(&format!("menus-projects-same-name-{id}"));
    screen.leave();
    screen.wait(REST);
    assert!(!screen.shows(folder), "{id}");
  }
}

/// The sizes tell one symbol from another.
fn around_the_name(sight: &mut Sight, id: &str) -> [Vec<(f32, f32)>; 2] {
  let glyphs = sight.glyphs(id);
  let of = |is_there: fn(f32) -> bool| {
    let there = glyphs.iter().filter(|glyph| is_there(glyph.from_left));
    there.map(|glyph| glyph.size).collect()
  };
  [of(|left| left < 28.0), of(|left| left > SIDEBAR - 60.0)]
}

#[test]
fn menus_rows_under_the_pointer_show_their_buttons_in_place_of_their_mark() {
  const SYMBOLS: [&str; 4] = ["folder", "chevron-right", "ellipsis", "square-pen"];
  let mut sight = Sight::of(|ctx| {
    let heard = Heard::default();
    let folded = |ctx: &mut Ctx, id: &str| ProjectRow {
      folded: Some((2, Some(Mark::New))),
      ..project(id, "photo-sorter", &heard, ctx)
    };
    let (closed, held) = (folded(ctx, "closed"), folded(ctx, "held").with_open_menu(true));
    let more = |ctx: &mut Ctx| Some(button(ctx, "ellipsis", "More").mount(ctx));
    let chat = |ctx: &mut Ctx, id: &str| ChatRow {
      is_selected: id == "chosen",
      menu: more(ctx),
      ..chat(id, "Speed up", &heard)
    };
    Column::new()
      .width(SIDEBAR)
      .with_children(SYMBOLS.map(|name| Row::new().id(name).child(symbol(name))))
      .child(project("open", "ferry-times", &heard, ctx))
      .child(closed)
      .child(held)
      .child(chat(ctx, "chat"))
      .child(chat(ctx, "chosen"))
      .into()
  });
  let [folder, right, more, new] = SYMBOLS.map(|name| sight.glyphs(name)[0].size);
  // What is turned is drawn without the pixel around it.
  let down = (right.1 - 2.0, right.0 - 2.0);
  let whole = [(SIDEBAR, 32.0)];
  let dot = [(8.0, 8.0)];
  let rests = |sight: &mut Sight| {
    assert_eq!(around_the_name(sight, "open"), [vec![folder], vec![]]);
    assert_eq!(around_the_name(sight, "closed"), [vec![folder], vec![]]);
    assert_eq!(sight.fills("closed", Shade::Link), dot);
    for id in ["open", "closed", "chat"] {
      assert_eq!(sight.fills(id, Shade::Panel), [], "{id}");
    }
    for id in ["chat", "chosen"] {
      let [before, after] = around_the_name(sight, id);
      assert!(
        before.is_empty() && after.len() == 2 && !after.contains(&more),
        "{id}: {after:?}"
      );
    }
    assert_eq!(sight.fills("chosen", Shade::Raised), whole);
  };
  rests(&mut sight);
  let pointed = [
    ("open", vec![down], vec![more, new], Shade::Panel),
    ("closed", vec![right], vec![more, new], Shade::Panel),
    ("chat", vec![], vec![more], Shade::Panel),
    ("chosen", vec![], vec![more], Shade::Raised),
  ];
  for (id, before, after, ground) in pointed {
    sight.hover(id);
    assert_eq!(around_the_name(&mut sight, id), [before, after], "{id}");
    assert_eq!(sight.fills(id, ground), whole, "{id}");
    assert_eq!(sight.fills(id, Shade::Link), [], "{id}");
    sight.leave();
    rests(&mut sight);
  }
  // Its menu holds it like that, wherever the pointer is.
  assert_eq!(around_the_name(&mut sight, "held"), [vec![right], vec![more, new]]);
  assert_eq!(sight.fills("held", Shade::Panel), whole);
}

#[test]
fn menus_rows_under_the_pointer_draw_nothing_anew() {
  let mut screen = drawn(|ctx| {
    let heard = Heard::default();
    vec![
      project("project", "ferry-times", &heard, ctx).into(),
      chat("chat", "Winter timetable parser", &heard).into(),
    ]
  });
  for id in ["project", "chat"] {
    let renders = screen.renders(|screen| screen.hover(id));
    assert!(!renders.contains_key("SidebarRow"), "{renders:?}");
  }
}

#[test]
fn menus_rows_of_settings_keep_their_control_beside_a_long_text() {
  let mut screen = drawn(|ctx| {
    let button = |ctx: &mut Ctx, id: &str| button(ctx, "plus", "Add").id(id).mount(ctx);
    let (on_page, in_section, in_setting) = (button(ctx, "page"), button(ctx, "section"), button(ctx, "setting"));
    let rows = [setting("Start with", LONG, in_setting).id("row")];
    let all = Column::new()
      .id("all")
      .child(heading(LONG, RIGHT_TO_LEFT, Some(on_page)))
      .child(section(LONG, Some(in_section), settings(rows)))
      .child(card().child(card_heading(LONG).note("34%").opens()));
    vec![all.into()]
  });
  assert_eq!(screen.sticks_out_of("all"), [""; 0]);
  assert_eq!(right(&mut screen, "page"), SIDEBAR);
  assert_eq!(right(&mut screen, "section"), SIDEBAR);
  assert_eq!(right(&mut screen, "setting"), right(&mut screen, "row") - 16.0);
}
