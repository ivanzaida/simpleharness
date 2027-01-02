use std::convert::Infallible;
use std::mem::Discriminant;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{iter, mem};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, StreamEmitter};
use lurq::app::events::MouseEvent;
use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Row, Text, TextOverflow};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::clock::Clock;
use crate::controls::{focus, tip};
use crate::explained::{self, Explained, Holder};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::motion::{FoldsWithin, PassesOver, passes_over, turned, unfolds};
use crate::pane::joined;
use crate::picture::SMALL_HIGH;
use crate::rows::changed;
use crate::theme::{Radius, Shade, Space, Type, even_digits, icon};
use crate::to_the_end::dots;

const ALL: Dimension = Dimension::Pct(100.0);
const HIGH: f32 = 20.0;
const AROUND: f32 = 2.0;
const SECOND: u64 = 1000;

const PART_BYTES: usize = 4096;

/// A word with more letters gives way to those with fewer, but never all of its room.
const LONG: usize = 24;
const LEAST: f32 = 64.0;

/// `since` is in milliseconds since 1970, `after` is how many it took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
  Running {
    since: u64,
  },
  /// It still ran at `at`, when its computer was last reached.
  LastSeen {
    since: u64,
    at: u64,
  },
  Done {
    after: Option<u64>,
  },
  Failed {
    after: Option<u64>,
  },
  Stopped {
    after: Option<u64>,
  },
}

/// Characters that hide something are written out already, but not in what is [`Explained`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
  Plain(String),
  Name(String),
  Code(String),
  Command(Explained),
  Said(Explained),
  Link(String),
}

impl Word {
  fn says(&self) -> &str {
    match self {
      Self::Plain(says) | Self::Name(says) | Self::Code(says) | Self::Link(says) => says,
      Self::Command(explained) => &explained.command,
      Self::Said(explained) => &explained.says,
    }
  }

  pub fn in_one_line(&self) -> String {
    match self {
      Self::Said(explained) => explained.says_in_one_line(),
      _ => written_out(&joined(self.says())).into_owned(),
    }
  }

