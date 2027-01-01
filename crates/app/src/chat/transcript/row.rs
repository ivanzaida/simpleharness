use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Memo, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{ShrinkLimit, Sticky};
use lurq::node::Element;
use simpleharness_link::chat::Begun;
use simpleharness_link::visible::written_out;
use simpleharness_ui::chat::{FIRST_LINES, MOST_LINES, SOON_REMOVED, byline, summed_up};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::mail::LINES as LONGEST_MESSAGE;
use simpleharness_ui::motion::{LEAST, Shown, TAKES_A_PLACE, fades_in_place, folds_away, grows, unfolds};
use simpleharness_ui::output;
use simpleharness_ui::picture::Whose;
use simpleharness_ui::reply::{APART, Pressed, Reply};
use simpleharness_ui::signals::set;
use simpleharness_ui::step::{Thought, sums_up};
use simpleharness_ui::theme::{Space, Type, height};
use simpleharness_ui::under_message::{self, LEFT_OF_WORDS};
use simpleharness_ui::waiting::{OnPress as OnWaiting, UnreadLine};
use simpleharness_ui::words::is_on_this_pc;

use super::acts::Standing;
use super::goes_on::{GoesOn, GoesOnProps};
use super::lines::{ABOVE_A_BUTTON, BELOW_UNREAD, Item, above_part, thought_of};
use super::reading::{Reading, WorkGoes};
use super::script::{FromScript, FromScriptProps, ScriptLine};
use super::under::{BETWEEN_BLOCKS, Part, Pointed, ROW_BELOW, Under, UnderRow};
use super::yours::{Yours, YoursProps};
use super::{ALL, TranscriptProps};
use crate::chat::answers;
use crate::chat::asks_you::{About, AsksYouLine, AsksYouLineProps};
use crate::chat::at_work::{AtWorkLine, line_that_goes, steps_that_go};
use crate::chat::compacts::{CompactsLine, CompactsLineProps};
use crate::chat::end::{EndLine, EndLineProps};
use crate::chat::mail::{WroteLine, WroteLineProps};
use crate::chat::own_message::{OwnMessageLine, OwnMessageLineProps};
use crate::chat::picture::small;
use crate::chat::plan::{self, PlanLine, PlanLineProps};
use crate::chat::planned::{PlannedLine, PlannedLineProps};
use crate::chat::step::thought::{self, ThoughtPart};
use crate::chat::step::{StepLine, StepLineProps};
use crate::chat::unanswered::{UnansweredLine, UnansweredLineProps};
use crate::chat::woken::{WokenLines, WokenLinesProps};
use crate::desk::Desk;
use crate::known::{OpenChat, lock};
use crate::place::Pane;
use crate::side::helpers::{HelperTask, HelperTaskProps};
use crate::story::{Key, Line, Opens, Says, Showed, WokenBy, line_of_thought};

const WIDEST: f32 = 720.0;
const BESIDE: f32 = 46.0;
const REASON_AND_ITS_BUTTONS: f32 = 360.0;
/// In a narrow window the time beside them is cut.
const ITS_BUTTONS: f32 = 2.0 * under_message::HIGH + Space::Xxs.px();

/// Only for what is not measured yet.
pub const ROW: f32 = 20.0;
pub const ROW_OF_A_STEP: f32 = BETWEEN_PARTS + ROW;
pub const BETWEEN_PARTS: f32 = Space::Md.px();
const ACROSS: usize = 90;
const PICTURES: f32 = 120.0;
const REPLY_PICTURE: f32 = 166.0 + Space::Sm.px();
const REPLY_PICTURES_IN_A_ROW: usize = 3;

pub type OnPress = Arc<dyn Fn(Pressed) + Send + Sync>;

pub fn leads_there(desk: Desk, chat: OpenChat, helper: Option<u32>) -> OnPress {
  Arc::new(move |pressed| match pressed {
    Pressed::Page(url) if is_on_this_pc(&url) => desk.show_beside(&url),
    Pressed::Page(url) => desk.show(&url),
    Pressed::PageBeside(url) => desk.show_beside(&url),
    Pressed::File(path) => desk.side.open(chat.pane_of(&desk.known, helper, &Pane::File { path })),
  })
}

