use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row, Text};
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::ui::CommandPalette;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{plain, quiet};
use simpleharness_ui::dialog::dialog;
use simpleharness_ui::dialogs::{Dialog, Dialogs, Opened};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::screen::{Backstage, Screen};
use simpleharness_ui::theme::height::TITLE_BAR;
use simpleharness_ui::window::{Around, chrome, pressable, title_bar};

/// From its top to its bottom. Above that the edge of the window begins.
const ACROSS: [f32; 3] = [4.0, TITLE_BAR / 2.0, TITLE_BAR - 1.0];

#[derive(Clone, Copy, PartialEq)]
enum Asks {
  Question,
  Another,
  Search,
}

impl Dialog for Asks {
  fn draw(ctx: &mut Ctx, opened: Opened<Self>) -> Element {
    ctx.mount_keyed::<Asked>(&opened.number().to_string(), opened)
  }

  fn dims(&self) -> bool {
    *self != Self::Search
  }
}

struct Asked;

impl Component for Asked {
  type Props = Opened<Asks>;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Asks>>().clone();
    let dialogs = Dialogs::<Asks>::of(ctx);
    match opened.dialog() {
      Asks::Search => Element::from(
        CommandPalette::new(opened.open().clone())
          .id("search")
          .on_dismiss(move || dialogs.close(&opened)),
      ),
      Asks::Question | Asks::Another => dialog(ctx, &opened, "Delete this chat?").into(),
    }
  }
}

#[derive(Clone)]
struct Shown {
  around: Around<Asks>,
  pressed: Signal<u32>,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    self.pressed.id() == other.pressed.id()
  }
}

struct Window(Shown);

impl Component for Window {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let shown = ctx.props::<Shown>().clone();
    shown.around.provide(ctx);
    Self(shown)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { around, pressed } = &self.0;
    let details = quiet("Details").id("details").on_click({
      let pressed = pressed.clone();
      move |_| pressed.update(|times| *times += 1)
    });
    let holds = Row::new()
      .child(Row::new().flex(1.0).child(Text::new("Timetable")))
      .child(pressable::<Asks>(details));
    let shows = plain(&format!("Pressed {}", pressed.get()));
    around.window(ctx, chrome(title_bar::<Asks>(holds)), |_| {
      Column::new().child(shows).into()
    })
  }
}

fn window() -> (Screen, Dialogs<Asks>) {
  let backstage = Arc::new(Backstage::new());
  let dialogs = Dialogs::default();
  let around = Around {
    clock: backstage.clock.clone(),
    keys: Keys::new(dialogs.clone(), Signal::new(true)),
    dialogs: dialogs.clone(),
    theme: Memo::new(Theme::default),
  };
  let mut screen = Screen::new(&backstage, (900, 600));
  let pressed = Signal::new(0);
  screen.show::<Window>(Shown { around, pressed });
  (screen, dialogs)
}

fn open(dialogs: &Dialogs<Asks>) -> Vec<Asks> {
  let open = dialogs.all().get_untracked();
  open.iter().map(|opened| *opened.dialog()).collect()
}

#[test]
fn title_bar_takes_what_is_pressed_in_it() {
  let (mut screen, _) = window();
  let details = screen.bounds("details").center();
  assert!(!screen.click_drags(details));
  assert!(screen.shows("Pressed 1"));
  for y in ACROSS {
    assert!(screen.click_drags((300.0, y)), "at {y}");
  }
}

#[test]
fn title_bar_closes_the_search_and_goes_on() {
  let (mut screen, dialogs) = window();
  dialogs.open(Asks::Search);
  screen.settle();
  assert!(screen.is_there("search"));
  let details = screen.bounds("details").center();
  assert!(!screen.click_drags(details));
  assert!(!screen.is_there("search"));
  assert!(screen.shows("Pressed 1"), "what it was for is done as well");

  for y in ACROSS {
    dialogs.open(Asks::Search);
    screen.settle();
    assert!(screen.is_there("search"));
    assert!(screen.click_drags((300.0, y)), "at {y}");
    assert!(!screen.is_there("search"), "at {y}");
  }
  assert!(screen.shows("Pressed 1"));
}

#[test]
fn title_bar_closes_only_what_does_not_dim_it() {
  let (mut screen, dialogs) = window();
  dialogs.open(Asks::Question);
  dialogs.open_over(Asks::Search);
  screen.settle();
  screen.click_at(300.0, TITLE_BAR / 2.0, MouseButton::Left, 1);
  assert!(open(&dialogs) == [Asks::Question]);
  let details = screen.bounds("details").center();
  assert!(screen.click_drags(details));
  assert!(open(&dialogs) == [Asks::Question]);
  assert!(screen.shows("Pressed 0"));
}

#[test]
fn title_bar_is_dimmed_as_often_as_the_page() {
  let (mut screen, dialogs) = window();
  dialogs.open(Asks::Question);
  dialogs.open_over(Asks::Another);
  dialogs.open_over(Asks::Search);
  screen.settle();
  for left in [2, 2, 1, 0] {
    assert_eq!(screen.ids("scrim-").len(), left);
    screen.key("Esc");
  }
}
