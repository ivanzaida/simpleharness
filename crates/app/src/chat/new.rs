use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::settings::Project;
use simpleharness_ui::chat::begins;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Space;

use super::{ALL, BESIDE, Part};
use crate::chat::at_work::AtWorkLine;
use crate::chat::message_box::{MessageBox, MessageBoxProps};
use crate::chat::refused::{Refused, RefusedProps};
use crate::chat::transcript::{BETWEEN_BLOCKS, TranscriptProps};
use crate::chat::under_box::{UnderBox, UnderBoxProps};
use crate::desk::Desk;
use crate::frame::room::Layout;
use crate::known::OpenChat;
use crate::runner_gone::{RunnerLine, RunnerLineProps};

const WIDEST: f32 = 680.0;

#[derive(Clone, PartialEq)]
pub struct NewChatProps {
  pub chat: OpenChat,
}

pub struct NewChat {
  desk: Desk,
  runner: Part,
  refused: Part,
}

impl Component for NewChat {
  type Props = NewChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      runner: Part::new(),
      refused: Part::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<NewChatProps>().chat.clone();
    let project = chat.project.get().and_then(|folder| {
      let settings = self.desk.known.settings().get();
      settings
        .project(&folder)
        .map(|project| Project::name(project).to_owned())
    });
    let runner = ctx.mount_keyed::<RunnerLine>("runner", RunnerLineProps { chat: chat.clone() });
    let refused = ctx.mount_keyed::<Refused>("refused", RefusedProps { chat: chat.clone() });
    let writes = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .child(ctx.mount_keyed::<IsSent>("is-sent", NewChatProps { chat: chat.clone() }))
      .child(self.runner.holds(runner))
      .child(self.refused.holds(refused))
      .child(ctx.mount_keyed::<MessageBox>("message-box", MessageBoxProps { chat: chat.clone() }))
      .child(
        Column::new()
          .width(ALL)
          .padding_top(Space::Sm)
          .child(ctx.mount_keyed::<UnderBox>("under-box", UnderBoxProps { chat })),
      );
    let middle = Column::new()
      .width(ALL)
      .max_width(WIDEST)
      .flex_shrink(1.0)
      .spacing(Space::Xl)
      .padding_bottom(Space::Section)
      .with_children(project.map(|name| begins(&Words::of(ctx), &name)))
      .child(writes);
    Column::new()
      .size(ALL, ALL)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .padding_horizontal(BESIDE)
      .padding_bottom(Space::Sm)
      .ref_element(Layout::of(ctx).over_anchor().clone())
      .child(middle)
  }
}

struct IsSent {
  has_work: Memo<bool>,
}

impl Component for IsSent {
  type Props = NewChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let work = ctx.props::<NewChatProps>().chat.work.clone();
    Self {
      has_work: ctx.memo(move || work.with(Option::is_some)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<NewChatProps>().chat.clone();
    let line = self
      .has_work
      .get()
      .then(|| ctx.mount_keyed::<AtWorkLine>("at-work", TranscriptProps { chat, helper: None }));
    let below = if line.is_some() { BETWEEN_BLOCKS } else { 0.0 };
    Column::new().width(ALL).padding_bottom(below).with_children(line)
  }
}
