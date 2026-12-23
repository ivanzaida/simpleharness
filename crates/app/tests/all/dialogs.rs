use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness::desk::Desk;
use simpleharness::keys::{self, Listening};
use simpleharness::parts::controls::{input, main, plain, quiet};
use simpleharness::parts::dialog::{buttons, dialog, says};
use simpleharness::parts::menu::{Handle, item, menu};
use simpleharness::place::{Dialog, Opened, Own};

use crate::keys::Models;
use crate::support::screen::Screen;
use crate::support::stage::Stage;

struct Asks {
  desk: Desk,
  heard: Signal<u32>,
  _keys: [Listening; 2],
}

impl Component for Asks {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let heard = ctx.signal(0);
    let keys = ["Esc", "Enter"].map(|key| {
      let heard = heard.clone();
      keys::on_page(ctx, key, move || {
        heard.update(|times| *times += 1);
        true
      })
    });
    Self {
      desk: Desk::of(ctx),
      heard,
      _keys: keys,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let dialogs = self.desk.dialogs.clone();
    Column::new()
      .child(plain(&format!("Heard {}", self.heard.get())))
      .child(quiet("Before").id("before"))
      .child(quiet("Delete").id("delete").on_click(move |_| dialogs.open(QUESTION)))
  }
}

pub const QUESTION: Dialog = Dialog::Own(Own {
  name: "question",
  draws: |ctx, opened| ctx.mount_keyed::<Question>(&opened.number().to_string(), opened),
});

const ON_TOP: Dialog = Dialog::Own(Own {
  name: "on top",
  draws: |ctx, opened| ctx.mount_keyed::<OnTop>(&opened.number().to_string(), opened),
});

struct Question {
  text: Signal<String>,
  tag: Signal<String>,
  tags: Signal<Vec<String>>,
  more: Handle,
}

impl Component for Question {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      text: Signal::new(String::new()),
      tag: Signal::new(String::new()),
      tags: ctx.signal(Vec::new()),
      more: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let desk = Desk::of(ctx);
    let close = {
      let opened = opened.clone();
      move || desk.dialogs.close(&opened)
    };
    let more = self.more.on(quiet("More")).id("more").mount(ctx);
    opened.on_enter(close.clone());
    dialog(ctx, &opened, "Delete this chat?")
      .child(says(
        "What was said in it is gone. What was changed in the project stays.",
      ))
      .child(input("Name", &self.text).id("name"))
      .child(input("Tag", &self.tag).id("tag").on_submit({
        let tags = self.tags.clone();
        move |tag| tags.update(|tags| tags.push(tag.to_owned()))
      }))
      .child(says(&format!("Tags: {}", self.tags.get().join(", "))))
      .child(more)
      .child(menu(&self.more).item(item("Rename").id("rename")))
      .child(ctx.mount::<Models>(()))
      .footer(buttons([
        quiet("Cancel").id("cancel").on_click({
          let close = close.clone();
          move |_| close()
        }),
        main("Delete").id("confirm").on_click(move |_| close()),
      ]))
  }
}

struct OnTop;

impl Component for OnTop {
  type Props = Opened;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let dialogs = Desk::of(ctx).dialogs.clone();
    opened.on_enter({
      let opened = opened.clone();
      move || dialogs.close(&opened)
    });
    dialog(ctx, &opened, "On top").child(says("Over the other one."))
  }
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::of(stage, (900, 600), |ctx| ctx.mount::<Asks>(()));
  screen.click("delete");
  assert!(screen.is_there("confirm"));
  assert!(screen.shows("Delete this chat?"));
  screen
}

#[test]
fn dialogs_give_the_focus_back() {
  let stage = Stage::new();
  for closes in ["Esc", "cancel"] {
    let mut screen = opened(&stage);
    screen.click("name");
    assert_eq!(screen.focus().as_deref(), Some("name"));
    match closes {
      "Esc" => screen.key("Esc"),
      button => screen.click(button),
    }
    assert!(!screen.is_there("confirm"), "after {closes}");
    assert!(!screen.desk.dialogs.is_open());
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("delete"), "after {closes}");
  }
}

#[test]
fn dialogs_keep_the_focus_inside() {
  let stage = Stage::new();
  let mut screen = opened(&stage);
  for _ in 0..12 {
    screen.key("Tab");
    let focus = screen.focus();
    assert!(
      !matches!(focus.as_deref(), Some("before" | "delete")),
      "the focus is behind the dialog"
    );
  }
}

