pub mod account_menu;
pub mod after_choice;
pub mod agent_menu;
pub mod answers;
pub mod approval;
pub mod asking;
pub mod asks_you;
pub mod at_work;
pub mod attached;
pub mod compacts;
pub mod end;
pub mod goal;
pub mod going_back;
pub mod making;
pub mod message_box;
pub mod mode_menu;
pub mod models;
mod naming;
pub mod new;
pub mod own_message;
pub mod picture;
pub mod places_menu;
pub mod plan;
pub mod planned;
pub mod project_menu;
pub mod proposed_plan;
pub mod question;
pub mod refused;
pub mod servers_menu;
pub mod slash;
pub mod step;
pub mod title;
pub mod transcript;
pub mod unanswered;
pub mod under_box;
pub mod waiting;
pub mod woken;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Stack};
use lurq::core::{ElementRef, Memo, Signal};
use lurq::layout::Alignment;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::message_box::Drops;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Shade, Space};

use crate::chat::asking::{Asking, AskingProps};
use crate::chat::goal::{GoalOfChat, GoalOfChatProps};
use crate::chat::making::{MakesWorktree, MakesWorktreeProps, is_made_a_worktree};
use crate::chat::message_box::{MessageBox, MessageBoxProps};
use crate::chat::new::{NewChat, NewChatProps};
use crate::chat::refused::{Refused, RefusedProps};
use crate::chat::transcript::reading::Reading;
use crate::chat::transcript::{Transcript, TranscriptProps, reading_of};
use crate::chat::under_box::{UnderBox, UnderBoxProps};
use crate::chat::waiting::{WaitingRows, WaitingRowsProps};
use crate::desk::Desk;
use crate::frame::room::Layout;
use crate::known::OpenChat;
use crate::runner_gone::{RunnerLine, RunnerLineProps};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 760.0;
const BESIDE: f32 = 26.0;

#[derive(Clone, PartialEq)]
pub struct ChatProps {
  pub chat: OpenChat,
}

/// What it holds comes and goes, and does not say so. With the distance to the next one always there, nothing would still
/// leave a gap.
struct Part {
  element: ElementRef,
  is_there: Signal<bool>,
}

impl Part {
  fn new() -> Self {
    let (element, is_there) = (ElementRef::new(), Signal::new(false));
    element.observe_rect_before_paint({
      let is_there = is_there.clone();
      move |rect| set(&is_there, rect.height > 0.0)
    });
    Self { element, is_there }
  }

  fn holds(&self, part: Element) -> Column {
    let gap = GapProps {
      is_there: self.is_there.clone(),
    };
    Column::new()
      .width(ALL)
      .child(Column::new().width(ALL).ref_element(self.element.clone()).child(part))
      .child(Element::component::<Gap>(gap))
  }
}

#[derive(Clone)]
struct GapProps {
  is_there: Signal<bool>,
}

impl PartialEq for GapProps {
  fn eq(&self, other: &Self) -> bool {
    self.is_there.id() == other.is_there.id()
  }
}

/// Beside what is measured: whatever stands around that would render it a second time.
struct Gap;

impl Component for Gap {
  type Props = GapProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let is_there = ctx.props::<GapProps>().is_there.get();
    Column::new().height(if is_there { Space::Sm.px() } else { 0.0 })
  }
}

pub struct Chat {
  desk: Desk,
  reading: Reading,
  below: ElementRef,
  is_covered_whole: Memo<bool>,
  drops: Drops,
  makes_worktree: Memo<bool>,
  waiting: Part,
  asking: Part,
  runner: Part,
  refused: Part,
  goal: Part,
}

