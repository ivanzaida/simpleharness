use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, ResizeHandlePolicy, Row};
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::border::BorderRadius;
use lurq::node::dimension::Dimension;
use lurq::ui::CommandPalette;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{icon_button, input, plain, quiet};
use simpleharness_ui::dialog::{dialog, says};
use simpleharness_ui::dialogs::{Dialog, Dialogs, Opened};
use simpleharness_ui::motion::{GOES, LINE_GROWS, come_and_go};
use simpleharness_ui::screen::CORNERS;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::theme::height::TITLE_BAR;
use simpleharness_ui::title_bar::{WindowButton, WindowButtons};
use simpleharness_ui::window::{Around, chrome, pressable, title_bar};

use crate::support::Screen;

/// From its top to its bottom. Above that the edge of the window begins.
const ACROSS: [f32; 3] = [4.0, TITLE_BAR / 2.0, TITLE_BAR - 1.0];

#[derive(Clone, Copy, Debug, PartialEq)]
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
      Asks::Question | Asks::Another => {
        let rows = come_and_go("rows").row("says", says("It is gone for good."));
        dialog(ctx, &opened, "Delete this chat?")
          .id("dialog")
          .child(rows)
          .into()
      }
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

fn window() -> Screen<Asks> {
  called("Timetable")
}

fn called(name: &str) -> Screen<Asks> {
  Screen::of_window::<Window>(Theme::Dark, (900, 600), |around| Shown {
    around,
    name: name.to_owned(),
    typed: Signal::new("Winter".to_owned()),
    message: Signal::new(String::new()),
    pressed: Signal::new(0),
    left: Signal::new(0),
  })
}

fn open(screen: &Screen<Asks>) -> Vec<Asks> {
  let open = screen.dialogs.all().get_untracked();
  open.iter().map(|opened| *opened.dialog()).collect()
}

#[test]
fn title_bar_takes_what_is_pressed_in_it() {
  let mut screen = window();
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
  let mut screen = window();
  let changes = screen.bounds("changes").center();
  screen.click_drags(changes);
}

#[test]
fn title_bar_makes_a_long_name_narrower_and_nothing_else() {
  let mut short = window();
  let mut long = called(&"Timetable ".repeat(20));
  assert!(short.bounds("name").width < long.bounds("name").width);
  for id in ["field", "changes", "details"] {
    assert_eq!(long.bounds(id).width, short.bounds(id).width, "{id}");
  }
  let details = long.bounds("details");
  assert!(details.x + details.width <= 900.0, "{details:?}");
}

#[test]
fn title_bar_takes_the_focus_from_a_field() {
  let mut screen = window();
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
  let mut screen = window();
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
  let mut screen = window();
  screen.dialogs.open(Asks::Search);
  screen.settle();
  assert!(screen.is_there("search"));
  let details = screen.bounds("details").center();
  for (x, y) in [details, (300.0, TITLE_BAR / 2.0)] {
    screen.click_at(x, y, MouseButton::Middle, 1);
    screen.settle();
    assert!(screen.is_there("search"), "the wheel is pressed to scroll");
  }
  assert!(!screen.click_drags(details));
  assert!(!screen.is_there("search"));
  assert!(screen.shows("Pressed 1"), "what it was for is done as well");

  for y in ACROSS {
    screen.dialogs.open(Asks::Search);
    screen.settle();
    assert!(screen.is_there("search"));
    assert!(screen.click_drags((300.0, y)), "at {y}");
    assert!(!screen.is_there("search"), "at {y}");
  }
  assert!(screen.shows("Pressed 1"));
}

#[test]
fn title_bar_closes_only_what_does_not_dim_it() {
  let mut screen = window();
  screen.dialogs.open(Asks::Question);
  screen.dialogs.open_over(Asks::Search);
  screen.settle();
  screen.click_at(300.0, TITLE_BAR / 2.0, MouseButton::Left, 1);
  assert!(open(&screen) == [Asks::Question]);
  let details = screen.bounds("details").center();
  assert!(screen.click_drags(details));
  assert!(open(&screen) == [Asks::Question]);
  assert!(screen.shows("Pressed 0"));
}

#[test]
fn title_bar_is_dimmed_as_often_as_the_page() {
  let mut screen = window();
  screen.dialogs.open(Asks::Question);
  screen.dialogs.open_over(Asks::Another);
  screen.dialogs.open_over(Asks::Search);
  screen.settle();
  for left in [2, 2, 1, 0] {
    assert_eq!(screen.ids("scrim-").len(), left);
    screen.key("Esc");
  }
}

const SECOND: Duration = Duration::from_secs(1);

fn still() -> Screen<Asks> {
  let mut screen = window();
  screen.hold_still();
  screen
}

fn opens(screen: &mut Screen<Asks>, asks: Asks) {
  screen.dialogs.open(asks);
  screen.turn();
  screen.after(Duration::ZERO);
}

/// The dark is drawn a frame after its time has passed.
fn passes(screen: &mut Screen<Asks>, time: Duration) {
  screen.after(time);
  screen.after(Duration::ZERO);
}

