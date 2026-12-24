use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::ElementRef;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_ui::controls::Rename;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals;

use super::menu::{Elsewhere, listed};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::{NamedAt, Places, Renaming};

const IN_TITLE_BAR: f32 = 320.0;
const IN_SIDEBAR: f32 = 220.0;
const UNTIL_THE_NEWS: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq)]
pub struct NameFieldProps {
  pub chat: ChatId,
  pub at: NamedAt,
}

pub struct NameField;

impl Component for NameField {
  type Props = NameFieldProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let NameFieldProps { chat, at } = ctx.props::<NameFieldProps>().clone();
    ctx.mount_keyed::<Naming>(&chat.to_string(), Renaming { chat, at })
  }
}

struct Naming {
  errand: Errand,
  name: Arc<str>,
  field: ElementRef,
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
  end: End,
  elsewhere: Elsewhere,
}

impl Component for Naming {
  type Props = Renaming;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let renaming = *ctx.props::<Renaming>();
    let (errand, field) = (Errand::default(), ElementRef::new());
    let end = End {
      places: desk.places.clone(),
      renaming,
      field: field.clone(),
      stand: Arc::default(),
    };
    let words = Words::of(ctx);
    let elsewhere = Elsewhere::of(&desk, &words, renaming.chat);
    let shown = desk.known.chats().with_untracked(|chats| listed(chats, renaming.chat));
    let name = shown.as_ref().map(|shown| words.chat_name(&shown.chat));
    let title: Arc<str> = shown.map_or_else(Arc::default, |shown| shown.chat.title.as_str().into());
    let save: Arc<dyn Fn(String) + Send + Sync> = {
      let (errand, end, before) = (errand.clone(), end.clone(), title);
      let elsewhere = elsewhere.clone();
      Arc::new(move |title| {
        end.forgets_the_refusal();
        let renamed = renames(&desk, renaming.chat, before.clone(), title);
        let (field, elsewhere) = (end.clone(), elsewhere.clone());
        let is_done = async move {
          let is_done = renamed.await;
          if let Err(refusal) = &is_done
            && !field.takes(refusal)
          {
            elsewhere.says(refusal.clone());
          }
          is_done
        };
        let end = end.clone();
        errand.run(&desk, is_done, move |()| drop(end.comes()));
      })
    };
    let cancel: Arc<dyn Fn() + Send + Sync> = {
      let end = end.clone();
      Arc::new(move || drop(end.comes()))
    };
    Self {
      errand,
      name: name.unwrap_or_default(),
      field,
      save,
      cancel,
      end,
      elsewhere,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let width = match ctx.props::<Renaming>().at {
      NamedAt::TitleBar => IN_TITLE_BAR,
      NamedAt::Sidebar => IN_SIDEBAR,
    };
    let words = Words::of(ctx);
    let refused = self.errand.refused().map(|refusal| words.told(&refusal.told));
    let rename = Rename {
      id: "chat-name".into(),
      label: words.t("search.name_of_the_chat"),
      name: self.name.clone(),
      width,
      refused,
      beside: false,
      save: self.save.clone(),
      cancel: self.cancel.clone(),
    };
    Column::new()
      .ref_element(self.field.clone())
      .width(width)
      .max_width(Dimension::Pct(100.0))
      .child(rename)
  }

  fn on_unmounted(&self) {
    // A press on another chat leaves the field, which is still there until the next render. Nobody reads what comes in between.
    if let Some(refusal) = self.end.comes() {
      self.elsewhere.says(refusal);
    }
  }
}

/// It can come twice, and after the same chat is being named anew.
#[derive(Clone)]
struct End {
  places: Places,
  renaming: Renaming,
  field: ElementRef,
  stand: Arc<Mutex<Stand>>,
}

#[derive(Default)]
enum Stand {
  #[default]
  Open,
  Refused(Refusal),
  Over,
}

impl End {
  fn stand(&self) -> MutexGuard<'_, Stand> {
    self.stand.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn forgets_the_refusal(&self) {
    let mut stand = self.stand();
    if matches!(*stand, Stand::Refused(_)) {
      *stand = Stand::Open;
    }
  }

  /// `false` if the field is gone.
  fn takes(&self, refusal: &Refusal) -> bool {
    let mut stand = self.stand();
    if matches!(*stand, Stand::Over) {
      return false;
    }
    *stand = Stand::Refused(refusal.clone());
    true
  }

  fn comes(&self) -> Option<Refusal> {
    let before = mem::replace(&mut *self.stand(), Stand::Over);
    let refused = match before {
      Stand::Open => None,
      Stand::Refused(refusal) => Some(refusal),
      Stand::Over => return None,
    };
    let has_focus = self.field.focus_visible_within_signal().get_untracked();
    let named = self.places.renaming();
    if named.get_untracked() == Some(self.renaming) {
      named.set(None);
    }
    if has_focus {
      self.places.to_message_box();
    }
    refused
  }
}

/// The news of the new name come after the answer. Without them the old one would stand there once more for a moment. If the
/// runner makes the old name of what was typed, there are none.
fn renames(
  desk: &Desk,
  chat: ChatId,
  before: Arc<str>,
  title: String,
) -> impl Future<Output = Result<(), Refusal>> + Send + 'static {
  let (known, clock) = (desk.known.clone(), desk.clock.clone());
  async move {
    known.ask(Ask::Rename { chat, title }).await?;
    let is_told = signals::until(known.chats(), move |chats| {
      listed(chats, chat).is_none_or(|shown| *shown.chat.title != *before)
    });
    tokio::select! {
      () = is_told => {}
      () = clock.after(UNTIL_THE_NEWS) => {}
    }
    Ok(())
  }
}