pub fn stands(helper: Option<u32>, above: f32, said: impl Into<Element>) -> Column {
  around(helper, column(helper, above).child(said))
}

/// The edge of a step that has the focus stands outside of it.
fn column(helper: Option<u32>, above: f32) -> Column {
  let column = Column::new().width(ALL).overflow_visible().padding_top(above);
  match helper {
    None => column.max_width(WIDEST),
    Some(_) => column,
  }
}

fn around(helper: Option<u32>, column: Column) -> Column {
  let beside = helper.map_or(BESIDE, |_| Space::Md.px());
  Column::new()
    .width(ALL)
    .overflow_visible()
    .align_items(Alignment::Center)
    .padding_horizontal(beside)
    .child(column)
}

fn lines(text: &str) -> usize {
  let ends = text.bytes().filter(|byte| *byte == b'\n').count();
  ends + text.len().div_ceil(ACROSS)
}

pub fn about_text(text: &str) -> f32 {
  lines(text) as f32 * ROW
}

fn about_message(text: &str) -> f32 {
  match lines(text) {
    lines if lines > LONGEST_MESSAGE => (LONGEST_MESSAGE + 1) as f32 * ROW,
    lines => lines as f32 * ROW,
  }
}

pub fn about(says: &Says) -> f32 {
  let rows = about_text;
  let reply =
    |text: &str| rows(text) + text.matches("![").count().div_ceil(REPLY_PICTURES_IN_A_ROW) as f32 * REPLY_PICTURE;
  match says {
    Says::You { text, pictures, .. } => {
      let pictures = if pictures.is_empty() { 0.0 } else { PICTURES };
      let lines = match lines(text) {
        lines if lines > MOST_LINES as usize => FIRST_LINES as usize + 1,
        lines => lines,
      };
      pictures + lines as f32 * ROW + 2.0 * Space::Sm.px() + ROW_BELOW
    }
    Says::FromScript { showed, is_named, .. } => {
      let name = if *is_named { ROW } else { 0.0 };
      name
        + match showed {
          Showed::Text(text) | Showed::Sent(text) => rows(text),
          Showed::File(_) => ROW,
          Showed::Markdown(text) => reply(text),
          Showed::Pictures(all) => all.len().div_ceil(REPLY_PICTURES_IN_A_ROW) as f32 * PICTURES,
          Showed::Notice { title, text } => rows(title) + rows(text),
        }
    }
    Says::Script(_) => ROW,
    Says::Task(text) => rows(text) + 2.0 * Space::Md.px(),
    Says::Text(text) => reply(text),
    Says::Wrote(wrote) => about_message(&wrote.text) + if wrote.fate.is_some() { ROW } else { 0.0 },
    Says::Answers(card) => {
      let pairs = card
        .answers
        .iter()
        .map(|pair| rows(&pair.question).min(2.0 * ROW) + Space::Xxs.px() + pair.said.as_deref().map_or(ROW, rows));
      pairs.sum::<f32>() + (card.answers.len() + 1) as f32 * Space::Md.px()
    }
    Says::ProposedPlan(plan) if plan.begins_open() => ROW + rows(&plan.plan) + 2.0 * Space::Sm.px(),
    Says::Agent { .. }
    | Says::OwnMessage(_)
    | Says::Thought(_)
    | Says::Step(_)
    | Says::Plan(_)
    | Says::ProposedPlan(_)
    | Says::Unanswered(_)
    | Says::SumsUp { .. }
    | Says::SummedUp { .. }
    | Says::Compacts(_)
    | Says::End(_) => ROW,
    Says::GoesOnFrom { .. } => ROW + Space::Sm.px(),
    Says::Written(texts) => {
      let all = texts.iter().map(|text| rows(text) + ROW + 2.0 * Space::Sm.px());
      all.sum::<f32>() + texts.len().saturating_sub(1) as f32 * Space::Sm.px()
    }
    Says::GoesOn { .. } => 2.0 * ROW + 2.0 * Space::Sm.px(),
    Says::NewChat { suggested, .. } => {
      rows(&suggested.brief).min(output::HIGH) + 2.0 * ROW + 2.0 * Space::Md.px() + Space::Sm.px()
    }
    Says::Woken(woken) => {
      let below = woken.untold.as_ref().map_or(0.0, |_| height::ROW);
      let all = woken.by.iter().map(|by| match by {
        WokenBy::Mail(mail) => ROW + BETWEEN_PARTS + about_message(&mail.text) + BETWEEN_BLOCKS,
        WokenBy::Task(_) | WokenBy::Helper(_) | WokenBy::File(_) => ROW + Space::Sm.px(),
      });
      all.sum::<f32>() - Space::Sm.px() + below
    }
  }
}

