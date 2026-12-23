//! A chat from top to bottom: what was said, what an agent asks, and the message box.

pub mod account_menu;
pub mod agent_menu;
pub mod answers;
pub mod approval;
pub mod asking;
pub mod attached;
pub mod end;
pub mod message_box;
pub mod mode_menu;
pub mod models;
pub mod new;
pub mod picture;
pub mod plan;
pub mod project_menu;
pub mod question;
pub mod refused;
pub mod servers_menu;
pub mod step;
pub mod transcript;
pub mod unanswered;
pub mod under_box;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::chat::asking::{Asking, AskingProps};
use crate::chat::message_box::{MessageBox, MessageBoxProps};
use crate::chat::new::{NewChat, NewChatProps};
use crate::chat::refused::{Refused, RefusedProps};
use crate::chat::transcript::{Transcript, TranscriptProps};
use crate::chat::under_box::{UnderBox, UnderBoxProps};
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::runner_gone::{RunnerLine, RunnerLineProps};

#[derive(Clone, PartialEq)]
pub struct ChatProps {
  pub chat: OpenChat,
}

/// The page of one chat, also of one that has not begun.
pub struct Chat {
  desk: Desk,
}

impl Component for Chat {
  type Props = ChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<ChatProps>().chat.clone();
    let page = Column::new().flex(1.0).min_width(0.0);
    if chat.number.get().is_none() {
      return page.child(ctx.mount_keyed::<NewChat>("new", NewChatProps { chat }));
    }
    let lines = TranscriptProps {
      chat: chat.clone(),
      helper: None,
    };
    // A pane that lies over the chat covers these, and nothing below them.
    let lines = Column::new()
      .flex(1.0)
      .min_height(0.0)
      .ref_element(self.desk.side.lines().clone())
      .child(ctx.mount_keyed::<Transcript>("lines", lines));
    page
      .child(lines)
      .child(ctx.mount_keyed::<Asking>("asking", AskingProps { chat: chat.clone() }))
      .child(ctx.mount_keyed::<RunnerLine>("runner", RunnerLineProps { chat: chat.clone() }))
      .child(ctx.mount_keyed::<Refused>("refused", RefusedProps { chat: chat.clone() }))
      .child(ctx.mount_keyed::<MessageBox>("message-box", MessageBoxProps { chat: chat.clone() }))
      .child(ctx.mount_keyed::<UnderBox>("under-box", UnderBoxProps { chat }))
  }
}
