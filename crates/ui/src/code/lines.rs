use std::fmt::{self, Display, Formatter};
use std::ops::Range;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Button, Column, Row, Text, VirtualizedList};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::node::padding::Padding;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::visible::written_out;

use super::coloured::{Coloured, Run};
use super::note::Note;
use super::painted::{painted, shown};
use super::{ALL, Reading};
use crate::controls::focus;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::theme::{Shade, Space, Type, height, icon};

/// In characters. A longer line would take the window too long to break into lines.
pub(crate) const LONGEST: usize = 4000;

/// Of a line that does not wrap.
pub(crate) const HIGH: f32 = LEADED + 2.0 * AROUND;
const LEADED: f32 = 18.0;
const AROUND: f32 = 1.0;
const NUMBERS: f32 = 44.0;
const SIGNS: f32 = 24.0;

/// So many characters have about room beside the numbers. Only for what is not measured yet.
const ACROSS: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Sign {
  Same,
  Added,
  Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
  Edge(&'static str, Space),
  Line(Line),
  /// Which lines of the text before.
  Folded(Range<usize>),
  Note {
    number: usize,
    is_of_line: bool,
    about: Note,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
  pub(crate) sign: Sign,
  /// It stays the same while lines come and go around it, so that the list knows it again.
  pub(crate) known_by: usize,
  pub(crate) at: usize,
  pub(crate) bytes: Range<usize>,
  /// One that is long and shown whole is in several.
  pub(crate) part: usize,
  /// In characters.
  pub(crate) missing: usize,
  pub(crate) opens: bool,
}

impl Line {
  pub(crate) fn cut(text: &str, sign: Sign, known_by: usize, at: usize, bytes: Range<usize>) -> Self {
    let (shown, missing) = cut(&text[bytes.clone()]);
    Self {
      sign,
      known_by,
      at,
      bytes: bytes.start..bytes.start + shown,
      part: 0,
      missing,
      opens: false,
    }
  }
}

impl Item {
  pub(crate) fn note(number: usize, about: Note) -> Self {
    Self::Note {
      number,
      is_of_line: false,
      about,
    }
  }

  fn row(&self) -> RowKey {
    match self {
      Self::Edge(which, _) => RowKey::Edge(which),
      Self::Line(line) => RowKey::Line(line.sign, line.known_by, line.part),
      Self::Folded(lines) => RowKey::Folded(lines.start),
      Self::Note { number, .. } => RowKey::Note(*number),
    }
  }

  fn about_as_high_as(&self) -> f32 {
    match self {
      Self::Edge(_, space) => space.px(),
      Self::Line(line) => line.bytes.len().div_ceil(ACROSS).max(1) as f32 * LEADED + 2.0 * AROUND,
      Self::Folded(_) | Self::Note { .. } => height::ROW,
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum RowKey {
  Edge(&'static str),
  Line(Sign, usize, usize),
  Folded(usize),
  Note(usize),
}

impl Display for RowKey {
  fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
    match self {
      Self::Edge(which) => formatter.write_str(which),
      Self::Line(sign, known_by, part) => write!(formatter, "{sign:?} {known_by} {part}"),
      Self::Folded(begins) => write!(formatter, "folded {begins}"),
      Self::Note(number) => write!(formatter, "note {number}"),
    }
  }
}

pub(crate) trait Texts: Send + Sync + 'static {
  fn of(&self, sign: Sign) -> &str;
  /// `None` if it stays plain.
  fn coloured(&self, sign: Sign) -> Option<&Coloured>;
}

/// Without its end. A `\r` alone is none.
pub(crate) fn text_of(line: &str) -> &str {
  match line.strip_suffix('\n') {
    Some(line) => line.strip_suffix('\r').unwrap_or(line),
    None => line,
  }
}

/// In bytes.
pub(super) fn shown_of(line: &str) -> usize {
  let cut = (line.len() > LONGEST)
    .then(|| line.char_indices().nth(LONGEST))
    .flatten();
  cut.map_or(line.len(), |(at, _)| at)
}

/// How many bytes are shown, and how many characters are not.
fn cut(line: &str) -> (usize, usize) {
  let shown = shown_of(line);
  (shown, line[shown..].chars().count())
}

/// A long line in pieces that are not too long. They do not part an accent from its letter if there is another place.
pub(crate) fn parts(line: &str) -> Vec<Range<usize>> {
  let mut parts = Vec::new();
  let mut begins = 0;
  loop {
    let rest = &line[begins..];
    let (shown, missing) = cut(rest);
    if missing == 0 {
      parts.push(begins..line.len());
      return parts;
    }
    let bytes = rest.as_bytes();
    let apart = (shown / 2..shown)
      .rev()
      .find(|at| bytes[*at - 1].is_ascii() && bytes[*at].is_ascii());
    let ends = begins + apart.unwrap_or(shown);
    parts.push(begins..ends);
    begins = ends;
  }
}

/// As it stands on the screen, but for the numbers, the signs and what is folded.
pub(crate) fn copied(words: &Words, items: &[Item], texts: &impl Texts) -> String {
  let mut copied = String::new();
  let lines = items.iter().filter_map(|item| match item {
    Item::Line(line) => Some(line),
    _ => None,
  });
  for (at, line) in lines.enumerate() {
    if at > 0 && line.part == 0 {
      copied.push('\n');
    }
    copied.push_str(&written_out(&texts.of(line.sign)[line.bytes.clone()]));
    if line.missing > 0 {
      copied.push(' ');
      copied.push_str(&words.t_count("code.characters_left_out", line.missing));
    }
  }
  copied
}

pub(crate) fn list<T: Texts>(
  ctx: &mut Ctx,
  reading: &Reading,
  items: &Arc<Vec<Item>>,
  texts: Arc<T>,
  within: impl FnOnce(VirtualizedList<'_, Item>) -> VirtualizedList<'_, Item>,
) -> Element {
  reading.keeps_only(items.iter().map(Item::row));
  let before = reading.clone();
  let about = move |item: &Item| {
    let before = before.height_before(item.row());
    before.unwrap_or_else(|| item.about_as_high_as())
  };
  let list = reading.list(ctx, items).estimate_height(about);
  within(list).mount_keyed::<CodeLine, _, _, _>(Item::row, move |item| CodeLineProps {
    row: item.row(),
    drawn: Drawn::of(item, &*texts),
  })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
  Folded(Range<usize>),
  Line(Sign, usize),
}

/// Without one nothing opens.
#[derive(Clone)]
pub(crate) struct Opens(pub(crate) Arc<dyn Fn(&Place) + Send + Sync>);

/// Without the place of its text, which changes with every line before it.
#[derive(Clone, PartialEq)]
enum Drawn {
  Edge(Space),
  Line {
    number: Option<usize>,
    sign: Sign,
    text: String,
    runs: Vec<Run>,
    missing: usize,
    opens: Option<Place>,
  },
  Folded(Range<usize>),
  Note {
    is_of_line: bool,
    about: Note,
  },
}

impl Drawn {
  fn of(item: &Item, texts: &impl Texts) -> Self {
    match item {
      Item::Edge(_, space) => Self::Edge(*space),
      Item::Line(line) => {
        let coloured = texts.coloured(line.sign).into_iter();
        let runs = coloured.flat_map(|coloured| coloured.within(line.bytes.clone()));
        let (text, runs) = shown(&texts.of(line.sign)[line.bytes.clone()], runs);
        Self::Line {
          number: (line.part == 0).then_some(line.at + 1),
          sign: line.sign,
          text,
          runs,
          missing: line.missing,
          opens: line.opens.then_some(Place::Line(line.sign, line.at)),
        }
      }
      Item::Folded(lines) => Self::Folded(lines.clone()),
      Item::Note { is_of_line, about, .. } => Self::Note {
        is_of_line: *is_of_line,
        about: about.clone(),
      },
    }
  }
}

#[derive(Clone, PartialEq)]
struct CodeLineProps {
  row: RowKey,
  drawn: Drawn,
}

struct CodeLine {
  row: RowKey,
  element: ElementRef,
  keys: Keys,
  reading: Reading,
  opens: Option<Opens>,
}

impl Component for CodeLine {
  type Props = CodeLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      row: ctx.props::<CodeLineProps>().row,
      element: ElementRef::new(),
      keys: Keys::of(ctx),
      reading: Reading::of(ctx),
      opens: ctx.use_context::<Opens>(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    match &ctx.props::<CodeLineProps>().drawn {
      Drawn::Edge(space) => Column::new()
        .width(ALL)
        .height(space.px())
        .ref_element(self.element.clone())
        .into(),
      Drawn::Line {
        number,
        sign,
        text,
        runs,
        missing,
        opens,
      } => {
        let rest = (*missing > 0).then(|| match opens {
          Some(place) => self.unfold(place, &words.t_count("code.more_characters", *missing), 0.0),
          None => note(&words.t_count("code.characters_left_out", *missing)).into(),
        });
        let code = painted(ctx, text, runs);
        self.line(*number, *sign, code, rest)
      }
      Drawn::Folded(lines) => {
        let many = words.t_count("code.unchanged_lines", lines.len());
        let unfold = self.unfold(&Place::Folded(lines.clone()), &many, Space::Md.px());
        let row = Column::new().width(ALL).ref_element(self.element.clone());
        row.child(unfold).into()
      }
      Drawn::Note { is_of_line, about } => {
        let left = if *is_of_line { NUMBERS + SIGNS } else { Space::Md.px() };
        Row::new()
          .ref_element(self.element.clone())
          .width(ALL)
          .min_height(height::ROW)
          .align_items(Alignment::Center)
          .padding(Padding::new().left(left).right(Space::Md))
          .child(note(&about.says(&words)).flex(1.0).min_width(0.0))
          .into()
      }
    }
  }

  fn after_layout(&self) {
    self.reading.is_laid_out(self.row, &self.element);
  }
}

fn note(text: &str) -> Text {
  Text::new(text).variant(Type::Caption.wrapped()).color(Shade::Soft)
}

impl CodeLine {
  fn line(&self, number: Option<usize>, sign: Sign, code: Text, rest: Option<Element>) -> Element {
    let (sign, shade, ground) = match sign {
      Sign::Same => ("", Shade::Soft, None),
      Sign::Added => ("+", Shade::Added, Some(Shade::AddedGround)),
      Sign::Removed => ("−", Shade::Removed, Some(Shade::RemovedGround)),
    };
    let beside = |text: &str, shade: Shade| Text::new(text).variant(Type::Code.wrapped()).color(shade).nowrap();
    let number = Column::new()
      .min_width(NUMBERS)
      .align_items(Alignment::End)
      .with_children(number.map(|number| beside(&number.to_string(), Shade::Soft)));
    let sign = Column::new()
      .width(SIGNS)
      .align_items(Alignment::Center)
      .child(beside(sign, shade));
    let mut text = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .min_height(LEADED)
      .align_items(Alignment::Stretch)
      .child(code)
      .with_children(rest);
    if self.reading.is_all() {
      text = text.background(Shade::Selection);
    }
    let mut row = Row::new()
      .ref_element(self.element.clone())
      .width(ALL)
      .align_items(Alignment::Start)
      .padding(Padding::vertical(AROUND).right(Space::Md))
      .child(number)
      .child(sign)
      .child(text);
    if let Some(ground) = ground {
      row = row.background(ground);
    }
    row.into()
  }

  fn unfold(&self, place: &Place, says: &str, before: f32) -> Element {
    let id = match place {
      Place::Folded(lines) => format!("{}-unfold-{}", self.reading.id, lines.start + 1),
      Place::Line(sign, at) => format!("{}-whole-{sign:?}-{}", self.reading.id, at + 1).to_lowercase(),
    };
    let press = {
      let (opens, reading, place) = (self.opens.clone(), self.reading.clone(), place.clone());
      self.keys.presses().once(&id, move || {
        if let Some(Opens(opens)) = &opens {
          opens(&place);
          reading.take_focus();
        }
      })
    };
    Button::empty()
      .id(id)
      .describe("a11y_role", "button")
      .describe("a11y_name", says)
      .tab_index(0)
      .focus_visible(|style| style.outline(focus()))
      .width(ALL)
      .height(height::ROW)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .padding(Padding::new().left(before).right(Space::Md))
      .cursor(CursorIcon::Pointer)
      .hovered(|style| style.background(Shade::Raised))
      .on_click(press)
      .child(icon("chevrons-up-down").size(IconSize::Xs).color(Shade::Soft))
      .child(Text::new(says).variant(Type::Caption).color(Shade::Soft).nowrap())
      .into()
  }
}
