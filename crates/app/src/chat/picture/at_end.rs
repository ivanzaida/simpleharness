use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::core::Signal;
use lurq::images::ImageKey;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::picture::{MorePictures, Small, SmallPicture, Why};
use simpleharness_ui::theme::Space;
use tokio::sync::Semaphore;
use tokio_util::task::AbortOnDropHandle;

use super::bytes::{Bytes, fetch};
use super::label;
use crate::desk::Desk;
use crate::known::{OpenChat, lock};
use crate::place::{Dialog, Seen};
use crate::story::{Brought, Key};

const MOST: usize = 3;

const FETCHED_OR_DECODED_AT_ONCE: usize = 3;

#[derive(Clone)]
struct Smalls(Arc<Inner>);

struct Inner {
  keys: Mutex<HashMap<String, ImageKey>>,
  places: Arc<Semaphore>,
}

impl Default for Smalls {
  fn default() -> Self {
    Self(Arc::new(Inner {
      keys: Mutex::default(),
      places: Arc::new(Semaphore::new(FETCHED_OR_DECODED_AT_ONCE)),
    }))
  }
}

impl Smalls {
  fn of(&self, name: &str) -> Option<Small> {
    let key = lock(&self.0.keys).get(name).copied();
    key.and_then(Small::kept)
  }

  async fn look_up(&self, desk: &Desk, bytes: &Bytes, chat: ChatId, name: &str) -> Small {
    let place = self.0.places.clone().acquire_owned().await;
    // The same picture can stand at several lines.
    if let Some(small) = self.of(name) {
      return small;
    }
    let image = match bytes.of(name) {
      Some(image) => image,
      None => match fetch(desk, chat, name).await {
        Ok(image) => image,
        Err(why) => return Small::Never(why),
      },
    };
    let (smalls, name) = (self.clone(), name.to_owned());
    // lurq decodes it to the end, also once its line is out of view, and holds its bytes until then.
    let decoding = desk.runtime().spawn(async move {
      let _place = place;
      let (key, small) = Small::read(image).await;
      lock(&smalls.0.keys).insert(name, key);
      small
    });
    decoding.await.unwrap_or(Small::Never(Why::Broken))
  }
}

#[derive(Clone, PartialEq)]
pub struct AtEndProps {
  pub chat: OpenChat,
  pub id: Arc<str>,
  pub pictures: Arc<[Brought]>,
}

pub struct AtEnd {
  /// A line can get more of them after the presses were made.
  pictures: Arc<Mutex<Arc<[Brought]>>>,
  on_open: [Arc<dyn Fn() + Send + Sync>; MOST + 1],
}

impl Component for AtEnd {
  type Props = AtEndProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let AtEndProps { chat, pictures, .. } = ctx.props::<AtEndProps>().clone();
    let pictures = Arc::new(Mutex::new(pictures));
    let on_open = std::array::from_fn(|at| {
      let (desk, chat, pictures) = (desk.clone(), chat.clone(), pictures.clone());
      Arc::new(move || {
        let Some(chat) = chat.number.get_untracked() else {
          return;
        };
        let seen = lock(&pictures)
          .iter()
          .map(|brought| Seen::Kept {
            chat,
            picture: brought.picture.clone(),
          })
          .collect();
        desk.dialogs.open(Dialog::Picture { pictures: seen, at });
      }) as Arc<dyn Fn() + Send + Sync>
    });
    Self { pictures, on_open }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AtEndProps { chat, id, pictures } = ctx.props::<AtEndProps>().clone();
    *lock(&self.pictures) = pictures.clone();
    let (words, all) = (Words::of(ctx), pictures.len());
    let shown = pictures.iter().zip(&self.on_open).take(MOST).enumerate();
    let shown = shown.map(|(at, (brought, on_open))| {
      let label = label(&words, at, all);
      let label = match &brought.from {
        Some(from) => words.t_args("pictures.with_name", [("picture", &label), ("name", from)]),
        None => label,
      };
      let props = OneProps {
        chat: chat.clone(),
        id: format!("{id}-small-{}", at + 1).into(),
        name: brought.picture.name.clone(),
        label,
        on_open: on_open.clone(),
      };
      ctx.mount_keyed::<One>(&format!("{at} {}", brought.picture.name), props)
    });
    let shown = shown.collect::<Vec<_>>();
    let more = (all > MOST).then(|| MorePictures {
      id: format!("{id}-small-more").into(),
      many: all - MOST,
      on_open: self.on_open[MOST].clone(),
    });
    Row::new().spacing(Space::Xs).with_children(shown).with_children(more)
  }
}

#[derive(Clone)]
struct OneProps {
  chat: OpenChat,
  id: Arc<str>,
  name: String,
  label: Arc<str>,
  on_open: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for OneProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.chat, &self.id, &self.name, &self.label) == (&other.chat, &other.id, &other.name, &other.label)
      && Arc::ptr_eq(&self.on_open, &other.on_open)
  }
}

struct One {
  small: Signal<Small>,
  _asking: Option<AbortOnDropHandle<()>>,
}

impl Component for One {
  type Props = OneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let OneProps { chat, name, .. } = ctx.props::<OneProps>().clone();
    let smalls = chat.own::<Smalls>(Key::Entry(0)).get_untracked();
    let there = smalls.of(&name);
    let number = chat.number.get_untracked().filter(|_| there.is_none());
    let small = Signal::new(there.unwrap_or(Small::NotYet));
    let asking = number.map(|number| {
      let bytes = chat.own::<Bytes>(Key::Entry(0)).get_untracked();
      let (desk, small) = (desk.clone(), small.clone());
      let runtime = desk.runtime().clone();
      runtime.spawn(async move { small.set(smalls.look_up(&desk, &bytes, number, &name).await) })
    });
    Self {
      small,
      _asking: asking.map(AbortOnDropHandle::new),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OneProps>();
    SmallPicture {
      id: props.id.clone(),
      label: props.label.to_string(),
      small: self.small.get(),
      on_open: props.on_open.clone(),
    }
  }
}
