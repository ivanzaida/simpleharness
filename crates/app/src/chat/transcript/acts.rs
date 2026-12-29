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
use crate::place::Dialog;
use crate::story::{Key, Line, Says, last_turn_is_over};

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
        let is_over = chat.lines.with(|lines| last_turn_is_over(lines));
        let is_asked = asked.iter().any(|asked| !asked.asks_to_go_on());
        let works = listed.is_some_and(|listed| match listed.chat.now {
          Now::Idle => false,
          Now::Waiting => is_asked || !is_over,
          Now::Working => true,
        });
        works || is_sending || is_asked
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
        let edited = editing.with(|editing| editing.as_ref().and_then(|editing| editing.earlier()));
        edited.filter(|_| !is_of_helper)
      }),
    }
  }

  fn why_not_now(&self, words: &Words, label: &Arc<str>) -> Option<Arc<str>> {
    match self.is_away.get() {
      true => Some(label.clone()),
      false => self.is_busy.get().then(|| words.t("transcript.stop_first")),
    }
  }

  pub fn goes_with_the_edited(&self, ctx: &mut Ctx, key: Key) -> Memo<bool> {
    let edited = self.edited.clone();
    ctx.memo(move || edited.get().is_some_and(|edited| number(key) > edited))
  }
}

fn number(key: Key) -> u64 {
  match key {
    Key::Entry(number)
    | Key::Several(number)
    | Key::Repeated(number)
    | Key::GoesOnAfter(number)
    | Key::Run(number)
    | Key::Untold(number)
    | Key::Unread(number)
    | Key::Listed(number)
    | Key::Thought(number, _) => number,
    Key::AtWork => u64::MAX,
  }
}

pub struct Acts {
  standing: Standing,
  is_edited: Memo<bool>,
  forks: Arc<dyn Fn() + Send + Sync>,
  goes_back: Arc<dyn Fn() + Send + Sync>,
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
    let goes_back = {
      let (desk, chat) = (desk.clone(), standing.chat.clone());
      Arc::new(move || {
        if let Some(chat) = chat.number.get_untracked() {
          desk.dialogs.open(Dialog::GoBack { chat, before: number });
        }
      })
    };
    let chat = standing.chat.clone();
    Self {
      standing,
      is_edited,
      forks,
      goes_back,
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

  pub fn go_back(&self, words: &Words, label_read_out: Option<Arc<str>>) -> Act {
    let label = words.t("transcript.go_back");
    Act::Runs(Runs {
      id: "back",
      symbol: "rotate-ccw",
      why_not_now: self.standing.why_not_now(words, &label),
      label_read_out: label_read_out.unwrap_or_else(|| label.clone()),
      label,
      on_press: self.goes_back.clone(),
    })
  }

  pub fn edit(&self, words: &Words, label_read_out: Option<Arc<str>>) -> Act {
    let standing = &self.standing;
    let is_edited = self.is_edited();
    let (label, label_read_out) = match is_edited {
      true => (words.t("message_box.stop_editing"), None),
      false => (words.t("transcript.edit"), label_read_out),
    };
    let why_not_now = match is_edited {
      true => standing.chat.sending.get().then(|| label.clone()),
      false => standing.why_not_now(words, &label),
    };
    Act::Runs(Runs {
      id: "edit",
      symbol: "pencil",
      why_not_now,
      label_read_out: label_read_out.unwrap_or_else(|| label.clone()),
      label,
      on_press: self.edits.clone(),
    })
  }
}
