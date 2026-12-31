use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::MouseEvent;
use lurq::app::window::WindowHandle;
use lurq::components::{Column, Row, ScrollVertical};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;
use lurq::ui::{DialogPart, DialogView, Length};

use crate::controls::{focus, icon_button};
use crate::keys::Keys;
use crate::motion::{before_the_dark, whole_pixels};
use crate::signals::set;
use crate::theme::Space;

pub(crate) const QUESTION: &str = "question";
const ALL: Dimension = Dimension::Pct(100.0);

/// A renderer is not told of a state, but it can ask for the part that is styled only in it.
pub(crate) fn asks() -> String {
  format!("is-{QUESTION}")
}

pub(crate) fn draw_dialog(mut view: DialogView) -> Element {
  let text = view.text();
  if text.is_none() && !view.close_button {
    let sheet = Sheet {
      is_question: false,
      has_lines: view.scrollable,
    };
    // Else the end of what scrolls would cut off the ring of a button there.
    let ring = Space::Xs.px();
    let body = Column::new()
      .width(ALL)
      .part(&view.part(DialogPart::Body))
      .padding_bottom(ring)
      .with_children(mem::take(&mut view.body));
    let around = |height: f32| Element::from(Column::new().height(height));
    let nothing = || Element::from(Column::new());
    let (above, below) = (around(Space::Xl.px()), around(Space::Xl.px() - ring));
    let parts = vec![above, nothing(), body.into(), nothing(), below];
    return in_panel(view, sheet, parts);
  }
  let heading = Row::new()
    .width(ALL)
    .align_items(Alignment::Start)
    .justify(Justify::End)
    .part(&view.part(DialogPart::Header))
    .with_children(text)
    .with_children(view.close_button.then(|| {
      Element::component::<Cross>(Closes {
        label: view.close_label.clone(),
        can_be_closed: view.dismiss_on_escape,
        close: Arc::new(view.dismisser()),
      })
    }));
  let body = Column::new()
    .width(ALL)
    .part(&view.part(DialogPart::Body))
    .with_children(mem::take(&mut view.body));
  let sheet = Sheet {
    is_question: view.recipe.has(asks()),
    has_lines: view.scrollable,
  };
  let parts = vec![
    heading.into(),
    view.separator().into(),
    body.into(),
    view.separator().into(),
  ];
  let parts = parts.into_iter().chain(view.footer().map(Element::from)).collect();
  in_panel(view, sheet, parts)
}

fn in_panel(view: DialogView, sheet: Sheet, parts: Vec<Element>) -> Element {
  // What lurq gives its panel for the most it is high goes over what the part says.
  let highest = match view.part(DialogPart::Panel).rest().max_height {
    Some(Length::Px(highest)) => Dimension::Px(highest),
    _ => ALL,
  };
  let panel = view
    .panel()
    .max_height(highest)
    .child(Element::component_with::<Drawn>(sheet, parts));
  if view.inline {
    return panel.into();
  }
  view.modal(Element::component_with::<Ground>((), vec![panel.into()]))
}

#[derive(Clone)]
struct Closes {
  label: Arc<str>,
  can_be_closed: bool,
  close: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Closes {
  fn eq(&self, other: &Self) -> bool {
    (&self.label, self.can_be_closed) == (&other.label, other.can_be_closed) && Arc::ptr_eq(&self.close, &other.close)
  }
}

struct Cross;

impl Component for Cross {
  type Props = Closes;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    const ID: &str = "dialog-close";
    let Closes {
      label,
      can_be_closed,
      close,
    } = ctx.props::<Closes>().clone();
    icon_button("x", &label)
      .id(ID)
      .disabled(!can_be_closed)
      .on_click(Keys::of(ctx).presses().once(ID, move || close()))
  }
}

struct Ground {
  keys: Keys,
  window: Option<WindowHandle>,
}

impl Component for Ground {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      keys: Keys::of(ctx),
      window: ctx.use_context(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let keys = self.keys.clone();
    // As much is left free below as the bar takes above, so that the panel stands in the middle of the window.
    let bar = self.window.as_ref().map_or(0.0, WindowHandle::title_bar_inset);
    let ground = Column::new()
      .size(ALL, ALL)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .padding(Padding::all(Space::Section).bottom(Space::Section.px() + bar))
      // Without it a press beside the dialog, or on a text in it, takes the focus out of the dialog.
      .focusable(false)
      .on_mouse_down(move |event: MouseEvent| keys.pressed(&event, &[]))
      .with_children(ctx.children().to_vec());
    before_the_dark(ground)
  }
}

