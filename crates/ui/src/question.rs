mod round;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::app::window::WindowHandle;
use lurq::components::{self, Column, Row, ScrollVertical, Stack, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::{Justify, ScrollState, Sticky};
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, FocusGroup, Style};
use lurq::ui::ButtonSize;
use simpleharness_link::question::Picked;
use simpleharness_link::visible::written_out;

pub use self::round::{End, Round};
use crate::approval::more_wait;
use crate::controls::scrolled::WheelWithin;
use crate::controls::{focus, growing, icon_button, main, plain};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::cut;
use crate::signals::{Watching, set};
use crate::theme::{NOT_NOW, Radius, Shade, Space, Type, height, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
const MARK: f32 = 16.0;
/// Half as wide as the circle, which takes 22 of the 24 parts that a symbol is wide. That of the symbol `circle-dot` is hard to see.
const DOT: f32 = MARK * 22.0 / 24.0 / 2.0;
const LINE: f32 = 20.0;
const OWN_WORDS: usize = 6;
const DIGIT: f32 = 8.0;
const OF: f32 = 20.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
  pub question: String,
  pub said: Option<String>,
}

impl Answer {
  pub fn of(question: &str, picked: &Picked) -> Self {
    let labels = picked.labels.join(" · ");
    let words = picked.words.as_deref().unwrap_or_default().trim();
    let said: Vec<&str> = [&*labels, words].into_iter().filter(|said| !said.is_empty()).collect();
    Self {
      question: question.to_owned(),
      said: (!said.is_empty()).then(|| said.join("\n")),
    }
  }
}

pub fn answers(words: &Words, answers: &[Answer]) -> Element {
  let not_answered = words.t("question.not_answered");
  let answers = answers.iter().map(|answer| {
    let (said, shade) = match &answer.said {
      Some(said) => (&**said, Shade::Text),
      None => (&*not_answered, Shade::Soft),
    };
    let says = |text: &str, shade: Shade| {
      Text::new(&written_out(text))
        .variant(Type::Label.wrapped())
        .color(shade)
        .selectable(true)
    };
    Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .child(says(&answer.question, Shade::Soft))
      .child(says(said, shade))
  });
  Column::new()
    .width(ALL)
    .spacing(Space::Md)
    .padding_horizontal(Space::Md)
    .padding_vertical(Space::Sm)
    .rounded(Radius::Lg)
    .background(Shade::Frame)
    .border_inside(1.0, Shade::Line)
    .with_children(answers)
    .into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
  pub name: String,
  pub note: Option<String>,
}

pub fn choice(
  id: &str,
  choice: &Choice,
  is_one_of_several: bool,
  is_chosen: bool,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  Element::from(choice_row(choice, is_one_of_several, is_chosen, on_click)).id(id)
}

fn choice_row(
  choice: &Choice,
  is_one_of_several: bool,
  is_chosen: bool,
  on_click: impl Fn() + Send + Sync + 'static,
) -> components::Button {
  let symbol = match (is_one_of_several, is_chosen) {
    (false, _) => "circle",
    (true, false) => "square",
    (true, true) => "square-check",
  };
  let shade = if is_chosen { Shade::Text } else { Shade::Soft };
  let dot = (is_chosen && !is_one_of_several).then(|| {
    Row::new()
      .absolute_position((MARK - DOT) / 2.0, (LINE - DOT) / 2.0)
      .size(DOT, DOT)
      .rounded(Radius::Full)
      .background(shade)
  });
  let name = written_out(&choice.name);
  let note = choice.note.as_deref().filter(|note| !note.is_empty()).map(|note| {
    Text::new(&written_out(note))
      .variant(Type::Caption.wrapped())
      .color(Shade::Soft)
  });
  let words = Column::new()
    .flex(1.0)
    .min_width(0.0)
    .spacing(Space::Xxs)
    .child(Text::new(&name).variant(Type::Label.wrapped()))
    .with_children(note);
  components::Button::empty()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding(Space::Sm)
    .rounded(Radius::Md)
    .hovered(|style| style.background(Shade::Raised2))
    .focus_visible(|style| style.outline(focus()))
    .disabled_style(Style::new().opacity(NOT_NOW).cursor(CursorIcon::Default))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", if is_one_of_several { "checkbox" } else { "radio" })
    .describe("a11y_name", &*name)
    .describe("a11y_checked", if is_chosen { "true" } else { "false" })
    .on_click(move |_| on_click())
    .child(mark(symbol, IconSize::Md, shade, LINE).with_children(dot))
    .child(words)
}

