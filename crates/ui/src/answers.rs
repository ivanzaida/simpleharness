use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Text};
use lurq::core::{ElementRef, RectObserver, Signal};
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::question::Picked;
use simpleharness_link::visible::written_out;

use crate::controls::focus;
use crate::i18n::Words;
use crate::question::Answer;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);

impl Answer {
  pub fn for_card(question: &str, picked: &Picked) -> Self {
    let labels = picked.labels.iter().map(|label| {
      let lines = label.split(['\r', '\n']).map(|line| line.trim_matches([' ', '\t']));
      lines.filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
    });
    let labels = labels.collect::<Vec<_>>().join(", ");
    let words = picked.words.as_deref().unwrap_or_default().trim();
    let said = match (labels.is_empty(), words.is_empty()) {
      (true, true) => None,
      (true, false) => Some(words.to_owned()),
      (false, true) => Some(labels),
      (false, false) => Some(format!("{labels}\n{words}")),
    };
    Self {
      question: question.to_owned(),
      said,
    }
  }
}

pub struct Answers {
  pub id: String,
  pub answers: Arc<[Answer]>,
  pub closed: bool,
}

impl From<Answers> for Element {
  fn from(card: Answers) -> Self {
    let pairs = card.answers.iter().enumerate().map(|(at, answer)| {
      let id = format!("{}-{at}", card.id);
      let pair = Pair {
        id: id.clone(),
        answer: answer.clone(),
        closed: card.closed,
      };
      Element::component_keyed::<QuestionAndAnswer>(id, pair)
    });
    Column::new()
      .width(ALL)
      .spacing(Space::Md)
      .padding_horizontal(Space::Lg)
      .padding_vertical(Space::Md)
      .rounded(Radius::Xl)
      .border_inside(1.0, Shade::Line)
      .with_children(pairs)
      .id(card.id)
      .into()
  }
}

#[derive(Clone, PartialEq)]
struct Pair {
  id: String,
  answer: Answer,
  closed: bool,
}

struct QuestionAndAnswer {
  question: ElementRef,
  is_long: Signal<bool>,
  is_open: Signal<bool>,
  _measuring: RectObserver,
}

impl Component for QuestionAndAnswer {
  type Props = Pair;

  fn create(ctx: &mut Ctx) -> Self {
    let question = ElementRef::new();
    let (is_long, is_open) = (ctx.signal(false), ctx.signal(false));
    let measuring = question.add_rect_observer_before_paint({
      let (question, is_long, is_open) = (question.clone(), is_long.clone(), is_open.clone());
      move |_| {
        if !is_open.get_untracked() {
          set(&is_long, question.text_cut());
        }
      }
    });
    Self {
      question,
      is_long,
      is_open,
      _measuring: measuring,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Pair { id, answer, closed } = ctx.props::<Pair>();
    let words = Words::of(ctx);
    let question = written_out(&answer.question);
    let (said, shade) = match &answer.said {
      Some(said) => (written_out(said).into_owned(), Shade::Text),
      None if *closed => (words.t("answers.closed").to_string(), Shade::Soft),
      None => (words.t("question.not_answered").to_string(), Shade::Soft),
    };
    let name = words.t_args("answers.pair", [("question", &*question), ("answer", &*said)]);
    let open = self.is_open.get();
    let prompt = Text::new(&question)
      .variant(Type::Label.wrapped())
      .color(Shade::Soft)
      .width(ALL)
      .max_lines(if open { 0 } else { 2 })
      .ref_element(self.question.clone());
    let prompt: Element = if self.is_long.get() {
      let toggle = self.is_open.clone();
      Button::empty()
        .id(format!("{id}-question"))
        .width(ALL)
        .rounded(Radius::Sm)
        .focus_visible(|style| style.outline(focus()))
        .cursor(CursorIcon::Pointer)
        .tab_index(0)
        .describe("a11y_role", "button")
        .describe("a11y_name", &*name)
        .describe("a11y_expanded", if open { "true" } else { "false" })
        .on_click(move |_| toggle.update(|open| *open = !*open))
        .child(prompt)
        .into()
    } else {
      prompt.selectable(true).into()
    };
    Column::new()
      .id(id.as_str())
      .width(ALL)
      .spacing(Space::Xxs)
      .describe("a11y_role", "group")
      .describe("a11y_name", &*name)
      .child(prompt)
      .child(
        Text::new(&said)
          .variant(Type::Label.wrapped())
          .color(shade)
          .selectable(true),
      )
  }
}