#[test]
fn dialogs_cover_what_is_behind_them() {
  let stage = Stage::new();
  let mut screen = opened(&stage);
  let number = screen.desk.dialogs.all().get_untracked()[0].number();
  screen.click("before");
  screen.click("delete");
  let open = screen.desk.dialogs.all().get_untracked();
  assert_eq!(open.len(), 1);
  assert_eq!(
    open[0].number(),
    number,
    "a press beside it neither closes it nor reaches what is behind"
  );
}

#[test]
fn dialogs_stay_when_a_menu_in_them_is_closed() {
  let stage = Stage::new();
  let mut screen = opened(&stage);
  screen.click("more");
  assert!(screen.is_there("rename"));
  screen.key("Esc");
  assert!(!screen.is_there("rename"));
  assert!(screen.is_there("confirm"), "Esc closes the topmost thing alone");
  screen.key("Esc");
  assert!(!screen.is_there("confirm"));
}

#[test]
fn dialogs_come_back_as_they_were() {
  let stage = Stage::new();
  let mut screen = opened(&stage);
  screen.click("name");
  screen.write("Winter");
  screen.desk.dialogs.open_over(ON_TOP);
  screen.turn();
  assert!(screen.shows("On top"));
  assert_eq!(screen.desk.dialogs.all().get_untracked().len(), 2);
  screen.key("Esc");
  assert_eq!(screen.desk.dialogs.all().get_untracked().len(), 1);
  assert_eq!(screen.value("name"), "Winter");
}

#[test]
fn dialogs_do_their_main_thing_when_they_are_on_top() {
  let stage = Stage::new();
  main_thing(opened(&stage));
}

#[test]
fn dialogs_do_their_main_thing_in_the_whole_window() {
  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  screen.desk.dialogs.open(QUESTION);
  screen.settle();
  main_thing(screen);
}

fn main_thing(mut screen: Screen<'_>) {
  let open = |screen: &Screen<'_>| screen.desk.dialogs.all().get_untracked().len();
  screen.desk.dialogs.open_over(ON_TOP);
  screen.settle();
  assert_eq!(open(&screen), 2);
  screen.hold("Enter", 4);
  assert_eq!(open(&screen), 1, "held, it was meant for the one on top alone");

  screen.click("more");
  screen.key("Enter");
  assert!(!screen.is_there("rename"));
  screen.click("models");
  screen.click("find");
  screen.key("Enter");
  assert!(!screen.is_there("fable"));
  assert_eq!(open(&screen), 1, "in a menu it chooses");

  screen.click("tag");
  screen.write("winter");
  screen.hold("Enter", 4);
  assert_eq!(
    open(&screen),
    1,
    "in a field that does something with it, that is all it does"
  );
  assert!(screen.shows("Tags: winter") && !screen.shows("winter, winter"));

  while screen.focus().as_deref() != Some("models") {
    screen.key("Tab");
  }
  screen.key("Enter");
  assert!(screen.is_there("fable"));
  screen.key("Esc");
  assert_eq!(open(&screen), 1);
  screen.click("name");
  screen.key("Enter");
  assert_eq!(open(&screen), 0);
}

#[test]
fn dialogs_close_one_at_a_time() {
  let stage = Stage::new();
  let mut screen = opened(&stage);
  screen.desk.dialogs.open_over(ON_TOP);
  screen.settle();
  for left in [1, 0] {
    screen.hold("Esc", 5);
    assert_eq!(screen.desk.dialogs.all().get_untracked().len(), left);
  }
}

#[test]
fn dialogs_keep_a_held_key_from_the_page() {
  let stage = Stage::new();
  for key in ["Esc", "Enter"] {
    let mut screen = opened(&stage);
    screen.hold(key, 5);
    assert!(!screen.desk.dialogs.is_open(), "{key} has closed it");
    assert!(
      screen.shows("Heard 0"),
      "{key} was meant for the dialog, however long it is held"
    );
    // Beside the button that has the focus again.
    screen.click_at(500.0, 500.0, MouseButton::Left, 1);
    screen.key(key);
    assert!(screen.shows("Heard 1"), "{key}");
  }
}
