use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::CommandPalette;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{icon_button, input, plain, quiet};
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
  name: String,
  typed: Signal<String>,
  message: Signal<String>,
  pressed: Signal<u32>,
  left: Signal<u32>,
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
    let Shown {
      around,
      name,
      typed,
      message,
      pressed,
      left,
    } = &self.0;
    let once_more = |times: &Signal<u32>| {
      let times = times.clone();
      move || times.update(|times| *times += 1)
    };
    let (presses, leaves, leaves_page) = (once_more(pressed), once_more(left), once_more(left));
    let details = icon_button("panel-right", "Details")
      .id("details")
      .on_click(move |_| presses());
    let changes = icon_button("file-diff", "Changes").id("changes").disabled(true);
    let field = input("Name", typed).id("field").on_blur(move |_| leaves());
    let holds = Row::new()
      .width(Dimension::Pct(100.0))
      .child(pressable::<Asks>(quiet(name).id("name")))
      .child(Row::new().flex(1.0))
      .child(pressable::<Asks>(Row::new().width(160.0).child(field)))
      .child(pressable::<Asks>(changes))
      .child(pressable::<Asks>(details));
    let shows = plain(&format!("Pressed {}, left {}", pressed.get(), left.get()));
    let message = input("Message", message).id("message").on_blur(move |_| leaves_page());
    around.window(ctx, chrome(title_bar::<Asks>(holds)), |_| {
      Column::new().child(shows).child(message).into()
    })
  }
}

fn window() -> (Screen, Dialogs<Asks>) {
  called("Timetable")
}

fn called(name: &str) -> (Screen, Dialogs<Asks>) {
  let backstage = Arc::new(Backstage::new());
  let dialogs = Dialogs::default();
  let around = Around {
    clock: backstage.clock.clone(),
    keys: Keys::new(dialogs.clone(), Signal::new(true)),
    dialogs: dialogs.clone(),
    theme: Memo::new(Theme::default),
  };
  let mut screen = Screen::new(&backstage, (900, 600));
  screen.show::<Window>(Shown {
    around,
    name: name.to_owned(),
    typed: Signal::new("Winter".to_owned()),
    message: Signal::new(String::new()),
    pressed: Signal::new(0),
    left: Signal::new(0),
  });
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
#[should_panic(expected = "nothing takes a press")]
fn title_bar_cannot_say_whether_it_drags_at_a_dimmed_control() {
  let (mut screen, _) = window();
  let changes = screen.bounds("changes").center();
  screen.click_drags(changes);
}

#[test]
fn title_bar_makes_a_long_name_narrower_and_nothing_else() {
  let (mut short, _) = window();
  let (mut long, _) = called(&"Timetable ".repeat(20));
  assert!(short.bounds("name").width < long.bounds("name").width);
  for id in ["field", "changes", "details"] {
    assert_eq!(long.bounds(id).width, short.bounds(id).width, "{id}");
  }
  let details = long.bounds("details");
  assert!(details.x + details.width <= 900.0, "{details:?}");
}

#[test]
fn title_bar_takes_the_focus_from_a_field() {
  let (mut screen, _) = window();
  screen.click("field");
  let field = screen.bounds("field").center();
  assert!(!screen.click_drags(field));
  assert_eq!(screen.focus().as_deref(), Some("field"));
  assert!(screen.shows("left 0"));
  assert!(screen.click_drags((300.0, TITLE_BAR / 2.0)));
  assert_eq!(screen.focus(), None);
  assert!(screen.shows("left 1"));

  screen.click("field");
  screen.click("details");
  assert!(screen.shows("Pressed 1, left 2"));
}

#[test]
fn title_bar_leaves_the_focus_to_a_field_on_the_page() {
  let (mut screen, _) = window();
  screen.click("message");
  screen.write("Run the ");
  assert!(screen.click_drags((300.0, TITLE_BAR / 2.0)));
  assert_eq!(screen.focus().as_deref(), Some("message"));
  screen.write("tests.");
  assert_eq!(screen.value("message"), "Run the tests.");
  assert!(screen.shows("left 0"));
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
