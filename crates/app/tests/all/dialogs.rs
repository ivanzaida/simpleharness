//! What a dialog does before anybody has put something into it: opening, closing, and where the focus is then.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness::desk::Desk;
use simpleharness::parts::controls::{input, main, quiet};
use simpleharness::parts::dialog::{buttons, dialog, says};
use simpleharness::parts::menu::{Handle, item, menu};
use simpleharness::place::{Dialog, Opened};

use crate::support::screen::Screen;
use crate::support::stage::Stage;

/// A page with a button that opens a dialog, and the dialog where the window has it.
struct Asks {
  desk: Desk,
}

impl Component for Asks {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let dialogs = self.desk.dialogs.clone();
    let open = dialogs.all().get();
    let shown = open.iter().map(|opened| {
      let key = opened.number().to_string();
      ctx.mount_keyed::<Question>(&key, opened.clone())
    });
    let shown: Vec<Element> = shown.collect();
    Column::new()
      .child(quiet("Before").id("before"))
      .child(
        quiet("Delete")
          .id("delete")
          .on_click(move |_| dialogs.open(Dialog::DeleteChat { chat: 1 })),
      )
      .with_children(shown)
  }
}

struct Question {
  text: Signal<String>,
  more: Handle,
}

impl Component for Question {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      text: Signal::new(String::new()),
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
    dialog(ctx, &opened, "Delete this chat?")
      .child(says(
        "What was said in it is gone. What was changed in the project stays.",
      ))
      .child(input("Name", &self.text).id("name"))
      .child(more)
      .child(menu(&self.more).item(item("Rename").id("rename")))
      .footer(buttons([
        quiet("Cancel").id("cancel").on_click({
          let close = close.clone();
          move |_| close()
        }),
        main("Delete").id("confirm").on_click(move |_| close()),
      ]))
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
  screen.desk.dialogs.open_over(Dialog::Search);
  screen.turn();
  assert_eq!(screen.desk.dialogs.all().get_untracked().len(), 2);
  screen.key("Esc");
  assert_eq!(screen.desk.dialogs.all().get_untracked().len(), 1);
  assert_eq!(screen.value("name"), "Winter");
}