fn mark(symbol: &'static str, size: IconSize, shade: Shade, high: f32) -> Row {
  Row::new()
    .size(MARK, high)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .child(icon(symbol).size(size).color(shade))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Choice(usize),
  Before,
  After,
  Skip,
  Answer,
  Close,
}

#[derive(Clone)]
pub struct Question {
  pub id: Arc<str>,
  pub agent: String,
  /// `None` if the agent of the chat asks itself.
  pub asked_by: Option<String>,
  pub waiting_behind: usize,
  pub asks: String,
  pub placeholder: Option<String>,
  pub choices: Arc<[Choice]>,
  pub takes_several: bool,
  pub chosen: Vec<usize>,
  /// One for each question, by which the card knows that it is another one.
  pub own_words: Signal<String>,
  /// "2 of 3", if there is more than one.
  pub place: Option<(usize, usize)>,
  pub is_busy: bool,
  pub refused: Option<String>,
  /// Made once, in `create`: a new one in each `render` would render the card each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
  /// The card takes no focus when it comes: whoever wants it there moves it to this.
  pub begins: Option<ElementRef>,
}

impl PartialEq for Question {
  fn eq(&self, other: &Self) -> bool {
    let begins = |question: &Self| question.begins.as_ref().map(|begins| begins.focus_signal().id());
    self.placeholder == other.placeholder
      && (&self.id, &self.agent, &self.asked_by, &self.asks) == (&other.id, &other.agent, &other.asked_by, &other.asks)
      && (&self.choices, self.takes_several, &self.chosen) == (&other.choices, other.takes_several, &other.chosen)
      && (self.place, self.is_busy, &self.refused) == (other.place, other.is_busy, &other.refused)
      && self.waiting_behind == other.waiting_behind
      && self.own_words.id() == other.own_words.id()
      && Arc::ptr_eq(&self.on_press, &other.on_press)
      && begins(self) == begins(other)
  }
}

impl From<Question> for Element {
  fn from(question: Question) -> Self {
    Element::component_keyed::<Card>(question.id.clone(), question)
  }
}

impl Question {
  fn on(&self, press: Press) -> impl Fn() + Send + Sync + 'static {
    let on_press = self.on_press.clone();
    move || on_press(press)
  }

  fn once(&self, keys: &Keys, name: &str, press: Press) -> impl Fn() + Send + Sync + 'static {
    let (control, on_press) = (keys.presses().control(&self.of_this_one(name)), self.on(press));
    move || {
      if control.hears() {
        on_press();
      }
    }
  }

  fn turns(
    &self,
    keys: &Keys,
    name: &str,
    press: Press,
    is_pressed: &Arc<AtomicBool>,
  ) -> impl Fn(MouseEvent) + Send + Sync + 'static {
    let (on_press, is_pressed) = (self.on(press), is_pressed.clone());
    let control = match press {
      // Those of the next question stand in the same place. An arrow stays the same control, to leaf on quickly.
      Press::Skip | Press::Answer | Press::Close => self.of_this_one(name),
      _ => self.part(name),
    };
    keys.presses().once(&control, move || {
      is_pressed.store(true, Ordering::Relaxed);
      on_press();
    })
  }

  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }

  fn of_this_one(&self, name: &str) -> String {
    format!("{}-{}", self.part(name), self.own_words.id())
  }
}

struct Card {
  keys: Keys,
  high: Signal<f32>,
  scrolls: Signal<bool>,
  watching: Watching,
  card: ElementRef,
  begins: ElementRef,
  arrows: ElementRef,
  scrolled: ScrollState,
  asked: AtomicUsize,
  is_pressed: Arc<AtomicBool>,
  /// A press gives the focus without showing it, and of that `focus_visible_within` knows nothing.
  has_key: Arc<AtomicBool>,
}