#[derive(Clone)]
pub struct RowProps {
  pub of: TranscriptProps,
  pub item: Item,
  pub reading: Reading,
  pub growing: Memo<Option<Key>>,
  pub on_press: OnPress,
  pub on_waiting: OnWaiting,
}

impl PartialEq for RowProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.of, &self.item, &self.reading) == (&other.of, &other.item, &other.reading)
      && self.growing.id() == other.growing.id()
      && Arc::ptr_eq(&self.on_press, &other.on_press)
      && Arc::ptr_eq(&self.on_waiting, &other.on_waiting)
  }
}

#[derive(Clone, PartialEq)]
enum Behind {
  Room { more: f32 },
  KeepsClear,
}

#[derive(Clone, PartialEq)]
struct BehindTheBoxProps {
  reading: Reading,
  has: Behind,
}

/// By itself, so that a box that gets higher renders no row.
struct BehindTheBox;

impl Component for BehindTheBox {
  type Props = BehindTheBoxProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let BehindTheBoxProps { reading, has } = ctx.props::<BehindTheBoxProps>().clone();
    let covered = reading.covered_below().get();
    let row = Column::new().width(ALL);
    match has {
      Behind::Room { more } => {
        let room = Column::new().width(ALL).height(reading.room().get());
        row
          .padding_top(more + covered)
          .child(room.ref_element(reading.laid_out_room().clone()))
      }
      // What takes the focus is scrolled by lurq to where nothing that sticks to the edge covers it, and lurq knows of nothing
      // else that lies there.
      Behind::KeepsClear => row.height(0.0).sticky(Sticky::bottom(covered)),
    }
  }
}

/// One of the rows that are built has to have it, and only those near the view are. Each that has it costs each time that one
/// scrolls.
fn has_what_keeps_clear(item: &Item, line: Option<&Line>) -> bool {
  const EACH: usize = 3;
  const CAN_FILL_THE_VIEW: usize = 1000;
  const STEPS_CAN_FILL_IT: usize = 3;
  let is_high = |line: &Line| match &line.says {
    Says::Text(text) => text.len() > CAN_FILL_THE_VIEW,
    Says::Step(step) => matches!(&step.opens, Opens::Steps(steps) if steps.len() >= STEPS_CAN_FILL_IT),
    _ => false,
  };
  match item {
    Item::Line { at, .. } => at % EACH == 0 || line.is_some_and(is_high),
    // A part of a long thought can fill the view by itself.
    Item::AtWork { .. } | Item::Thought { .. } | Item::Unread(..) => true,
    Item::FoldsAboveTheWork { .. }
    | Item::LeavingPlan(_)
    | Item::Under { .. }
    | Item::Bottom(_)
    | Item::RoomBehindTheBox { .. }
    | Item::RoomAbove(_) => false,
  }
}

fn line_of_thought_beside(of: &TranscriptProps, lines: &[Arc<Line>], key: Key) -> Option<Arc<Line>> {
  let Key::Entry(first) = key else { return None };
  let in_lines = line_of_thought(lines, first).cloned();
  in_lines.or_else(|| line_of_thought(&of.work()?.made.lines, first).cloned())
}

