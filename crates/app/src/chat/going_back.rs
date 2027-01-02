use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Ref, Signal};
use lurq::node::Element;
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused};
use simpleharness_ui::going_back::GoingBack;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::kept::Kept;
use simpleharness_ui::signals::{set, until};

use crate::chat::attached::{Attaching, NoLongerKept};
use crate::chat::message_box::editing;
use crate::chat::message_box::just_put::is_put;
use crate::chats::fork::pictures_of;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::connection::{No, asking};
use crate::known::{Editing, Edits, Known, OpenChat, Opening};
use crate::place::Opened;
use crate::side::panes::{Following, Got};
use crate::story::{Key, Line, Says};

type Files = Arc<[Returning]>;

#[derive(Clone, Default, PartialEq)]
pub struct StayAfterAll(pub Arc<[String]>);

#[derive(Clone, Default, PartialEq)]
struct MayBeGone(Option<Arc<Line>>);

#[derive(Clone, PartialEq)]
pub struct GoBackProps {
  pub opened: Opened,
  pub chat: ChatId,
  pub before: u64,
}

pub struct GoBack {
  desk: Desk,
  chat: OpenChat,
  message: Option<Arc<Line>>,
  following: Following<Files>,
  puts_back: Signal<bool>,
  errand: Errand,
  shown: Ref<Got<Files>>,
}

impl Component for GoBack {
  type Props = GoBackProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let GoBackProps {
      opened,
      chat: id,
      before,
    } = ctx.props::<GoBackProps>().clone();
    let chat = desk.known.shown().get_untracked();
    ctx.on_effect({
      let (chat, dialogs, shown) = (chat.clone(), desk.dialogs.clone(), desk.known.shown().clone());
      move || {
        // Another window can go back further, or delete the chat.
        let (lines, opening, shown) = (chat.lines.get(), chat.opening.get(), shown.get());
        let is_there = message(&lines, before).is_some() && chat.number.get_untracked() == Some(id);
        if !is_there || shown != chat || matches!(opening, Opening::Lost { .. }) {
          dialogs.close(&opened);
        }
      }
    });
    let ask = move || Some(Ask::FilesOfGoingBack { chat: id, before });
    let following = Following::begin(ctx, &desk, &Kept::default(), &chat, None, ask, |reply| match reply {
      Reply::FilesOfGoingBack(files) => Some(files.into()),
      _ => None,
    });
    ctx.on_effect({
      let (listed, in_front) = (chat.listed.clone(), desk.places.in_front().clone());
      let again = following.again();
      move || {
        listed.with(|_| ());
        if in_front.get() {
          again();
        }
      }
    });
    Self {
      message: chat.lines.with_untracked(|lines| message(lines, before).cloned()),
      desk,
      chat,
      following,
      puts_back: Signal::new(true),
      errand: Errand::default(),
      shown: ctx.create_ref(Got::NotYet),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (props, words) = (ctx.props::<GoBackProps>().clone(), Words::of(ctx));
    let (is_under_way, is_away) = (self.errand.is_busy(), self.desk.known.is_away());
    // The files change before the runner answers, and the question would change under the eyes of the person.
    let got = match is_under_way {
      true => self.shown.get(),
      false => self.following.got.get(),
    };
    self.shown.set(got.clone());
    let (files, why) = match got {
      Got::NotYet => (None, None),
      Got::Is(files) => (Some(files), None),
      Got::No(why) => (Some(Files::default()), Some(why)),
    };
    let why = self.errand.refused().map(|refusal| refusal.told).or(why);
    let presses = self.desk.keys.presses();
    let go_back = quiet(&words.t("going_back.go_back"))
      .id("go-back")
      .loading(is_under_way)
      .disabled(is_away || !matches!(self.shown.get(), Got::Is(_)))
      .on_click(presses.once("go-back", self.goes(&props, files.clone())));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), props.opened.clone());
      move || dialogs.close(&opened)
    };
    let asks = self.message.as_deref().and_then(|message| {
      let (text, pictures, at, planned_by) = match &message.says {
        Says::You { text, pictures, at, .. } => (text.as_str().into(), pictures.len(), *at, None),
        Says::OwnMessage(own) => (own.text.clone(), 0, own.at_in_ms, Some(own.by.agent.as_str().into())),
        _ => return None,
      };
      Some(GoingBack {
        id: "going-back".into(),
        text,
        pictures,
        at_in_ms: at,
        planned_by,
        files,
        puts_back: self.puts_back.clone(),
        is_under_way,
      })
    });
    question(ctx, &props.opened, &words.t("going_back.title"))
      .id("go-back-in-chat")
      .children(asks)
      .children(why.map(|why| refused(&words.told(&why))))
      .footer(buttons([
        go_back,
        main(&words.t("common.cancel"))
          .id("cancel")
          .on_click(presses.once("cancel", cancel)),
      ]))
  }
}

