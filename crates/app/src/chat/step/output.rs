use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::turn::ToolAnswer;
use simpleharness_ui::code::Stands;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::output::{Output, Printed};

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::printed::Following;
use crate::side::tasks::shown::Which;
use crate::story::Key;

/// Without it a step that comes back into view would begin as an empty box.
#[derive(Clone, Default)]
struct Last(Option<Signal<Printed>>);

pub fn forget(chat: &OpenChat, key: Key) {
  chat.own::<Last>(key).set(Last(None));
}

#[derive(Clone, PartialEq)]
pub struct PrintingProps {
  pub chat: OpenChat,
  pub key: Key,
  pub task: Which,
  pub answered: AnsweredProps,
}

#[derive(Clone, Copy, PartialEq)]
enum Shows {
  Last,
  Now,
  Answer,
}

pub struct Printing {
  last: Signal<Printed>,
  now: Signal<Printed>,
  shows: Memo<Shows>,
  _following: Option<Following>,
}

impl Component for Printing {
  type Props = PrintingProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let PrintingProps { chat, key, task, .. } = ctx.props::<PrintingProps>().clone();
    let kept = chat.own::<Last>(key);
    let last = kept.get_untracked().0;
    let is_over = last
      .as_ref()
      .is_some_and(|last| last.with_untracked(|last| last.is_over));
    let following = match chat.number.get_untracked() {
      Some(chat) if !is_over => Some(Following::begin(&desk, chat, task)),
      _ => None,
    };
    let now = match (&following, &last) {
      (Some(following), _) => following.printed.clone(),
      (None, Some(last)) => last.clone(),
      (None, None) => Signal::new(Printed::default()),
    };
    let had_last = last.is_some();
    let shows = {
      let now = now.clone();
      ctx.memo(move || {
        now.with(|printed| match printed {
          Printed { is_gone: true, .. } => Shows::Answer,
          Printed { is_there: false, .. } if had_last => Shows::Last,
          _ => Shows::Now,
        })
      })
    };
    if following.is_some() {
      let printed = now.clone();
      ctx.watch(&now, move |now| {
        let is_kept = kept.with_untracked(|kept| kept.0.as_ref().is_some_and(|kept| kept.id() == printed.id()));
        if now.is_there && !is_kept {
          kept.set(Last(Some(printed.clone())));
        }
      });
    }
    Self {
      last: last.unwrap_or_else(|| now.clone()),
      now,
      shows,
      _following: following,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AnsweredProps { id, label, answer } = ctx.props::<PrintingProps>().answered.clone();
    let printed = match self.shows.get() {
      Shows::Answer if answer.is_some() => return AnsweredProps { id, label, answer }.mount(ctx),
      Shows::Last => self.last.clone(),
      Shows::Now | Shows::Answer => self.now.clone(),
    };
    boxed(ctx, id, label, printed)
  }
}

#[derive(Clone, PartialEq)]
pub struct AnsweredProps {
  pub id: Arc<str>,
  pub label: Arc<str>,
  pub answer: Option<Arc<ToolAnswer>>,
}

impl AnsweredProps {
  pub fn mount(self, ctx: &mut Ctx) -> Element {
    let key = if self.answer.is_some() { "answer" } else { "gone" };
    ctx.mount_keyed::<Answered>(key, self)
  }
}

pub struct Answered {
  printed: Signal<Printed>,
}

impl Component for Answered {
  type Props = AnsweredProps;

  fn create(ctx: &mut Ctx) -> Self {
    let answer = ctx.props::<AnsweredProps>().answer.clone();
    let printed = Printed {
      is_gone: answer.is_none(),
      pieces: answer.iter().map(|answer| answer.text.as_str().into()).collect(),
      is_there: true,
      is_over: true,
      ..Printed::default()
    };
    Self {
      printed: Signal::new(printed),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AnsweredProps { id, label, .. } = ctx.props::<AnsweredProps>().clone();
    boxed(ctx, id, label, self.printed.clone())
  }
}

fn boxed(ctx: &Ctx, id: Arc<str>, label: Arc<str>, printed: Signal<Printed>) -> Element {
  let output = Output {
    id,
    label,
    heading: Some(Words::of(ctx).t("transcript.output")),
    printed,
    stands: Stands::InChat,
  };
  output.into()
}