impl Component for Card {
  type Props = Question;

  fn create(ctx: &mut Ctx) -> Self {
    let window = ctx
      .use_context::<WindowHandle>()
      .expect("the outermost component provides what is around the page");
    let asked = ctx.props::<Question>().own_words.id();
    Self {
      keys: Keys::of(ctx),
      high: ctx.signal(window.info().logical_height()),
      scrolls: ctx.signal(false),
      watching: Watching::default(),
      card: ElementRef::new(),
      begins: ElementRef::new(),
      arrows: ElementRef::new(),
      scrolled: ScrollState::new(),
      asked: AtomicUsize::new(asked),
      is_pressed: Arc::default(),
      has_key: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let question = ctx.props::<Question>().clone();
    self.goes_on(ctx, &question);
    let closes = {
      let (keys, close, is_busy) = (self.keys.clone(), question.on(Press::Close), question.is_busy);
      let has_key = self.has_key.clone();
      move |event: KeyboardEvent| {
        has_key.store(event.focus_within || !event.text_input_focused, Ordering::Relaxed);
        if event.key == "Escape" && event.focus_within && !event.composing && !keys.is_held() {
          event.stop_propagation();
          event.prevent_default();
          if !is_busy {
            close();
          }
        }
      }
    };
    let refused = question
      .refused
      .as_deref()
      .map(|why| Text::new(why).variant(Type::Label.wrapped()).color(Shade::Attention));
    let refused = refused.map(|why| Row::new().padding_horizontal(Space::Sm).child(why));
    Column::new()
      .id(&*question.id)
      .ref_element(self.card.clone())
      .width(ALL)
      .max_height(self.high.get() / 2.0)
      .spacing(Space::Sm)
      .padding(Space::Sm)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "group")
      .describe("a11y_name", &*written_out(&question.asks))
      .on_key_down(closes)
      .child(self.body(ctx, &question))
      .with_children(refused)
      .child(self.own_words(&Words::of(ctx), &question))
      .child(ctx.mount::<Height>(HeightProps(self.high.clone())))
  }
}

impl Card {
  /// The button that was pressed can be dimmed in the next question. Ctrl+Enter leaves the focus in a field that is elsewhere.
  fn goes_on(&self, ctx: &Ctx, question: &Question) {
    let asked = question.own_words.id();
    if self.asked.swap(asked, Ordering::Relaxed) == asked {
      return;
    }
    self.scrolled.set_scroll_pending(0.0, 0.0);
    let is_in = |part: &ElementRef| part.focus_visible_within_signal().get_untracked();
    let can_go_both_ways = question.place.is_some_and(|(at, of)| 1 < at && at < of);
    let (is_pressed, begins) = (self.is_pressed.swap(false, Ordering::Relaxed), self.begins(question));
    let has_key = self.has_key.swap(false, Ordering::Relaxed);
    match (is_in(&self.card), is_in(&self.arrows) && can_go_both_ways) {
      (true, false) => ctx.focus_visible(begins),
      (false, _) if is_pressed => ctx.focus(begins),
      (false, _) if has_key => ctx.focus_visible(begins),
      _ => {}
    }
  }

  fn begins<'a>(&'a self, question: &'a Question) -> &'a ElementRef {
    question.begins.as_ref().unwrap_or(&self.begins)
  }