impl Component for Chat {
  type Props = ChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let drops = Drops::default();
    ctx.provide(drops.clone());
    let chat = ctx.props::<ChatProps>().chat.clone();
    picture::looks_at_files_again(&chat);
    let reading = reading_of(&TranscriptProps {
      chat: chat.clone(),
      helper: None,
    });
    ctx.provide(reading.within().clone());
    let below = ElementRef::new();
    below.observe_rect_before_paint({
      let covered = reading.covered_below().clone();
      move |rect| set(&covered, rect.height)
    });
    let layout = Layout::of(ctx);
    Self {
      reading,
      below,
      is_covered_whole: ctx.memo(move || layout.covers_the_lines()),
      desk: Desk::of(ctx),
      drops,
      makes_worktree: ctx.memo(move || is_made_a_worktree(&chat)),
      waiting: Part::new(),
      asking: Part::new(),
      runner: Part::new(),
      refused: Part::new(),
      goal: Part::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<ChatProps>().chat.clone();
    let page = self.drops.on(Column::new().flex(1.0).min_width(0.0));
    if chat.number.get().is_none() {
      return page.child(ctx.mount_keyed::<NewChat>("new", NewChatProps { chat }));
    }
    let lines = TranscriptProps {
      chat: chat.clone(),
      helper: None,
    };
    // Below a pane that covers them all their bar would still be seen.
    let lines = Column::new()
      .size(ALL, ALL)
      .opacity(if self.is_covered_whole.get() { 0.0 } else { 1.0 })
      .ref_element(self.desk.side.lines().clone())
      .child(ctx.mount_keyed::<Transcript>("lines", lines));
    // A pane that lies over the chat covers this, and nothing below it.
    let in_sight = Column::new()
      .id("lines-in-sight")
      .width(ALL)
      .flex(1.0)
      .min_height(0.0)
      .pointer_events_none()
      .ref_element(Layout::of(ctx).over_anchor().clone());
    let waiting = ctx.mount_keyed::<WaitingRows>("waiting", WaitingRowsProps { chat: chat.clone() });
    let asking = ctx.mount_keyed::<Asking>("asking", AskingProps { chat: chat.clone() });
    let runner = ctx.mount_keyed::<RunnerLine>("runner", RunnerLineProps { chat: chat.clone() });
    let refused = ctx.mount_keyed::<Refused>("refused", RefusedProps { chat: chat.clone() });
    let goal = ctx.mount_keyed::<GoalOfChat>("goal", GoalOfChatProps { chat: chat.clone() });
    let below = Column::new()
      .width(ALL)
      .max_width(WIDEST)
      .flex_shrink(1.0)
      .padding_bottom(Space::Sm)
      .background(Shade::Panel)
      .ref_element(self.below.clone())
      .on_wheel(self.reading.hears_wheel())
      .child(self.waiting.holds(waiting))
      .child(self.asking.holds(asking))
      .child(self.runner.holds(runner))
      .child(self.refused.holds(refused))
      .child(self.goal.holds(goal))
      .child(ctx.mount_keyed::<MessageBox>("message-box", MessageBoxProps { chat: chat.clone() }))
      .child(
        Column::new()
          .width(ALL)
          .padding_top(Space::Sm)
          .child(ctx.mount_keyed::<UnderBox>("under-box", UnderBoxProps { chat })),
      );
    let below = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .align_items(Alignment::Center)
      .padding_horizontal(BESIDE)
      .hit_test(HitTestBehavior::ContentOnly)
      .child(below);
    let over = Column::new()
      .size(ALL, ALL)
      .hit_test(HitTestBehavior::ContentOnly)
      .child(in_sight)
      .child(below);
    let lines = Stack::new()
      .width(ALL)
      .flex(1.0)
      .min_height(0.0)
      .child(lines)
      .child(over);
    let makes_worktree = self.makes_worktree.get();
    let makes_worktree = makes_worktree.then(|| {
      let chat = ctx.props::<ChatProps>().chat.clone();
      ctx.mount_keyed::<MakesWorktree>("makes-worktree", MakesWorktreeProps { chat })
    });
    page.with_children(makes_worktree).child(lines)
  }
}