  fn is_path(&self) -> bool {
    let has_slash = self.says().contains(['/', '\\']);
    match self {
      Self::Plain(_) => has_slash,
      Self::Code(says) | Self::Command(Explained { command: says, .. }) => {
        has_slash && !says.contains(char::is_whitespace)
      }
      Self::Link(_) => true,
      Self::Name(_) | Self::Said(_) => false,
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opens {
  #[default]
  Nothing,
  Below {
    is_open: bool,
  },
  Pane {
    is_open: bool,
  },
}

impl Opens {
  pub fn is_open(self) -> bool {
    matches!(self, Self::Below { is_open: true } | Self::Pane { is_open: true })
  }
}

pub fn step(id: impl Into<Arc<str>>, state: State, did: &str) -> Step {
  Step {
    line: Line {
      id: id.into(),
      state,
      did: did.to_owned(),
      about: Arc::default(),
      lines: None,
      result: None,
      at_work: None,
      counts: true,
      keeps_the_focus: false,
      opens: Opens::Nothing,
      link_in_pane: false,
      moves: true,
      on_press: None,
      on_link: None,
    },
    at_end: None,
    keeps_its_height: false,
    on_room: None,
    below: None,
    folds: None,
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Step {
  line: Line,
  at_end: Option<Element>,
  keeps_its_height: bool,
  on_room: Option<Box<dyn Fn(MouseEvent) + Send + Sync>>,
  below: Option<Element>,
  folds: Option<FoldsWithin>,
}

impl Step {
  pub fn about(mut self, about: impl Into<Arc<[Word]>>) -> Self {
    self.line.about = about.into();
    self
  }

  pub fn lines(mut self, lines: Option<Lines>) -> Self {
    self.line.lines = lines;
    self
  }

  pub fn result(mut self, result: Option<String>) -> Self {
    self.line.result = result;
    self
  }

  pub(crate) fn folds_within(mut self, folds: Option<FoldsWithin>) -> Self {
    self.folds = folds;
    self
  }

  /// `false` while it runs since nobody knows when, and `since` is not heeded.
  pub fn counts(mut self, counts: bool) -> Self {
    self.line.counts = counts;
    self
  }

  pub(crate) fn at_work(mut self, at_work: AtWork) -> Self {
    self.line.at_work = Some(at_work);
    self
  }

  pub fn waits_as(self, agent: impl Into<Arc<str>>) -> Self {
    self.at_work(AtWork {
      agent: Some(agent.into()),
      steps: None,
      again: None,
      words_pass_over: false,
    })
  }

  /// Also while there is nothing to open: what cannot be pressed is another element, and with the old one the focus would go.
  pub(crate) fn keeps_the_focus(mut self) -> Self {
    self.line.keeps_the_focus = true;
    self
  }

  /// `on_press` is made once, in `create`: a new one in each `render` would render the line each time.
  pub fn opens(mut self, opens: Opens, on_press: Arc<dyn Fn() + Send + Sync>) -> Self {
    self.line.opens = opens;
    self.line.on_press = (opens != Opens::Nothing).then_some(on_press);
    self
  }

  pub fn link_in_pane(mut self, is_open: bool) -> Self {
    self.line.link_in_pane = is_open;
    self
  }

  /// Is told the place of the word in `about`, and is made once as well.
  pub fn on_link(mut self, on_link: Arc<dyn Fn(usize) + Send + Sync>) -> Self {
    self.line.on_link = Some(on_link);
    self
  }

  /// Comes after `opens`, for what is free of the line then opens the step as well.
  pub fn at_end(mut self, ctx: &mut Ctx, at_end: impl Into<Element>) -> Self {
    self.at_end = Some(at_end.into());
    let on_press = self.line.on_press.clone();
    self.on_room = on_press.map(|on_press| {
      let opens = Keys::of(ctx).presses().once(&self.line.id, move || on_press());
      Box::new(opens) as Box<dyn Fn(MouseEvent) + Send + Sync>
    });
    self
  }

  /// Small pictures at its end are higher than the line, and reach as far above it as below.
  pub fn keeps_its_height(mut self) -> Self {
    self.keeps_its_height = true;
    self
  }

  pub fn moves(mut self, moves: bool) -> Self {
    self.line.moves = moves;
    self
  }

  pub fn below(mut self, below: impl Into<Element>) -> Self {
    self.below = Some(below.into());
    self
  }
}

impl From<Step> for Element {
  fn from(step: Step) -> Self {
    // The line at work has nothing to open once its steps are in another line, and those that were open still fold.
    let can_open =
      matches!(step.line.opens, Opens::Below { .. }) || step.below.is_some() || step.line.at_work.is_some();
    let below = can_open.then(|| {
      unfolds(&format!("{}-below", step.line.id), step.below)
        .above(Space::Sm.px())
        .moves(step.line.moves)
        .folds_within(step.folds)
    });
    let at_end = step.at_end.map(|at_end| {
      let at_end = Row::new().flex_shrink(0.0).child(at_end);
      match step.keeps_its_height {
        // Else lurq makes it as low as the line, and it is cut there.
        true => at_end.height(SMALL_HIGH),
        false => at_end,
      }
    });
    // Also without anything at its end: the line would lose the focus if it got another parent once something comes.
    let mut line = Row::new()
      .width(ALL)
      .overflow_visible()
      .spacing(Space::Md)
      .align_items(Alignment::Center)
      .justify(Justify::SpaceBetween)
      .child(Element::component_keyed::<StepLine>(step.line.id.clone(), step.line))
      .with_children(at_end);
    if step.keeps_its_height {
      line = line.height(HIGH);
    }
    if let Some(on_room) = step.on_room {
      line = line.cursor(CursorIcon::Pointer).on_click(on_room);
    }
    Column::new()
      .width(ALL)
      .overflow_visible()
      .align_items(Alignment::Start)
      .child(line)
      .with_children(below)
      .into()
  }
}

#[derive(Clone, PartialEq)]
pub(crate) struct AtWork {
  pub agent: Option<Arc<str>>,
  pub steps: Option<Arc<str>>,
  pub again: Option<u64>,
  pub words_pass_over: bool,
}

#[derive(Clone)]
struct Line {
  id: Arc<str>,
  state: State,
  did: String,
  about: Arc<[Word]>,
  lines: Option<Lines>,
  result: Option<String>,
  at_work: Option<AtWork>,
  counts: bool,
  keeps_the_focus: bool,
  opens: Opens,
  link_in_pane: bool,
  moves: bool,
  on_press: Option<Arc<dyn Fn() + Send + Sync>>,
  on_link: Option<Arc<dyn Fn(usize) + Send + Sync>>,
}

impl PartialEq for Line {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.state, &self.did, &self.about) == (&other.id, other.state, &other.did, &other.about)
      && (self.lines, &self.result, self.counts) == (other.lines, &other.result, other.counts)
      && self.at_work == other.at_work
      && (self.opens, self.link_in_pane, self.keeps_the_focus, self.moves)
        == (other.opens, other.link_in_pane, other.keeps_the_focus, other.moves)
      && is_same(self.on_press.as_ref(), other.on_press.as_ref())
      && is_same(self.on_link.as_ref(), other.on_link.as_ref())
  }
}

fn is_same<T: ?Sized>(one: Option<&Arc<T>>, other: Option<&Arc<T>>) -> bool {
  match (one, other) {
    (Some(one), Some(other)) => Arc::ptr_eq(one, other),
    (None, None) => true,
    _ => false,
  }
}

impl Line {
  fn is_bright(&self) -> bool {
    self.opens.is_open() || self.link_in_pane || matches!(self.state, State::Running { .. } | State::Failed { .. })
  }

  fn name(&self) -> String {
    let words: Vec<_> = self.about.iter().map(Word::in_one_line).collect();
    let parts = [self.did.as_str()]
      .into_iter()
      .chain(words.iter().map(String::as_str))
      .chain(self.result.as_deref())
      .chain(self.at_work.as_ref().and_then(|at_work| at_work.steps.as_deref()));
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
  }

  fn notes(&self, ctx: &mut Ctx) -> Vec<Element> {
    let (Some(at_work), State::Running { since }) = (&self.at_work, self.state) else {
      return self.note(ctx).into_iter().collect();
    };
    let again = at_work
      .again
      .map(|at| Element::component::<Counting>(Counts::Down { at }));
    let result = self.result.as_ref().map(|says| {
      let text = cut(note(says, Shade::Soft));
      whole_under_the_pointer(
        ctx,
        &format!("{}-result", self.id),
        says,
        false,
        text,
        |text, scrolls| held(&format!("{}-result", self.id), says, text, scrolls),
      )
    });
    let steps = at_work.steps.as_ref().map(|steps| {
      let steps = note(steps, Shade::Soft).id(format!("{}-steps", self.id));
      steps.flex_shrink(0.0).into()
    });
    let time = self.counts.then(|| {
      let counts = Counts::Up { since, behind: None };
      Element::component::<Counting>(counts)
    });
    [again, result, steps, time].into_iter().flatten().collect()
  }

  fn note(&self, ctx: &mut Ctx) -> Option<Element> {
    let (after, shade) = match self.state {
      State::LastSeen { at, .. } => {
        let (words, clock) = (Words::of(ctx), Clock::of(ctx));
        let as_of = words.as_of_time(at, clock.by_the_minute(), &clock.zone());
        let said = with_time(&words, self.result.as_deref(), Some(as_of));
        return Some(self.cut_note(ctx, &said, Shade::Soft));
      }
      State::Running { .. } if !self.counts => (None, Shade::Soft),
      State::Running { since } => {
        let counts = Counts::Up {
          since,
          behind: self.result.clone(),
        };
        return Some(Element::component::<Counting>(counts));
      }
      State::Failed { after } => (after, Shade::Attention),
      State::Done { after } | State::Stopped { after } => (after, Shade::Soft),
    };
    let said = and_time(&Words::of(ctx), self.result.as_deref(), after);
    (!said.is_empty()).then(|| self.cut_note(ctx, &said, shade))
  }

  fn cut_note(&self, ctx: &mut Ctx, said: &str, shade: Shade) -> Element {
    let id = format!("{}-result", self.id);
    let text = cut(note(said, shade));
    whole_under_the_pointer(ctx, &id, said, false, text, |text, scrolls| {
      held(&id, said, text, scrolls)
    })
  }
}

pub(crate) fn marks(opens: Opens, link_in_pane: bool, is_bright: bool, moves: bool) -> impl Iterator<Item = Element> {
  let (points_down, in_pane) = match opens {
    Opens::Nothing => (None, link_in_pane),
    Opens::Pane { is_open: true } => (None, true),
    Opens::Below { is_open } => (Some(is_open), link_in_pane),
    Opens::Pane { is_open: false } => (Some(false), link_in_pane),
  };
  let chevron = points_down.map(|points_down| {
    let chevron = icon("chevron-right").size(IconSize::Xs);
    // Without a colour of its own it gets brighter with its line, while the pointer is on it.
    let chevron = if is_bright { chevron.color(Shade::Soft) } else { chevron };
    Element::from(turned(chevron, points_down, moves))
  });
  let pane = in_pane.then(|| icon("panel-right").size(IconSize::Sm).color(Shade::Text));
  chevron.into_iter().chain(pane.map(Element::from))
}

pub(crate) struct Frame {
  pub id: Arc<str>,
  pub name: String,
  pub opens: Opens,
  pub shade: Shade,
  pub keeps_the_focus: bool,
  pub on_press: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Frame {
  pub fn around(self, ctx: &mut Ctx, inside: Vec<Element>) -> Element {
    let Some(on_press) = self.on_press else {
      if self.keeps_the_focus {
        return self.unpressed(inside);
      }
      return Element::from(
        Row::new()
          .height(HIGH)
          .max_width(ALL)
          .min_width(0.0)
          .flex_shrink(1.0)
          .spacing(Space::Sm)
          .align_items(Alignment::Center)
          .foreground(self.shade)
          .with_children(inside),
      )
      .id(self.id);
    };
    let does = Keys::of(ctx).presses().once(&self.id, move || on_press());
    let mut row = frame_of_a_button(self.shade)
      .hovered(|style| style.foreground(Shade::Text))
      .cursor(CursorIcon::Pointer)
      .tab_index(0)
      .stops_inside(true)
      .describe("a11y_role", "button")
      .describe("a11y_name", self.name)
      .on_click(move |event: MouseEvent| {
        // The room around it would hear of it too, and close again what was opened.
        event.stop_propagation();
        does(event);
      })
      .with_children(inside);
    if let Opens::Below { is_open } = self.opens {
      row = row.describe("a11y_expanded", if is_open { "true" } else { "false" });
    }
    Element::from(row).id(self.id)
  }

  fn unpressed(self, inside: Vec<Element>) -> Element {
    let row = frame_of_a_button(self.shade)
      .cursor(CursorIcon::Default)
      .tab_index(-1)
      .stops_inside(true)
      .describe("a11y_role", "group")
      .describe("a11y_name", self.name)
      .with_children(inside);
    Element::from(row).id(self.id)
  }
}

fn frame_of_a_button(shade: Shade) -> components::Button {
  components::Button::empty()
    .height(HIGH)
    .max_width(ALL)
    .min_width(0.0)
    .flex_shrink(1.0)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .padding_right(Space::Xs)
    .rounded(Radius::Sm)
    .foreground(shade)
    // Within the line it would lie on the first letter. So what is around a step must not cut what stands over its edge.
    .focus_visible(|style| style.outline(focus().offset(AROUND)))
}

fn and_time(words: &Words, result: Option<&str>, after: Option<u64>) -> Arc<str> {
  with_time(words, result, after.map(|after| words.took(after)))
}

fn with_time(words: &Words, result: Option<&str>, time: Option<Arc<str>>) -> Arc<str> {
  match (result, time) {
    (Some(result), Some(time)) => words.t_args("step.result_and_time", [("result", result), ("time", &*time)]),
    (Some(result), None) => result.into(),
    (None, time) => time.unwrap_or_default(),
  }
}

fn note(says: &str, shade: Shade) -> Text {
  even_digits(Text::new(says).variant(Type::Label).color(shade).nowrap())
}

fn verb(did: &str) -> Text {
  Text::new(did).variant(Type::Name).nowrap()
}

/// lurq takes the room first from what has the lowest order.
fn gives_way(says: &str) -> (f32, i32) {
  match says.chars().count() > LONG {
    true => (LEAST, 0),
    false => (0.0, 1),
  }
}

pub(crate) fn cut(text: Text) -> Text {
  text
    .text_overflow(TextOverflow::Elipsis)
    .flex_shrink(1.0)
    .min_width(0.0)
}

/// Whether they pass over is known when they come: an animation that is taken from them later or given to them begins anew.
struct Said {
  words: String,
  of: Option<Discriminant<Word>>,
  from: Option<f32>,
}

struct StepLine {
  said: Mutex<Vec<Said>>,
  passes_over: PassesOver,
}

impl StepLine {
  fn pass_over_from(&self, line: &Line) -> Vec<Option<f32>> {
    let Some(at_work) = &line.at_work else {
      return vec![None; line.about.len() + 1];
    };
    let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
    // What comes together with its line, such as a row that is scrolled into view, is there at once.
    let is_first = said.is_empty();
    let mut before = mem::take(&mut *said).into_iter();
    let mut begins = None;
    let about = line.about.iter();
    let now =
      iter::once((line.did.clone(), None)).chain(about.map(|word| (word.in_one_line(), Some(mem::discriminant(word)))));
    *said = now
      .map(|(words, of)| {
        let from = match before.next() {
          Some(before) if before.words == words && before.of == of => before.from,
          // The same words of another kind stand in another element, in which they would begin anew.
          Some(before) if before.words == words => None,
          _ if is_first || !at_work.words_pass_over => None,
          _ => Some(*begins.get_or_insert_with(|| self.passes_over.begins())),
        };
        Said { words, of, from }
      })
      .collect();
    said.iter().map(|said| said.from).collect()
  }
}

impl Component for StepLine {
  type Props = Line;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      said: Mutex::default(),
      passes_over: PassesOver::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let line = ctx.props::<Line>().clone();
    let pass_over_from = self.pass_over_from(&line);
    let mut inside: Vec<Element> = Vec::new();
    match (&line.at_work, line.state) {
      (Some(at_work), _) => inside.push(dots(at_work.agent.clone().unwrap_or_default())),
      (None, State::Running { .. }) => inside.push(works()),
      _ => {}
    }
    if !line.did.is_empty() {
      let did = verb(&line.did);
      inside.push(
        if line.at_work.is_some() {
          passes_over(ctx, did, &line.did, pass_over_from[0])
        } else {
          did
        }
        .into(),
      );
    }
    for (at, word) in line.about.iter().enumerate() {
      inside.push(told(ctx, &line, at, word, pass_over_from[at + 1]));
    }
    inside.extend(line.lines.filter(|lines| lines.added + lines.removed > 0).map(changed));
    inside.extend(line.notes(ctx));
    inside.extend(marks(line.opens, line.link_in_pane, line.is_bright(), line.moves));
    let frame = Frame {
      name: line.name(),
      opens: line.opens,
      shade: if line.is_bright() { Shade::Text } else { Shade::Soft },
      keeps_the_focus: line.keeps_the_focus,
      on_press: line.on_press,
      id: line.id,
    };
    frame.around(ctx, inside)
  }
}

fn told(ctx: &mut Ctx, line: &Line, at: usize, word: &Word, passes_over_from: Option<f32>) -> Element {
  let says = word.says();
  let of = match word {
    Word::Code(_) | Word::Command(_) => Type::Code,
    Word::Name(_) | Word::Said(_) => Type::Name,
    Word::Plain(_) | Word::Link(_) => Type::Label,
  };
  let (shown, id) = (word.in_one_line(), format!("{}-{at}", line.id));
  let mut text = cut(Text::new(&shown).variant(of).nowrap());
  if word.is_path() {
    text = text.text_overflow(TextOverflow::ElipsisMiddle);
  }
  if line.at_work.is_some() {
    text = passes_over(ctx, text, &shown, passes_over_from);
  }
  let holder = |is_stop| Holder::Told {
    shown: shown.as_str().into(),
    is_stop,
  };
  if let Word::Command(explained) | Word::Said(explained) = word {
    // The focus on the line would else have to show it, over what stands below, for each line that it comes by.
    return explained.mount(ctx, &id, holder(true), text);
  }
  if of == Type::Code {
    return explained::whole(ctx, &id, says, holder(explained::scrolls(says)), text);
  }
  let (Word::Link(name), Some(on_link)) = (word, line.on_link.clone()) else {
    return whole_under_the_pointer(ctx, &id, says, false, text, |text, scrolls| {
      held(&id, &shown, text, scrolls)
    });
  };
  let does = Keys::of(ctx).presses().once(&id, move || on_link(at));
  whole_under_the_pointer(ctx, &id, says, false, text.color(Shade::Link), |text, _| {
    let (least, order) = gives_way(&shown);
    let link = components::Button::empty()
      .flex_shrink(1.0)
      .min_width(least)
      .shrink_order(order)
      .rounded(Radius::Sm)
      .focus_visible(|style| style.outline(focus().offset(0.0)))
      .cursor(CursorIcon::Pointer)
      .tab_index(0)
      .describe("a11y_role", "link")
      .describe("a11y_name", name.as_str())
      .on_click(move |event: MouseEvent| {
        // lurq tells the line of a press on what is in it.
        event.stop_propagation();
        does(event);
      })
      .child(text);
    Element::from(link).id(&*id)
  })
}

fn held(id: &str, says: &str, text: Text, is_stop: bool) -> Element {
  can_hold_a_card(id, says, holder(says).child(text), is_stop)
}

pub(crate) fn holder(says: &str) -> Row {
  let (least, order) = gives_way(says);
  Row::new().flex_shrink(1.0).min_width(least).shrink_order(order)
}

/// lurq shows a card on something that can hold it, which a text cannot. From the focus on it Tab goes into the card.
pub(crate) fn can_hold_a_card(id: &str, says: &str, held: Row, is_stop: bool) -> Element {
  match is_stop {
    true => stop(id, says, held).into(),
    false => held.into(),
  }
}

pub(crate) fn stop(id: &str, says: &str, held: Row) -> Row {
  held
    .id(id)
    .rounded(Radius::Sm)
    .focus_visible(|style| style.outline(focus().offset(0.0)))
    .tab_index(0)
    .describe("a11y_role", "group")
    .describe("a11y_name", says)
}

pub(crate) fn whole_under_the_pointer(
  ctx: &mut Ctx,
  id: &str,
  says: &str,
  is_code: bool,
  text: Text,
  holds: impl FnOnce(Text, bool) -> Element,
) -> Element {
  let label = ctx.element_ref();
  let shown = holds(text.ref_element(label.clone()), explained::scrolls(says));
  whole_if_one_is_cut(ctx, id, says, is_code, &[label], shown)
}

pub(crate) fn whole_if_one_is_cut(
  ctx: &mut Ctx,
  id: &str,
  says: &str,
  is_code: bool,
  labels: &[ElementRef],
  shown: Element,
) -> Element {
  if !explained::scrolls(says) {
    let tip = tip(says).mono(is_code).max_width(explained::WIDEST);
    return match says.contains('\n') {
      true => tip,
      false => labels.iter().fold(tip, |tip, label| tip.when_cut(label)),
    }
    .mount(ctx, shown);
  }
  explained::beside(says, explained::all(id, says, says, is_code)).mount(ctx, shown)
}

fn works() -> Element {
  icon("loader-circle")
    .size(IconSize::Sm)
    .color(Shade::Text)
    .spin(true)
    .into()
}

/// `again` is when it is asked once more, in milliseconds since 1970, and can be over. With `attempt` is said how many there
/// will be, if that is known.
pub fn unanswered(words: &Words, again: Option<u64>, attempt: Option<(u32, Option<u32>)>) -> Element {
  let again = match again {
    Some(at) => Element::component::<Counting>(Counts::Down { at }),
    None => note(&words.t("step.trying_again"), Shade::Text).into(),
  };
  let attempt = attempt.map(|attempt| attempt_of(words, attempt));
  Row::new()
    .height(HIGH)
    .max_width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(works())
    .child(verb(&words.t("step.no_answer")))
    .child(again)
    .with_children(attempt.map(|attempt| note(&attempt, Shade::Soft)))
    .into()
}

pub(crate) fn attempt_of(words: &Words, (attempt, all): (u32, Option<u32>)) -> Arc<str> {
  match all {
    Some(all) => words.t_args("step.attempt_of", [("attempt", attempt), ("all", all)]),
    None => words.t_args("step.attempt", [("attempt", attempt)]),
  }
}

pub(crate) fn summing_up(words: &Words) -> (String, String) {
  let parts = words.t_parts("step.sums_up");
  let did = parts.iter().find_map(|part| match part {
    Part::Text(text) => Some(text.trim().to_owned()),
    Part::Place(_) => None,
  });
  (did.unwrap_or_default(), words.t("step.sums_up_what").to_string())
}

pub fn sums_up(words: &Words, since: u64) -> Element {
  let (did, what) = summing_up(words);
  Row::new()
    .height(HIGH)
    .max_width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(works())
    .child(verb(&did))
    .child(cut(note(&what, Shade::Text)))
    .child(Element::component::<Counting>(Counts::Up { since, behind: None }))
    .into()
}

#[derive(Clone, PartialEq)]
enum Counts {
  Up { since: u64, behind: Option<String> },
  Down { at: u64 },
}

impl Counts {
  /// How long what is said at this moment stays true.
  fn holds(&self, now: u64) -> Option<Duration> {
    let millis = match self {
      Self::Up { since, .. } => SECOND - now.saturating_sub(*since) % SECOND,
      Self::Down { at } => (at.checked_sub(now)?.checked_sub(1)?) % SECOND + 1,
    };
    Some(Duration::from_millis(millis))
  }

  fn text(&self, words: &Words, now: u64) -> Text {
    match self {
      Self::Up { since, behind } => {
        let took = now.saturating_sub(*since);
        note(&and_time(words, behind.as_deref(), Some(took)), Shade::Soft)
      }
      Self::Down { at } => {
        let left = at.saturating_sub(now).div_ceil(SECOND);
        let says = match left {
          0 => words.t("step.trying_again"),
          left => words.t_args("step.trying_again_in", [("time", words.took(left * SECOND))]),
        };
        note(&says, Shade::Text)
      }
    }
  }
}

/// By itself, because it renders with each second.
struct Counting {
  clock: Clock,
}

impl Component for Counting {
  type Props = Counts;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let counts = ctx.props::<Counts>().clone();
    let clock = self.clock.clone();
    ctx.stream(
      counts.clone(),
      move |counts: Counts, told: StreamEmitter<u64, Infallible>| {
        let clock = clock.clone();
        async move {
          while let Some(holds) = counts.holds(clock.now()) {
            clock.after(holds).await;
            told.emit(clock.now());
          }
        }
      },
    );
    counts.text(&Words::of(ctx), self.clock.now())
  }
}

/// An empty line would be lost at the end of a text, but not at the beginning of the next one.
fn end_of_line(text: &str) -> Option<usize> {
  let mut ends = text.rmatch_indices('\n').map(|(at, _)| at);
  ends.find(|at| !text[..*at].trim_end_matches('\r').is_empty() && !text[..*at].trim_end_matches('\r').ends_with('\n'))
}

#[derive(Clone, PartialEq)]
pub struct Thought {
  pub id: Arc<str>,
  pub words: Arc<str>,
}

impl Thought {
  /// Where the first of them ends does not change while more is told, so that only the last one is laid out again.
  pub fn parts_of(words: &str) -> impl Iterator<Item = &str> {
    let mut rest = words.trim_end();
    iter::from_fn(move || {
      if rest.len() <= PART_BYTES {
        return Some(mem::take(&mut rest)).filter(|part| !part.is_empty());
      }
      let fits = &rest[..rest.floor_char_boundary(PART_BYTES)];
      let (end, next) = end_of_line(fits)
        .or_else(|| fits.rfind(' ').filter(|at| *at > 0))
        .map_or((fits.len(), fits.len()), |at| (at, at + 1));
      let part = &rest[..end];
      rest = &rest[next..];
      Some(part)
    })
  }
}

impl From<Thought> for Element {
  fn from(thought: Thought) -> Self {
    Element::component_keyed::<ThoughtBody>(thought.id.clone(), thought)
  }
}

struct ThoughtBody;

impl Component for ThoughtBody {
  type Props = Thought;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let thought = ctx.props::<Thought>();
    let words = Text::new(&written_out(&thought.words))
      .variant(Type::Label.wrapped())
      .color(Shade::Soft)
      .width(ALL)
      .selectable(true);
    Column::new()
      .id(thought.id.clone())
      .width(ALL)
      .padding_left(Space::Md)
      .border_left(Border::inside(1.0, Shade::Line))
      .child(words)
  }
}
