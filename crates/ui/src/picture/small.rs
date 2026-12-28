use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{self, Text};
use lurq::core::PictureError;
use lurq::images::{ImageData, ImageDecodeError, ImageKey, ImageLoadState, ImageSizeCap, ImageSource, decoded_images};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::told::Told;
use simpleharness_link::turn::Image;
use simpleharness_link::visible::written_out;
use tokio::sync::Notify;

use super::SHARP;
use crate::controls::{focus, symbol, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::theme::{Radius, Shade, Type};

const WIDE: f32 = 56.0;
pub const SMALL_HIGH: f32 = 32.0;

/// Of one that is twice as high as it is wide all of the width is still sharp.
const SIDE: u32 = 2 * SHARP * WIDE as u32;
const CAP: ImageSizeCap = ImageSizeCap::new(SIDE, SIDE);

/// It holds only the pixels that are shown, and none of the picture they were made from.
#[derive(Clone)]
pub enum Small {
  NotYet,
  Never(Why),
  There(ImageData),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
  NoLongerKept,
  Refused(Told),
  TooLarge,
  Broken,
}

impl PartialEq for Small {
  fn eq(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::NotYet, Self::NotYet) => true,
      (Self::Never(why), Self::Never(other)) => why == other,
      (Self::There(pixels), Self::There(other)) => pixels.id() == other.id(),
      _ => false,
    }
  }
}

impl Small {
  /// `None` once lurq has given it up for others.
  pub fn kept(key: ImageKey) -> Option<Self> {
    decoded_images().state(key, Some(CAP)).and_then(Self::of)
  }

  pub async fn read(image: Image) -> (ImageKey, Self) {
    let key = ImageKey::of_bytes(&image.bytes);
    loop {
      let over = Arc::new(Notify::new());
      let wake = {
        let over = over.clone();
        Arc::new(move || over.notify_one())
      };
      let source = || ImageSource::Bytes(image.bytes.clone());
      if let Some(small) = Self::of(decoded_images().load(key, Some(CAP), source, Some(wake))) {
        return (key, small);
      }
      over.notified().await;
    }
  }

  fn of(state: ImageLoadState) -> Option<Self> {
    match state {
      ImageLoadState::Loading => None,
      ImageLoadState::Ready(pixels) => Some(Self::There(pixels)),
      ImageLoadState::Failed(error) => Some(Self::Never(Why::from(&*error))),
    }
  }
}

impl From<&ImageDecodeError> for Why {
  fn from(error: &ImageDecodeError) -> Self {
    match error.kind() {
      PictureError::TooLarge => Self::TooLarge,
      _ => Self::Broken,
    }
  }
}

impl Why {
  fn says(&self, words: &Words) -> Arc<str> {
    match self {
      Self::NoLongerKept => words.t("picture.no_longer_kept"),
      Self::Refused(told) => words.told(told),
      Self::TooLarge => words.t("picture.too_large"),
      Self::Broken => words.t("picture.broken"),
    }
  }
}

#[derive(Clone)]
pub struct SmallPicture {
  pub id: Arc<str>,
  /// It stands beside the pointer, such as "Picture 2 of 3, page.png".
  pub label: String,
  pub small: Small,
  /// Made once, in `create`.
  pub on_open: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for SmallPicture {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.small) == (&other.id, &other.label, &other.small)
      && Arc::ptr_eq(&self.on_open, &other.on_open)
  }
}

impl From<SmallPicture> for Element {
  fn from(picture: SmallPicture) -> Self {
    Element::component_keyed::<InLine>(picture.id.clone(), picture)
  }
}

struct InLine;

impl Component for InLine {
  type Props = SmallPicture;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let SmallPicture {
      id,
      label,
      small,
      on_open,
    } = ctx.props::<SmallPicture>().clone();
    let words = Words::of(ctx);
    let label = written_out(&label);
    let place = tile(ctx, &id, &label, WIDE, on_open).background(Shade::Raised);
    let (place, says) = match small {
      Small::NotYet => (
        place.describe("a11y_description", words.t("picture.on_its_way")),
        label.into(),
      ),
      Small::Never(why) => {
        let why = why.says(&words);
        let says = words.t_args("picture.why_not", [("picture", &*label), ("why", &*why)]);
        (place.child(symbol("image-off")).describe("a11y_description", why), says)
      }
      Small::There(pixels) => (
        place.background_image(pixels).background_cover().image_anchor(0.0, 0.0),
        label.into(),
      ),
    };
    tip(&says).mount(ctx, Element::from(place).id(id))
  }
}

/// For those of a line that are not shown.
#[derive(Clone)]
pub struct MorePictures {
  pub id: Arc<str>,
  pub many: usize,
  /// Made once, in `create`.
  pub on_open: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for MorePictures {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.many) == (&other.id, other.many) && Arc::ptr_eq(&self.on_open, &other.on_open)
  }
}

impl From<MorePictures> for Element {
  fn from(more: MorePictures) -> Self {
    Element::component_keyed::<More>(more.id.clone(), more)
  }
}

struct More;

impl Component for More {
  type Props = MorePictures;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let MorePictures { id, many, on_open } = ctx.props::<MorePictures>().clone();
    let words = Words::of(ctx);
    let label = words.t_count("picture.more", many);
    let count = Text::new(&words.t_args("picture.plus", [("count", words.number(many))]))
      .variant(Type::Label)
      .color(Shade::Soft)
      .nowrap();
    let place = tile(ctx, &id, &label, SMALL_HIGH, on_open)
      .hovered(|style| style.background(Shade::Raised))
      .child(count);
    tip(&label).mount(ctx, Element::from(place).id(id))
  }
}

fn tile(ctx: &mut Ctx, id: &str, label: &str, least: f32, on_open: Arc<dyn Fn() + Send + Sync>) -> components::Button {
  components::Button::empty()
    .min_width(least)
    .height(SMALL_HIGH)
    .flex_shrink(0.0)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .rounded(Radius::Sm)
    .border_inside(1.0, Shade::Edge)
    .focus_visible(|style| style.outline(focus()))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "button")
    .describe("a11y_name", label)
    .on_click(Keys::of(ctx).presses().once(id, move || on_open()))
}
