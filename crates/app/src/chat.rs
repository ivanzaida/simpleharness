pub mod account_menu;
pub mod after_choice;
pub mod agent_menu;
pub mod answers;
pub mod approval;
pub mod asking;
pub mod asks_you;
pub mod at_work;
pub mod attached;
pub mod comes;
pub mod compacts;
pub mod computers_menu;
pub mod end;
pub mod goal;
pub mod going_back;
pub mod mail;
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
use lurq::core::{ElementRef, Memo};
use lurq::layout::Alignment;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::chat::begins;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::message_box::{Drops, SameBox};
use simpleharness_ui::motion::{comes_behind, fades_away, glides};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Shade, Space};

use crate::chat::asking::{Asking, AskingProps};
use crate::chat::goal::{GoalOfChat, GoalOfChatProps};
use crate::chat::making::{MakesWorktree, MakesWorktreeProps, is_made_a_worktree};
use crate::chat::message_box::{MessageBox, MessageBoxProps};
use crate::chat::new::{Begins, NewChat, NewChatProps};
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

pub struct Chat {
  desk: Desk,
  reading: Reading,
  below: ElementRef,
  is_covered_whole: Memo<bool>,
  drops: Drops,
  makes_worktree: Memo<bool>,
  message_box: ElementRef,
  begins: Begins,
}

impl Component for Chat {
  type Props = ChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let drops = Drops::default();
    ctx.provide(drops.clone());
    let chat = ctx.props::<ChatProps>().chat.clone();
    ctx.provide(SameBox::new(chat.taken.clone()));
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
      message_box: ElementRef::new(),
      begins: Begins::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<ChatProps>().chat.clone();
    let page = self.drops.on(Column::new().flex(1.0).min_width(0.0));
    if chat.number.get().is_none() {
      let begins = self.begins.clone();
      return page.child(ctx.mount_keyed::<NewChat>("new", NewChatProps { chat, begins }));
    }
    let began = self.begins.stood();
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
    let lines_in_view = match &began {
      Some(_) => comes_behind(ctx, lines),
      None => lines,
    };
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
    let message_box = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .ref_element(self.message_box.clone())
      .child(ctx.mount_keyed::<MessageBox>("message-box", MessageBoxProps { chat: chat.clone() }));
    let below = Column::new()
      .width(ALL)
      .max_width(WIDEST)
      .flex_shrink(1.0)
      .padding_bottom(Space::Sm)
      .background(Shade::Panel)
      .ref_element(self.below.clone())
      .on_wheel(self.reading.hears_wheel())
      .child(waiting)
      .child(asking)
      .child(runner)
      .child(refused)
      .child(goal)
      .child(message_box)
      .child(
        Column::new()
          .width(ALL)
          .padding_top(Space::Sm)
          .child(ctx.mount_keyed::<UnderBox>("under-box", UnderBoxProps { chat })),
      );
    let below = match &began {
      Some(began) => glides("below", began.message_box, &self.message_box, below),
      None => below.into(),
    };
    let below = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .align_items(Alignment::Center)
      .padding_horizontal(BESIDE)
      .hit_test(HitTestBehavior::ContentOnly)
      .child(below);
    let over = Column::new().size(ALL, ALL).hit_test(HitTestBehavior::ContentOnly);
    // The box is seen around its place while it glides there, also where the details now stand beside the page.
    let (page, below, over) = match &began {
      Some(_) => (
        page.overflow_visible(),
        below.overflow_visible(),
        over.overflow_visible(),
      ),
      None => (page, below, over),
    };
    let lines = Stack::new().width(ALL).flex(1.0).min_height(0.0);
    let lines = match &began {
      Some(_) => lines.overflow_visible(),
      None => lines,
    };
    let lines = lines.child(lines_in_view).child(over.child(in_sight).child(below));
    let makes_worktree = self.makes_worktree.get();
    let makes_worktree = makes_worktree.then(|| {
      let chat = ctx.props::<ChatProps>().chat.clone();
      ctx.mount_keyed::<MakesWorktree>("makes-worktree", MakesWorktreeProps { chat })
    });
    let heading = began.and_then(|began| began.heading);
    let heading = heading.map(|(name, at)| fades_away("heading", at, begins(&Words::of(ctx), &name)));
    page.with_children(makes_worktree).child(lines).with_children(heading)
  }
}