fn dark(screen: &Screen<Asks>) -> [f32; 2] {
  [300.0, TITLE_BAR / 2.0].map(|at| {
    let over = screen.scrims().into_iter();
    let over = over.filter(|(top, high, _)| (*top..top + high).contains(&at));
    1.0 - over.map(|(.., seen)| 1.0 - seen).product::<f32>()
  })
}

fn letters(screen: &Screen<Asks>) -> usize {
  let list = screen.drawn();
  let is_seen = |order| {
    let mut layers = list.layers.iter();
    !layers.any(|layer| layer.opacity == 0.0 && (layer.start_order..layer.end_order).contains(&order))
  };
  list.glyphs.iter().filter(|glyph| is_seen(glyph.order)).count()
}

fn is_half_way([page, bar]: [f32; 2]) -> bool {
  page == bar && page > 0.05 && page < 0.95
}

#[test]
fn window_has_a_dialog_at_once_and_only_the_dark_behind_it_fades() {
  let mut screen = still();
  let of_the_page = letters(&screen);
  opens(&mut screen, Asks::Question);
  assert!(letters(&screen) > of_the_page);
  assert_eq!(dark(&screen), [0.0; 2], "it only begins");
  assert_eq!(screen.seen("dialog"), 1.0, "the dialog itself is there");
  passes(&mut screen, LINE_GROWS / 2);
  assert!(is_half_way(dark(&screen)), "{:?}", dark(&screen));
  assert_eq!(screen.seen("dialog"), 1.0);
  passes(&mut screen, LINE_GROWS / 2);
  assert_eq!(dark(&screen), [1.0; 2]);
  screen.key("Esc");
  assert_eq!((open(&screen), screen.is_there("dialog")), (Vec::new(), false));
  screen.after(Duration::ZERO);
  assert_eq!(letters(&screen), of_the_page, "the dialog is gone before its dark");
  passes(&mut screen, GOES / 2);
  assert_eq!(letters(&screen), of_the_page);
  assert!(is_half_way(dark(&screen)), "{:?}", dark(&screen));
  passes(&mut screen, GOES / 2);
  assert_eq!(dark(&screen), [0.0; 2]);
}

#[test]
fn window_takes_a_press_while_the_dark_goes() {
  let mut screen = still();
  opens(&mut screen, Asks::Question);
  screen.rest();
  screen.key("Esc");
  screen.click("details");
  assert!(screen.shows("Pressed 1"));
  screen.click("message");
  assert_eq!(screen.focus().as_deref(), Some("message"));
}

#[test]
fn window_turns_the_dark_round_from_where_it_is() {
  let mut screen = still();
  opens(&mut screen, Asks::Question);
  passes(&mut screen, LINE_GROWS / 2);
  let half = dark(&screen);
  screen.key("Esc");
  screen.after(Duration::ZERO);
  assert_eq!(dark(&screen), half, "it goes from there");
  passes(&mut screen, GOES / 4);
  let less = dark(&screen);
  assert!(less[0] < half[0] && less[0] > 0.0, "{less:?} after {half:?}");
  opens(&mut screen, Asks::Another);
  assert_eq!(dark(&screen), less, "and comes back from there");
  passes(&mut screen, LINE_GROWS);
  assert_eq!(dark(&screen), [1.0; 2]);
}

#[test]
fn window_stays_as_dark_when_a_dialog_comes_in_the_place_of_another() {
  let mut screen = still();
  opens(&mut screen, Asks::Question);
  screen.rest();
  opens(&mut screen, Asks::Another);
  for _ in 0..10 {
    assert_eq!(dark(&screen), [1.0; 2]);
    passes(&mut screen, Duration::from_millis(16));
  }
  assert_eq!(open(&screen), [Asks::Another]);
}

#[test]
fn window_is_dark_at_once_with_less_motion() {
  let mut screen = still();
  screen.reduce_motion();
  opens(&mut screen, Asks::Question);
  assert_eq!(dark(&screen), [1.0; 2]);
  screen.key("Esc");
  assert_eq!(dark(&screen), [0.0; 2]);
}

#[test]
fn window_draws_no_frame_once_the_dark_is_there_or_gone() {
  let mut screen = still();
  opens(&mut screen, Asks::Question);
  assert!(screen.draws_in(SECOND) > 4);
  assert_eq!(screen.draws_in(SECOND), 0);
  screen.key("Esc");
  assert!(screen.draws_in(SECOND) > 4);
  assert_eq!(screen.draws_in(SECOND), 0);
}

const BARE: (u32, u32) = (900, 600);

#[derive(Clone)]
struct Bare {
  around: Around<Asks>,
  can_resize: bool,
  pressed: Arc<Mutex<Vec<WindowButton>>>,
}

impl PartialEq for Bare {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.pressed, &other.pressed)
  }
}

struct BareWindow {
  bare: Bare,
  buttons: WindowButtons,
}

impl Component for BareWindow {
  type Props = Bare;

