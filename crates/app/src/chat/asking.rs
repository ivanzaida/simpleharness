use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Signal};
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
  has_focus: Signal<bool>,
}

impl Component for Asking {
  type Props = AskingProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<AskingProps>().chat.clone());
    let has_focus = Signal::new(false);
    // What had the focus goes with the question, and else nothing would have it.
    ctx.on_effect({
      let (has_focus, before) = (has_focus.clone(), Mutex::new(None));
      move || {
        let now = oldest(&chat).map(|asked| place_of(&asked));
        let is_another = differs(&before, now);
        if is_another && has_focus.with_untracked(|has_focus| *has_focus) {
          has_focus.set(false);
          desk.places.to_message_box();
        }
      }
    });
    Self { has_focus }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<AskingProps>().chat.clone();
    let asks = oldest(&chat).map(|asked| {
      let place = place_of(&asked);
      let has_focus = self.has_focus.clone();
      match asked.question {
        Question::Approval(_) => ctx.mount_keyed::<ApprovalRow>(&place, ApprovalRowProps { chat, asked, has_focus }),
        Question::Choices(_) => {
          let (comes, goes) = (has_focus.clone(), has_focus);
          Column::new()
            .width(Dimension::Pct(100.0))
            .on_focus(move || comes.set(true))
            .on_blur(move || goes.set(false))
            .child(ctx.mount_keyed::<QuestionCard>(&place, QuestionCardProps { chat, asked }))
            .into()
        }
      }
    });
    Column::new().width(Dimension::Pct(100.0)).with_children(asks)
  }
}

/// The next approval takes the place of the one before, so that the focus stays where it is.
fn place_of(asked: &Asked) -> String {
  match asked.question {
    Question::Approval(_) => "approval".to_owned(),
    Question::Choices(_) => format!("question-{}", asked.number),
  }
}

fn differs<T: PartialEq>(before: &Mutex<T>, now: T) -> bool {
  let mut before = before.lock().unwrap_or_else(PoisonError::into_inner);
  let differs = *before != now;
  *before = now;
  differs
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
    let is_new = differs(&before, now);
    if let Some(asked) = asked.filter(|asked| is_new && can_be_compared(&asked.question)) {
      side.open(Pane::Proposed { question: asked.number });
    }
  })
}