  fn body(&self, ctx: &mut Ctx, question: &Question) -> Element {
    let (texts, scrolls) = (Words::of(ctx), self.scrolls.get());
    let (room, content) = (ctx.element_ref(), ctx.element_ref());
    self.watching.watches_only([&room, &content], {
      let (room, content, scrolls) = (room.clone(), content.clone(), self.scrolls.clone());
      move || set(&scrolls, content.height() > room.height() + 0.5)
    });
    let on_top = self.on_top(ctx, question);
    let asked_by = question.asked_by.as_deref().map(|asked_by| {
      Row::new()
        .height(height::ROW)
        .max_width(Dimension::Pct(50.0))
        .align_items(Alignment::Center)
        .child(cut(asked_by, Type::Label))
    });
    let hint = question.takes_several.then(|| {
      Text::new(&texts.t("question.choose_all"))
        .variant(Type::Caption.wrapped())
        .color(Shade::Soft)
    });
    let words = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Xxs)
      .padding_vertical(Space::Xs)
      .child(Text::new(&written_out(&question.asks)).variant(Type::Strong.wrapped()))
      .with_children(hint)
      .with_children((question.waiting_behind > 0).then(|| more_wait(&texts, question.waiting_behind)));
    let heading = Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Start)
      .padding_left(Space::Sm)
      .padding_right(room_on_top(&texts, question.place) + Space::Sm.px())
      .child(mark(
        words::agent_symbol(&question.agent),
        IconSize::Sm,
        Shade::Soft,
        height::ROW,
      ))
      .with_children(asked_by)
      .child(words);
    let mut whole = Column::new().width(ALL).spacing(Space::Sm).child(heading);
    if !question.choices.is_empty() {
      whole = whole.child(self.choices(question, scrolls));
    }
    // It stays while the rest scrolls, and what stays is drawn over what comes after it.
    let content = Stack::new()
      .ref_element(content)
      .width(ALL)
      .stack_align(StackAlignment::TopEnd)
      .child(on_top.sticky(Sticky::top(0.0)))
      .child(whole);
    let mut body = ScrollVertical::new(content)
      .with_scroll_state(self.scrolled.clone())
      .scrollbars_clear_of_sticky(true)
      .middle_button_autoscroll(true)
      .on_scroll(WheelWithin::takes(ctx))
      .ref_element(room)
      .width(ALL)
      .min_height(height::ROW)
      .flex_shrink(1.0);
    if scrolls {
      // What is above the first answer is reached by no other key.
      body = body
        .border_bottom(Border::inside(1.0, Shade::Line))
        .tab_index(0)
        .focus_visible(|style| style.outline(focus()))
        .describe("a11y_role", "region")
        .describe("a11y_name", texts.t("question.whole"));
    }
    Element::from(body).id(question.part("body"))
  }

  fn choices(&self, question: &Question, scrolls: bool) -> Column {
    let entry = question.chosen.iter().copied().min().unwrap_or(0);
    let rows = question.choices.iter().enumerate().map(|(at, choice)| {
      let is_chosen = question.chosen.contains(&at);
      let name = format!("choice-{at}");
      let mut row = choice_row(
        choice,
        question.takes_several,
        is_chosen,
        question.once(&self.keys, &name, Press::Choice(at)),
      )
      .focus_entry(at == entry)
      .disabled(question.is_busy);
      if at == entry {
        row = row.ref_element(self.begins(question).clone());
      }
      Element::from(row).id(question.part(&name))
    });
    let group = Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .focus_group(FocusGroup::vertical().one_stop(true))
      .describe("a11y_role", if question.takes_several { "group" } else { "radiogroup" })
      .with_children(rows);
    match scrolls {
      true => group.padding_right(Space::Lg).padding_bottom(Space::Xs),
      false => group,
    }
  }

  fn on_top(&self, ctx: &mut Ctx, question: &Question) -> Row {
    let words = Words::of(ctx);
    let mut button = |symbol, label: &str, name: &str, press: Press, can: bool| {
      icon_button(symbol, &words.t(label))
        .id(question.part(name))
        .disabled(!can || question.is_busy)
        .on_click(question.turns(&self.keys, name, press, &self.is_pressed))
        .mount(ctx)
    };
    let close = button("x", "question.close", "close", Press::Close, true);
    let count = question.place.map(|(at, of)| {
      let place = Text::new(&says_place(&words, at, of))
        .variant(Type::Label)
        .color(Shade::Soft)
        .nowrap();
      let place = Row::new()
        .width(place_width(&words, at, of))
        .justify(Justify::Center)
        .child(place);
      Row::new()
        .ref_element(self.arrows.clone())
        .align_items(Alignment::Center)
        .child(button(
          "chevron-left",
          "question.before",
          "before",
          Press::Before,
          at > 1,
        ))
        .child(place)
        .child(button("chevron-right", "question.next", "after", Press::After, at < of))
    });
    Row::new()
      .height(height::ROW)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .rounded(Radius::Md)
      .background(Shade::Raised)
      .with_children(count)
      .child(close)
  }

  fn own_words(&self, words: &Words, question: &Question) -> Row {
    let has_choices = !question.choices.is_empty();
    let hint = words.t(if has_choices {
      "question.or_own_words"
    } else {
      "question.own_words"
    });
    let hint = question
      .placeholder
      .as_deref()
      .filter(|s| !s.is_empty())
      .unwrap_or(&hint);
    let field = growing(hint, &question.own_words, OWN_WORDS)
      .placeholder(hint)
      .read_only(question.is_busy)
      .id(question.part("words"));
    let mut place = Column::new().flex(1.0).min_width(0.0);
    if !has_choices {
      place = place.ref_element(self.begins(question).clone());
    }
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::End)
      .with_children((!has_choices || question.placeholder.is_none()).then(|| place.child(field)))
      .child(Element::component::<Buttons>(ButtonsProps {
        question: question.clone(),
        is_pressed: self.is_pressed.clone(),
      }))
  }
}