pub struct LineRow {
  line: Memo<Option<Arc<Line>>>,
  grows: Memo<bool>,
  words: Option<Memo<Option<Arc<str>>>>,
  key: Option<Key>,
  reading: Reading,
  element: ElementRef,
  placed: Option<(String, u64)>,
  pointed: Pointed,
  part: Option<Part>,
  goes_with_the_edited: Option<Memo<bool>>,
  opens: bool,
  opens_from: Option<f32>,
  work_goes: Mutex<Option<WorkGoes>>,
  has_steps_that_go: Signal<bool>,
  on_steps_gone: Arc<dyn Fn() + Send + Sync>,
}

impl Component for LineRow {
  type Props = RowProps;

  fn create(ctx: &mut Ctx) -> Self {
    let RowProps {
      of,
      item,
      reading,
      growing,
      ..
    } = ctx.props::<RowProps>().clone();
    let key = item.key();
    let element = ElementRef::new();
    let is_a_row = !matches!(
      item,
      Item::Bottom(_) | Item::RoomBehindTheBox { .. } | Item::RoomAbove(_)
    );
    let placed = is_a_row.then(|| (item.name(), reading.row_comes(item.name(), &element)));
    let desk = Desk::of(ctx);
    if let Some(Key::Entry(entry)) = key {
      let link = ctx.props::<RowProps>().on_press.clone();
      ctx.provide(crate::chat::picture::replies(
        desk,
        of.chat.clone(),
        of.helper,
        entry,
        link,
      ));
    }
    let was_at = AtomicUsize::new(match item {
      Item::Line { at, .. } => at,
      _ => 0,
    });
    let standing = Standing::of(ctx);
    let stands_at = match &item {
      Item::Under { under, .. } => Some(under.head.key),
      _ => key,
    };
    let goes_with_the_edited = stands_at.map(|key| standing.goes_with_the_edited(ctx, key));
    let words = match item {
      Item::Thought { first, part, .. } => {
        let of = of.clone();
        Some(ctx.memo(move || {
          let thought = thought_of(&of, first)?;
          Thought::parts_of(&thought.words).nth(part).map(Arc::from)
        }))
      }
      _ => None,
    };
    let has_line = matches!(item, Item::Line { .. });
    let line = ctx.memo(move || {
      key.filter(|_| has_line)?;
      let lines = of.lines();
      let is_it = |line: &&Arc<Line>| Some(line.row()) == key;
      let at = was_at.load(Ordering::Relaxed);
      if let Some(line) = lines.get(at).filter(is_it) {
        return Some(line.clone());
      }
      let Some(at) = lines.iter().position(|line| is_it(&line)) else {
        return line_of_thought_beside(&of, &lines, key?);
      };
      was_at.store(at, Ordering::Relaxed);
      Some(lines[at].clone())
    });
    let opens = key.is_some_and(|key| {
      let is_the_plan =
        matches!(&item, Item::Line { line, .. } if matches!(&line.says, Says::Plan(plan) if plan.works));
      is_the_plan || reading.opening(key).is_some() || growing.get() == Some(key)
    });
    let work_goes = reading.takes_the_work_that_goes(&item.name());
    let has_steps_that_go = ctx.signal(work_goes.as_ref().is_some_and(|goes| !goes.steps.left.is_zero()));
    let on_steps_gone = {
      let has_steps_that_go = has_steps_that_go.clone();
      Arc::new(move || set(&has_steps_that_go, false))
    };
    Self {
      line,
      opens,
      opens_from: reading.takes_the_under_that_opens(&item.name()),
      work_goes: Mutex::new(work_goes),
      has_steps_that_go,
      on_steps_gone,
      grows: ctx.memo(move || growing.get().is_some_and(|growing| Some(growing) == key)),
      words,
      key,
      reading,
      element,
      placed,
      pointed: Pointed::of(ctx),
      part: item.part(),
      goes_with_the_edited,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<RowProps>().clone();
    let is_dimmed = self.goes_with_the_edited.as_ref().is_some_and(Memo::get);
    let dims = |row: Column| if is_dimmed { row.opacity(SOON_REMOVED) } else { row };
    let line = self.line.get();
    let behind = |ctx: &mut Ctx, has: Behind| {
      let reading = props.reading.clone();
      ctx.mount_keyed::<BehindTheBox>("behind", BehindTheBoxProps { reading, has })
    };
    let has_what_keeps_clear = props.of.helper.is_none() && has_what_keeps_clear(&props.item, line.as_deref());
    let keeps_clear = has_what_keeps_clear.then(|| behind(ctx, Behind::KeepsClear));
    let (above, below) = match &props.item {
      Item::Line { above, below, .. } => (*above, *below),
      Item::AtWork { above, .. } => {
        let line = ctx.mount_keyed::<AtWorkLine>("at-work", props.of.clone());
        let row = column(props.of.helper, *above).child(line);
        return dims(around(props.of.helper, self.watched(row)))
          .with_children(keeps_clear)
          .ref_element(self.element.clone());
      }
      Item::Thought {
        first,
        part,
        above,
        below,
        ..
      } => {
        let Some(words) = self.words.as_ref().and_then(Memo::get) else {
          return Column::new();
        };
        let (chat, reading, first) = (props.of.chat.clone(), props.reading.clone(), *first);
        let look = ctx.app_ref().theme().clone();
        let words = Column::new()
          .width(ALL)
          .on_click(move |_| thought::folds_live(&chat, first, &reading, !look.reduced_motion()))
          .child(ThoughtPart {
            thought: first,
            part: *part,
            words,
          });
        if let Some(key) = self.key {
          let lacks = above_part(*part) - above;
          props.reading.has_beside_its_words(key, below - lacks);
        }
        let comes = props.reading.words_come(first);
        let from = comes.as_ref().and_then(|words| words.from);
        let words = unfolds("words", Some(words.into()))
          .above(*above)
          .comes(from.map(|from| Shown {
            high: if *part == 0 { from.high.max(LEAST) } else { LEAST },
            ..from
          }))
          .shows_its_end(comes.as_ref().is_some_and(|words| words.are_above_the_work))
          .tells(comes.map(|words| words.now));
        let row = column(props.of.helper, 0.0).child(words).padding_bottom(*below);
        return dims(around(props.of.helper, self.watched(row)))
          .with_children(keeps_clear)
          .ref_element(self.element.clone());
      }
      Item::FoldsAboveTheWork { first, below, .. } => {
        let folds = thought_of(&props.of, *first).and_then(|thought| thought::above_the_work(&props.of.chat, &thought));
        let row = column(props.of.helper, 0.0).with_children(folds).padding_bottom(*below);
        return dims(around(props.of.helper, self.watched(row))).ref_element(self.element.clone());
      }
      Item::LeavingPlan(leaves) => {
        let frame = plan::leaving(ctx, &props.of.chat, leaves.key, &leaves.plan, leaves.is_open);
        let frame = column(props.of.helper, leaves.above)
          .child(frame)
          .padding_bottom(leaves.below);
        let folds = folds_away(
          "folds",
          leaves.from,
          around(props.of.helper, frame),
          leaves.on_gone.clone(),
        );
        return dims(Column::new().width(ALL).child(folds.within(TAKES_A_PLACE))).ref_element(self.element.clone());
      }
      Item::Under { above, under } => {
        let goes = self.work_that_goes(ctx, |line| Column::new().padding_left(LEFT_OF_WORDS).child(line));
        let row = Column::new()
          .width(ALL)
          .max_width(WIDEST + LEFT_OF_WORDS)
          .padding_top(*above)
          .with_children(goes)
          .child(ctx.mount_keyed::<UnderRow>("under", under.clone()));
        let row = Column::new()
          .width(ALL)
          .align_items(Alignment::Center)
          .padding_left(BESIDE - LEFT_OF_WORDS)
          .padding_right(BESIDE)
          .child(self.watched(row));
        let row = match self.opens_from {
          Some(high) => {
            let row = unfolds("opens", Some(row.into())).comes(Some(Shown { high, seen: 0.0 }));
            Column::new().width(ALL).child(row)
          }
          None => row,
        };
        return dims(self.with_the_steps_that_go(&props.of, *above, row)).ref_element(self.element.clone());
      }
      Item::Unread(row, asking, held) => {
        let chat = props.of.chat.clone();
        let key = Key::Unread(row.number);
        let message = yours(ctx, chat, key, &row.words, &row.pictures.clone().into(), None);
        let line = UnreadLine {
          number: row.number,
          agent: row.by.agent.clone(),
          asking: *asking,
          held: held.clone(),
          on_press: props.on_waiting.clone(),
        };
        let block = column(None, 0.0)
          .align_items(Alignment::End)
          .spacing(Space::Sm)
          .child(message)
          .child(line)
          .padding_bottom(BELOW_UNREAD);
        return around(None, block)
          .with_children(keeps_clear)
          .ref_element(self.element.clone());
      }
      Item::Bottom(height) | Item::RoomAbove(height) => return Column::new().width(ALL).height(*height),
      Item::RoomBehindTheBox { more } => {
        return Column::new()
          .width(ALL)
          .child(behind(ctx, Behind::Room { more: *more }));
      }
    };
    let Some(line) = line else {
      return Column::new();
    };
    let mut said = self.said(ctx, &props, &line);
    if let Item::Line {
      beside: Some(under), ..
    } = &props.item
    {
      let why = Row::new()
        .min_width(0.0)
        .flex_shrink(1.0)
        .shrink_limit(ShrinkLimit::ContentOr(REASON_AND_ITS_BUTTONS))
        .shrink_then(2, ShrinkLimit::MinSize)
        .child(said);
      let under = Row::new()
        .min_width(ITS_BUTTONS)
        .flex_shrink(1.0)
        .shrink_order(1)
        .child(ctx.mount_keyed::<UnderRow>("under", under.clone()));
      said = Row::new()
        .width(ALL)
        .height(height::ROW)
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .child(why)
        .child(under)
        .into();
    }
    let column = column(props.of.helper, above);
    let column = match Under::message(&line) {
      Some(under) => {
        let under = self.part.map(|_| ctx.mount_keyed::<UnderRow>("under", under));
        let block = Column::new()
          .align_items(Alignment::End)
          .spacing(Space::Sm)
          .child(said)
          .with_children(under);
        column
          .align_items(Alignment::End)
          .padding_bottom(below)
          .child(self.watched(block))
      }
      // The space above a reply is not a part of it, as that between its lines is.
      None if matches!(line.says, Says::Agent { .. }) => {
        column.child(self.watched(Column::new().width(ALL).padding_bottom(below).child(said)))
      }
      None => {
        let goes = self.work_that_goes(ctx, |work| Column::new().padding_top(ABOVE_A_BUTTON).child(work));
        self.watched(column.padding_bottom(below).with_children(goes).child(said))
      }
    };
    let row = around(props.of.helper, column);
    let row = match self.opens {
      true => self.opening(row, &line, above + below),
      false => self.with_the_steps_that_go(&props.of, above + ABOVE_A_BUTTON, row),
    };
    dims(row).with_children(keeps_clear).ref_element(self.element.clone())
  }

  fn after_layout(&self) {
    if let Some(key) = self.key
      && self.element.is_attached()
    {
      self.reading.measured(key, self.element.height());
    }
  }

  fn on_unmounted(&self) {
    if let Some((name, number)) = &self.placed {
      self.reading.row_leaves(name, *number);
    }
    if let Some(part) = self.part {
      self.pointed.is_gone(part);
    }
  }
}

impl LineRow {
  fn opening(&self, row: Column, line: &Line, around_it: f32) -> Column {
    let row = grows("grows", row)
      .around(around_it)
      .moves(!self.reading.is_away().get())
      .comes(self.key.and_then(|key| self.reading.opening(key)));
    let row = match &line.says {
      Says::Plan(_) => row
        .within(TAKES_A_PLACE)
        .only_comes()
        .fades(true)
        .tells(Some(self.reading.plan_seen().clone())),
      _ => row.at_most_behind(Type::Body.wrapped_line(), APART.px().max(around_it)),
    };
    Column::new().width(ALL).overflow_visible().child(row)
  }

