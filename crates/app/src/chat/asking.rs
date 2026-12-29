use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Effect;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::Question;
use simpleharness_link::question::Who;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::words::in_one_line;

use crate::chat::approval::{ApprovalRow, ApprovalRowProps, can_be_compared};
use crate::chat::proposed_plan::{PlanCard, PlanCardProps};
use crate::chat::question::{QuestionCard, QuestionCardProps};
use crate::known::{Known, OpenChat};
use crate::place::{Pane, Side};
use crate::story::Asked;

#[derive(Clone, PartialEq)]
pub struct AskingProps {
  pub chat: OpenChat,
}

pub struct Asking;

impl Component for Asking {
  type Props = AskingProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<AskingProps>().chat.clone();
    let waiting_behind = chat.asked.with(|asked| shown(asked).count().saturating_sub(1));
    let asks = oldest(&chat).and_then(|asked| match asked.question {
      // The next one takes the place of this one, so the focus stays where it is.
      Question::Approval(_) | Question::ToRun(_) => Some(ctx.mount_keyed::<ApprovalRow>(
        "approval",
        ApprovalRowProps {
          chat,
          asked,
          waiting_behind,
        },
      )),
      Question::Choices(_) | Question::OfScript(_) => {
        let key = format!("question-{}", asked.number);
        Some(ctx.mount_keyed::<QuestionCard>(
          &key,
          QuestionCardProps {
            chat,
            asked,
            waiting_behind,
          },
        ))
      }
      Question::Plan(_) => {
        // Questions of two chats can have the same number.
        let key = format!("plan-{}-{}", chat.identity, asked.number);
        Some(ctx.mount_keyed::<PlanCard>(
          &key,
          PlanCardProps {
            chat,
            asked,
            waiting_behind,
          },
        ))
      }
      Question::InPage(_) | Question::GoesOn(_) | Question::NewChat(_) => None,
    });
    Column::new().width(Dimension::Pct(100.0)).with_children(asks)
  }
}

fn oldest(chat: &OpenChat) -> Option<Arc<Asked>> {
  chat.asked.with(|asked| first(asked))
}

/// One that nobody can answer here must not hold back those of the helpers behind it.
fn shown(asked: &[Arc<Asked>]) -> impl Iterator<Item = &Arc<Asked>> {
  asked.iter().filter(|asked| asked.is_above_the_box())
}

pub fn first(asked: &[Arc<Asked>]) -> Option<Arc<Asked>> {
  shown(asked).next().cloned()
}

pub fn first_in_a_page(asked: &[Arc<Asked>]) -> Option<Arc<Asked>> {
  let mut asked = asked.iter();
  asked
    .find(|asked| matches!(asked.question, Question::InPage(_)))
    .cloned()
}

/// `None` for the agent of the chat itself.
pub fn name_of(chat: &OpenChat, who: &Who) -> Option<Arc<str>> {
  let number = who.helper?;
  chat.who_helps.with(|who| {
    let own = who.iter().find(|helper| helper.number == number)?;
    Some(own.name.clone())
  })
}

pub fn asked_by(words: &Words, chat: &OpenChat, who: &Who) -> Option<String> {
  if let Some(script) = &who.script {
    let name = script_name(words, chat, script);
    if who.agent.starts_with('/') {
      return Some(name.to_string());
    }
    let helper = helper_and_agent(words, chat, who);
    let agent = helper.as_deref().unwrap_or(&who.agent);
    return Some(
      words
        .t_args("scripts.called_by", [("command", &*name), ("agent", agent)])
        .to_string(),
    );
  }
  let asked_by = helper_and_agent(words, chat, who).or_else(|| words.asked_by(who))?;
  Some(asked_by.to_string())
}

fn helper_and_agent(words: &Words, chat: &OpenChat, who: &Who) -> Option<Arc<str>> {
  name_of(chat, who).map(|name| words.helper(&in_one_line(&name), &who.agent))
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

pub fn script_name(words: &Words, chat: &OpenChat, script: &simpleharness_link::scripts::Script) -> Arc<str> {
  match script.whose {
    simpleharness_link::commands::Whose::Person => words.t_args("scripts.yours", [("name", &script.name)]),
    _ => {
      let folder = chat.project.get().unwrap_or_default();
      let project = simpleharness_ui::words::split_path(&folder).0;
      words.t_args(
        "scripts.project",
        [("name", script.name.as_str()), ("project", &in_one_line(project))],
      )
    }
  }
}
