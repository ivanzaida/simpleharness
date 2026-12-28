use super::{OnPress, leads_to, lock, written::Illustration};
use crate::controls::{focus, quiet, scroll};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::picture::{Got, Picture, Whose};
use crate::theme::{Radius, Shade, Space, Type};
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, Text};
use lurq::core::{ElementRef, Signal, VisibilityObserver, VisibilityOptions};
use lurq::layout::Alignment;
use lurq::node::{CursorIcon, Element, dimension::Dimension};
use lurq::ui::Recipe;
use simpleharness_link::messages::ReplyPicture;
use simpleharness_link::turn::Image;
use simpleharness_link::visible::written_out;
use std::sync::{Arc, Mutex};

/// An address can be a whole file, as `data:` has it.
const LONGEST_SHOWN: usize = 500;
const ALL: Dimension = Dimension::Pct(100.0);
/// A picture of 16 to 9 is as large in it as in a message.
const OF_SEVERAL: f32 = 214.0;

pub type KnownPicture = Arc<dyn Fn(&str) -> Option<ReplyPicture> + Send + Sync>;
/// It ends when what it gives back is dropped.
pub type LoadPicture = Arc<dyn Fn(String, bool, Signal<Option<ReplyPicture>>) -> Box<dyn Send + Sync> + Send + Sync>;
type Open = Arc<dyn Fn(Image, String, Option<String>) + Send + Sync>;

#[derive(Clone)]
pub struct ReplyPictures {
  pub known: KnownPicture,
  pub load: LoadPicture,
  pub open: Open,
  pub link: OnPress,
}

/// A picture is as wide as in a message if it is alone. Of several each has the same place, or those that come in would move
/// the others.
pub(super) fn row(group: Vec<(String, Illustration, bool)>) -> Element {
  let is_alone = group.len() == 1;
  let tiles = group
    .into_iter()
    .map(|(id, picture, is_named_above)| tile(id, picture, is_named_above, is_alone));
  Row::new()
    .wrap()
    .width(ALL)
    .spacing(Space::Sm)
    .with_children(tiles)
    .into()
}

fn tile(id: String, picture: Illustration, is_named_above: bool, is_alone: bool) -> Element {
  let key = format!("{id}:{}:{}", picture.address.len(), picture.address);
  Element::component_keyed::<Tile>(
    key,
    TileProps {
      id,
      picture,
      is_named_above,
      is_alone,
    },
  )
}

#[derive(Clone, PartialEq)]
struct TileProps {
  id: String,
  picture: Illustration,
  is_named_above: bool,
  is_alone: bool,
}

struct Tile {
  element: ElementRef,
  response: Signal<Option<ReplyPicture>>,
  _watch: VisibilityObserver,
  show: Arc<dyn Fn() + Send + Sync>,
  open: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Tile {
  type Props = TileProps;
  fn create(ctx: &mut Ctx) -> Self {
    let service = ctx
      .use_context::<ReplyPictures>()
      .expect("only a reply with pictures makes a tile");
    let picture = ctx.props::<TileProps>().picture.clone();
    let element = ElementRef::new();
    let response = Signal::new((service.known)(&picture.address));
    let ask = {
      let response = response.clone();
      let task = Mutex::new(None);
      Arc::new(move |show: bool| {
        let mut task = lock(&task);
        if !show && (task.is_some() || response.with_untracked(Option::is_some)) {
          return;
        }
        if show {
          response.set(None);
        }
        *task = Some((service.load)(picture.address.clone(), show, response.clone()));
      })
    };
    let watch = element.observe_visibility(VisibilityOptions::new(), {
      let ask = ask.clone();
      move |seen| {
        if seen.visible {
          ask(false)
        }
      }
    });
    let open = {
      let response = response.clone();
      Arc::new(move || {
        let (image, folder) = match response.get_untracked() {
          Some(ReplyPicture::Loaded(image)) => (image, None),
          Some(ReplyPicture::Local { image, folder }) => (image, Some(folder)),
          _ => return,
        };
        (service.open)(image, picture.name.clone(), folder);
      })
    };
    Self {
      element,
      response,
      _watch: watch,
      show: Arc::new(move || ask(true)),
      open,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let TileProps {
      id,
      picture,
      is_named_above,
      is_alone,
    } = ctx.props::<TileProps>().clone();
    let words = Words::of(ctx);
    let state = self.response.get();
    let name = written_out(&picture.name);
    let mut column = Column::new()
      .ref_element(self.element.clone())
      .width(if is_alone { ALL } else { OF_SEVERAL.into() })
      .max_width(ALL)
      .height(166.)
      .spacing(Space::Xs);
    let caption = Text::new(&name).variant(Type::Label).max_lines(2);
    let reason = match state {
      None | Some(ReplyPicture::Loaded(_) | ReplyPicture::Local { .. }) => {
        let got = match state {
          Some(ReplyPicture::Loaded(image) | ReplyPicture::Local { image, .. }) => Got::There(image),
          _ => Got::NotYet,
        };
        let small = Picture {
          id: id.into(),
          label: name.to_string(),
          got,
          whose: Whose::Yours,
          on_open: self.open.clone(),
        };
        return column
          .child(Column::new().height(120.).align_items(Alignment::Start).child(small))
          .with_children((!is_named_above).then_some(caption));
      }
      Some(ReplyPicture::Ask(address)) => {
        let show = self.show.clone();
        let site = Text::new(&written_out(&address))
          .variant(Type::Caption)
          .color(Shade::Soft)
          .selectable(true);
        let button = quiet(&words.t("reply.show"))
          .id(format!("{id}-show"))
          .rules(&Recipe::new().describe("a11y_name", words.t_args("reply.show_name", [("name", &*name)])))
          .on_click(move |_| show())
          .mount(ctx);
        return column
          .child(caption)
          .child(scroll(site).id(format!("{id}-address")).max_height(76.))
          .child(button);
      }
      Some(ReplyPicture::Link) => None,
      Some(ReplyPicture::Missing) => Some("reply.missing"),
      Some(ReplyPicture::Large) => Some("reply.large"),
      Some(ReplyPicture::Broken) => Some("reply.broken"),
      Some(ReplyPicture::Failed) => Some("reply.failed"),
      Some(ReplyPicture::Full) => Some("reply.full"),
    };
    let address = &picture.address;
    if let Some(press) = leads_to(address)
      && let Some(service) = ctx.use_context::<ReplyPictures>()
    {
      let link = Button::empty()
        .max_width(ALL)
        .rounded(Radius::Sm)
        .focus_visible(|style| style.outline(focus()))
        .cursor(CursorIcon::Pointer)
        .tab_index(0)
        .describe("a11y_role", "link")
        .describe("a11y_name", &*name)
        .on_click(Keys::of(ctx).presses().once(&id, move || (service.link)(press.clone())))
        .child(caption.color(Shade::Link));
      let link = Element::from(link).id(id.clone());
      column = column.child(link);
    } else {
      column = column.child(caption)
    }
    let shown = match address.char_indices().nth(LONGEST_SHOWN) {
      Some((end, _)) => format!("{}…", &address[..end]),
      None => address.clone(),
    };
    let path = Text::new(&written_out(&shown)).variant(Type::Caption).selectable(true);
    column = column.child(scroll(path).max_height(64.).id(format!("{id}-path")));
    if let Some(key) = reason {
      column = column.child(Text::new(&words.t(key)).variant(Type::Caption).color(Shade::Soft))
    }
    column
  }
}