fn is_answered(chosen: &[usize], own_words: &str) -> bool {
  !chosen.is_empty() || !own_words.trim().is_empty()
}

fn says_place(words: &Words, at: usize, of: usize) -> Arc<str> {
  words.t_args("question.place", [("at", words.number(at)), ("of", words.number(of))])
}

fn place_width(words: &Words, at: usize, of: usize) -> f32 {
  let digits = words.number(at).chars().count() + words.number(of).chars().count();
  digits as f32 * DIGIT + OF
}

/// What stays at the top lies over the question, which must not reach below it.
fn room_on_top(words: &Words, place: Option<(usize, usize)>) -> f32 {
  let count = place.map(|(at, of)| 2.0 * height::ROW + place_width(words, at, of) + Space::Sm.px());
  height::ROW + count.unwrap_or_default()
}

#[derive(Clone)]
struct ButtonsProps {
  question: Question,
  is_pressed: Arc<AtomicBool>,
}

impl PartialEq for ButtonsProps {
  fn eq(&self, other: &Self) -> bool {
    self.question == other.question && Arc::ptr_eq(&self.is_pressed, &other.is_pressed)
  }
}

/// By themselves, because they render with each letter of one's own words.
struct Buttons;

impl Component for Buttons {
  type Props = ButtonsProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let ButtonsProps { question, is_pressed } = ctx.props::<ButtonsProps>().clone();
    let has_answer = question.own_words.with(|words| is_answered(&question.chosen, words));
    let is_last = question.place.is_none_or(|(at, of)| at >= of);
    let skip = question.place.map(|_| {
      plain(&words.t("question.skip"))
        .size(ButtonSize::Sm)
        .id(question.part("skip"))
        .disabled(has_answer || question.is_busy)
        .on_click(question.turns(&keys, "skip", Press::Skip, &is_pressed))
    });
    let says = if is_last {
      "question.answer"
    } else {
      "question.next_one"
    };
    let answer = main(&words.t(says))
      .size(ButtonSize::Sm)
      .id(question.part("answer"))
      .loading(question.is_busy)
      .disabled(!has_answer)
      .on_click(question.turns(&keys, "answer", Press::Answer, &is_pressed));
    Row::new()
      .height(height::FIELD)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(skip)
      .child(answer)
  }
}

#[derive(Clone)]
pub(crate) struct HeightProps(pub(crate) Signal<f32>);

impl PartialEq for HeightProps {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

/// By itself, because it renders with whatever happens to the window, such as while it is moved.
pub(crate) struct Height;

impl Component for Height {
  type Props = HeightProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    set(&ctx.props::<HeightProps>().0, ctx.window().info().logical_height());
    Row::new().absolute_position(0.0, 0.0)
  }
}
