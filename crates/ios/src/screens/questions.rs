use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, ScrollVertical, TextInputController};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::phone::{Answer, Choice, Picked as Given};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use super::asks::Answers;
use crate::look::{BUBBLE, MARGIN, PRESSED, Size, symbol, wrapped};
use crate::parts::buttons::{prominent_if, quiet};
use crate::parts::rows::{INSET, divided};
use crate::parts::sheet::{Inside, most};
use crate::parts::{ALL, field};

const ROWS: usize = 6;
const AROUND: f32 = 300.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Picked {
  ticked: Vec<usize>,
  own: String,
}

#[derive(Clone)]
pub struct Answering {
  at: Signal<usize>,
  picked: Signal<Vec<Picked>>,
  writes: Signal<bool>,
  own: Signal<String>,
}

impl Default for Answering {
  fn default() -> Self {
    Self {
      at: Signal::new(0),
      picked: Signal::new(Vec::new()),
      writes: Signal::new(false),
      own: Signal::new(String::new()),
    }
  }
}

impl PartialEq for Answering {
  fn eq(&self, other: &Self) -> bool {
    self.at.id() == other.at.id()
  }
}

impl Answering {
  pub fn begins(&self) {
    set(&self.at, 0);
    set(&self.picked, Vec::new());
    set(&self.writes, false);
    set(&self.own, String::new());
  }

  pub fn draw(&self, ctx: &mut Ctx, words: &Words, agent: &str, questions: &[Choice], answers: &Answers) -> Inside {
    let at = self.at.get().min(questions.len() - 1);
    let question = &questions[at];
    let picked = self.of(at);
    let asked = wrapped(&question.question, Size::Title3, Shade::Text).width(ALL);
    if self.writes.get() {
      return self.own_words(ctx, words, agent, asked.into(), at, questions, answers);
    }
    let mut parts: Vec<Element> = vec![asked.into()];
    if question.several {
      parts.push(wrapped(&words.t("sheets.all_that_fit"), Size::Subhead, Shade::Soft).into());
    }
    parts.push(self.choices(words, question, at, &picked));
    let parts = Column::new().width(ALL).spacing(12.0).with_children(parts);
    let parts = ScrollVertical::new(parts)
      .id("question")
      .width(ALL)
      .max_height(most(ctx, AROUND));
    let title = match questions.len() {
      1 => words.t_args("sheets.asks", [("agent", agent)]),
      all => {
        let (number, all) = ((at + 1).to_string(), all.to_string());
        words.t_args(
          "sheets.asks_several",
          [("agent", agent), ("number", &*number), ("all", &*all)],
        )
      }
    };
    Inside {
      title,
      back: None,
      parts: vec![parts.into()],
      last: self.buttons(words, at, questions, answers, &picked),
    }
  }

  fn of(&self, at: usize) -> Picked {
    self.picked.get().get(at).cloned().unwrap_or_default()
  }

  fn changes(&self, at: usize, how: impl FnOnce(&mut Picked)) {
    self.picked.update(|picked| {
      if picked.len() <= at {
        picked.resize(at + 1, Picked::default());
      }
      how(&mut picked[at]);
    });
  }

  fn buttons(&self, words: &Words, at: usize, questions: &[Choice], answers: &Answers, picked: &Picked) -> Element {
    let is_last = at + 1 == questions.len();
    let back = (at > 0).then(|| {
      let own = self.at.clone();
      quiet("question-back", &words.t("sheets.back"), Shade::Text, move || {
        own.set(at - 1)
      })
    });
    let (own, all, gives) = (self.clone(), questions.to_vec(), answers.clone());
    let skip = quiet("skip", &words.t("sheets.skip"), Shade::Text, move || {
      own.changes(at, |picked| *picked = Picked::default());
      own.goes_on(at, &all, &gives);
    });
    let (own, all, gives) = (self.clone(), questions.to_vec(), answers.clone());
    let label = if is_last { "sheets.answer" } else { "sheets.next" };
    let next = prominent_if(!picked.ticked.is_empty(), "answer", &words.t(label), move || {
      own.goes_on(at, &all, &gives);
    });
    let each = back.into_iter().chain([skip, next]);
    let each = each.map(|button| Column::new().flex(1.0).child(button));
    Row::new()
      .width(ALL)
      .spacing(8.0)
      .with_children(each.collect::<Vec<_>>())
      .into()
  }

  fn goes_on(&self, at: usize, questions: &[Choice], answers: &Answers) {
    if at + 1 < questions.len() {
      self.at.set(at + 1);
      return;
    }
    let picked = self.picked.get_untracked();
    let all = questions.iter().enumerate().map(|(at, question)| match picked.get(at) {
      Some(picked) => given(question, picked),
      None => Given::default(),
    });
    answers.gives(Answer::Picked { all: all.collect() });
  }

