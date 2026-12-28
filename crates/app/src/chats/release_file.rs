use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Ref};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::mail::HeldFile;
use simpleharness_link::messages::Ask;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, Mark, card, row};
use simpleharness_ui::words::split_path;

use super::menu::{busy, listed};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Busy;
use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct ReleaseFileProps {
  pub opened: Opened,
  pub file: u64,
}

pub struct ReleaseFile {
  desk: Desk,
  held: Memo<Option<HeldFile>>,
  errand: Errand,
  /// It is gone from the list before the answer is there.
  before: Ref<Option<HeldFile>>,
}

impl Component for ReleaseFile {
  type Props = ReleaseFileProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ReleaseFileProps { opened, file } = ctx.props::<ReleaseFileProps>().clone();
    let held = {
      let all = desk.known.held().clone();
      ctx.memo(move || all.with(|all| all.iter().find(|held| held.id == file).cloned()))
    };
    let (own, dialogs) = (held.clone(), desk.dialogs.clone());
    ctx.on_effect(move || {
      // The chat can be done with it meanwhile.
      if own.get().is_none() {
        dialogs.close(&opened);
      }
    });
    Self {
      desk,
      held,
      errand: Errand::default(),
      before: ctx.create_ref(None),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ReleaseFileProps { opened, file } = ctx.props::<ReleaseFileProps>().clone();
    let words = Words::of(ctx);
    let held = self.held.get().or_else(|| self.before.get());
    self.before.set(held.clone());
    let name = held
      .as_ref()
      .map(|held| written_out(split_path(&held.path).0).into_owned());
    let title = words.t_args("search.release.title", [("file", name.unwrap_or_default())]);
    let presses = self.desk.keys.presses();
    let (cancel, closes) = (self.desk.dialogs.clone(), self.desk.dialogs.clone());
    let (asks, gone) = (opened.clone(), opened.clone());
    let (desk, errand) = (self.desk.clone(), self.errand.clone());
    let release = quiet(&words.t("search.release.release"))
      .id("release")
      .loading(self.errand.is_busy())
      .disabled(self.desk.known.is_away())
      .on_click(presses.once("release", move || {
        let (known, closes, asks) = (desk.known.clone(), closes.clone(), asks.clone());
        let asked = async move { known.ask(Ask::ReleaseFile(file)).await };
        errand.run(&desk, asked, move |_| closes.close(&asks));
      }));
    let why = self.errand.refused().map(|refusal| refused(&words.told(&refusal.told)));
    question(ctx, &opened, &title)
      .id("release-file")
      .children(held.as_ref().map(|held| card().child(self.holder(&words, held))))
      .children(held.as_ref().map(|held| says(&self.what_happens(&words, held))))
      .children(why)
      .footer(buttons([
        release,
        main(&words.t("common.cancel"))
          .id("cancel")
          .on_click(presses.once("cancel", move || cancel.close(&gone))),
      ]))
  }
}

impl ReleaseFile {
  fn title(&self, words: &Words, chat: ChatId) -> Arc<str> {
    match self.desk.known.title_of(chat) {
      Some(title) if !title.is_empty() => written_out(&title).as_ref().into(),
      _ => words.t("words.new_chat"),
    }
  }

  fn holder(&self, words: &Words, held: &HeldFile) -> Entry {
    let (known, clock) = (&self.desk.known, &self.desk.clock);
    let shown = known.chats().with(|chats| listed(chats, held.chat));
    let row = row(&self.title(words, held.chat));
    let row = match shown.and_then(|shown| busy(known, &shown)) {
      Some(Busy::Waits) => row.leading(Mark::Needs),
      Some(Busy::Works) => row.leading(Mark::Works),
      Some(Busy::Runs(_)) => row.symbol("square-terminal"),
      None => row,
    };
    let since = words.since_time(held.since, clock.by_the_minute(), &clock.zone());
    row.note(&*words.t_args("search.release.has_held_it", [("since", since)]))
  }

  fn what_happens(&self, words: &Words, held: &HeldFile) -> String {
    let holder = self.title(words, held.chat);
    let (file, why) = (written_out(&held.path), written_out(&held.why));
    let holds = [("file", file.as_ref()), ("why", why.as_ref())];
    let holds = words.t_args("search.release.holds", holds);
    let refused: Vec<_> = held
      .refused
      .iter()
      .filter(|chat| self.desk.known.title_of(**chat).is_some())
      .map(|chat| self.title(words, *chat))
      .collect();
    let holder = ("holder", holder);
    let is_told = match &refused[..] {
      [] => words.t_args("search.release.is_told", [holder]),
      [one] => words.t_args("search.release.one_goes_on", [holder, ("chat", one.clone())]),
      [first @ .., last] => {
        let first: Arc<str> = first.join(", ").into();
        words.t_args(
          "search.release.many_go_on",
          [holder, ("chats", first), ("last", last.clone())],
        )
      }
    };
    format!("{holds} {is_told}")
  }
}
