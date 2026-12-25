use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Ref};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Shown};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, card, row};
use simpleharness_ui::words::{Ago, split_path};

use super::menu::{Elsewhere, busy, listed};
use crate::closing::with_state;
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
  before: Ref<Option<Arc<Shown>>>,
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
      before: ctx.create_ref(None),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let DeleteChatProps { opened, chat } = ctx.props::<DeleteChatProps>().clone();
    let words = Words::of(ctx);
    let (is_deleting, is_away) = (self.errand.is_busy(), self.desk.known.is_away());
    // What runs in it is stopped before the runner answers, and the question would change under the eyes of the person.
    let shown = match is_deleting {
      true => self.before.get(),
      false => self.shown.get(),
    };
    let busy = shown.as_deref().and_then(|shown| busy(&self.desk.known, shown));
    let what_goes = match busy {
      None => words.t("search.delete.all_is_gone"),
      Some(Busy::Waits | Busy::Works) => words.t("search.delete.agent_stops"),
      Some(Busy::Runs(commands)) => {
        let commands = usize::try_from(commands).unwrap_or(usize::MAX);
        words.t_count("search.delete.command_stops", commands)
      }
    };
    let has_planned = shown.as_deref().is_some_and(|shown| shown.chat.next_planned.is_some());
    let what_goes = match has_planned {
      true => words.t_args("search.delete.with_the_planned", [("what_goes", what_goes)]),
      false => what_goes,
    };
    let chat_row = shown
      .as_deref()
      .map(|shown| card().child(self.row(&words, shown, busy)));
    let is_refused = self.errand.refused().map(|refusal| refused(&words.told(&refusal.told)));
    let presses = self.desk.keys.presses();
    let delete = quiet(&words.t("common.delete"))
      .id("delete")
      .loading(is_deleting)
      .disabled(is_away)
      .on_click(presses.once("delete", self.deletes(chat, shown, opened.clone())));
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
        main(&words.t("common.cancel"))
          .id("cancel")
          .on_click(presses.once("cancel", cancel)),
      ]))
  }
}

impl DeleteChat {
  fn row(&self, words: &Words, shown: &Shown, busy: Option<Busy>) -> Entry {
    let chat = &shown.chat;
    let project = written_out(split_path(&chat.project).0);
    let row = row(&words.chat_name(chat)).detail(project);
    match busy {
      Some(busy) => with_state(row, busy, words),
      None => row.note(&*words.ago(Ago::of(chat.changed, self.desk.clock.by_the_minute()))),
    }
  }

  fn deletes(&self, chat: ChatId, shown: Option<Arc<Shown>>, opened: Opened) -> impl Fn() + Send + Sync + use<> {
    let (desk, errand, before) = (self.desk.clone(), self.errand.clone(), self.before.clone());
    move || {
      before.set(shown.clone());
      let elsewhere = Elsewhere::of(&desk, chat);
      let (places, dialogs, asks) = (desk.places.clone(), desk.dialogs.clone(), opened.clone());
      let is_seen = {
        let (all, opened) = (desk.dialogs.all().clone(), opened.clone());
        move || all.with_untracked(|all| all.contains(&opened))
      };
      elsewhere.ask(&errand, Ask::Delete(chat), is_seen, move || {
        dialogs.close(&asks);
        places.forget(|place| *place == Place::Chat(chat));
      });
    }
  }
}
