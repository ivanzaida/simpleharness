mod over;
mod small;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::App;
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Row, ScrollBoth, Stack, Text};
use lurq::core::{ElementRef, Signal};
use lurq::images::{ImageData, ImageKey, ImageLoadState, ImageSizeCap, ImageSource, decoded_images};
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::dimension::Dimension;
use lurq::node::{BackgroundSize, CursorIcon, Element, Style};
use lurq::ui::ButtonPart;
use simpleharness_link::turn::Image;
use simpleharness_link::visible::written_out;

pub use self::over::{Large, over};
pub use self::small::{MorePictures, SMALL_HIGH, Small, SmallPicture, Why};
use crate::controls::{focus, icon_button, spinner, symbol, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::presses::Presses;
use crate::signals::set;
use crate::theme::{NOT_NOW, Radius, Shade, Space, Type, icon};

#[derive(Clone)]
pub struct PictureFolder(pub Arc<dyn Fn() + Send + Sync>);

const ALL: Dimension = Dimension::Pct(100.0);

/// How many pixels a picture keeps for each that it takes, for a screen on which everything is twice as large.
const SHARP: u32 = 2;
/// No picture is kept larger, whatever its form is.
const LARGEST: u32 = 4096;
/// Wider than this many times its height it is cut at its right.
const WIDEST: f32 = 6.0;
const LOWEST: f32 = 56.0;

const ARROW_SCROLLS: f32 = 40.0;

const ATTACHED: f32 = 56.0;
const CROSS: f32 = 18.0;
const CROSS_AT: (f32, f32) = (34.0, 4.0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Got {
  NotYet,
  Never,
  There(Image),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
  Yours,
  Tool,
}

impl Whose {
  fn high(self) -> f32 {
    match self {
      Self::Yours => 120.0,
      Self::Tool => 240.0,
    }
  }

  fn narrowest(self) -> f32 {
    match self {
      // A photo that was taken upright is seen whole.
      Self::Yours => 90.0,
      Self::Tool => 120.0,
    }
  }

  fn cap(self) -> ImageSizeCap {
    let high = self.high();
    ImageSizeCap::new(SHARP * (high * WIDEST) as u32, SHARP * high as u32)
  }

  fn cap_of_a_tall_one(self) -> ImageSizeCap {
    ImageSizeCap::new(SHARP * self.narrowest() as u32, LARGEST)
  }
}

/// A picture is never enlarged: one that is smaller than the least place stands in its middle. Of what is too long for its
/// place the beginning is seen.
struct Place {
  width: f32,
  height: f32,
  fit: BackgroundSize,
  begins: (f32, f32),
}

impl Place {
  fn of((width, height): (f32, f32), whose: Whose) -> Self {
    let (narrowest, high) = (whose.narrowest(), height.min(whose.high()));
    if width < narrowest || height < LOWEST {
      let place_height = high.max(LOWEST);
      let place_width = width.clamp(narrowest, place_height * WIDEST);
      let begins = |long: f32, room: f32| if long < room { 0.5 } else { 0.0 };
      return Self {
        width: place_width,
        height: place_height,
        fit: BackgroundSize::Natural,
        begins: (begins(width, place_width), begins(height, place_height)),
      };
    }
    Self {
      width: (width * high / height).clamp(narrowest, high * WIDEST),
      height: high,
      fit: BackgroundSize::Cover,
      begins: (0.0, 0.0),
    }
  }
}

#[derive(Clone)]
pub struct Picture {
  pub id: Arc<str>,
  /// Only a screen reader says it.
  pub label: String,
  pub got: Got,
  pub whose: Whose,
  /// Made once, in `create`, as all that is given here.
  pub on_open: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Picture {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, self.whose, &self.got) == (&other.id, &other.label, other.whose, &other.got)
      && Arc::ptr_eq(&self.on_open, &other.on_open)
  }
}

impl From<Picture> for Element {
  fn from(picture: Picture) -> Self {
    Element::component_keyed::<InChat>(picture.id.clone(), picture)
  }
}

/// lurq reads pictures on threads of its own, and keeps those that were used last within 128 MB. What is on the screen is
/// kept here besides, or it would be read again with each render once there are too many.
struct Pixels {
  news: Signal<u32>,
  kept: Mutex<Option<Kept>>,
}

struct Kept {
  bytes: Arc<[u8]>,
  key: ImageKey,
  read: Vec<(ImageSizeCap, ImageData)>,
}

impl Pixels {
  fn new(ctx: &mut Ctx) -> Self {
    Self {
      news: ctx.signal(0),
      kept: Mutex::default(),
    }
  }

  fn of(&self, image: &Image, cap: ImageSizeCap) -> ImageLoadState {
    let bytes = &image.bytes;
    let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = match &mut *kept {
      Some(kept) if Arc::ptr_eq(&kept.bytes, bytes) => kept,
      other => other.insert(Kept {
        bytes: bytes.clone(),
        key: ImageKey::of_bytes(bytes),
        read: Vec::new(),
      }),
    };
    if let Some((_, pixels)) = kept.read.iter().find(|(of, _)| *of == cap) {
      return ImageLoadState::Ready(pixels.clone());
    }
    let news = self.news.clone();
    let wake = Arc::new(move || news.update(|news| *news = news.wrapping_add(1)));
    let source = || ImageSource::Bytes(bytes.clone());
    let state = decoded_images().load(kept.key, Some(cap), source, Some(wake));
    if let ImageLoadState::Ready(pixels) = &state {
      kept.read.push((cap, pixels.clone()));
    }
    state
  }
}

fn size(pixels: &ImageData) -> (f32, f32) {
  (pixels.width() as f32, pixels.height() as f32)
}

struct InChat {
  pixels: Pixels,
}

impl Component for InChat {
  type Props = Picture;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      pixels: Pixels::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, picture) = (Words::of(ctx), ctx.props::<Picture>().clone());
    let shown = match &picture.got {
      Got::NotYet => waits(&words, picture.whose),
      Got::Never => cannot_be_shown(&words),
      Got::There(image) => match self.sharp(image, picture.whose) {
        ImageLoadState::Loading => waits(&words, picture.whose),
        ImageLoadState::Failed(_) => cannot_be_shown(&words),
        ImageLoadState::Ready(pixels) => Element::from(stands(&picture, pixels, Keys::of(ctx).presses())),
      },
    };
    shown.id(picture.id)
  }
}

