use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Shown};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu, item, menu, trouble};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Busy;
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
    let Some(shown) = known.chats().with(|chats| listed(chats, chat)) else {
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
    let put = if shown.chat.put_away {
      item(&words.t("search.menu.bring_back")).id("chat-bring-back")
    } else {
      let why = match Busy::of(&shown) {
        Some(Busy::Waits) => words.t("search.menu.waits_for_you"),
        Some(Busy::Works) => words.t("search.menu.still_working"),
        Some(Busy::Runs(_)) => words.t("search.menu.command_runs"),
        None => "".into(),
      };
      item(&words.t("search.menu.archive"))
        .id("chat-archive")
        .unavailable(&why)
    };
    let refused = self.errand.refused().map(|refusal| trouble(&refusal.sentence));
    let menu = menu
      .item(
        item(&words.t("common.rename"))
          .id("chat-rename")
          .disabled(is_away)
          .on_select(rename),
      )
      .item(
        put
          .disabled(is_away)
          .keeps_open(true)
          .on_select(self.puts(chat, !shown.chat.put_away, handle)),
      );
    let menu = refused.into_iter().fold(menu, Menu::child);
    menu.separator().item(
      item(&words.t("common.delete"))
        .id("chat-delete")
        .disabled(is_away)
        .on_select(delete),
    )
  }
}

impl ChatMenu {
  fn puts(&self, chat: ChatId, away: bool, handle: Handle) -> impl Fn() + Send + Sync + 'static {
    let (desk, errand) = (self.desk.clone(), self.errand.clone());
    move || {
      let (places, handle) = (desk.places.clone(), handle.clone());
      errand.ask(&desk, Ask::PutAway { chat, away }, move |_| {
        handle.close();
        if away {
          places.forget(|place| *place == Place::Chat(chat));
        }
      });
    }
  }
}

pub(super) fn listed(chats: &[Arc<Shown>], chat: ChatId) -> Option<Arc<Shown>> {
  chats.iter().find(|shown| shown.chat.id == chat).cloned()
}
