use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Text};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_link::visible::written_out;

use super::{ALL, line, strip};
use crate::controls::{main, plain, quiet, symbol};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::cut;
use crate::theme::{Shade, Space, Type};
use crate::words::agent_symbol;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
  Works,
  Waits,
  WaitsForAnswer,
  Out,
}

#[derive(Clone)]
pub struct AgentRow {
  pub agent: Arc<str>,
  pub at: At,
  pub around_last_stop: ElementRef,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for AgentRow {
  fn eq(&self, other: &Self) -> bool {
    (&self.agent, self.at) == (&other.agent, other.at) && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AgentRow> for Element {
  fn from(row: AgentRow) -> Self {
    Element::component_keyed::<InPage>("browser-agent", row)
  }
}

struct InPage;

impl Component for InPage {
  type Props = AgentRow;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AgentRow {
      agent,
      at,
      around_last_stop,
      on_press,
    } = ctx.props::<AgentRow>().clone();
    let words = Words::of(ctx);
    let (sign, says, does) = match at {
      At::Works => (agent_symbol(&agent), "browser.agent.uses", "browser.agent.take_over"),
      At::Waits => ("pause", "browser.agent.waits", "browser.agent.take_over"),
      At::WaitsForAnswer => ("pause", "browser.agent.waits_for_answer", "browser.agent.take_over"),
      At::Out => (agent_symbol(&agent), "browser.agent.is_out", "browser.agent.give_back"),
    };
    let presses = Keys::of(ctx).presses().once("browser-take-over", move || on_press());
    let button = quiet(&words.t(does))
      .size(ButtonSize::Sm)
      .id("browser-take-over")
      .on_click(presses);
    let says = Row::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .child(cut(&written_out(&agent), Type::Name).name())
      .child(cut(&words.t(says), Type::Label).detail());
    strip()
      .id("browser-agent")
      .padding_left(Space::Lg)
      .describe("a11y_role", "status")
      .child(symbol(sign).size(IconSize::Sm))
      .child(says)
      .child(Row::new().flex_shrink(0.0).ref_element(around_last_stop).child(button))
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
  Done,
  NotNow,
}

#[derive(Clone)]
pub struct AgentAsks {
  pub agent: Arc<str>,
  pub words: Arc<str>,
  pub note: Arc<str>,
  pub around_last_stop: ElementRef,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Reply) + Send + Sync>,
}

impl PartialEq for AgentAsks {
  fn eq(&self, other: &Self) -> bool {
    (&self.agent, &self.words, &self.note) == (&other.agent, &other.words, &other.note)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AgentAsks> for Element {
  fn from(asks: AgentAsks) -> Self {
    Element::component_keyed::<Asks>("browser-asks", asks)
  }
}

struct Asks;

impl Component for Asks {
  type Props = AgentAsks;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let asks = ctx.props::<AgentAsks>().clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let once = |id: &str, reply: Reply| {
      let on_press = asks.on_press.clone();
      keys.presses().once(id, move || on_press(reply))
    };
    let not_now = plain(&words.t("browser.agent.not_now"))
      .size(ButtonSize::Sm)
      .id("browser-not-now")
      .on_click(once("browser-not-now", Reply::NotNow));
    let done = main(&words.t("browser.agent.done"))
      .size(ButtonSize::Sm)
      .id("browser-done")
      .on_click(once("browser-done", Reply::Done));
    let says = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Xxs)
      .child(Text::new(&written_out(&asks.words)).variant(Type::Label.wrapped()))
      .child(
        Text::new(&written_out(&asks.note))
          .variant(Type::Caption.wrapped())
          .color(Shade::Soft),
      );
    let sign = Row::new()
      .flex_shrink(0.0)
      .padding_top((Type::Label.wrapped_line() - Space::Lg.px()) / 2.0)
      .child(symbol(agent_symbol(&asks.agent)));
    Column::new()
      .id("browser-asks")
      .width(ALL)
      .flex_shrink(0.0)
      .padding(Space::Sm)
      .spacing(Space::Sm)
      .border_bottom(line())
      .describe("a11y_role", "group")
      .describe("a11y_name", written_out(&asks.words).into_owned())
      .child(
        Row::new()
          .width(ALL)
          .padding_left(Space::Sm)
          .padding_top(Space::Xs)
          .spacing(Space::Sm)
          .align_items(Alignment::Start)
          .child(sign)
          .child(says),
      )
      .child(
        Row::new()
          .width(ALL)
          .spacing(Space::Sm)
          .justify(Justify::End)
          .child(not_now)
          .child(Row::new().ref_element(asks.around_last_stop.clone()).child(done)),
      )
  }
}
