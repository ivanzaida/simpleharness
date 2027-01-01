use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::ButtonSize;
use simpleharness_link::terminal::Runs;
use simpleharness_link::visible::written_out;

use super::Does;
use crate::browser::line;
use crate::clock::Clock;
use crate::controls::{quiet, symbol, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::cut;
use crate::signals::set;
use crate::theme::{Shade, Space, Type};

const HIGH: f32 = 36.0;
/// What is over sooner needs no button, which would only flash.
const LONG: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub(super) struct Above {
  pub folder: Arc<str>,
  /// `None` once the shell does not work.
  pub runs: Option<Runs>,
  pub is_asked: bool,
  pub screen: ElementRef,
  pub on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

impl PartialEq for Above {
  fn eq(&self, other: &Self) -> bool {
    (&self.folder, &self.runs, self.is_asked) == (&other.folder, &other.runs, other.is_asked)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Above> for Element {
  fn from(above: Above) -> Self {
    let runs = matches!(above.runs, Some(Runs::Programs(_) | Runs::Unknown));
    let key = if runs {
      "terminal-above-running"
    } else {
      "terminal-above"
    };
    Element::component_keyed::<LineAbove>(key, above)
  }
}

struct LineAbove {
  has_run_long: Signal<bool>,
}

impl Component for LineAbove {
  type Props = Above;

  fn create(ctx: &mut Ctx) -> Self {
    let now = Clock::of(ctx).now();
    let for_now = match &ctx.props::<Above>().runs {
      None | Some(Runs::Nothing) => None,
      Some(Runs::Unknown) => Some(Duration::ZERO),
      Some(Runs::Programs(running)) => Some(Duration::from_millis(now.saturating_sub(running.since))),
    };
    let has_run_long = ctx.signal(for_now.is_some_and(|for_now| for_now >= LONG));
    if let Some(left) = for_now.and_then(|for_now| LONG.checked_sub(for_now)) {
      let has_run_long = has_run_long.clone();
      ctx.create_timeout(left, move || set(&has_run_long, true)).start();
    }
    Self { has_run_long }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Above {
      folder,
      is_asked,
      screen,
      on_press,
      ..
    } = ctx.props::<Above>().clone();
    let words = Words::of(ctx);
    let has_button = self.has_run_long.get() && !is_asked;
    let agents = words.t("terminal.above.agents");
    let users = symbol("users").size(IconSize::Sm);
    let who = match has_button {
      true => tip(&agents).mount(ctx, Row::new().describe("a11y_name", agents.clone()).child(users)),
      false => Row::new()
        .flex_shrink(0.0)
        .spacing(Space::Xs)
        .align_items(Alignment::Center)
        .child(users)
        .child(Text::new(&agents).variant(Type::Label).color(Shade::Soft).nowrap())
        .into(),
    };
    let button = has_button.then(|| {
      let focus = ctx.focus_handle();
      let presses = Keys::of(ctx).presses().once("terminal-to-background", move || {
        focus.focus(&screen);
        on_press(Does::ToBackground);
      });
      let button = quiet(&words.t("terminal.above.to_background"))
        .size(ButtonSize::Sm)
        .id("terminal-to-background")
        .on_click(presses);
      tip(&words.t("terminal.above.to_background_says")).mount(ctx, button)
    });
    Row::new()
      .id("terminal-above")
      .width(Dimension::Pct(100.0))
      .height(HIGH)
      .flex_shrink(0.0)
      .padding_left(Space::Lg)
      .padding_right(if has_button { Space::Sm } else { Space::Lg })
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .border_bottom(line())
      .child(
        Row::new().id("terminal-folder").flex(1.0).min_width(0.0).child(
          cut(&written_out(&folder), Type::Label)
            .color(Shade::Soft)
            .keeps_its_end(),
        ),
      )
      .child(who)
      .with_children(button)
  }
}
