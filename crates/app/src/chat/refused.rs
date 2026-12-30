use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::{MOST_BYTES_OF_PICTURES, MOST_PICTURES};
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice;
use simpleharness_ui::signals::set;

use crate::chat::attached::queue::Over;
use crate::chat::attached::{LeftOut, NoLongerKept};
use crate::chat::comes::{comes, moves_for_the_reader};
use crate::chat::going_back::StayAfterAll;
use crate::desk::Desk;
use crate::known::{Edits, NotDone, OpenChat};
use crate::story::Key;

const NAMED: usize = 3;

pub fn forget_all_refused(chat: &OpenChat) {
  set(&chat.refused, None);
  set(&chat.own(Key::Entry(0)), LeftOut::default());
  set(&chat.own(Key::Entry(0)), Over::default());
  set(&chat.own(Key::Entry(0)), NoLongerKept::default());
  set(&chat.own(Key::Entry(0)), StayAfterAll::default());
  set(&chat.own(Key::Entry(0)), ReadAlready::default());
}

#[derive(Clone, Default, PartialEq)]
pub struct ReadAlready(pub Option<String>);

#[derive(Clone, PartialEq)]
pub struct RefusedProps {
  pub chat: OpenChat,
}

pub struct Refused {
  close: Arc<dyn Fn() + Send + Sync>,
  close_left_out: Arc<dyn Fn() + Send + Sync>,
  close_over_the_number: Arc<dyn Fn() + Send + Sync>,
  close_over_the_size: Arc<dyn Fn() + Send + Sync>,
  close_no_longer_kept: Arc<dyn Fn() + Send + Sync>,
  close_stay: Arc<dyn Fn() + Send + Sync>,
  close_read_already: Arc<dyn Fn() + Send + Sync>,
  close_missing: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Refused {
  type Props = RefusedProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (places, chat) = (Desk::of(ctx).places.clone(), ctx.props::<RefusedProps>().chat.clone());
    let close = {
      let (places, refused) = (places.clone(), chat.refused.clone());
      Arc::new(move || {
        set(&refused, None);
        places.to_message_box();
      })
    };
    let left_out = chat.own(Key::Entry(0));
    let close_left_out = {
      let places = places.clone();
      Arc::new(move || {
        set(&left_out, LeftOut::default());
        places.to_message_box();
      })
    };
    let closes_over = |close: fn(&mut Over)| {
      let (places, over) = (places.clone(), chat.own::<Over>(Key::Entry(0)));
      Arc::new(move || {
        over.update(close);
        places.to_message_box();
      })
    };
    let close_over_the_number = closes_over(|over| over.by_number = 0);
    let close_over_the_size = closes_over(|over| over.by_size = 0);
    let no_longer_kept = chat.own(Key::Entry(0));
    let close_no_longer_kept = {
      let places = places.clone();
      Arc::new(move || {
        set(&no_longer_kept, NoLongerKept::default());
        places.to_message_box();
      })
    };
    let read_already = chat.own(Key::Entry(0));
    let close_read_already = {
      let places = places.clone();
      Arc::new(move || {
        set(&read_already, ReadAlready::default());
        places.to_message_box();
      })
    };
    let close_missing = {
      let (places, chat) = (places.clone(), chat.clone());
      Arc::new(move || {
        let editing = chat.editing.get_untracked();
        if let Some(Edits::Sent { kept, .. }) = editing.as_deref().map(|editing| &editing.what) {
          kept.update(|kept| kept.missing = Arc::default());
        }
        places.to_message_box();
      })
    };
    let stay = chat.own(Key::Entry(0));
    let close_stay = Arc::new(move || {
      set(&stay, StayAfterAll::default());
      places.to_message_box();
    });
    Self {
      close,
      close_left_out,
      close_over_the_number,
      close_over_the_size,
      close_no_longer_kept,
      close_stay,
      close_read_already,
      close_missing,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<RefusedProps>().chat.clone();
    let words = Words::of(ctx);
    let refused = chat.refused.get().map(|refused| NoticeProps {
      id: "refused-close",
      says: why(&words, &refused),
      on_close: self.close.clone(),
    });
    let LeftOut(names) = chat.own(Key::Entry(0)).get();
    let left_out = (!names.is_empty()).then(|| NoticeProps {
      id: "left-out-close",
      says: match named(&words, &names) {
        (named, 0) => words.t_count_args("message_box.left_out", names.len(), [("names", named)]),
        (named, more) => words.t_count_args("message_box.more_left_out", more, [("names", named)]),
      },
      on_close: self.close_left_out.clone(),
    });
    let over: Over = chat.own(Key::Entry(0)).get();
    let over_the_number = (over.by_number > 0).then(|| NoticeProps {
      id: "over-the-number-close",
      says: words.t_count_args(
        "message_box.over_the_number",
        over.by_number,
        [("most", words.number(MOST_PICTURES))],
      ),
      on_close: self.close_over_the_number.clone(),
    });
    let over_the_size = (over.by_size > 0).then(|| NoticeProps {
      id: "over-the-size-close",
      says: words.t_count_args(
        "message_box.over_the_size",
        over.by_size,
        [("most", words.size(MOST_BYTES_OF_PICTURES as u64))],
      ),
      on_close: self.close_over_the_size.clone(),
    });
    let NoLongerKept(many) = chat.own(Key::Entry(0)).get();
    let no_longer_kept = (many > 0).then(|| NoticeProps {
      id: "no-longer-kept-close",
      says: words.t_count("message_box.no_longer_kept", many),
      on_close: self.close_no_longer_kept.clone(),
    });
    let StayAfterAll(files) = chat.own(Key::Entry(0)).get();
    let stay = (!files.is_empty()).then(|| NoticeProps {
      id: "stay-close",
      says: match named(&words, &files) {
        (named, 0) => words.t_count_args("going_back.stay_after_all", files.len(), [("names", named)]),
        (named, more) => words.t_count_args("going_back.more_stay_after_all", more, [("names", named)]),
      },
      on_close: self.close_stay.clone(),
    });
    let ReadAlready(agent) = chat.own(Key::Entry(0)).get();
    let read_already = agent.map(|agent| NoticeProps {
      id: "read-already-close",
      says: words.t_args("message_box.read_already", [("agent", agent)]),
      on_close: self.close_read_already.clone(),
    });
    let editing = chat.editing.get();
    let missing = match editing.as_deref().map(|editing| &editing.what) {
      Some(Edits::Sent { kept, .. }) => kept.with(|kept| kept.missing.clone()),
      _ => Arc::default(),
    };
    let numbers = missing.iter().map(|number| words.number(*number).to_string());
    let missing = joined(&words, numbers).map(|numbers| NoticeProps {
      id: "missing-pictures-close",
      says: words.t_count_args("message_box.missing_pictures", missing.len(), [("numbers", numbers)]),
      on_close: self.close_missing.clone(),
    });
    let notices = [
      ("refused", refused),
      ("left-out", left_out),
      ("over-the-number", over_the_number),
      ("over-the-size", over_the_size),
      ("no-longer-kept", no_longer_kept),
      ("missing-pictures", missing),
      ("stay", stay),
      ("read-already", read_already),
    ];
    let moves = moves_for_the_reader(&ctx.props::<RefusedProps>().chat);
    let notices = notices.map(|(id, notice)| {
      let notice = notice.map(|notice| ctx.mount_keyed::<Notice>(notice.id, notice));
      comes(id, notice, moves)
    });
    Column::new().width(Dimension::Pct(100.0)).with_children(notices)
  }
}

fn why(
  words: &Words,
  NotDone {
    refusal, of_another, ..
  }: &NotDone,
) -> Arc<str> {
  let why = words.told(&refusal.told);
  match of_another {
    None => why,
    Some(other) => words.t_args(
      "search.about_another_chat",
      [("chat", words.chat_name(&other.chat)), ("why", why)],
    ),
  }
}

fn named(words: &Words, names: &[String]) -> (String, usize) {
  let (named, others) = names.split_at(names.len().min(NAMED));
  let named = joined(words, named.iter().map(|name| written_out(name).into_owned()));
  (named.unwrap_or_default(), others.len())
}

fn joined(words: &Words, all: impl Iterator<Item = String>) -> Option<String> {
  all.reduce(|names, next| {
    let both = words.t_args("message_box.names", [("names", names), ("next", next)]);
    both.to_string()
  })
}

#[derive(Clone)]
struct NoticeProps {
  id: &'static str,
  says: Arc<str>,
  on_close: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for NoticeProps {
  fn eq(&self, other: &Self) -> bool {
    (self.id, &self.says) == (other.id, &other.says) && Arc::ptr_eq(&self.on_close, &other.on_close)
  }
}

/// By itself, so that the button of one does not take over what the pointer did on that of the one before it.
struct Notice;

impl Component for Notice {
  type Props = NoticeProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let NoticeProps { id, says, on_close } = ctx.props::<NoticeProps>().clone();
    notice::refused(ctx, id, &says, move || on_close())
  }
}
