use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Shown};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, Mark, card, row};
use simpleharness_ui::words;

use super::menu::listed;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Busy;
use crate::place::{Opened, Place};

#[derive(Clone, PartialEq)]
pub struct DeleteChatProps {
  pub opened: Opened,
  pub chat: ChatId,
}

pub struct DeleteChat {
  desk: Desk,
  shown: Memo<Option<Arc<Shown>>>,
  errand: Errand,
}

impl Component for DeleteChat {
  type Props = DeleteChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let DeleteChatProps { opened, chat } = ctx.props::<DeleteChatProps>().clone();
    let shown = {
      let chats = desk.known.chats().clone();
      ctx.memo(move || chats.with(|chats| listed(chats, chat)))
    };
    let (own, dialogs) = (shown.clone(), desk.dialogs.clone());
    ctx.on_effect(move || {
      // Another window can delete it too.
      if own.get().is_none() {
        dialogs.close(&opened);
      }
    });
    Self {
      desk,
      shown,
      errand: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let DeleteChatProps { opened, chat } = ctx.props::<DeleteChatProps>().clone();
    let words = Words::of(ctx);
    let shown = self.shown.get();
    let what_goes = match shown.as_deref().and_then(Busy::of) {
      None => words.t("search.delete.all_is_gone"),
      Some(Busy::Waits | Busy::Works) => words.t("search.delete.agent_stops"),
      Some(Busy::Runs(commands)) => {
        let commands = usize::try_from(commands).unwrap_or(usize::MAX);
        words.t_count("search.delete.command_stops", commands)
      }
    };
    let chat_row = shown.map(|shown| card().child(self.row(&shown)));
    let is_refused = self.errand.refused().map(|refusal| refused(&refusal.sentence));
    let delete = quiet(&words.t("common.delete"))
      .id("delete")
      .loading(self.errand.is_busy())
      .on_click(self.deletes(chat, opened.clone()));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    question(ctx, &opened, &words.t("search.delete.title"))
      .id("delete-chat")
      .children(chat_row)
      .child(says(&what_goes))
      .children(is_refused)
      .footer(buttons([
        delete,
        main(&words.t("common.cancel")).id("cancel").on_click(move |_| cancel()),
      ]))
  }
}

impl DeleteChat {
  fn row(&self, shown: &Shown) -> Entry {
    let chat = &shown.chat;
    let project = written_out(words::split_path(&chat.project).0);
    let row = row(words::chat_name(chat)).detail(project);
    let Some(busy) = Busy::of(shown) else {
      return row.note(words::ago(chat.changed, self.desk.clock.by_the_minute()));
    };
    match busy {
      Busy::Waits => row.leading(Mark::Needs).trouble(busy.words()),
      Busy::Works => row.leading(Mark::Works).note(busy.words()),
      Busy::Runs(_) => row.symbol("square-terminal").note(busy.words()),
    }
  }

  fn deletes(&self, chat: ChatId, opened: Opened) -> impl Fn(MouseEvent) + Send + Sync + 'static {
    let (desk, errand) = (self.desk.clone(), self.errand.clone());
    move |_| {
      let (places, dialogs, opened) = (desk.places.clone(), desk.dialogs.clone(), opened.clone());
      errand.ask(&desk, Ask::Delete(chat), move |_| {
        dialogs.close(&opened);
        places.forget(|place| *place == Place::Chat(chat));
      });
    }
  }
}