  fn work_that_goes(&self, ctx: &mut Ctx, placed: impl FnOnce(Element) -> Column) -> Option<Element> {
    let goes = lock(&self.work_goes);
    let line = line_that_goes(&Words::of(ctx), &goes.as_ref()?.work);
    Some(fades_in_place("work-goes", placed(line).width(ALL)))
  }

  fn with_the_steps_that_go(&self, of: &TranscriptProps, above_the_work: f32, row: Column) -> Column {
    if !self.has_steps_that_go.get() {
      return row;
    }
    let goes = lock(&self.work_goes);
    let Some(goes) = goes.as_ref() else { return row };
    let steps = column(of.helper, 0.0).child(steps_that_go(of, &goes.work));
    let from = Shown {
      high: (goes.high - above_the_work - ROW).max(0.0),
      seen: goes.steps.seen,
    };
    let folds = folds_away("steps-go", from, around(of.helper, steps), self.on_steps_gone.clone());
    let folds = folds.within(goes.steps.left);
    Column::new().width(ALL).overflow_visible().child(row).child(folds)
  }

  fn watched(&self, column: Column) -> Column {
    match self.part {
      Some(part) => self.pointed.watches(column, part),
      None => column,
    }
  }

  fn said(&self, ctx: &mut Ctx, props: &RowProps, line: &Arc<Line>) -> Element {
    let (chat, key) = (props.of.chat.clone(), line.key);
    match &line.says {
      Says::You {
        text,
        pictures,
        command,
        ..
      } => yours(ctx, chat, key, text, pictures, command.clone()),
      Says::FromScript {
        script,
        showed,
        is_named,
      } => ctx.mount_keyed::<FromScript>(
        "from-script",
        FromScriptProps {
          chat,
          key,
          script: script.clone(),
          showed: showed.clone(),
          is_named: *is_named,
          on_press: props.on_press.clone(),
        },
      ),
      Says::Script(_) => ctx.mount_keyed::<ScriptLine>(
        "script",
        StepLineProps {
          nested: false,
          is_said_above: false,
          chat,
          helper: None,
          line: line.clone(),
        },
      ),
      Says::OwnMessage(own) => {
        let own = own.clone();
        ctx.mount_keyed::<OwnMessageLine>("own-message", OwnMessageLineProps { chat, key, own })
      }
      Says::Agent { by, .. } => ctx.mount_keyed::<Byline>(
        "agent",
        BylineProps {
          by: by.clone(),
          helper: props.of.helper.is_some(),
        },
      ),
      Says::Task(text) => {
        // It is said once, together with the task.
        let from = works_for(props);
        let task = HelperTaskProps {
          from: from.unwrap_or_default(),
          text: text.as_str().into(),
          is_later: false,
        };
        ctx.mount_keyed::<HelperTask>("task", task)
      }
      Says::Written(texts) => {
        let from = works_for(props).unwrap_or_default();
        let texts = texts.iter().enumerate().map(|(at, text)| {
          let task = HelperTaskProps {
            from: from.clone(),
            text: text.clone(),
            is_later: true,
          };
          ctx.mount_keyed::<HelperTask>(&format!("written-{at}"), task)
        });
        let texts: Vec<Element> = texts.collect();
        Column::new().width(ALL).spacing(Space::Sm).with_children(texts).into()
      }
      Says::GoesOn { question, with, title } => {
        let about = About::GoesOn {
          with: *with,
          title: title.clone(),
        };
        asks_you(ctx, chat, *question, about)
      }
      Says::NewChat { question, suggested } => asks_you(ctx, chat, *question, About::NewChat(suggested.clone())),
      Says::Text(text) => Reply {
        id: format!("reply-{key}").into(),
        text: text.as_str().into(),
        grows: self.grows.get(),
        on_press: props.on_press.clone(),
      }
      .into(),
      Says::Wrote(wrote) => {
        let (helper, wrote) = (props.of.helper, wrote.clone());
        ctx.mount_keyed::<WroteLine>(
          "wrote",
          WroteLineProps {
            chat,
            helper,
            key,
            wrote,
          },
        )
      }
      Says::Thought(_) | Says::Step(_) => {
        let (helper, line) = (props.of.helper, line.clone());
        ctx.mount_keyed::<StepLine>(
          "step",
          StepLineProps {
            chat,
            helper,
            line,
            nested: false,
            is_said_above: false,
          },
        )
      }
      Says::Plan(plan) => {
        let plan = plan.clone();
        ctx.mount_keyed::<PlanLine>("plan", PlanLineProps { chat, key, plan })
      }
      Says::Answers(replies) => answers::card(key, replies).into(),
      Says::ProposedPlan(plan) => {
        let (plan, on_link) = (plan.clone(), props.on_press.clone());
        let line = PlannedLineProps {
          chat,
          key,
          plan,
          on_link,
        };
        ctx.mount_keyed::<PlannedLine>("planned", line)
      }
      Says::Unanswered(unanswered) => {
        let unanswered = *unanswered;
        ctx.mount_keyed::<UnansweredLine>("unanswered", UnansweredLineProps { chat, key, unanswered })
      }
      Says::SumsUp { since } => sums_up(&Words::of(ctx), *since),
      Says::SummedUp { agent } => summed_up(&Words::of(ctx), agent),
      Says::Compacts(compacts) => {
        let line = CompactsLineProps {
          chat,
          key,
          compacts: compacts.clone(),
          on_link: props.on_press.clone(),
        };
        ctx.mount_keyed::<CompactsLine>("compacts", line)
      }
      Says::End(end) => {
        let end = end.clone();
        ctx.mount_keyed::<EndLine>("end", EndLineProps { chat, key, end })
      }
      Says::Woken(woken) => {
        let woken = woken.clone();
        ctx.mount_keyed::<WokenLines>("woken", WokenLinesProps { chat, key, woken })
      }
      Says::GoesOnFrom { chat: from, title } => {
        let (from, title_then) = (*from, title.clone());
        ctx.mount_keyed::<GoesOn>("goes-on", GoesOnProps { key, from, title_then })
      }
    }
  }
}

fn works_for(props: &RowProps) -> Option<Arc<str>> {
  props.of.chat.helpers.with_untracked(|helpers| {
    let helper = props.of.helper(helpers);
    helper.map(|helper| helper.works_for.as_str().into())
  })
}

fn asks_you(ctx: &mut Ctx, chat: OpenChat, question: u64, about: About) -> Element {
  let line = AsksYouLineProps { chat, question, about };
  ctx.mount_keyed::<AsksYouLine>("asks-you", line)
}

#[derive(Clone, PartialEq)]
struct BylineProps {
  helper: bool,
  by: Begun,
}

struct Byline {
  desk: Desk,
}

impl Component for Byline {
  type Props = BylineProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<BylineProps>();
    let by = &props.by;
    let known = &self.desk.known;
    let mut model = known.model_name(&by.account, by.model.as_deref()).unwrap_or_default();
    if props.helper
      && let Some(name) = known.name_beside_others(&by.account)
    {
      model = if model.is_empty() {
        name
      } else {
        Words::of(ctx).helper(&name, &model).to_string()
      };
    }
    byline(&written_out(&by.agent), &model)
  }
}

fn yours(
  ctx: &mut Ctx,
  chat: OpenChat,
  key: Key,
  text: &str,
  pictures: &Arc<[simpleharness_link::chat::Picture]>,
  command: Option<simpleharness_link::commands::Command>,
) -> Element {
  let pictures = (!pictures.is_empty()).then(|| small(&chat, &format!("message-{key}"), pictures, Whose::Yours));
  // Without words an empty bubble would stand there.
  let message = (!text.is_empty()).then(|| {
    let yours = YoursProps {
      chat,
      key,
      text: text.into(),
      command,
    };
    ctx.mount_keyed::<Yours>("yours", yours)
  });
  Column::new()
    .align_items(Alignment::End)
    .spacing(Space::Sm)
    .with_children(pictures)
    .with_children(message)
    .into()
}
