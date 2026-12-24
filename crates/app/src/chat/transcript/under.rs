use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::chat::Now;
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::under_message::{self, Act, HIGH, Runs, UnderMessage};

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::Dialog;
use crate::story::{Key, Line, Says};

pub const ROW_BELOW: f32 = Space::Sm.px() + HIGH;
pub const BETWEEN_BLOCKS: f32 = ROW_BELOW + Space::Sm.px();

const BEGINS: usize = 60;

#[derive(Clone, PartialEq)]
pub struct Under {
  pub head: Arc<Line>,
  pub words: Option<Arc<Line>>,
  pub at: u64,
}

impl Under {
  pub fn message(line: &Arc<Line>) -> Option<Self> {
    let Says::You { text, at, .. } = &line.says else {
      return None;
    };
    Some(Self {
      head: line.clone(),
      words: (!text.is_empty()).then(|| line.clone()),
      at: *at,
    })
  }

  pub fn id(&self) -> String {
    format!("under-{}", self.head.key)
  }
}

#[derive(Clone, PartialEq)]
pub struct UnderRowProps {
  pub chat: OpenChat,
  pub under: Under,
}

pub struct UnderRow {
  works: Memo<bool>,
  on_go_back: Arc<dyn Fn() + Send + Sync>,
  is_pointed: Memo<bool>,
  is_drawn: Signal<bool>,
  drawn: Timeout,
}

impl Component for UnderRow {
  type Props = UnderRowProps;

  fn create(ctx: &mut Ctx) -> Self {
    let UnderRowProps { chat, under } = ctx.props::<UnderRowProps>().clone();
    let (of, is_drawn) = (under.head.key, Signal::new(false));
    let works = {
      let (sending, listed) = (chat.sending.clone(), chat.listed.clone());
      ctx.memo(move || {
        let (is_sending, listed) = (sending.get(), listed.get());
        is_sending || listed.is_some_and(|listed| listed.chat.now != Now::Idle)
      })
    };
    let on_go_back = {
      let desk = Desk::of(ctx);
      Arc::new(move || {
        if let (Key::Entry(before), Some(chat)) = (of, chat.number.get_untracked()) {
          desk.dialogs.open(Dialog::GoBack { chat, before });
        }
      })
    };
    let drawn = {
      let is_drawn = is_drawn.clone();
      ctx.create_timeout(Duration::ZERO, move || set(&is_drawn, true))
    };
    Self {
      works,
      on_go_back,
      is_pointed: Pointed::of(ctx).is_on(ctx, of),
      is_drawn,
      drawn,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (of, words) = (ctx.props::<UnderRowProps>().under.clone(), Words::of(ctx));
    let text = of.words.as_ref().and_then(|line| match &line.says {
      // As its bubble shows it.
      Says::You { text, .. } => Some(written_out(text)),
      Says::Text(text) => Some(Cow::Borrowed(&**text)),
      _ => None,
    });
    let begins = text.as_deref().map(begins).unwrap_or_default();
    let (under, label_read_out) = match &of.head.says {
      Says::Agent { by, .. } => {
        let label = [("agent", &*written_out(&by.agent)), ("begins", &begins)];
        (
          under_message::Under::Reply,
          words.t_args("transcript.copy_reply", label),
        )
      }
      _ => {
        let label = words.t_args("transcript.copy_message", [("begins", &begins)]);
        (under_message::Under::YourMessage, label)
      }
    };
    let goes_back = (under == under_message::Under::YourMessage).then(|| self.goes_back(&words, &begins));
    let copies = text.map(|text| Act::Copies {
      label_read_out,
      text: text.into(),
    });
    UnderMessage {
      id: of.id().into(),
      under,
      at: of.at,
      acts: goes_back.into_iter().chain(copies).collect(),
      // lurq shows at once what an element has in the frame it comes in, and one can come under the pointer.
      is_shown: self.is_pointed.get() && self.is_drawn.get(),
    }
  }

  fn after_layout(&self) {
    if !self.is_drawn.get_untracked() {
      self.drawn.start();
    }
  }
}

impl UnderRow {
  fn goes_back(&self, words: &Words, begins: &str) -> Act {
    let label = words.t("transcript.go_back");
    Act::Runs(Runs {
      id: "back",
      symbol: "rotate-ccw",
      label_read_out: match begins {
        "" => label.clone(),
        begins => words.t_args("transcript.go_back_before", [("begins", begins)]),
      },
      label,
      why_not_now: self.works.get().then(|| words.t("transcript.stop_first")),
      on_press: self.on_go_back.clone(),
    })
  }
}

fn begins(text: &str) -> String {
  let line = text.trim_start().lines().next().unwrap_or_default().trim_end();
  match line.char_indices().nth(BEGINS) {
    Some((end, _)) => written_out(line[..end].trim_end()).into_owned() + "…",
    None => written_out(line).into_owned(),
  }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Part {
  pub of: Key,
  pub line: Option<Key>,
}

#[derive(Clone)]
pub struct Pointed {
  on: Signal<Option<Part>>,
  leaves: Timeout,
}

impl Pointed {
  pub fn new(ctx: &mut Ctx) -> Self {
    let on = Signal::new(None);
    let leaves = {
      let on = on.clone();
      ctx.create_timeout(Duration::ZERO, move || set(&on, None))
    };
    Self { on, leaves }
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    let provided = ctx.use_context::<Self>();
    provided.expect("the lines provide what the pointer is on")
  }

  fn is_on(&self, ctx: &mut Ctx, of: Key) -> Memo<bool> {
    let on = self.on.clone();
    ctx.memo(move || on.get().is_some_and(|part| part.of == of))
  }

  /// A line is left before the next one is entered, and both can be of one reply. So what is left is let go of only when no
  /// other line has been entered by the end of the turn.
  pub fn watches(&self, column: Column, part: Part) -> Column {
    let (pointed, leaves) = (self.clone(), self.leaves.clone());
    column
      .on_mouse_enter(move || {
        pointed.leaves.cancel();
        set(&pointed.on, Some(part));
      })
      .on_mouse_leave(move || leaves.restart())
  }

  /// What is no longer built does not hear that the pointer has left it.
  pub fn is_gone(&self, part: Part) {
    if self.on.get_untracked() == Some(part) {
      self.leaves.restart();
    }
  }
}