  fn create(ctx: &mut Ctx) -> Self {
    let bare = ctx.props::<Bare>().clone();
    bare.around.provide(ctx);
    let pressed = bare.pressed.clone();
    let buttons = WindowButtons {
      id: "window".into(),
      is_maximized: !bare.can_resize,
      are_lights: false,
      on_press: Arc::new(move |button| pressed.lock().unwrap().push(button)),
    };
    Self { bare, buttons }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chrome = chrome(title_bar::<Asks>(Row::new()).trailing(self.buttons.clone()));
    let chrome = match self.bare.can_resize {
      true => chrome,
      false => chrome.resize_handles(ResizeHandlePolicy::Disabled),
    };
    self.bare.around.window(ctx, chrome, |_| {
      let all = Dimension::Pct(100.0);
      Column::new().size(all, all).background(Shade::Panel).into()
    })
  }
}

struct Lined {
  screen: Screen<Asks>,
  pressed: Arc<Mutex<Vec<WindowButton>>>,
}

impl Lined {
  fn new(theme: Theme, can_resize: bool) -> Self {
    let pressed = Arc::default();
    let mut screen = Screen::of_window::<BareWindow>(theme, BARE, |around| Bare {
      around,
      can_resize,
      pressed: Arc::clone(&pressed),
    });
    screen.settle();
    Self { screen, pressed }
  }

  fn corners(&self, theme: Theme) -> Option<f32> {
    let lines = in_the_colour_of_the_line_at_the_edge(&self.screen, theme);
    assert!(lines.len() < 2, "it is in one piece");
    let line = lines.first()?;
    let (width, height) = (BARE.0 as f32, BARE.1 as f32);
    assert_eq!((line.x, line.y, line.width, line.height), (0.0, 0.0, width, height));
    let border = line.border.unwrap();
    for side in [border.top, border.right, border.bottom, border.left] {
      assert_eq!(side.unwrap().width, 1.0);
    }
    let radius = line.border_radius.unwrap_or_default();
    assert_eq!(radius, BorderRadius::all(radius.top_left));
    Some(radius.top_left)
  }
}

fn in_the_colour_of_the_line_at_the_edge(screen: &Screen<Asks>, theme: Theme) -> Vec<Quad> {
  let color = Shade::Line.value(theme);
  let mut quads = screen.painted();
  quads.retain(|quad| {
    let is_line = quad
      .border
      .is_some_and(|border| border.top.is_some_and(|top| top.color == color));
    let is_strip = matches!(quad.content, QuadContent::Rect { color: fill, .. } if fill == color);
    let (right, bottom) = (quad.x + quad.width, quad.y + quad.height);
    let is_at_edge = quad.x <= 0.0 || quad.y <= 0.0 || right >= BARE.0 as f32 || bottom >= BARE.1 as f32;
    (is_line || is_strip) && is_at_edge
  });
  quads
}

#[test]
fn window_has_one_line_that_goes_round_its_corners() {
  for theme in [Theme::Dark, Theme::Light] {
    let mut lined = Lined::new(theme, true);
    assert_eq!(lined.corners(theme), Some(CORNERS));
    lined.screen.window().set_rounded_corners(false);
    lined.screen.settle();
    assert_eq!(lined.corners(theme), Some(0.0));
    lined.screen.window().set_rounded_corners(true);
    lined.screen.settle();
    assert_eq!(lined.corners(theme), Some(CORNERS));
  }
}

#[test]
fn window_has_its_line_over_what_dims_it() {
  let mut lined = Lined::new(Theme::Dark, true);
  lined.screen.dialogs.open(Asks::Question);
  lined.screen.settle();
  let quads = lined.screen.painted();
  let scrim = Shade::Scrim.value(Theme::Dark);
  let is_scrim = |quad: &Quad| matches!(quad.content, QuadContent::Rect { color, .. } if color == scrim);
  let scrims = quads.iter().filter(|quad| is_scrim(quad)).count();
  assert_eq!(scrims, 2, "of the title bar and of the page");
  let line = quads
    .iter()
    .position(|quad| quad.border.is_some() && quad.width == BARE.0 as f32);
  assert!(line > quads.iter().rposition(is_scrim), "{line:?}");
  assert_eq!(lined.corners(Theme::Dark), Some(CORNERS));
}

#[test]
fn window_leaves_every_press_to_what_is_below_its_line() {
  let (right, bottom) = (BARE.0 as f32 - 0.5, BARE.1 as f32 - 0.5);
  let mut lined = Lined::new(Theme::Dark, true);
  for at in [
    (0.5, 300.0),
    (right, 300.0),
    (450.0, bottom),
    (right, 0.5),
    (0.5, bottom),
  ] {
    assert!(lined.screen.click_drags(at), "the window is resized at {at:?}");
  }
  assert!(lined.pressed.lock().unwrap().is_empty());

  // As in one that fills the screen, but with the line, which is gone there.
  let mut lined = Lined::new(Theme::Dark, false);
  assert_eq!(lined.corners(Theme::Dark), Some(CORNERS));
  assert!(!lined.screen.click_drags((right, 0.5)));
  assert_eq!(*lined.pressed.lock().unwrap(), [WindowButton::Close]);
}
