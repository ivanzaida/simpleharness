use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::app::theme::IconSize;
use lurq::components::Row;
use lurq::layout::Alignment;
use lurq::ui::{Button, ButtonPart, ButtonSize};

use super::{dimmed_if, main, tip};
use crate::menu::Handle;
use crate::theme::{Radius, Shade};

const ARROW: f32 = 24.0;
const BETWEEN: (f32, f32) = (1.0, 16.0);

type OnMouse = Arc<dyn Fn(MouseEvent) + Send + Sync>;

/// Without an arrow it is one button. `sets` changes it before it is mounted, with `.id(..)` or `.loading(..)`.
pub fn split_button(label: &str, sets: impl FnOnce(Button) -> Button) -> SplitButton {
  SplitButton {
    does: sets(main(label).size(ButtonSize::Sm)),
    goes_down: None,
    arrow: None,
    is_dimmed: false,
  }
}

#[must_use = "it is an element once it is mounted"]
pub struct SplitButton {
  does: Button,
  goes_down: Option<OnMouse>,
  arrow: Option<Button>,
  is_dimmed: bool,
}

impl SplitButton {
  /// Of the button alone, not of the arrow.
  pub fn on_mouse_down(mut self, goes_down: impl Fn(MouseEvent) + Send + Sync + 'static) -> Self {
    self.goes_down = Some(Arc::new(goes_down));
    self
  }

  /// The focus stays where it is, unlike with `Button::disabled`.
  pub fn dimmed(mut self, is_dimmed: bool) -> Self {
    self.is_dimmed = is_dimmed;
    self
  }

  /// `can_open` is asked at each press.
  pub fn arrow(
    mut self,
    menu: &Handle,
    label: &str,
    can_open: impl Fn() -> bool + Send + Sync + 'static,
    sets: impl FnOnce(Button) -> Button,
  ) -> Self {
    let stays = move |event: MouseEvent| {
      if !can_open() {
        event.stop_immediate_propagation();
      }
    };
    let arrow = menu
      .on(main(label).on_click(stays))
      .size(ButtonSize::Sm)
      .icon("chevron-down")
      .icon_only(true)
      .tooltip(tip(label))
      .style(ButtonPart::Root, |style| {
        style.width(ARROW).corners(0.0, Radius::Lg, Radius::Lg, 0.0)
      })
      .style(ButtonPart::Icon, |style| style.square(IconSize::Xs));
    self.arrow = Some(sets(arrow));
    self
  }

  pub fn mount(self, ctx: &mut Ctx) -> Row {
    let has_arrow = self.arrow.is_some();
    let does = self.does.style(ButtonPart::Root, |style| {
      let style = style.opacity(1.0);
      match has_arrow {
        true => style.corners(Radius::Lg, 0.0, 0.0, Radius::Lg),
        false => style,
      }
    });
    let mut does = Row::new().child(does);
    if let Some(goes_down) = self.goes_down {
      does = does.on_mouse_down(move |event: MouseEvent| goes_down(event));
    }
    let arrow = self.arrow.map(|arrow| arrow.mount(ctx));
    let (width, height) = BETWEEN;
    let between = arrow
      .is_some()
      .then(|| Row::new().size(width, height).background(Shade::OnStrongLine));
    let whole = Row::new()
      .align_items(Alignment::Center)
      .rounded(Radius::Lg)
      .background(Shade::Strong)
      .child(does)
      .with_children(between)
      .with_children(arrow);
    dimmed_if(self.is_dimmed, whole)
  }
}
