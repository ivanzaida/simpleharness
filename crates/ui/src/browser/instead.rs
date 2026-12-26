use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextAlign;
use lurq::node::Element;
use lurq::ui::{Button, ButtonSize};
use simpleharness_link::visible::written_out;

use super::ALL;
use crate::controls::{plain, quiet};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::theme::{Shade, Space, Type};

const WIDEST: f32 = 400.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
  Expired,
  OtherSite,
  Unknown,
  TakenBack,
  Other,
}

impl Fault {
  pub(super) fn says(self, words: &Words) -> Arc<str> {
    words.t(match self {
      Self::Expired => "browser.instead.certificate.expired",
      Self::OtherSite => "browser.instead.certificate.other_site",
      Self::Unknown => "browser.instead.certificate.unknown",
      Self::TakenBack => "browser.instead.certificate.back",
      Self::Other => "browser.instead.certificate.other",
    })
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
  NoInternet,
  NotThere {
    site: Arc<str>,
  },
  NoAnswer {
    site: Arc<str>,
    is_here: bool,
    was_of: Option<Arc<str>>,
  },
  NotStarted,
  NotLoaded,
  Crashed,
  Stuck,
  Certificate(Fault),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
  LoadAgain,
  Stop,
  Start,
  ShowOutput,
  OpenAnyway,
  Back,
}

#[derive(Clone)]
pub struct Instead {
  pub why: Why,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

impl PartialEq for Instead {
  fn eq(&self, other: &Self) -> bool {
    self.why == other.why && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Instead> for Element {
  fn from(instead: Instead) -> Self {
    Element::component_keyed::<Drawn>("browser-instead", instead)
  }
}

struct Drawn;

impl Component for Drawn {
  type Props = Instead;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Instead { why, on_press } = ctx.props::<Instead>().clone();
    let words = Words::of(ctx);
    let (title, says) = why.says(&words);
    let presses = Keys::of(ctx).presses().clone();
    let button = |of: fn(&str) -> Button, does: Does| {
      let (id, label) = does.named(&why);
      let on_press = on_press.clone();
      of(&match label {
        Label::Plain(label) => words.t(label),
        Label::Of(label, agent) => words.t_args(label, [("agent", written_out(&agent))]),
      })
      .size(ButtonSize::Sm)
      .id(id)
      .on_click(presses.once(id, move || on_press(does)))
    };
    let buttons: Vec<Button> = match &why {
      Why::NoInternet | Why::NotThere { .. } => Vec::new(),
      Why::NoAnswer { was_of: Some(_), .. } => vec![button(quiet, Does::Start), button(plain, Does::ShowOutput)],
      Why::NoAnswer { was_of: None, .. } | Why::NotStarted | Why::NotLoaded | Why::Crashed => {
        vec![button(quiet, Does::LoadAgain)]
      }
      Why::Stuck => vec![button(quiet, Does::Stop)],
      Why::Certificate(_) => vec![button(plain, Does::OpenAnyway), button(quiet, Does::Back)],
    };
    let buttons = (!buttons.is_empty()).then(|| {
      Row::new()
        .padding_top(Space::Sm)
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .with_children(buttons)
    });
    let text = |says: &str, of: Type, shade: Shade| {
      Text::new(says)
        .variant(of.wrapped())
        .color(shade)
        .text_align(TextAlign::Center)
    };
    let says = says.map(|says| text(&says, Type::Label, Shade::Soft));
    let card = Column::new()
      .max_width(WIDEST)
      .align_items(Alignment::Center)
      .spacing(Space::Xxs)
      .describe("a11y_role", "status")
      .child(text(&title, Type::Strong, Shade::Text))
      .with_children(says)
      .with_children(buttons);
    Column::new()
      .id("browser-instead")
      .size(ALL, ALL)
      .padding(Space::Lg)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .background(Shade::Panel)
      .child(card)
  }
}

enum Label {
  Plain(&'static str),
  Of(&'static str, Arc<str>),
}

impl Does {
  fn named(self, why: &Why) -> (&'static str, Label) {
    let agent = match why {
      Why::NoAnswer {
        was_of: Some(agent), ..
      } => agent.clone(),
      _ => Arc::default(),
    };
    match self {
      Self::LoadAgain => ("browser-load-again", Label::Plain("browser.instead.load_again")),
      Self::Stop => ("browser-stop-script", Label::Plain("browser.instead.stop")),
      Self::Start => ("browser-start-server", Label::Of("browser.instead.start", agent)),
      Self::ShowOutput => ("browser-show-output", Label::Plain("browser.instead.output")),
      Self::OpenAnyway => ("browser-open-anyway", Label::Plain("browser.instead.open_anyway")),
      Self::Back => ("browser-go-back", Label::Plain("browser.instead.back")),
    }
  }
}

impl Why {
  fn says(&self, words: &Words) -> (Arc<str>, Option<Arc<str>>) {
    let (title, says) = match self {
      Self::NoInternet => (
        words.t("browser.instead.no_internet"),
        words.t("browser.instead.no_internet_says"),
      ),
      Self::NotThere { site } => (
        words.t_args("browser.instead.not_there", [("site", written_out(site))]),
        words.t("browser.instead.not_there_says"),
      ),
      Self::NoAnswer { site, is_here, was_of } => (
        words.t_args("browser.instead.no_answer", [("site", written_out(site))]),
        match (was_of, is_here) {
          (Some(agent), _) => words.t_args("browser.instead.no_answer_since", [("agent", written_out(agent))]),
          (None, true) => words.t("browser.instead.no_answer_here"),
          (None, false) => words.t("browser.instead.no_answer_elsewhere"),
        },
      ),
      Self::NotStarted => (
        words.t("browser.instead.not_started"),
        words.t("browser.instead.not_started_says"),
      ),
      Self::NotLoaded => return (words.t("browser.instead.not_loaded"), None),
      Self::Crashed => (
        words.t("browser.instead.crashed"),
        words.t("browser.instead.crashed_says"),
      ),
      Self::Stuck => (words.t("browser.instead.stuck"), words.t("browser.instead.stuck_says")),
      Self::Certificate(fault) => (words.t("browser.instead.certificate.title"), fault.says(words)),
    };
    (title, Some(says))
  }
}
