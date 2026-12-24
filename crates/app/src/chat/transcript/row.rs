use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Memo};
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::chat::Begun;
use simpleharness_link::visible::written_out;
use simpleharness_ui::chat::{FIRST_LINES, MOST_LINES, SOON_REMOVED, byline};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::picture::Whose;
use simpleharness_ui::reply::{Pressed, Reply};
use simpleharness_ui::theme::Space;
use simpleharness_ui::under_message::LEFT_OF_WORDS;

use super::acts::{Acts, Standing};
use super::goes_on::{GoesOn, GoesOnProps};
use super::lines::Item;
use super::reading::Reading;
use super::under::Pointed;
use super::yours::{Yours, YoursProps};
use super::{ALL, TranscriptProps};
use crate::chat::answers::{AnswersLine, AnswersLineProps};
use crate::chat::end::{EndLine, EndLineProps};
use crate::chat::picture::small;
use crate::chat::plan::{PlanLine, PlanLineProps};
use crate::chat::step::{StepLine, StepLineProps};
use crate::chat::unanswered::{UnansweredLine, UnansweredLineProps};
use crate::desk::Desk;
use crate::side::helpers::{HelperTask, HelperTaskProps};
use crate::story::{Key, Line, Says};

const WIDEST: f32 = 720.0;
const BESIDE: f32 = 46.0;

/// Only for what is not measured yet.
const ROW: f32 = 20.0;
const ACROSS: usize = 90;
const PICTURES: f32 = 120.0;

pub type OnPress = Arc<dyn Fn(Pressed) + Send + Sync>;

pub fn stands(helper: Option<u32>, above: Option<Space>, said: impl Into<Element>) -> Column {
  let (beside, widest) = match helper {
    None => (BESIDE, Some(WIDEST)),
    Some(_) => (Space::Md.px(), None),
  };
  // The edge of a step that has the focus stands outside of it.
  let mut column = Column::new()
    .width(ALL)
    .overflow_visible()
    .padding_top(above.map_or(0.0, Space::px))
    .child(said);
  if let Some(widest) = widest {
    column = column.max_width(widest);
  }
  Column::new()
    .width(ALL)
    .overflow_visible()
    .align_items(Alignment::Center)
    .padding_horizontal(beside)
    .child(column)
}

fn stands_under(row: Row) -> Column {
  Column::new()
    .width(ALL)
    .align_items(Alignment::Center)
    .padding_left(BESIDE - LEFT_OF_WORDS)
    .padding_right(BESIDE)
    .child(row.max_width(WIDEST + LEFT_OF_WORDS))
}

pub fn about(says: &Says) -> f32 {
  let lines = |text: &str| {
    let ends = text.bytes().filter(|byte| *byte == b'\n').count();
    ends + text.len().div_ceil(ACROSS)
  };
  let rows = |text: &str| lines(text) as f32 * ROW;
  match says {
    Says::You { text, pictures, .. } => {
      let pictures = if pictures.is_empty() { 0.0 } else { PICTURES };
      let lines = match lines(text) {
        lines if lines > MOST_LINES as usize => FIRST_LINES as usize + 1,
        lines => lines,
      };
      pictures + lines as f32 * ROW + 2.0 * Space::Sm.px()
    }
    Says::Task(text) => rows(text) + 2.0 * Space::Md.px(),
    Says::Text(text) => rows(text),
    Says::Agent { .. }
    | Says::Step(_)
    | Says::Plan(_)
    | Says::Answers(_)
    | Says::Unanswered(_)
    | Says::End(_)
    | Says::GoesOnFrom { .. } => ROW,
  }
}

#[derive(Clone)]
pub struct RowProps {
  pub of: TranscriptProps,
  pub item: Item,
  pub reading: Reading,
  pub growing: Memo<Option<Key>>,
  pub on_press: OnPress,
}

impl PartialEq for RowProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.of, &self.item, &self.reading) == (&other.of, &other.item, &other.reading)
      && self.growing.id() == other.growing.id()
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

