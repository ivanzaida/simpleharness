use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Row};
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::dialogs::Own;
use simpleharness_ui::menu::{Handle, menu};
use simpleharness_ui::window::{Around, chrome, title_bar};

use super::{SIZE, lines};
use crate::support::Screen;

const AWAY: f32 = 14.0;

#[derive(Clone)]
struct Low {
  around: Around<Own>,
  button: f32,
  lines: usize,
  placement: Placement,
}

impl PartialEq for Low {
  fn eq(&self, other: &Self) -> bool {
    self.around.theme.id() == other.around.theme.id()
  }
}

struct Window(Around<Own>);

impl Component for Window {
  type Props = Low;

  fn create(ctx: &mut Ctx) -> Self {
    let around = ctx.props::<Low>().around.clone();
    around.provide(ctx);
    Self(around)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let low = ctx.props::<Low>().clone();
    self.0.window(ctx, chrome(title_bar::<Own>(Row::new())), move |_| {
      Element::component_with::<Opens>(low.clone(), Vec::new())
    })
  }
}

struct Opens(Handle);

impl Component for Opens {
  type Props = Low;

  fn create(ctx: &mut Ctx) -> Self {
    Self(Handle::new(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let low = ctx.props::<Low>().clone();
    let menu = menu(&self.0)
      .id("menu")
      .placement(low.placement)
      .offset(0.0, AWAY)
      .items(lines(low.lines));
    Column::new()
      .padding_top(low.button)
      .child(self.0.on(menu_button("Opens")).id("opens").mount(ctx))
      .child(menu)
  }
}

#[test]
fn menus_cover_neither_their_button_nor_the_title_bar() {
  let (width, high) = (SIZE.0, 480);
  for placement in [Placement::TopStart, Placement::BottomStart] {
    for button in [60.0, 160.0, 180.0, 200.0, 300.0, 380.0] {
      for lines in [2, 5, 40] {
        let mut screen = Screen::of_window::<Window>(Theme::Dark, (width, high), move |around| Low {
          around,
          button,
          lines,
          placement,
        });
        screen.click("opens");
        screen.settle();
        let (menu, button) = (screen.bounds("menu"), screen.bounds("opens"));
        let of = format!("{lines} lines {placement:?} at {}: {menu:?}", button.y);
        let bar = screen.window().title_bar_inset();
        let (above, below) = (
          button.y - AWAY - bar,
          high as f32 - button.y - button.height - AWAY,
        );
        let is_above = menu.y + menu.height == button.y - AWAY;
        assert!(is_above || menu.y == button.y + button.height + AWAY, "{of}");
        assert!(bar > 0.0 && menu.y >= bar && menu.y + menu.height <= high as f32, "{of}");
        if lines == 40 {
          assert_eq!(menu.height, above.max(below) - 8.0, "{of}");
        }
      }
    }
  }
}
