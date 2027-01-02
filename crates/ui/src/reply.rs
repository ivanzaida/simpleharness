pub(crate) mod block;
pub(crate) mod leads;
mod meant;
mod pictures;
mod pieces;
pub use pictures::{LoadPicture, ReplyPictures};
mod unfinished;
mod written;

use std::collections::HashMap;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::App;
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::{MarkdownInlineStyle, MarkdownLinkState};
use lurq::components::{Column, Markdown, MarkdownLink, MarkdownLinkPresentation, MarkdownProps};
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};

use self::block::KnownColours;
pub use self::leads::Pressed;
use self::leads::{leads_to, shown};
use self::pieces::Pieces;
use self::written::{Illustration, Section, Shows, Written, plain_end};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::presses::Control;
use crate::theme::{Shade, Space, text};

/// Provided where nothing can be opened beside the talk.
#[derive(Clone, Copy)]
pub struct NoPagesBeside;

enum Part {
  Text {
    document: Box<MarkdownProps>,
    plain_end: String,
  },
  Pictures(Vec<Illustration>),
}

pub const APART: Space = text::APART;

pub type OnPress = Arc<dyn Fn(Pressed) + Send + Sync>;

#[derive(Clone)]
pub struct Reply {
  pub id: Arc<str>,
  pub text: Arc<str>,
  /// While more of it can come, what its end could still become is held back.
  pub grows: bool,
  /// Made once, in `create`: a new one in each `render` would render the reply each time.
  pub on_press: OnPress,
}

impl PartialEq for Reply {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.text, self.grows) == (&other.id, &other.text, other.grows)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Reply> for Element {
  fn from(reply: Reply) -> Self {
    drawn(reply, false)
  }
}

impl Reply {
  pub(crate) fn small(self) -> Element {
    drawn(self, true)
  }
}

fn drawn(reply: Reply, is_small: bool) -> Element {
  Element::component_keyed::<ReplyText>(reply.id.clone(), Drawn { reply, is_small })
}

#[derive(Clone, PartialEq)]
struct Drawn {
  reply: Reply,
  is_small: bool,
}

#[derive(Clone, Default, PartialEq)]
struct Names {
  code: Arc<str>,
  unnamed_picture: Arc<str>,
  beside: Arc<str>,
}

struct ReplyText {
  app: App,
  keys: Keys,
  pieces: Mutex<Pieces<Vec<Part>>>,
  names_in_pieces: Mutex<Names>,
  /// What the links ask, for they are not made again with a new one.
  on_press: Arc<Mutex<OnPress>>,
}

impl Component for ReplyText {
  type Props = Drawn;

  fn create(ctx: &mut Ctx) -> Self {
    ctx.provide(KnownColours::default());
    Self {
      app: ctx.app_ref().clone(),
      keys: Keys::of(ctx),
      pieces: Mutex::default(),
      names_in_pieces: Mutex::default(),
      on_press: Arc::new(Mutex::new(ctx.props::<Drawn>().reply.on_press.clone())),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Drawn { reply, is_small } = ctx.props::<Drawn>().clone();
    let Reply {
      id,
      text,
      grows,
      on_press,
    } = reply;
    *lock(&self.on_press) = on_press;
    let words = Words::of(ctx);
    let names = Names {
      code: words.t("reply.code"),
      unnamed_picture: words.t("reply.picture"),
      beside: words.t("reply.beside"),
    };
    let mut pieces = lock(&self.pieces);
    if mem::replace(&mut *lock(&self.names_in_pieces), names.clone()) != names {
      *pieces = Pieces::default();
    }
    let pictures = ctx.use_context::<ReplyPictures>().is_some();
    let shows = Shows {
      unnamed_picture: &names.unnamed_picture,
      pages_beside: ctx.use_context::<NoPagesBeside>().is_none(),
    };
    pieces.follow(&text, grows, shows, |written, source, defined| {
      let document = |part: &Written| Part::Text {
        document: Box::new(self.document(&id, part, &names).state(text::SMALL, is_small)),
        plain_end: plain_end(&part.source),
      };
      if pictures && source.contains("![") {
        let parts = written::illustrated(source, defined, written.codes_before, shows);
        if !parts.is_empty() {
          return parts
            .into_iter()
            .map(|part| match part {
              Section::Text(text) => document(&text),
              Section::Pictures(pictures) => Part::Pictures(pictures),
            })
            .collect();
        }
      }
      vec![document(written)]
    });
    let mut documents = Vec::new();
    let mut next = 0;
    let mut group = Vec::new();
    let mut above = "";
    for (number, parts) in pieces.iter() {
      for (at, part) in parts.iter().enumerate() {
        match part {
          Part::Text { document, plain_end } => {
            above = plain_end;
            if !group.is_empty() {
              documents.push(pictures::row(mem::take(&mut group)));
            }
            documents.push(Element::component_keyed::<Markdown>(
              format!("{number}-{at}"),
              document.as_ref().clone(),
            ))
          }
          Part::Pictures(pictures) => {
            for picture in pictures {
              next += 1;
              let is_named_above = group.is_empty() && plain_end(&picture.name) == above;
              let id = format!("{id}-picture-{next}");
              group.push((id, picture.clone(), is_named_above));
            }
          }
        }
      }
    }
    if !group.is_empty() {
      documents.push(pictures::row(group));
    }
    Column::new()
      .id(id.clone())
      .width(Dimension::Pct(100.0))
      .spacing(if is_small { Space::Xs } else { text::APART })
      .with_children(documents)
  }
}

impl ReplyText {
  fn document(&self, id: &Arc<str>, written: &Written, names: &Names) -> MarkdownProps {
    let (app, on_press) = (self.app.clone(), self.on_press.clone());
    let drawn: Arc<Mutex<HashMap<String, Control>>> = Arc::default();
    let draws = {
      let (id, keys, drawn) = (id.clone(), self.keys.clone(), drawn.clone());
      let beside = names.beside.clone();
      move |link: &MarkdownLink| {
        let address = link.destination();
        let control = keys.presses().control(&format!("{id}-{address}"));
        lock(&drawn).insert(address.to_owned(), control);
        presented(link, &app, &beside)
      }
    };
    MarkdownProps::new(&*written.source)
      .selectable(true)
      .link_presentation(draws)
      .on_link_select(move |link| {
        let address = link.destination();
        let hears = || lock(&drawn).get(address).is_none_or(Control::hears);
        if let Some(pressed) = leads_to(address).filter(|_| hears()) {
          let on_press = lock(&on_press).clone();
          on_press(pressed);
        }
      })
      .code_blocks(block::numbered(
        names.code.clone(),
        id.clone(),
        written.codes_before,
        written.codes.clone(),
      ))
  }
}

fn presented(link: &MarkdownLink, app: &App, beside: &str) -> MarkdownLinkPresentation {
  let address = link.destination();
  let leads = shown(address, app);
  let link = MarkdownLinkPresentation::link();
  match leads_to(address) {
    // An agent can write one as well, so it also says where it leads.
    Some(Pressed::PageBeside(_)) => link
      .tooltip(format!("{beside}\n{leads}"))
      .style(text::sign())
      .hovered(MarkdownLinkState::new().color(Shade::Text)),
    Some(_) => link.tooltip(leads).style(text::link()),
    None => link
      .tooltip(leads)
      .pointer_only()
      .cursor(CursorIcon::Default)
      .style(MarkdownInlineStyle::default())
      .hovered(MarkdownLinkState::default()),
  }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