impl GoBack {
  fn goes(&self, props: &GoBackProps, files: Option<Files>) -> impl Fn() + Send + Sync + use<> {
    let (errand, puts_back) = (self.errand.clone(), self.puts_back.clone());
    let going = Going {
      desk: self.desk.clone(),
      chat: self.chat.clone(),
      message: self.message.clone(),
      props: props.clone(),
    };
    move || {
      let puts_back = puts_back.get_untracked();
      let returning = files.iter().flat_map(|files| files.iter());
      let returning = returning.filter(|file| puts_back && !file.stays());
      let files = returning.map(|file| file.path.clone()).collect();
      errand.run(&going.desk, going.clone().goes(files), |()| ());
    }
  }
}

#[derive(Clone)]
struct Going {
  desk: Desk,
  chat: OpenChat,
  message: Option<Arc<Line>>,
  props: GoBackProps,
}

impl Going {
  async fn goes(self, files: Vec<String>) -> Result<(), Refusal> {
    let Self {
      desk,
      chat,
      message,
      props: GoBackProps {
        opened,
        chat: id,
        before,
      },
    } = self;
    let ask = match files.is_empty() {
      true => Ask::GoBack { chat: id, before },
      false => Ask::GoBackWithFiles {
        chat: id,
        before,
        files,
      },
    };
    set(&chat.own(Key::Entry(0)), MayBeGone::default());
    let _kept_open = chat.keep_open();
    let pictures = pictures_of(&chat, before);
    let (message, stay_after_all) = match asking(&desk.known, ask).await {
      Ok(Reply::WentBack(message)) => (message, Vec::new()),
      Ok(Reply::WentBackWithFiles {
        message,
        stay_after_all,
      }) => (message, stay_after_all),
      Ok(other) => unreachable!("the runner answers what it is asked and not {other:?}"),
      Err(no) => {
        // The runner can have gone back and gone itself before it had answered.
        if !matches!(no, No::Refused(_)) {
          set(&chat.own(Key::Entry(0)), MayBeGone(message));
        }
        let refusal = no.refusal();
        if !desk.dialogs.all().with_untracked(|all| all.contains(&opened)) {
          chat.refused.set(Some(refusal.clone().into()));
        }
        return Err(refusal);
      }
    };
    // When a message is taken the box is emptied, and with it what would come into it before that.
    until(&chat.sending, |is_sending| !is_sending).await;
    while let Some(editing) = chat.editing.get_untracked()
      && is_gone(&desk.known, id, before, &editing).await
    {
      editing::goes_into_the_draft(&chat, &editing);
    }
    let gone = pictures.saturating_sub(message.images.len());
    if gone > 0 {
      set(&chat.own(Key::Entry(0)), NoLongerKept(gone));
    }
    chat.draft.begins_with_message(message);
    desk.known.has_unsent();
    let stay_after_all = stay_after_all.into_iter().map(|file| file.path);
    set(&chat.own(Key::Entry(0)), StayAfterAll(stay_after_all.collect()));
    is_put(&desk.clock, &chat);
    desk.dialogs.close(&opened);
    if desk.known.shown().get_untracked() == chat {
      desk.places.to_message_box();
    }
    Ok(())
  }
}

async fn is_gone(known: &Known, chat: ChatId, before: u64, editing: &Editing) -> bool {
  match editing.what {
    Edits::Earlier { entry } => entry >= before,
    // Nobody else has it any more.
    Edits::Waiting { .. } | Edits::Sent { .. } => false,
    // What an agent has planned since then goes as well, and only the runner knows when that was.
    Edits::Planned { number: planned, .. } => {
      let held = asking(known, Ask::HoldPlanned { chat, planned }).await;
      matches!(held, Ok(Reply::TookOut(None)))
    }
  }
}

fn message(lines: &[Arc<Line>], number: u64) -> Option<&Arc<Line>> {
  lines.iter().find(|line| line.key == Key::Entry(number))
}

pub fn brings_back_the_words(desk: &Desk, chat: &OpenChat) -> impl Fn() + Send + Sync + use<> {
  let may_be_gone = chat.own::<MayBeGone>(Key::Entry(0));
  let attaching = Attaching {
    desk: desk.clone(),
    chat: chat.clone(),
  };
  move || {
    let chat = &attaching.chat;
    let (MayBeGone(line), lines) = (may_be_gone.get(), chat.lines.get());
    let (is_sending, opening) = (chat.sending.get(), chat.opening.get());
    let Some(line) = line.filter(|_| opening == Opening::There) else {
      return;
    };
    let is_there = lines.iter().any(|there| there.key == line.key);
    if is_there != is_sending {
      return;
    }
    set(&may_be_gone, MayBeGone::default());
    // One that is there while another message is sent goes with that one, if at all.
    if let Says::You {
      text,
      pictures,
      command,
      ..
    } = &line.says
      && !is_there
    {
      chat.draft.begins_with(text, &[]);
      chat.draft.begins_with_command(command.clone());
      attaching.kept_with_a_message(pictures);
    }
  }
}
