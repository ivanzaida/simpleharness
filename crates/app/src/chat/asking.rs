use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Effect;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::Question;

use crate::chat::approval::{ApprovalRow, ApprovalRowProps, can_be_compared};
use crate::chat::question::{QuestionCard, QuestionCardProps};
use crate::desk::Desk;
use crate::known::{Known, OpenChat};
use crate::place::{Pane, Side};
use crate::story::Asked;

#[derive(Clone, PartialEq)]
pub struct AskingProps {
  pub chat: OpenChat,
}

pub struct Asking {
  has_focus: Arc<AtomicBool>,
}

impl Component for Asking {
  type Props = AskingProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<AskingProps>().chat.clone());
    let has_focus = Arc::new(AtomicBool::new(false));
    // What had the focus goes with the question, and else nothing would have it.
    ctx.on_effect({
      let has_focus = has_focus.clone();
      move || {
        let is_over = chat.asked.with(|asked| asked.is_empty());
        if is_over && has_focus.swap(false, Ordering::Relaxed) {
          desk.places.to_message_box();
        }
      }
    });
    Self { has_focus }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<AskingProps>().chat.clone();
    let has_focus = |is_in| {
      let own = self.has_focus.clone();
      move || own.store(is_in, Ordering::Relaxed)
    };
    let asks = oldest(&chat).map(|asked| match asked.question {
      // The next one takes the place of this one, so the focus stays where it is.
      Question::Approval(_) => ctx.mount_keyed::<ApprovalRow>("approval", ApprovalRowProps { chat, asked }),
      Question::Choices(_) => {
        let key = format!("question-{}", asked.number);
        ctx.mount_keyed::<QuestionCard>(&key, QuestionCardProps { chat, asked })
      }
    });
    Column::new()
      .width(Dimension::Pct(100.0))
      .on_focus(has_focus(true))
      .on_blur(has_focus(false))
      .with_children(asks)
  }
}

fn oldest(chat: &OpenChat) -> Option<Arc<Asked>> {
  chat.asked.with(|asked| asked.first().cloned())
}

/// For the desk. As an effect of the row it would write while the page is built, and all around the row would be built twice.
#[must_use = "it holds only as long as this is kept"]
pub fn opens_what_is_proposed(known: Known, side: Side) -> Effect {
  let before = Mutex::new(None);
  Effect::new(move || {
    let chat = known.shown().get();
    let asked = oldest(&chat);
    let now = asked.as_ref().map(|asked| (chat.identity, asked.number));
    // One that the person has closed stays closed while others come after it.
    let is_new = {
      let mut before = before.lock().unwrap_or_else(PoisonError::into_inner);
      std::mem::replace(&mut *before, now) != now
    };
    if let Some(asked) = asked.filter(|asked| is_new && can_be_compared(&asked.question)) {
      side.open(Pane::Proposed { question: asked.number });
    }
  })
}