pub struct LineRow {
  line: Memo<Option<Arc<Line>>>,
  grows: Memo<bool>,
  key: Option<Key>,
  reading: Reading,
  element: Arc<ElementRef>,
  pointed: Pointed,
  is_pointed: Option<Memo<bool>>,
  goes_with_the_edited: Option<Memo<bool>>,
  acts: Option<Acts>,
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
    let (key, element) = (item.key(), Arc::new(ElementRef::new()));
    if key.is_some() {
      reading.scrolled().has_row(&element);
    }
    let was_at = AtomicUsize::new(match item {
      Item::Line { at, .. } => at,
      Item::Under(_) | Item::Bottom(_) => 0,
    });
    let pointed = ctx
      .use_context::<Pointed>()
      .expect("the lines provide what the pointer is on");
    let standing = ctx
      .use_context::<Standing>()
      .expect("the lines provide how the chat stands");
    let (is_pointed, acts) = match &item {
      Item::Under(under) => {
        let (key, says) = (under.head.key, &under.head.says);
        let acts = Acts::new(ctx, standing.clone(), &of.chat, key, says);
        (Some(pointed.is_on(ctx, key)), Some(acts))
      }
      Item::Line { .. } | Item::Bottom(_) => (None, None),
    };
    let stands_at = match &item {
      Item::Under(under) => Some(under.head.key),
      Item::Line { .. } | Item::Bottom(_) => key,
    };
    let goes_with_the_edited = stands_at.map(|key| standing.goes_with_the_edited(ctx, key));
    let line = ctx.memo(move || {
      key?;
      let lines = of.lines();
      let is_it = |line: &&Arc<Line>| Some(line.key) == key;
      let at = was_at.load(Ordering::Relaxed);
      if let Some(line) = lines.get(at).filter(is_it) {
        return Some(line.clone());
      }
      let at = lines.iter().position(|line| is_it(&line))?;
      was_at.store(at, Ordering::Relaxed);
      Some(lines[at].clone())
    });
    Self {
      line,
      grows: ctx.memo(move || growing.get().is_some_and(|growing| Some(growing) == key)),
      key,
      reading,
      element,
      pointed,
      is_pointed,
      goes_with_the_edited,
      acts,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<RowProps>().clone();
    let is_dimmed = self.goes_with_the_edited.as_ref().is_some_and(Memo::get);
    let dims = |row: Column| if is_dimmed { row.opacity(SOON_REMOVED) } else { row };
    let (above, head) = match (&props.item, &self.acts) {
      (Item::Line { above, head, .. }, _) => (*above, *head),
      (Item::Under(under), Some(acts)) => {
        let is_pointed = self.is_pointed.as_ref().is_some_and(Memo::get);
        let row = stands_under(under.shown(&Words::of(ctx), is_pointed, acts));
        return self.pointed.watches(dims(row), under.head.key);
      }
      (Item::Under(_), None) => unreachable!("a row keeps its name, and by it what it is"),
      (Item::Bottom(height), _) => return Column::new().width(ALL).height(*height),
    };
    let Some(line) = self.line.get() else {
      return Column::new();
    };
    let said = self.said(ctx, &props, &line);
    let row = dims(stands(props.of.helper, above, said)).ref_element((*self.element).clone());
    match head {
      Some(head) => self.pointed.watches(row, head),
      None => row,
    }
  }

  fn after_layout(&self) {
    if let Some(key) = self.key
      && self.element.is_attached()
    {
      self.reading.measured(key, self.element.height());
    }
  }
}

impl LineRow {
  fn said(&self, ctx: &mut Ctx, props: &RowProps, line: &Arc<Line>) -> Element {
    let (chat, key) = (props.of.chat.clone(), line.key);
    match &line.says {
      Says::You { text, pictures, .. } => {
        let pictures = (!pictures.is_empty()).then(|| small(&chat, &format!("message-{key}"), pictures, Whose::Yours));
        // Without words an empty bubble would stand there.
        let message = (!text.is_empty()).then(|| {
          let text = written_out(text).into();
          ctx.mount_keyed::<Yours>("yours", YoursProps { chat, key, text })
        });
        Column::new()
          .width(ALL)
          .spacing(Space::Sm)
          .with_children(pictures)
          .with_children(message)
          .into()
      }
      Says::Agent { by, .. } => ctx.mount_keyed::<Byline>("agent", BylineProps { by: by.clone() }),
      Says::Task(text) => {
        // It is said once, together with the task.
        let from = chat.helpers.with_untracked(|helpers| {
          let helper = props.of.helper(helpers);
          helper.map(|helper| helper.works_for.as_str().into())
        });
        let task = HelperTaskProps {
          from: from.unwrap_or_default(),
          text: text.as_str().into(),
        };
        ctx.mount_keyed::<HelperTask>("task", task)
      }
      Says::Text(text) => Reply {
        id: format!("reply-{key}").into(),
        text: text.as_str().into(),
        grows: self.grows.get(),
        on_press: props.on_press.clone(),
      }
      .into(),
      Says::Step(_) => {
        let line = line.clone();
        ctx.mount_keyed::<StepLine>("step", StepLineProps { chat, line })
      }
      Says::Plan(plan) => {
        let plan = plan.clone();
        ctx.mount_keyed::<PlanLine>("plan", PlanLineProps { chat, key, plan })
      }
      Says::Answers(answers) => {
        let answers = answers.clone();
        ctx.mount_keyed::<AnswersLine>("answers", AnswersLineProps { chat, key, answers })
      }
      Says::Unanswered(unanswered) => {
        let unanswered = *unanswered;
        ctx.mount_keyed::<UnansweredLine>("unanswered", UnansweredLineProps { chat, key, unanswered })
      }
      Says::End(end) => {
        let end = end.clone();
        ctx.mount_keyed::<EndLine>("end", EndLineProps { chat, key, end })
      }
      Says::GoesOnFrom { chat: from, title } => {
        let (from, title) = (*from, title.clone());
        ctx.mount_keyed::<GoesOn>("goes-on", GoesOnProps { key, from, title })
      }
    }
  }
}

#[derive(Clone, PartialEq)]
struct BylineProps {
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
    let by = ctx.props::<BylineProps>().by.clone();
    let model = self.desk.known.model_name(&by.account, by.model.as_deref());
    byline(&written_out(&by.agent), &model.unwrap_or_default())
  }
}
