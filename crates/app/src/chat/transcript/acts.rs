use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use simpleharness_link::chat::Now;
use simpleharness_link::messages::Until;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::under_message::{Act, Runs};

use super::TranscriptProps;
use crate::chat::message_box::editing;
use crate::chats::fork;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::{Key, Line, Says};

/// For all rows at once: what goes on in the chat renders a row only if it says something else then.
#[derive(Clone)]
pub struct Standing {
  chat: OpenChat,
  is_busy: Memo<bool>,
  is_away: Memo<bool>,
  edited: Memo<Option<u64>>,
}

impl Standing {
  pub fn of(ctx: &mut Ctx) -> Self {
    let provided = ctx.use_context::<Self>();
    provided.expect("the lines provide how the chat stands")
  }

  pub fn new(ctx: &mut Ctx, desk: &Desk, of: &TranscriptProps) -> Self {
    let is_busy = {
      let chat = of.chat.clone();
      move || {
        let (listed, asked, is_sending) = (chat.listed.get(), chat.asked.get(), chat.sending.get());
        let works = listed.is_some_and(|listed| listed.chat.now != Now::Idle);
        works || is_sending || !asked.is_empty()
      }
    };
    let known = desk.known.clone();
    let editing = of.chat.editing.clone();
    let is_of_helper = of.helper.is_some();
    Self {
      chat: of.chat.clone(),
      is_busy: ctx.memo(is_busy),
      is_away: ctx.memo(move || known.is_away()),
      edited: ctx.memo(move || {
        let edited = editing.with(|editing| editing.as_ref().map(|editing| editing.of));
        edited.filter(|_| !is_of_helper)
      }),
    }
  }

  pub fn goes_with_the_edited(&self, ctx: &mut Ctx, key: Key) -> Memo<bool> {
    let edited = self.edited.clone();
    ctx.memo(move || edited.get().is_some_and(|edited| number(key) > edited))
  }
}

fn number(key: Key) -> u64 {
  let (Key::Entry(number) | Key::Several(number)) = key;
  number
}

pub struct Acts {
  standing: Standing,
  is_edited: Memo<bool>,
  forks: Arc<dyn Fn() + Send + Sync>,
  edits: Arc<dyn Fn() + Send + Sync>,
}

impl Acts {
  pub fn new(ctx: &mut Ctx, head: &Line) -> Self {
    let (desk, standing, number) = (Desk::of(ctx), Standing::of(ctx), number(head.key));
    let until = match &head.says {
      Says::Agent { .. } => Until::ThroughReply(number),
      _ => Until::BeforeMessage(number),
    };
    let is_edited = {
      let edited = standing.edited.clone();
      ctx.memo(move || edited.get() == Some(number))
    };
    let forks = {
      let (desk, chat) = (desk.clone(), standing.chat.clone());
      Arc::new(move || fork::forks(&desk, &chat, until))
    };
    let chat = standing.chat.clone();
    Self {
      standing,
      is_edited,
      forks,
      edits: Arc::new(move || editing::begins_or_ends(&desk, &chat, number)),
    }
  }

  pub fn is_edited(&self) -> bool {
    self.is_edited.get()
  }

  pub fn fork(&self, words: &Words, label_read_out: Option<Arc<str>>) -> Act {
    let label = words.t("transcript.new_chat");
    Act::Runs(Runs {
      id: "fork",
      symbol: "split",
      why_not_now: self.standing.is_away.get().then(|| label.clone()),
      label_read_out: label_read_out.unwrap_or_else(|| label.clone()),
      label,
      on_press: self.forks.clone(),
    })
  }

  pub fn edit(&self, words: &Words, label_read_out: Option<Arc<str>>) -> Act {
    let (is_busy, is_away) = (self.standing.is_busy.get(), self.standing.is_away.get());
    let (label, label_read_out) = match self.is_edited() {
      true => (words.t("message_box.stop_editing"), None),
      false => (words.t("transcript.edit"), label_read_out),
    };
    Act::Runs(Runs {
      id: "edit",
      symbol: "pencil",
      why_not_now: match (is_away, is_busy) {
        (true, _) => Some(label.clone()),
        (false, true) => Some(words.t("transcript.stop_first")),
        (false, false) => None,
      },
      label_read_out: label_read_out.unwrap_or_else(|| label.clone()),
      label,
      on_press: self.edits.clone(),
    })
  }
}
