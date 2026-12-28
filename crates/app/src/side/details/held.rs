use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::mail::HeldFile;
use simpleharness_ui::details::{self, HeldFiles};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::words::split_path;

use super::{CardProps, Kept, card_if_any};
use crate::desk::Desk;

pub struct HeldOfChat {
  files: Memo<Arc<[Held]>>,
  is_open: Signal<bool>,
}

#[derive(Clone, PartialEq)]
struct Held {
  id: u64,
  name: Arc<str>,
  /// `None` if it is this one.
  holder: Option<String>,
}

impl Component for HeldOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<CardProps>().chat.clone());
    let is_open = Kept::with(&chat).shows_all_held;
    let files = ctx.memo(move || {
      let (all, project, own) = (desk.known.held().get(), chat.project.get(), chat.number.get());
      let title = |chat: ChatId| desk.known.title_of(chat).unwrap_or_default();
      let of_project = all.iter().filter(|file| Some(&file.project) == project.as_ref());
      held(of_project.collect(), own, title)
    });
    Self { files, is_open }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (files, words) = (self.files.get(), Words::of(ctx));
    let shown = files.iter().map(|file| details::HeldFile {
      id: file.id,
      name: file.name.clone(),
      holder: match file.holder.as_deref() {
        None => words.t("details.this_chat"),
        Some("") => words.t("words.new_chat"),
        Some(title) => title.into(),
      },
    });
    let card = (!files.is_empty()).then(|| HeldFiles {
      files: shown.collect(),
      is_open: self.is_open.clone(),
      on_press: ctx.props::<CardProps>().on_press.clone(),
    });
    card_if_any(card)
  }
}

fn held(mut files: Vec<&HeldFile>, own: Option<ChatId>, title: impl Fn(ChatId) -> String) -> Arc<[Held]> {
  files.sort_by_key(|file| match own {
    Some(own) if file.refused.contains(&own) => 0,
    Some(own) if file.chat == own => 1,
    _ => 2,
  });
  let shown = files.iter().map(|file| {
    let (name, folder) = split_path(&file.path);
    let is_another = |other: &&HeldFile| other.id != file.id && split_path(&other.path).0 == name;
    let folder = folder.rsplit(['/', '\\']).find(|part| !part.is_empty());
    let folder = folder.filter(|_| files.iter().any(is_another));
    Held {
      id: file.id,
      name: match folder {
        Some(folder) => format!("{folder}/{name}").into(),
        None => name.into(),
      },
      holder: (own != Some(file.chat)).then(|| title(file.chat)),
    }
  });
  shown.collect()
}