  fn choices(&self, words: &Words, question: &Choice, at: usize, picked: &Picked) -> Element {
    let own_words = question.options.len();
    let own_note = match &*picked.own {
      "" => words.t("sheets.write_your_answer"),
      own => own.into(),
    };
    let offered = question.options.iter().map(|choice| {
      let note = (!choice.note.is_empty()).then(|| choice.note.as_str().into());
      (choice.label.as_str().into(), note)
    });
    let offered = offered.chain([(words.t("sheets.own_words"), Some(own_note))]);
    let rows = offered.enumerate().map(|(number, (says, note))| {
      let is_ticked = picked.ticked.contains(&number);
      let note = note.map(|note: Arc<str>| wrapped(&note, Size::Subhead, Shade::Soft));
      let both = Column::new()
        .flex(1.0)
        .min_width(0.0)
        .spacing(2.0)
        .child(wrapped(&says, Size::Body, Shade::Text))
        .with_children(note);
      let mark = match (question.several, is_ticked) {
        (true, true) => Some(symbol("square-check").size(20.0).color(Shade::Text)),
        (true, false) => Some(symbol("square").size(20.0).color(Shade::Soft)),
        (false, true) => Some(symbol("check").size(20.0).color(Shade::Text)),
        (false, false) => None,
      };
      let (before, after) = if question.several { (mark, None) } else { (None, mark) };
      let (own, several) = (self.clone(), question.several);
      Button::empty()
        .id(format!("choice-{number}"))
        .width(ALL)
        .padding_horizontal(MARGIN)
        .padding_vertical(14.0)
        .spacing(12.0)
        .align_items(Alignment::Center)
        .active(|style| style.opacity(PRESSED))
        .with_children(before)
        .child(both)
        .with_children(after)
        .on_click(move |_| {
          if number == own_words {
            let written = own.picked.with_untracked(|picked| picked.get(at).cloned());
            own.own.set(written.unwrap_or_default().own);
            own.writes.set(true);
            return;
          }
          own.changes(at, |picked| match several {
            true if picked.ticked.contains(&number) => picked.ticked.retain(|ticked| *ticked != number),
            true => picked.ticked.push(number),
            false => picked.ticked = vec![number],
          });
        })
        .into()
    });
    let left = if question.several { INSET } else { MARGIN };
    divided(Shade::Raised2, left, rows.collect::<Vec<_>>())
  }

  #[expect(clippy::too_many_arguments, reason = "all of it is what the page shows or leads to")]
  fn own_words(
    &self,
    ctx: &mut Ctx,
    words: &Words,
    agent: &str,
    asked: Element,
    at: usize,
    questions: &[Choice],
    answers: &Answers,
  ) -> Inside {
    let (own, all, gives) = (self.clone(), questions.to_vec(), answers.clone());
    let is_only_one = questions.len() == 1;
    let label = if is_only_one { "sheets.answer" } else { "sheets.done" };
    let done = Done {
      text: self.own.clone(),
      label,
      does: Arc::new(move || {
        let question = &all[at];
        let (last, text) = (question.options.len(), own.own.get_untracked().trim().to_owned());
        own.changes(at, |picked| {
          if question.several {
            picked.ticked.retain(|ticked| *ticked != last);
          } else {
            picked.ticked.clear();
          }
          picked.ticked.push(last);
          picked.own = text;
        });
        own.writes.set(false);
        if is_only_one {
          own.goes_on(at, &all, &gives);
        }
      }),
    };
    let back = self.writes.clone();
    Inside {
      title: words.t_args("sheets.asks", [("agent", agent)]),
      back: Some(Box::new(move || back.set(false))),
      parts: vec![asked, ctx.mount_keyed::<OwnWords>("own-words", Text(self.own.clone()))],
      last: ctx.mount_keyed::<DoneButton>("own-done", done),
    }
  }
}

fn given(question: &Choice, picked: &Picked) -> Given {
  let mut ticked = picked.ticked.clone();
  ticked.sort_unstable();
  let labels = ticked.iter().filter_map(|number| question.options.get(*number));
  let has_own_words = ticked.contains(&question.options.len());
  Given {
    labels: labels.map(|offered| offered.label.clone()).collect(),
    words: has_own_words.then(|| picked.own.clone()),
  }
}

#[derive(Clone)]
struct Text(Signal<String>);

impl PartialEq for Text {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct OwnWords {
  field: TextInputController,
}

impl Component for OwnWords {
  type Props = Text;

  fn create(ctx: &mut Ctx) -> Self {
    let field = TextInputController::new();
    field.focus(ctx);
    Self { field }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let text = ctx.props::<Text>().0.clone();
    let hint = Words::of(ctx).t("sheets.write_your_answer");
    let field = field(ctx, "own-words", text, &hint, Size::Body.wrapped())
      .controller(self.field.clone())
      .multiline()
      .rows(1, ROWS)
      .width(ALL);
    Column::new()
      .width(ALL)
      .padding_vertical(15.0)
      .padding_horizontal(MARGIN)
      .rounded(BUBBLE)
      .background(Shade::Panel)
      .border_inside(1.0, Shade::Focus)
      .child(field)
  }
}

#[derive(Clone)]
struct Done {
  text: Signal<String>,
  label: &'static str,
  does: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Done {
  fn eq(&self, other: &Self) -> bool {
    self.text.id() == other.text.id() && self.label == other.label && Arc::ptr_eq(&self.does, &other.does)
  }
}

struct DoneButton;

impl Component for DoneButton {
  type Props = Done;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Done { text, label, does } = ctx.props::<Done>().clone();
    let may = text.with(|text| !text.trim().is_empty());
    prominent_if(may, "own-done", &Words::of(ctx).t(label), move || does())
  }
}
