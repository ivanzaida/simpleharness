mod bytes;
mod over;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::core::Signal;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::Picture;
use simpleharness_ui::picture::{self as drawn, Got, Whose};
use simpleharness_ui::theme::Space;
use tokio_util::task::AbortOnDropHandle;

use self::bytes::{Bytes, look_up};
use self::over::{Large, over};
use crate::desk::Desk;
use crate::known::{Attached, OpenChat};
use crate::place::{Dialog, Opened, Seen};
use crate::story::Key;

fn label(at: usize, of: usize) -> String {
  match of {
    1 => "Picture".to_owned(),
    of => format!("Picture {} of {of}", at + 1),
  }
}

pub fn small(chat: &OpenChat, id: &str, pictures: &Arc<[Picture]>, whose: Whose) -> Element {
  let all = pictures.iter().enumerate().map(|(at, picture)| {
    let props = SmallProps {
      chat: chat.clone(),
      id: format!("{id}-picture-{}", at + 1).into(),
      pictures: pictures.clone(),
      at,
      whose,
    };
    Element::component_keyed::<Small>(format!("{at} {}", picture.name), props)
  });
  Row::new()
    .width(Dimension::Pct(100.0))
    .wrap()
    .spacing(Space::Sm)
    .justify(match whose {
      Whose::Yours => Justify::End,
      Whose::Tool => Justify::Start,
    })
    .with_children(all)
    .into()
}

#[derive(Clone, PartialEq)]
struct SmallProps {
  chat: OpenChat,
  id: Arc<str>,
  pictures: Arc<[Picture]>,
  at: usize,
  whose: Whose,
}

struct Small {
  got: Signal<Got>,
  on_open: Arc<dyn Fn() + Send + Sync>,
  _asking: Option<AbortOnDropHandle<()>>,
}

impl Component for Small {
  type Props = SmallProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let SmallProps { chat, pictures, at, .. } = ctx.props::<SmallProps>().clone();
    let bytes = chat.own::<Bytes>(Key::Entry(0)).get_untracked();
    let there = bytes.of(&pictures[at].name);
    let got = Signal::new(there.map_or(Got::NotYet, Got::There));
    let number = chat.number.get_untracked();
    let asking = number
      .filter(|_| got.with_untracked(|got| *got == Got::NotYet))
      .map(|chat| {
        let (desk, name, got) = (desk.clone(), pictures[at].name.clone(), got.clone());
        desk
          .clone()
          .runtime()
          .spawn(async move { got.set(look_up(&desk, &bytes, chat, &name).await) })
      });
    let on_open = Arc::new(move || {
      let Some(chat) = chat.number.get_untracked() else {
        return;
      };
      let seen = pictures.iter().map(|picture| Seen::Kept {
        chat,
        picture: picture.clone(),
      });
      desk.dialogs.open(Dialog::Picture {
        pictures: seen.collect(),
        at,
      });
    });
    Self {
      got,
      on_open,
      _asking: asking.map(AbortOnDropHandle::new),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<SmallProps>();
    drawn::Picture {
      id: props.id.clone(),
      label: label(props.at, props.pictures.len()),
      got: self.got.get(),
      whose: props.whose,
      on_open: self.on_open.clone(),
    }
  }
}

#[derive(Clone, PartialEq)]
pub struct PictureOverProps {
  pub opened: Opened,
  pub pictures: Arc<[Seen]>,
  pub at: usize,
}

pub struct PictureOver {
  large: Signal<Arc<[Large]>>,
  on_shown: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for PictureOver {
  type Props = PictureOverProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let pictures = ctx.props::<PictureOverProps>().pictures.clone();
    let many = pictures.len();
    let large = pictures.iter().enumerate().map(|(at, seen)| {
      let label = label(at, many);
      match seen {
        Seen::Kept { .. } => Large {
          label,
          got: Got::NotYet,
        },
        Seen::Attached(Attached { image, name }) => Large {
          label: name.as_ref().map_or(label.clone(), |name| format!("{label}, {name}")),
          got: Got::There(image.clone()),
        },
      }
    });
    let large = Signal::new(large.collect::<Arc<[_]>>());
    let on_shown = {
      let (large, asking) = (large.clone(), Mutex::new(HashMap::new()));
      Arc::new(move |at: usize| {
        let Some(Seen::Kept { chat, picture }) = pictures.get(at) else {
          return;
        };
        let (chat, name) = (*chat, picture.name.clone());
        let shown = desk.known.shown().get_untracked();
        let bytes = if shown.number.get_untracked() == Some(chat) {
          shown.own::<Bytes>(Key::Entry(0)).get_untracked()
        } else {
          Bytes::default()
        };
        let mut asking = asking.lock().unwrap_or_else(PoisonError::into_inner);
        asking.entry(at).or_insert_with(|| {
          let (desk, large) = (desk.clone(), large.clone());
          AbortOnDropHandle::new(desk.clone().runtime().spawn(async move {
            let got = look_up(&desk, &bytes, chat, &name).await;
            large.update(|large| {
              let mut all = large.to_vec();
              all[at].got = got;
              *large = all.into();
            });
          }))
        });
      })
    };
    Self { large, on_shown }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PictureOverProps { opened, at, .. } = ctx.props::<PictureOverProps>().clone();
    over(&opened, self.large.get(), at, self.on_shown.clone())
  }
}