impl InChat {
  /// Of a very tall one, made as small as the others, too little would be left of its width.
  fn sharp(&self, image: &Image, whose: Whose) -> ImageLoadState {
    let state = self.pixels.of(image, whose.cap());
    let is_too_narrow = state.ready().is_some_and(|pixels| {
      let was_cut_down = pixels.height() >= whose.cap().height;
      was_cut_down && pixels.width() < whose.cap_of_a_tall_one().width
    });
    match is_too_narrow {
      true => self.pixels.of(image, whose.cap_of_a_tall_one()),
      false => state,
    }
  }
}

fn stands(picture: &Picture, pixels: ImageData, presses: &Presses) -> components::Button {
  let place = Place::of(size(&pixels), picture.whose);
  let on_open = picture.on_open.clone();
  framed(pixels, place.fit, place.begins)
    .width(place.width)
    .max_width(ALL)
    .aspect_ratio(place.width / place.height)
    .background(Shade::Raised)
    .focus_visible(|style| style.outline(focus()))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "button")
    .describe("a11y_name", &*written_out(&picture.label))
    .on_click(presses.once(&picture.id, move || on_open()))
}

fn framed(pixels: ImageData, fit: BackgroundSize, begins: (f32, f32)) -> components::Button {
  components::Button::empty()
    .rounded(Radius::Lg)
    .border_inside(1.0, Shade::Edge)
    .background_image(pixels)
    .background_size(fit)
    .image_anchor(begins.0, begins.1)
}

fn empty(width: f32, height: f32) -> Row {
  Row::new()
    .width(width)
    .max_width(ALL)
    .height(height)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .rounded(Radius::Lg)
    .background(Shade::Raised)
    .border_inside(1.0, Shade::Line)
}

fn waits(words: &Words, whose: Whose) -> Element {
  let high = whose.high();
  empty(high * 4.0 / 3.0, high)
    .describe("a11y_name", words.t("picture.on_its_way"))
    .child(spinner().size(IconSize::Md))
    .into()
}

fn cannot_be_shown(words: &Words) -> Element {
  let says = words.t("picture.cannot_be_shown");
  empty(240.0, LOWEST)
    .child(symbol("image-off"))
    .child(Text::new(&says).variant(Type::Label).color(Shade::Soft).nowrap())
    .into()
}

