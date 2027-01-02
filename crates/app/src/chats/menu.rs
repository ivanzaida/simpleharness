use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Ref;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, Shown};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{ByKey, Handle, Menu, item, menu, trouble};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Busy, Known, NotDone, OpenChat};
use crate::place::{Dialog, NamedAt, Place, Renaming};

const WIDTH: f32 = 200.0;
const FROM_BUTTON: f32 = Space::Sm.px();

#[derive(Clone, PartialEq)]
pub struct ChatMenuProps {
  pub chat: ChatId,
  pub handle: Handle,
  pub at: NamedAt,
}

pub struct ChatMenu {
  desk: Desk,
  errand: Errand,
  before: Ref<Option<Arc<Shown>>>,
}

impl Component for ChatMenu {
  type Props = ChatMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let errand = Errand::default();
    let (handle, own) = (ctx.props::<ChatMenuProps>().handle.clone(), errand.clone());
    ctx.on_effect(move || {
      // What was refused while it was open is not said when it opens again.
      handle.is_open();
      own.forget();
    });
    Self {
      desk: Desk::of(ctx),
      errand,
      before: ctx.create_ref(None),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ChatMenuProps { chat, handle, at } = ctx.props::<ChatMenuProps>().clone();
    let menu = menu(&handle)
      .id("chat-menu")
      .width(WIDTH)
      .offset(FROM_BUTTON, FROM_BUTTON);
    if !handle.is_open() {
      return menu;
    }
    let known = &self.desk.known;
    let is_asking = self.errand.is_busy();
    // The news come before the answer, and "Archive" would become "Bring back" in the menu that is about to close.
    let before = self.before.get().filter(|before| is_asking && before.chat.id == chat);
    let Some(shown) = before.or_else(|| known.chats().with(|chats| listed(chats, chat))) else {
      return menu;
    };
    let is_away = known.is_away();
    let words = Words::of(ctx);
    let rename = {
      let places = self.desk.places.clone();
      move || set(places.renaming(), Some(Renaming { chat, at }))
    };
    let delete = {
      let dialogs = self.desk.dialogs.clone();
      move || dialogs.open(Dialog::DeleteChat { chat })
    };
    let (put, can_be_put) = if shown.chat.put_away {
      let back = item(&words.t("search.menu.bring_back"))
        .id("chat-bring-back")
        .icon("archive-restore");
      (back, true)
    } else {
      let why = match busy(known, &shown) {
        Some(Busy::Waits) => words.t("search.menu.waits_for_you"),
        Some(Busy::Works) => words.t("search.menu.still_working"),
        Some(Busy::Runs(_)) => words.t("search.menu.command_runs"),
        None => "".into(),
      };
      let away = item(&words.t("search.menu.archive"))
        .id("chat-archive")
        .icon("archive")
        .unavailable(&why);
      (away, why.is_empty())
    };
    let refused = self.errand.refused().map(|refusal| trouble(&words.told(&refusal.told)));
    let menu = menu
      .by_key(ByKey {
        item: item(&words.t("common.rename")).id("chat-rename").icon("pencil"),
        key: "R",
        can_be: !is_away,
        keeps_open: false,
        does: Arc::new(rename),
      })
      .by_key(ByKey {
        item: put,
        key: "A",
        can_be: !is_away && can_be_put,
        keeps_open: true,
        does: Arc::new(self.puts(shown, handle)),
      });
    let menu = refused.into_iter().fold(menu, Menu::child);
    menu.separator().by_key(ByKey {
      item: item(&words.t("common.delete")).id("chat-delete").icon("trash-2"),
      key: "D",
      can_be: !is_away,
      keeps_open: false,
      does: Arc::new(delete),
    })
  }
}

impl ChatMenu {
  fn puts(&self, shown: Arc<Shown>, handle: Handle) -> impl Fn() + Send + Sync + 'static {
    let (desk, errand, before) = (self.desk.clone(), self.errand.clone(), self.before.clone());
    let (chat, away) = (shown.chat.id, !shown.chat.put_away);
    move || {
      before.set(Some(shown.clone()));
      let elsewhere = Elsewhere::of(&desk, chat);
      let (places, asks, handle) = (desk.places.clone(), handle.clone(), handle.clone());
      elsewhere.ask(
        &errand,
        Ask::PutAway { chat, away },
        move || asks.is_open(),
        move || {
          handle.close();
          if away {
            places.forget(|place| *place == Place::Chat(chat));
          }
        },
      );
    }
  }
}

/// What ran in a runner went with it.
pub(super) fn busy(known: &Known, shown: &Arc<Shown>) -> Option<Busy> {
  Busy::of(&known.with_its_terminal(shown)).filter(|_| !known.is_away())
}

/// The menu, the question or the field can be gone before the runner refuses what was asked there.
#[derive(Clone)]
pub(super) struct Elsewhere {
  desk: Desk,
  chat: ChatId,
  own: Option<OpenChat>,
}

impl Elsewhere {
  pub fn of(desk: &Desk, chat: ChatId) -> Self {
    Self {
      desk: desk.clone(),
      chat,
      own: open(&desk.known, chat),
    }
  }

  pub fn ask(
    self,
    errand: &Errand,
    ask: Ask,
    is_seen: impl Fn() -> bool + Send + 'static,
    then: impl FnOnce() + Send + 'static,
  ) {
    let desk = self.desk.clone();
    let asked = async move {
      let answer = self.desk.known.ask(ask).await;
      if let Err(refusal) = &answer
        && !is_seen()
      {
        self.says(refusal.clone());
      }
      answer
    };
    errand.run(&desk, asked, move |_| then());
  }

  pub fn says(&self, refusal: Refusal) {
    let known = &self.desk.known;
    if let Some(own) = self.own.clone().or_else(|| open(known, self.chat)) {
      own.refused.set(Some(refusal.into()));
      return;
    }
    let Some(shown) = known.chats().with_untracked(|chats| listed(chats, self.chat)) else {
      return;
    };
    known.shown().get_untracked().refused.set(Some(NotDone {
      of_another: Some(shown),
      ..refusal.into()
    }));
  }
}

fn open(known: &Known, chat: ChatId) -> Option<OpenChat> {
  let open = known.shown().get_untracked();
  (open.number.get_untracked() == Some(chat)).then_some(open)
}

pub(super) fn listed(chats: &[Arc<Shown>], chat: ChatId) -> Option<Arc<Shown>> {
  chats.iter().find(|shown| shown.chat.id == chat).cloned()
}