#[derive(Clone, PartialEq)]
struct Sheet {
  is_question: bool,
  has_lines: bool,
}

#[derive(Clone)]
struct White(ElementRef);

struct Drawn {
  content: ElementRef,
  body: ElementRef,
  room: ElementRef,
  white: ElementRef,
  /// How much of the room at each end is there. It comes with what no longer fits, so that nothing is pushed down at once.
  at_the_ends: Signal<f32>,
  focus: FocusHandle,
  begins: AtomicBool,
  has_begun: Arc<AtomicBool>,
}

impl Component for Drawn {
  type Props = Sheet;

  fn create(ctx: &mut Ctx) -> Self {
    let (content, body, room) = (ElementRef::new(), ElementRef::new(), ElementRef::new());
    let at_the_ends = Signal::new(0.0);
    let window = ctx
      .use_context::<WindowHandle>()
      .expect("the outermost component provides what is around the page");
    let heights = Arc::new(Mutex::new([0.0, 0.0]));
    for (at, watched) in [&body, &room].into_iter().enumerate() {
      let (heights, at_the_ends, window) = (heights.clone(), at_the_ends.clone(), window.clone());
      watched.observe_rect_before_paint(move |element| {
        let [body, room] = {
          let mut heights = heights.lock().unwrap_or_else(PoisonError::into_inner);
          heights[at] = element.height;
          *heights
        };
        let too_much = body - room;
        let high = match too_much > 0.5 {
          true => whole_pixels(&window, (too_much / 2.0).clamp(1.0, Space::Lg.px())),
          false => 0.0,
        };
        set(&at_the_ends, high);
      });
    }
    let white = ElementRef::new();
    ctx.provide(White(white.clone()));
    let begins = match ctx.props::<Sheet>().is_question {
      true => &white,
      false => &content,
    };
    ctx.focus(begins);
    Self {
      content,
      body,
      room,
      white,
      at_the_ends,
      focus: ctx.focus_handle(),
      begins: AtomicBool::new(true),
      has_begun: Arc::default(),
    }
  }

  fn after_layout(&self) {
    let is_first = self.begins.swap(false, Ordering::Relaxed);
    if is_first && !self.has_begun.load(Ordering::Relaxed) {
      self.focus.focus(&self.white);
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Sheet { is_question, has_lines } = *ctx.props::<Sheet>();
    let high = self.at_the_ends.get();
    let scrolls = high > 0.0;
    let mut parts = ctx.children().to_vec().into_iter();
    let (heading, above, body, below) = (parts.next(), parts.next(), parts.next(), parts.next());
    let line = |line: Option<Element>| {
      let line = line.filter(|_| scrolls && has_lines);
      line.map(|line| Column::new().width(ALL).opacity(high / Space::Lg.px()).child(line))
    };
    let has_begun = self.has_begun.clone();
    let content = Column::new()
      .width(ALL)
      .padding_vertical(high)
      .ref_element(self.content.clone())
      .on_focus(move || has_begun.store(true, Ordering::Relaxed))
      .child(
        Column::new()
          .width(ALL)
          .flex_shrink(0.0)
          .ref_element(self.body.clone())
          .with_children(body),
      );
    let mut middle = ScrollVertical::new(content)
      .width(ALL)
      .flex_full(0.0, 1.0, None)
      .middle_button_autoscroll(true)
      // It would be made anew once a line stands above it, and the focus gone with it.
      .key("middle");
    if is_question && scrolls {
      // Nothing else in it takes the focus, and the keys scroll only what has it.
      middle = middle.tab_index(0).focus_visible(|style| style.outline(focus()));
    }
    Column::new()
      .width(ALL)
      .flex_full(0.0, 1.0, None)
      .min_height(0.0)
      .with_children(heading)
      .child(
        Column::new()
          .width(ALL)
          .flex_full(0.0, 1.0, None)
          .min_height(0.0)
          .ref_element(self.room.clone())
          .with_children(line(above))
          .child(middle)
          .with_children(line(below)),
      )
      .with_children(parts)
  }
}

pub(super) fn white(button: Element) -> Element {
  // Without a key it would be made anew, and the focus gone with it, once something more stands above it.
  Element::component_with::<Last>((), vec![button]).key("white")
}

struct Last(Option<White>);

impl Component for Last {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(ctx.use_context::<White>())
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let row = Row::new().with_children(ctx.children().to_vec());
    match &self.0 {
      Some(White(button)) => row.ref_element(button.clone()),
      None => row,
    }
  }
}