#[derive(Clone)]
pub struct Attached {
  pub id: Arc<str>,
  pub image: Image,
  /// It stands beside the pointer, such as "2 of 2 · timetable.jpg".
  pub label: String,
  pub is_refused: bool,
  /// It is dimmed, and cannot be opened or removed.
  pub is_being_prepared: bool,
  /// Made once, in `create`, as `on_remove`.
  pub on_open: Arc<dyn Fn() + Send + Sync>,
  pub on_remove: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Attached {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, self.is_refused, self.is_being_prepared)
      == (&other.id, &other.label, other.is_refused, other.is_being_prepared)
      && self.image == other.image
      && Arc::ptr_eq(&self.on_open, &other.on_open)
      && Arc::ptr_eq(&self.on_remove, &other.on_remove)
  }
}

impl From<Attached> for Element {
  fn from(attached: Attached) -> Self {
    Element::component_keyed::<InBox>(attached.id.clone(), attached)
  }
}

struct InBox {
  pixels: Pixels,
}

impl Component for InBox {
  type Props = Attached;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      pixels: Pixels::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, attached) = (Words::of(ctx), ctx.props::<Attached>().clone());
    let label = written_out(&attached.label);
    // Of one that is twice as wide as it is high the middle is still sharp.
    let side = 2 * SHARP * ATTACHED as u32;
    let on_open = attached.on_open.clone();
    let mut small = components::Button::empty()
      .size(ATTACHED, ATTACHED)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .rounded(Radius::Lg)
      .background(Shade::Raised2)
      .border_inside(
        1.0,
        if attached.is_refused {
          Shade::Attention
        } else {
          Shade::Edge
        },
      )
      .focus_visible(|style| style.outline(focus()))
      .cursor(CursorIcon::Pointer)
      .tab_index(0)
      .disabled(attached.is_being_prepared)
      .disabled_style(Style::new().cursor(CursorIcon::Default))
      .describe("a11y_role", "button")
      .describe("a11y_name", &*label)
      .on_click(move |_| on_open());
    // What is still being read has no bytes yet, and is not broken for that.
    let pixels = match attached.is_being_prepared && attached.image.bytes.is_empty() {
      true => ImageLoadState::Loading,
      false => self.pixels.of(&attached.image, ImageSizeCap::new(side, side)),
    };
    small = match pixels {
      ImageLoadState::Loading => small,
      ImageLoadState::Failed(_) => small
        .child(symbol("image-off"))
        .describe("a11y_description", words.t("picture.cannot_be_shown")),
      ImageLoadState::Ready(pixels) => small.background_image(pixels).background_cover(),
    };
    let small = Element::from(small).id(attached.id.clone());
    let cross = (!attached.is_being_prepared).then(|| {
      let on_remove = attached.on_remove.clone();
      let cross = components::Button::empty()
        .absolute(CROSS_AT.0, CROSS_AT.1, CROSS, CROSS)
        .align_items(Alignment::Center)
        .justify(Justify::Center)
        .rounded(Radius::Full)
        .background(Shade::Panel)
        .hovered(|style| style.background(Shade::Raised2))
        .border_inside(1.0, Shade::Line)
        .focus_visible(|style| style.outline(focus()))
        .cursor(CursorIcon::Pointer)
        .tab_index(0)
        .describe("a11y_role", "button")
        .describe("a11y_name", words.t_args("picture.remove", [("picture", &label)]))
        .on_click(move |_| on_remove())
        .child(icon("x").size(IconSize::Xs).color(Shade::Text));
      Element::from(cross).id(format!("{}-remove", attached.id))
    });
    Stack::new()
      .size(ATTACHED, ATTACHED)
      .opacity(if attached.is_being_prepared { NOT_NOW } else { 1.0 })
      .stack_align(StackAlignment::TopStart)
      .child(tip(&label).mount(ctx, small))
      .with_children(cross)
  }
}

/// It fills what it stands in and is never larger than it is.
#[derive(Clone)]
pub struct OpenPicture {
  pub id: Arc<str>,
  pub label: String,
  pub got: Got,
  /// Of a press beside it. Made once, in `create`.
  pub on_beside: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for OpenPicture {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.got) == (&other.id, &other.label, &other.got)
      && Arc::ptr_eq(&self.on_beside, &other.on_beside)
  }
}

