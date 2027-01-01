mod at_end;
pub(super) mod bytes;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::core::Signal;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::chat::Picture;
use simpleharness_link::messages::{Ask, ReplyPicture};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::picture::{self as drawn, Got, Large, Whose, over};
use simpleharness_ui::reply::{OnPress, ReplyPictures};
use simpleharness_ui::theme::Space;
use tokio_util::task::AbortOnDropHandle;

pub use self::at_end::{AtEnd, AtEndProps};
use self::bytes::{Bytes, look_up, look_up_for_reply};
use crate::desk::Desk;
use crate::known::{Attached, OpenChat};
use crate::place::{Dialog, Opened, Seen};
use crate::story::Key;

pub fn replies(desk: Desk, chat: OpenChat, helper: Option<u32>, entry: u64, link: OnPress) -> ReplyPictures {
  let viewing = desk.clone();
  let bytes = chat.own::<Bytes>(Key::Entry(0)).get_untracked();
  let kept_as = move |address: &str| format!("{entry} {address}");
  let known = {
    let bytes = bytes.clone();
    move |address: &str| {
      let (image, folder) = bytes.with_folder(&kept_as(address))?;
      Some(match folder {
        Some(folder) => ReplyPicture::Local { image, folder },
        None => ReplyPicture::Loaded(image),
      })
    }
  };
  ReplyPictures {
    known: Arc::new(known),
    load: Arc::new(move |address, show, response| {
      let (desk, bytes) = (desk.clone(), bytes.clone());
      let number = chat.number.get_untracked();
      Box::new(AbortOnDropHandle::new(desk.clone().runtime().spawn(async move {
        let Some(chat) = number else { return };
        let name = kept_as(&address);
        let ask = Ask::ReplyPicture {
          chat,
          entry,
          helper,
          address,
          show,
        };
        let got = look_up_for_reply(&desk, &ask).await;
        match &got {
          ReplyPicture::Loaded(image) => bytes.keep(&name, image, None),
          ReplyPicture::Local { image, folder } => bytes.keep(&name, image, Some(folder.clone())),
          _ => {}
        }
        response.set(Some(got));
      })))
    }),
    open: Arc::new(move |image, name, folder| {
      let picture = Attached {
        image,
        name: Some(name),
      };
      let seen = match folder {
        Some(folder) => Seen::Local { picture, folder },
        None => Seen::Attached(picture),
      };
      viewing.dialogs.open(Dialog::Picture {
        pictures: Arc::from([seen]),
        at: 0,
      });
    }),
    link,
  }
}

pub fn looks_at_files_again(chat: &OpenChat) {
  let bytes = chat.own::<Bytes>(Key::Entry(0)).get_untracked();
  bytes.forget_files();
}

fn label(words: &Words, at: usize, of: usize) -> Arc<str> {
  match of {
    1 => words.t("pictures.only"),
    of => words.t_args("pictures.of_several", [("number", at + 1), ("all", of)]),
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
      label: label(&Words::of(ctx), props.at, props.pictures.len()).to_string(),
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
  got: Signal<Arc<[Got]>>,
  on_shown: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for PictureOver {
  type Props = PictureOverProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let pictures = ctx.props::<PictureOverProps>().pictures.clone();
    if let [Seen::Local { folder, .. }] = pictures.as_ref()
      && desk.known.elsewhere().is_none()
    {
      let outside = desk.outside.clone();
      let folder = folder.clone();
      ctx.provide(drawn::PictureFolder(Arc::new(move || outside.open_folder(&folder))));
    }
    let got = pictures.iter().map(|seen| match seen {
      Seen::Kept { .. } => Got::NotYet,
      Seen::Local {
        picture: Attached { image, .. },
        ..
      }
      | Seen::Attached(Attached { image, .. }) => Got::There(image.clone()),
    });
    let got = Signal::new(got.collect::<Arc<[_]>>());
    let on_shown = {
      let (got, asking) = (got.clone(), Mutex::new(HashMap::new()));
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
          let (desk, got) = (desk.clone(), got.clone());
          AbortOnDropHandle::new(desk.clone().runtime().spawn(async move {
            let own = look_up(&desk, &bytes, chat, &name).await;
            got.update(|got| {
              let mut all = got.to_vec();
              all[at] = own;
              *got = all.into();
            });
          }))
        });
      })
    };
    Self { got, on_shown }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PictureOverProps { opened, pictures, at } = ctx.props::<PictureOverProps>().clone();
    let (words, got) = (Words::of(ctx), self.got.get());
    let large = pictures.iter().zip(&*got).enumerate().map(|(at, (seen, got))| {
      let label = label(&words, at, pictures.len());
      let label = match seen {
        Seen::Local {
          picture: Attached { name: Some(name), .. },
          ..
        }
        | Seen::Attached(Attached { name: Some(name), .. }) => {
          words.t_args("pictures.with_name", [("picture", &*label), ("name", name.as_str())])
        }
        _ => label,
      };
      Large {
        label: label.to_string(),
        got: got.clone(),
      }
    });
    over(&opened, large.collect(), at, self.on_shown.clone())
  }
}