impl From<OpenPicture> for Element {
  fn from(picture: OpenPicture) -> Self {
    Element::component_keyed::<Over>(picture.id.clone(), picture)
  }
}

struct Over {
  pixels: Pixels,
  room: Signal<(f32, f32)>,
  is_in_own_size: Signal<bool>,
  scrolled: ScrollState,
}

impl Component for Over {
  type Props = OpenPicture;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      pixels: Pixels::new(ctx),
      room: ctx.signal((0.0, 0.0)),
      is_in_own_size: ctx.signal(false),
      scrolled: ScrollState::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, picture) = (Words::of(ctx), ctx.props::<OpenPicture>().clone());
    let room = ctx.element_ref();
    room.observe_rect_before_paint({
      let room = self.room.clone();
      move |rect| set(&room, (rect.width, rect.height))
    });
    let taken = |event: MouseEvent| event.stop_propagation();
    let aside = |shown: Element| Element::from(Row::new().on_click(taken).child(shown));
    let shown = match &picture.got {
      Got::NotYet => aside(waits(&words, Whose::Tool)),
      Got::Never => aside(cannot_be_shown(&words)),
      Got::There(image) => match self.pixels.of(image, ImageSizeCap::new(LARGEST, LARGEST)) {
        ImageLoadState::Loading => aside(waits(&words, Whose::Tool)),
        ImageLoadState::Failed(_) => aside(cannot_be_shown(&words)),
        ImageLoadState::Ready(pixels) => self.shown(ctx, &picture, pixels),
      },
    };
    let on_beside = picture.on_beside.clone();
    let beside = Column::new()
      .ref_element(room)
      .size(ALL, ALL)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .on_click(move |_| on_beside())
      .child(shown);
    Element::from(beside).id(picture.id)
  }
}

impl Over {
  fn shown(&self, ctx: &mut Ctx, picture: &OpenPicture, pixels: ImageData) -> Element {
    let (room, own) = (self.room.get(), size(&pixels));
    let share = (room.0 / own.0).min(room.1 / own.1).min(1.0);
    let is_too_large = share < 1.0;
    let is_in_own_size = is_too_large && self.is_in_own_size.get();
    let (width, height) = match is_in_own_size {
      true => own,
      // The room divided and multiplied again can be a hair more than the room, and that would get a scroll bar.
      false => ((own.0 * share).min(room.0), (own.1 * share).min(room.1)),
    };
    let drawn = ctx.element_ref();
    let mut shown = framed(pixels, BackgroundSize::Stretch, (0.5, 0.5))
      .ref_element(drawn.clone())
      .size(width, height)
      .flex_shrink(0.0)
      .describe("a11y_name", &*written_out(&picture.label));
    if is_in_own_size {
      let scrolled = self.scrolled.clone();
      shown = shown.on_key_down(move |event: KeyboardEvent| {
        if scrolls(&scrolled, &event) {
          event.stop_propagation();
          event.prevent_default();
        }
      });
    }
    shown = if is_too_large {
      let (is_large, scrolled) = (self.is_in_own_size.clone(), self.scrolled.clone());
      shown
        .cursor(if is_in_own_size {
          CursorIcon::ZoomOut
        } else {
          CursorIcon::ZoomIn
        })
        .tab_index(0)
        .focus_visible(|style| style.outline(focus()))
        .describe("a11y_role", "button")
        .describe(
          "a11y_description",
          Words::of(ctx).t(if is_in_own_size {
            "picture.whole"
          } else {
            "picture.in_own_size"
          }),
        )
        .on_click(move |event: MouseEvent| {
          event.stop_propagation();
          if !is_in_own_size {
            let at = in_the_middle(&drawn, (event.x, event.y), own, room);
            scrolled.set_scroll_pending(at.0, at.1);
          }
          is_large.set(!is_in_own_size);
        })
    } else {
      shown
        .describe("a11y_role", "img")
        .on_click(|event: MouseEvent| event.stop_propagation())
    };
    let shown = Element::from(shown).id(format!("{}-pixels", picture.id));
    // Also around one that is whole: one that a press moves to another parent does not get the focus.
    let content = Row::new()
      .min_width(room.0)
      .min_height(room.1)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(shown);
    ScrollBoth::new(content)
      .with_scroll_state(self.scrolled.clone())
      .middle_button_autoscroll(true)
      .size(ALL, ALL)
      .into()
  }
}

/// Not where it ends on that side: there the arrows lead to the other pictures.
fn scrolls(scrolled: &ScrollState, event: &KeyboardEvent) -> bool {
  let (right, down) = match event.key.as_str() {
    "ArrowLeft" => (-ARROW_SCROLLS, 0.0),
    "ArrowRight" => (ARROW_SCROLLS, 0.0),
    "ArrowUp" => (0.0, -ARROW_SCROLLS),
    "ArrowDown" => (0.0, ARROW_SCROLLS),
    "PageUp" => (0.0, -scrolled.viewport_height()),
    "PageDown" => (0.0, scrolled.viewport_height()),
    _ => return false,
  };
  event.focus_within && scrolled.scroll_sideways_by_with_overflow(right, down) != (right, down)
}

fn in_the_middle(drawn: &ElementRef, pressed: (f32, f32), own: (f32, f32), room: (f32, f32)) -> (f32, f32) {
  let drawn = drawn.bounds();
  let at = |pressed: f32, begins: f32, long: f32, own: f32, room: f32| {
    let share = if long > 0.0 { (pressed - begins) / long } else { 0.5 };
    // A key presses it nowhere.
    let share = if (0.0..=1.0).contains(&share) { share } else { 0.5 };
    (share * own - room / 2.0).clamp(0.0, (own - room).max(0.0))
  };
  (
    at(pressed.0, drawn.x, drawn.width, own.0, room.0),
    at(pressed.1, drawn.y, drawn.height, own.1, room.1),
  )
}

/// Of one picture alone it is only the cross.
#[derive(Clone)]
pub struct Controls {
  pub id: Arc<str>,
  pub at: usize,
  pub of: usize,
  /// Made once, in `create`, as the others.
  pub on_before: Arc<dyn Fn() + Send + Sync>,
  pub on_after: Arc<dyn Fn() + Send + Sync>,
  pub on_close: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Controls {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.at, self.of) == (&other.id, other.at, other.of)
      && Arc::ptr_eq(&self.on_before, &other.on_before)
      && Arc::ptr_eq(&self.on_after, &other.on_after)
      && Arc::ptr_eq(&self.on_close, &other.on_close)
  }
}

impl From<Controls> for Element {
  fn from(controls: Controls) -> Self {
    Element::component::<Leads>(controls)
  }
}

struct Leads;

impl Component for Leads {
  type Props = Controls;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Controls {
      id: whole,
      at,
      of,
      on_before,
      on_after,
      on_close,
    } = ctx.props::<Controls>().clone();
    let words = Words::of(ctx);
    let widest = widest_place(&words, ctx.app_ref(), of);
    let folder = ctx.use_context::<PictureFolder>();
    let mut button = |symbol, label: &str, name: &str, can: bool, does: Arc<dyn Fn() + Send + Sync>| {
      icon_button(symbol, &words.t(label))
        .id(format!("{whole}-{name}"))
        .style(ButtonPart::Icon, |part| part.foreground(Shade::Text))
        .disabled(!can)
        .on_click(move |_| does())
        .mount(ctx)
    };
    let mut inside: Vec<Element> = Vec::new();
    if let Some(PictureFolder(open)) = folder {
      inside.push(button("folder", "reply.folder", "folder", true, open));
    }
    if of > 1 {
      let place = Text::new(&place(&words, at, of)).variant(Type::Label).nowrap();
      let place = Row::new().min_width(widest).justify(Justify::Center).child(place);
      inside.push(button("chevron-left", "picture.before", "before", at > 1, on_before));
      inside.push(place.into());
      inside.push(button("chevron-right", "picture.next", "after", at < of, on_after));
    }
    inside.push(button("x", "common.close", "close", true, on_close));
    Row::new()
      .spacing(Space::Xxs)
      .align_items(Alignment::Center)
      .padding(Space::Xs)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .with_children(inside)
  }
}

fn place(words: &Words, at: usize, of: usize) -> Arc<str> {
  words.t_args("picture.place", [("at", words.number(at)), ("of", words.number(of))])
}

/// If each were as wide as it is, the arrows would move under the pointer from one picture to the next.
fn widest_place(words: &Words, app: &App, of: usize) -> f32 {
  let style = Type::Label.style();
  let widths = (1..=of).map(|at| app.measure_text(&place(words, at, of), &style).width);
  widths.fold(0.0, f32::max)
}
