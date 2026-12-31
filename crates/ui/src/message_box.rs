mod drops;
mod naming;
mod slash;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Timeout};
use lurq::app::events::{ClipboardImage, KeyboardEvent, PasteEvent, TextInputEvent};
use lurq::app::theme::IconSize;
use lurq::components::{
  CaretInfo, Column, InputEditError, Row, ScrollVertical, Text, TextInput, TextInputController, TextOverflow,
};
use lurq::core::{ElementRef, Memo, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{ScrollState, ShrinkLimit};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonPart, ButtonShape, ButtonSize, ButtonVariant};
use simpleharness_link::later::{Times, When};
use simpleharness_link::visible::written_out;

pub use self::drops::Drops;
use self::naming::Naming;
use self::slash::Counted;
pub use self::slash::{Commands, Counts, Edit, How, Slash};
use crate::clock::Clock;
use crate::controls::scrolled::WheelWithin;
use crate::controls::{edge, icon_button, plain, spinner, symbol, tip};
use crate::file_menu::Names;
use crate::i18n::Words;
use crate::keys::{CTRL_ENTER, IS_A_MAC, Keys};
use crate::menu::Handle;
use crate::motion::{Lowers, Stood};
use crate::picture::Attached;
use crate::presses::DOUBLE;
use crate::send_later::SendLater;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);

const MOST_LINES: usize = 10;
/// The line of the drawing stands closer to what is above and below it than one that can wrap.
const LEADING: f32 = 2.0;

const PICTURE: f32 = 56.0;
const MOST_ROWS: f32 = 3.0;

const PLUS: f32 = 16.0;
const NOTE: f32 = 14.0;
/// The drawing has a cross without a button, and so a line as low as its words.
const AROUND_LINE: f32 = (height::PANE_BUTTON - 16.0) / 2.0;
const BESIDE_CROSS: f32 = (height::PANE_BUTTON - NOTE) / 2.0;
const STOP: f32 = 10.0;
const STOP_CORNER: f32 = 2.0;
const LONGEST_AGENT: f32 = 128.0;
/// The next press can still be meant for the button that was there before.
const AFTER_A_PRESS: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
  #[default]
  Ready,
  CannotSend,
  NoAccount,
  /// For a moment only, so the plus does not dim as with `CannotSend`.
  NotYet,
  /// One can go on writing, but nothing goes and nothing else comes into the box.
  AwaitsPictures,
  OnItsWay,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edits {
  Earlier,
  Waiting,
  Sent,
  Planned(Times),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Send,
  Steer,
  SendWithoutAccount,
  Stop,
  TakeBack,
  Attach,
  Pasted(ClipboardImage),
  /// Folders and what is no picture as well.
  Files(Vec<PathBuf>),
  StopsEditing,
  GoesBack(usize),
  GoesForward(usize),
  DoesNotSend,
  LooksFor(Option<Arc<str>>),
  SendLater(When),
  SendWaiting,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Delivery {
  pub queue_after: Option<String>,
  pub can_steer: bool,
  pub card_has_enter: bool,
}

#[derive(Clone)]
pub struct MessageBox {
  pub id: Arc<str>,
  /// One for each draft, by which the box knows that it is another one. Whoever has it empties it once the message is taken.
  pub text: Signal<String>,
  pub hint: String,
  /// In place of `hint` while the box is empty. What is left of it stands behind what is written as long as it begins with that, and
  /// Tab makes all of it the text.
  pub suggestion: Option<Arc<str>>,
  pub edits: Option<Edits>,
  pub pictures: Arc<[Attached]>,
  pub sees_no_pictures: bool,
  pub state: State,
  pub agent_works: bool,
  pub delivery: Delivery,
  /// Each other number asks for the focus, also one from before the box was there. With 0 nobody has asked.
  pub focus: Signal<u64>,
  /// The byte before which the caret comes to stand in the next draft, which takes it from here. Nobody renders with it.
  pub caret: Signal<Option<usize>>,
  /// Without a project there is no file to name.
  pub names_files: bool,
  /// Made once, as `on_press`.
  pub names: Signal<Option<Names>>,
  /// What it reads renders it alone. Made once, in `create`, as `on_press`: a new one in each `render` would render the box each
  /// time.
  pub agent: Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>,
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for MessageBox {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.hint, self.sees_no_pictures, self.state)
      == (&other.id, &other.hint, other.sees_no_pictures, other.state)
      && (&self.edits, self.agent_works, self.names_files) == (&other.edits, other.agent_works, other.names_files)
      && (&self.delivery, &self.suggestion) == (&other.delivery, &other.suggestion)
      && self.pictures == other.pictures
      && (self.text.id(), self.focus.id()) == (other.text.id(), other.focus.id())
      && Arc::ptr_eq(&self.agent, &other.agent)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<MessageBox> for Element {
  fn from(message: MessageBox) -> Self {
    Element::component_keyed::<Whole>(message.id.clone(), message)
  }
}

impl MessageBox {
  fn on(&self, press: Press) -> impl Fn() + Send + Sync + 'static {
    let on_press = self.on_press.clone();
    move || on_press(press.clone())
  }

  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }

  fn is_locked(&self) -> bool {
    self.state == State::OnItsWay
  }

  fn stays_as_it_is(&self) -> bool {
    matches!(self.state, State::OnItsWay | State::AwaitsPictures)
  }

  fn can_name_files(&self) -> bool {
    self.names_files && !self.is_locked()
  }

  fn suggested(&self) -> Option<&Arc<str>> {
    let is_free = !self.agent_works && self.edits.is_none() && self.pictures.is_empty() && !self.is_locked();
    self.suggestion.as_ref().filter(|_| is_free)
  }

  fn above_content(&self) -> f32 {
    match &self.edits {
      Some(_) => Space::Md.px() - AROUND_LINE,
      None => Space::Md.px(),
    }
  }

  /// An earlier message is gone once another one stands in its place, and until then it cannot wait.
  fn can_be_planned(&self) -> bool {
    self.edits != Some(Edits::Earlier)
  }

  fn is_taken_back_when_empty(&self) -> bool {
    self.edits == Some(Edits::Waiting)
  }

  fn can_attach(&self) -> bool {
    !matches!(self.state, State::OnItsWay | State::CannotSend | State::NoAccount)
  }
}

fn says_something(text: &str) -> bool {
  !text.trim().is_empty()
}

#[derive(Clone, Default)]
pub struct SameBox(Stood);

type Goes = Arc<dyn Fn() + Send + Sync>;

struct Whole {
  keys: Keys,
  focus: FocusHandle,
  naming: Naming,
  field: ElementRef,
  note: ElementRef,
  scrolled: ScrollState,
  has_focus_above: Arc<AtomicBool>,
  many: AtomicUsize,
  draft: AtomicUsize,
  clock: Handle,
  on_later: Arc<dyn Fn(When) + Send + Sync>,
  drops: Drops,
  has_drops_around: bool,
  caret_goes_to: Mutex<Option<usize>>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  text: Arc<Mutex<Signal<String>>>,
  is_sent: Arc<AtomicBool>,
  has_made_way: Arc<AtomicBool>,
  came_with_a_key: Arc<AtomicBool>,
  lowers: Lowers,
}

impl Component for Whole {
  type Props = MessageBox;

  fn create(ctx: &mut Ctx) -> Self {
    let around = ctx.use_context::<Drops>();
    let naming = Naming::new(ctx);
    let SameBox(stood) = ctx.use_context::<SameBox>().unwrap_or_default();
    let (is_sent, has_made_way) = (stood.is_sent.clone(), stood.has_made_way.clone());
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (on_press, is_sent) = (ctx.props::<MessageBox>().on_press.clone(), is_sent.clone());
      Arc::new(move |press| {
        let sends = matches!(press, Press::Send | Press::Steer | Press::SendLater(_));
        is_sent.store(sends, Ordering::Relaxed);
        on_press(press);
      })
    };
    let line = ctx.theme().typography_style(Type::Body.wrapped());
    let text = Arc::new(Mutex::new(ctx.props::<MessageBox>().text.clone()));
    let lowers = Lowers::of(ctx, stood, line.font_size * line.line_height, {
      let text = text.clone();
      move || {
        let text = text.lock().unwrap_or_else(PoisonError::into_inner);
        text.with_untracked(String::is_empty)
      }
    });
    let sends_later = on_press.clone();
    Self {
      on_press,
      text,
      is_sent,
      has_made_way,
      came_with_a_key: Arc::default(),
      lowers,
      on_later: Arc::new(move |when| sends_later(Press::SendLater(when))),
      has_drops_around: around.is_some(),
      drops: around.unwrap_or_default(),
      keys: Keys::of(ctx),
      focus: ctx.focus_handle(),
      field: naming.field.element_ref().clone(),
      naming,
      note: ElementRef::new(),
      scrolled: ScrollState::new(),
      has_focus_above: Arc::default(),
      many: AtomicUsize::new(ctx.props::<MessageBox>().pictures.len()),
      draft: AtomicUsize::new(ctx.props::<MessageBox>().text.id()),
      clock: Handle::new(ctx),
      caret_goes_to: Mutex::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let message = MessageBox {
      on_press: self.on_press.clone(),
      ..ctx.props::<MessageBox>().clone()
    };
    let name = Words::of(ctx).t("message_box.message");
    let many = message.pictures.len();
    let before = self.many.swap(many, Ordering::Relaxed);
    if many > before {
      self.shows_the_last_picture();
    }
    if many < before {
      self.goes_on_writing(ctx);
    }
    let draft = message.text.id();
    let sent = {
      let mut text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
      std::mem::replace(&mut *text, message.text.clone())
    };
    let is_another = self.draft.swap(draft, Ordering::Relaxed) != draft;
    if is_another && self.is_sent.swap(false, Ordering::Relaxed) {
      // What could not be sent as an edit any more goes into the draft below, and there it is still to be sent.
      let is_kept =
        sent.with_untracked(|sent| !sent.is_empty() && message.text.with_untracked(|text| text.starts_with(sent)));
      self.has_made_way.store(!is_kept, Ordering::Relaxed);
    }
    if is_another {
      let mut goes_to = self.caret_goes_to.lock().unwrap_or_else(PoisonError::into_inner);
      *goes_to = message.caret.with_untracked(|caret| *caret);
      set(&message.caret, None);
    }
    if is_another || !message.can_be_planned() {
      goes_on_without_the_clock(ctx, &self.clock, &self.field);
    }
    let asks = Asks {
      number: message.focus.clone(),
      field: self.field.clone(),
    };
    let goes = self.goes(&message, Press::Send);
    self.naming.enters_if_nothing_is_found(goes.clone());
    // With another command the text gets its colours anew.
    if let Some(counted) = self.naming.counted(&message.text) {
      counted.with(|_| ());
    }
    let edge_shade = match self.drops.are_over(&message) {
      true => Shade::Focus,
      false => Shade::Line,
    };
    let content = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .with_children(self.editing(ctx, &message))
      .with_children(self.pictures(ctx, &message))
      .child(self.words(ctx, &message, &name, goes));
    let whole = Column::new()
      .id(&*message.id)
      .width(ALL)
      .flex_shrink(1.0)
      .padding_bottom(Space::Sm)
      .rounded(Radius::Xxl)
      .background(Shade::Raised)
      .border(edge(edge_shade))
      .focuses(&self.field)
      .describe("a11y_role", "group")
      .describe("a11y_name", name.clone())
      .ref_element(self.naming.anchor().clone())
      // Before all others, or Enter would send and Esc end the editing while the menu is open.
      .on_key_down({
        let naming = self.naming.clone();
        move |event: KeyboardEvent| naming.hears_key(&event)
      })
      .on_key_down({
        let (keys, came_with_it) = (self.keys.clone(), self.came_with_a_key.clone());
        move |_: KeyboardEvent| {
          if !keys.is_held() {
            came_with_it.store(false, Ordering::Relaxed);
          }
        }
      })
      .on_key_down(self.stops_editing(&message))
      .with_children(self.lowers.holds(content))
      .child(self.controls(ctx, &message))
      .child(Element::component_keyed::<Asked>(message.focus.id().to_string(), asks))
      .with_children(message.can_name_files().then(|| self.naming.menu(&message.text)));
    match self.has_drops_around {
      true => whole,
      false => self.drops.on(whole),
    }
  }

  fn after_layout(&self) {
    self.has_made_way.store(false, Ordering::Relaxed);
    let mut goes_to = self.caret_goes_to.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(caret) = *goes_to
      && self.naming.field.select(caret, caret) != Err(InputEditError::NotMounted)
    {
      *goes_to = None;
    }
  }
}

impl Whole {
  fn shows_the_last_picture(&self) {
    self.scrolled.set_scroll_pending(0.0, f32::MAX);
  }

  fn goes_on_writing(&self, ctx: &Ctx) {
    if self.has_focus_above.load(Ordering::Relaxed) {
      ctx.focus(&self.field);
    }
  }

  fn stops_editing(&self, message: &MessageBox) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let (keys, stops) = (self.keys.clone(), message.on(Press::StopsEditing));
    let is_editing = message.edits.is_some() && !message.is_locked();
    move |event: KeyboardEvent| {
      let is_own = event.focus_within && !event.composing && !event.default_prevented();
      if is_editing && event.key == "Escape" && is_own && !keys.is_held() {
        event.stop_propagation();
        event.prevent_default();
        stops();
      }
    }
  }

  fn editing(&self, ctx: &mut Ctx, message: &MessageBox) -> Option<Row> {
    let (words, stop) = (Words::of(ctx), message.part("stop-editing"));
    let edits = message.edits.as_ref()?;
    let (says, ends) = match edits {
      Edits::Earlier => (told(&words.t("message_box.editing")).into(), "message_box.stop_editing"),
      Edits::Waiting => (told(&words.t("message_box.changing")).into(), "message_box.put_back"),
      Edits::Sent => (
        told(&words.t("message_box.sent_before")).into(),
        "message_box.leave_copy",
      ),
      Edits::Planned(times) => (
        ctx.mount_keyed::<ForItsTime>("for", times.clone()),
        "message_box.put_back",
      ),
    };
    let sign = match edits {
      Edits::Sent => "history",
      Edits::Earlier | Edits::Waiting | Edits::Planned(_) => "pencil",
    };
    let stops = self.keys.presses().once(&stop, message.on(Press::StopsEditing));
    let cross = icon_button("x", &words.t(ends))
      .style(ButtonPart::Root, |part| {
        part.square(height::PANE_BUTTON).radius(Radius::Md)
      })
      .style(ButtonPart::Icon, |part| part.square(IconSize::Sm))
      .id(stop)
      .disabled(message.is_locked())
      .focuses(&self.field)
      .on_click(stops)
      .mount(ctx);
    let does_not_send = message.part("does-not-send");
    let does_not_send = (*edits == Edits::Waiting).then(|| {
      let takes_back = self.keys.presses().once(&does_not_send, message.on(Press::DoesNotSend));
      plain(&words.t("message_box.does_not_send"))
        .size(ButtonSize::Sm)
        .style(ButtonPart::Root, |root| {
          root
            .height(height::PANE_BUTTON)
            .padding_x(Space::Xs)
            .radius(Radius::Md)
            .foreground(Shade::Text)
        })
        .id(does_not_send)
        .disabled(message.is_locked())
        .focuses(&self.field)
        .on_click(takes_back)
        .mount(ctx)
    });
    let says = Column::new()
      .flex_full(1.0, 1.0, None)
      .min_width(0.0)
      .padding_vertical((height::PANE_BUTTON - Type::Label.wrapped_line()) / 2.0)
      .child(says);
    let line = Row::new()
      .id(message.part("editing"))
      .width(ALL)
      .padding_left(Space::Md)
      .padding_top(Space::Md.px() - AROUND_LINE)
      .padding_right(Space::Md.px() - BESIDE_CROSS)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .describe("a11y_role", "status")
      .child(symbol(sign).size(IconSize::Sm))
      .child(says)
      .child(
        Row::new()
          .align_items(Alignment::Center)
          .with_children(does_not_send)
          .child(cross),
      );
    Some(line)
  }

  fn pictures(&self, ctx: &mut Ctx, message: &MessageBox) -> Option<Column> {
    if message.pictures.is_empty() {
      return None;
    }
    let pictures = message.pictures.iter().map(|picture| Attached {
      is_being_prepared: picture.is_being_prepared || message.is_locked(),
      ..picture.clone()
    });
    let rows = Row::new()
      .width(ALL)
      .wrap()
      .spacing(Space::Sm)
      .padding_right(Space::Sm)
      .with_children(pictures);
    let scrolls = ScrollVertical::new(rows)
      .with_scroll_state(self.scrolled.clone())
      .on_scroll(WheelWithin::takes(ctx))
      .middle_button_autoscroll(true)
      .width(ALL)
      .max_height(MOST_ROWS * PICTURE + (MOST_ROWS - 1.0) * Space::Sm.px());
    let has_focus = |is_in| {
      let own = self.has_focus_above.clone();
      move || own.store(is_in, Ordering::Relaxed)
    };
    let above = Column::new()
      .width(ALL)
      .padding_left(Space::Md)
      .padding_top(message.above_content())
      .on_focus(has_focus(true))
      .on_blur(has_focus(false))
      .child(Element::from(scrolls).id(message.part("pictures")));
    Some(above)
  }

  fn words(&self, ctx: &mut Ctx, message: &MessageBox, name: &Arc<str>, goes: Goes) -> Column {
    let is_locked = message.is_locked();
    let above = match message.pictures.is_empty() {
      true => message.above_content(),
      false => Space::Md.px(),
    };
    let takes_wheel = WheelWithin::takes(ctx);
    let look = ctx.theme();
    let ink = |shade: Shade| TextStyle {
      color: look.palette_color(shade),
      ..look.typography_style(Type::Body.wrapped())
    };
    let (edited, moved, left) = (self.naming.clone(), self.naming.clone(), self.naming.clone());
    let is_sent = self.is_sent.clone();
    let (keys, comes_with_a_key) = (self.keys.clone(), self.came_with_a_key.clone());
    let came_with_a_key = self.came_with_a_key.clone();
    let (presses, focus, own) = (self.keys.presses().clone(), self.focus.clone(), self.field.clone());
    let can_name_files = message.can_name_files();
    let field = TextInput::new(message.text.clone())
      .multiline()
      .rows(1, MOST_LINES)
      .text_style(ink(if is_locked { Shade::Soft } else { Shade::Text }))
      .placeholder_style(ink(Shade::Soft))
      .placeholder(&written_out(message.suggested().map_or(&message.hint, |words| words)))
      .controller(self.naming.field.clone())
      .width(ALL)
      .padding_right(Space::Sm)
      .tab_index(0)
      .on_scroll(takes_wheel)
      .describe("a11y_role", "textbox")
      .describe("a11y_name", name.clone())
      .describe("a11y_multiline", "true")
      .describe("a11y_readonly", if is_locked { "true" } else { "false" })
      .on_input(move |event: TextInputEvent| {
        // One that is still held has pressed a button elsewhere, and that has led here.
        let is_of_a_button = came_with_a_key.load(Ordering::Relaxed) && keys.is_held();
        if is_locked || is_of_a_button || is_other_enter(&event.keyboard) {
          event.prevent_default();
          return;
        }
        is_sent.store(false, Ordering::Relaxed);
        if can_name_files {
          edited.hears_edit(&event);
        }
      })
      .on_focus(move || comes_with_a_key.store(true, Ordering::Relaxed))
      .on_caret(move |caret: &CaretInfo| moved.hears_caret(caret))
      .on_blur(move || {
        left.ends();
        // The first one has led here, and what has come below the second one is not meant.
        if presses.are_a_double_click() {
          focus.focus(&own);
        }
      });
    let field = match is_locked {
      true => field,
      false => field.tokens_with(self.naming.in_blue()),
    };
    let hint = self
      .naming
      .counted_in_render(&message.text)
      .and_then(|c| c.counts.hint)
      .map(|hint| {
        let width = message.text.with_untracked(|text| {
          ctx
            .app_ref()
            .measure_text(text, &look.typography_style(Type::Body))
            .width
        });
        Row::new()
          .width(ALL)
          .padding_left(width + Space::Xs.px())
          .pointer_events_none()
          .child(
            Text::new(&written_out(&hint))
              .id(message.part("command-hint"))
              .variant(Type::Body.wrapped())
              .color(Shade::Soft)
              .nowrap()
              .flex_shrink(1.0),
          )
      });
    let rest = message.suggested().map(|suggested| {
      let rest = SuggestedProps {
        id: message.part("suggestion"),
        text: message.text.clone(),
        suggested: suggested.clone(),
      };
      Element::component_keyed::<Rest>(rest.key("rest"), rest)
    });
    let input = Element::from(field)
      .key(message.text.id().to_string())
      .id(message.part("text"));
    Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .padding_left(Space::Md)
      .padding_top(above - LEADING)
      .padding_bottom(Space::Md.px() - LEADING)
      .cursor(CursorIcon::Text)
      .on_key_down(self.sends(message, goes))
      .on_key_down(self.goes_through_the_messages(message))
      .on_key_down(self.takes_the_suggestion(message))
      .on_key_down(self.stays_after_esc())
      .on_paste(pastes(message))
      // Another draft gets another field, or Ctrl+Z would bring back what was written in the one before.
      .child(
        lurq::components::Stack::new()
          .width(ALL)
          .child(input)
          .with_children(hint)
          .with_children(rest),
      )
  }

  fn goes(&self, message: &MessageBox, send: Press) -> Goes {
    let (naming, text, has_pictures) = (self.naming.clone(), message.text.clone(), !message.pictures.is_empty());
    let enters = match message.state {
      State::Ready => Some(send),
      State::NoAccount => Some(Press::SendWithoutAccount),
      State::CannotSend | State::NotYet | State::AwaitsPictures | State::OnItsWay => None,
    };
    let (enters, stays) = (enters.map(|press| message.on(press)), message.stays_as_it_is());
    let has_menu = message.can_name_files();
    let takes_back = message
      .is_taken_back_when_empty()
      .then(|| message.on(Press::DoesNotSend));
    Arc::new(move || {
      let has_something = has_pictures || text.with_untracked(|text| says_something(text));
      if let Some(takes_back) = takes_back.as_ref().filter(|_| !stays && !has_something) {
        return takes_back();
      }
      if stays || !has_something || naming.has_acted(&text) {
        return;
      }
      if naming.can_go(&text) {
        enters.iter().for_each(|enters| enters());
      } else if has_menu {
        naming.says_why_not(&text);
      }
    })
  }

  fn sends(&self, message: &MessageBox, goes: Goes) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let keys = self.keys.clone();
    let card = message.delivery.card_has_enter;
    let ctrl = match message.delivery.can_steer {
      true => self.goes(message, Press::Steer),
      false => goes.clone(),
    };
    let (text, waiting) = (message.text.clone(), message.on(Press::SendWaiting));
    let can_be_for_the_rows = message.edits.is_none() && message.pictures.is_empty();
    move |event: KeyboardEvent| {
      let (has_ctrl, has_other) = match IS_A_MAC {
        true => (event.meta, event.ctrl),
        false => (event.ctrl, event.meta),
      };
      if event.key != "Enter"
        || event.shift
        || event.alt
        || has_other
        || !event.focus_within
        || event.composing
        || (has_ctrl && card)
      {
        return;
      }
      event.stop_propagation();
      event.prevent_default();
      if !keys.is_held() {
        if has_ctrl && can_be_for_the_rows && !text.with_untracked(|text| says_something(text)) {
          waiting();
        } else if has_ctrl {
          ctrl();
        } else {
          goes();
        }
      }
    }
  }

  fn goes_through_the_messages(&self, message: &MessageBox) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let (keys, field, text) = (self.keys.clone(), self.naming.field.clone(), message.text.clone());
    let (clock, on_press, is_locked) = (self.clock.clone(), message.on_press.clone(), message.is_locked());
    move |event: KeyboardEvent| {
      let goes: fn(usize) -> Press = match &*event.key {
        "ArrowUp" => Press::GoesBack,
        "ArrowDown" => Press::GoesForward,
        _ => return,
      };
      let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
      let is_free = event.focus_within && !event.composing && !event.default_prevented();
      if is_locked || !is_plain || !is_free || keys.is_held() || clock.is_open_or_still_drawn() {
        return;
      }
      let end = match &*event.key {
        "ArrowUp" => 0,
        _ => text.with_untracked(String::len),
      };
      if let Some(caret) = unselected_caret_in_shown_row_of(&field, end) {
        on_press(goes(caret));
      }
    }
  }

  fn takes_the_suggestion(&self, message: &MessageBox) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let (keys, naming, text) = (self.keys.clone(), self.naming.clone(), message.text.clone());
    let stands_at = |naming: &Naming, byte: usize| {
      let selection = naming.field.selection();
      selection.is_ok_and(|selection| selection.range().is_empty() && selection.caret == byte)
    };
    let suggested = message.suggested().cloned();
    move |event: KeyboardEvent| {
      let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
      let is_own = matches!(&*event.key, "Tab" | "ArrowRight") && is_plain && event.focus_within;
      let is_free = !event.composing && !event.default_prevented() && !keys.is_held();
      if let Some(words) = &suggested
        && is_own
        && is_free
        && let written = text.get_untracked()
        && let Some(rest) = rest_of(words, &written)
        && (event.key == "Tab" || stands_at(&naming, written.len()))
        && naming.takes_suggestion(written.len(), rest)
      {
        event.stop_propagation();
        event.prevent_default();
      }
    }
  }

  /// lurq takes the focus from a field with Esc.
  fn stays_after_esc(&self) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let (focus, field) = (self.focus.clone(), self.field.clone());
    move |event: KeyboardEvent| {
      if event.key == "Escape" && event.focus_within {
        focus.focus(&field);
      }
    }
  }

  fn controls(&self, ctx: &mut Ctx, message: &MessageBox) -> Row {
    let attach = message.on(Press::Attach);
    let plus = icon_button("plus", &Words::of(ctx).t("message_box.attach"))
      .id(message.part("attach"))
      .disabled(!message.can_attach())
      .focuses(&self.field)
      .on_click(move |_| attach())
      .mount(ctx);
    let note = self.note(ctx, message);
    let least = note.as_ref().map_or(0.0, |_| Space::Xxs.px() + NOTE);
    let later = message.can_be_planned().then(|| {
      let later = SendsLaterProps {
        message: message.clone(),
        naming: self.naming.clone(),
        field: self.field.clone(),
        clock: self.clock.clone(),
        on_send: self.on_later.clone(),
      };
      Element::component_keyed::<SendsLater>(format!("later-{}", message.text.id()), later)
    });
    // Its place is there already while nothing is in the box, or the name of the agent would be cut with the first letter.
    let least = least + later.as_ref().map_or(0.0, |_| Space::Xxs.px() + height::ROW);
    let takes_it = message.suggested().map(|suggested| {
      let takes_it = SuggestedProps {
        id: message.part("takes-suggestion"),
        text: message.text.clone(),
        suggested: suggested.clone(),
      };
      Element::component_keyed::<TakesIt>(takes_it.key("takes"), takes_it)
    });
    let begins = Row::new()
      .flex_full(1.0, 1.0, None)
      .min_width(height::ROW + least)
      .spacing(Space::Xxs)
      .align_items(Alignment::Center)
      .child(plus)
      .with_children(later)
      .with_children(takes_it)
      .with_children(note);
    let goes = GoProps {
      message: message.clone(),
      naming: self.naming.clone(),
      field: self.field.clone(),
    };
    // The components have keys, or they would be made anew and lose the focus as pictures come and go before them.
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      // The symbol of the plus stands below the text, and its button is wider.
      .padding_left(Space::Md.px() - (height::ROW - PLUS) / 2.0)
      .padding_right(Space::Sm)
      .child(begins)
      .child(
        Column::new()
          .flex_shrink(1.0)
          .shrink_limit(ShrinkLimit::Content)
          .child(Element::component_keyed::<Agent>("agent", Draws(message.agent.clone()))),
      )
      .child(Element::component_keyed::<Go>(message.text.id().to_string(), goes))
  }

  fn note(&self, ctx: &mut Ctx, message: &MessageBox) -> Option<Element> {
    let (many, words) = (message.pictures.len(), Words::of(ctx));
    let of_command = || {
      let counted = self.naming.counted_in_render(&message.text)?;
      counted.counts.note.filter(|_| counted.can_go)
    };
    let awaited = message
      .pictures
      .iter()
      .filter(|picture| picture.is_being_prepared)
      .count();
    let (symbol, says) = match message.state {
      State::AwaitsPictures if awaited > 0 => (Some(spinner()), words.t_count("message_box.preparing", awaited)),
      State::AwaitsPictures => (Some(spinner()), words.t("message_box.choosing")),
      State::OnItsWay if many > 0 => (Some(spinner()), words.t_count("message_box.preparing", many)),
      _ if many > 0 && message.sees_no_pictures => (
        Some(symbol("image-off").size(IconSize::Sm)),
        words.t("message_box.cannot_see"),
      ),
      _ => (None, of_command()?),
    };
    let note = Row::new()
      .id(message.part("note"))
      .flex_shrink(1.0)
      .min_width(NOTE)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .describe("a11y_role", "status")
      .with_children(symbol)
      .child(cut(&says, Type::Label, &self.note).color(Shade::Soft));
    Some(tip(&says).when_cut(&self.note).mount(ctx, note))
  }
}

fn unselected_caret_in_shown_row_of(field: &TextInputController, byte: usize) -> Option<usize> {
  let selection = field.selection().ok()?;
  let (caret, there) = (field.caret_point(selection.caret).ok()?, field.caret_point(byte).ok()?);
  let is_in_it = (caret.y - there.y).abs() < caret.height / 2.0;
  (selection.range().is_empty() && is_in_it).then_some(selection.caret)
}

/// lurq makes a new line with each Enter, whatever is held beside it. It is refused here and not where the key comes, for Ctrl+Enter
/// can belong to a card on the page.
fn is_other_enter(event: &KeyboardEvent) -> bool {
  let is_new_line = event.shift && !(event.ctrl || event.alt || event.meta);
  // Of what an input method writes the key is the text.
  event.key == "Enter" && !event.composing && !is_new_line
}

/// Cells of a table and letters of a document lie in the clipboard as a picture as well, but are meant as the text.
fn pastes(message: &MessageBox) -> impl Fn(PasteEvent) + Send + Sync + 'static {
  let (on_press, is_locked) = (message.on_press.clone(), message.is_locked());
  move |event: PasteEvent| {
    let press = match event.image() {
      _ if !event.files().is_empty() => Press::Files(event.files().to_vec()),
      _ if event.text().is_some_and(|text| !text.is_empty()) => return,
      Some(image) => Press::Pasted(image.clone()),
      None => return,
    };
    event.stop_propagation();
    event.prevent_default();
    if !is_locked {
      on_press(press);
    }
  }
}

#[derive(Clone)]
struct Asks {
  number: Signal<u64>,
  field: ElementRef,
}

impl PartialEq for Asks {
  fn eq(&self, other: &Self) -> bool {
    self.number.id() == other.number.id()
  }
}

/// By itself, so that the box does not render because somebody asks for the focus.
struct Asked {
  known: AtomicU64,
}

impl Component for Asked {
  type Props = Asks;

  fn create(_: &mut Ctx) -> Self {
    Self {
      known: AtomicU64::new(0),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let asks = ctx.props::<Asks>().clone();
    let number = asks.number.get();
    if self.known.swap(number, Ordering::Relaxed) != number {
      ctx.focus(&asks.field);
    }
    Row::new().absolute_position(0.0, 0.0)
  }
}

#[derive(Clone)]
struct Draws(Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>);

impl PartialEq for Draws {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

struct Agent;

impl Component for Agent {
  type Props = Draws;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Draws(draws) = ctx.props::<Draws>().clone();
    draws(ctx)
  }
}

fn told(says: &str) -> Text {
  Text::new(says).variant(Type::Label.wrapped()).color(Shade::Soft)
}

/// By itself, because "tomorrow" is "today" at midnight.
struct ForItsTime {
  clock: Clock,
}

impl Component for ForItsTime {
  type Props = Times;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (times, words) = (ctx.props::<Times>(), Words::of(ctx));
    let (now, zone) = (self.clock.by_the_minute(), self.clock.zone());
    let (key, when) = match times.every {
      None => ("message_box.changing_planned", words.for_time(times.next, now, &zone)),
      Some(_) => ("message_box.changing_series", words.planned(times, now, &zone)),
    };
    told(&words.t_args(key, [("when", when)]))
  }
}

#[derive(Clone)]
struct SendsLaterProps {
  message: MessageBox,
  naming: Naming,
  field: ElementRef,
  clock: Handle,
  on_send: Arc<dyn Fn(When) + Send + Sync>,
}

impl PartialEq for SendsLaterProps {
  fn eq(&self, other: &Self) -> bool {
    self.message == other.message
  }
}

/// By itself, because it comes with the first letter.
struct SendsLater {
  has_words: Memo<bool>,
}

impl Component for SendsLater {
  type Props = SendsLaterProps;

  fn create(ctx: &mut Ctx) -> Self {
    let text = ctx.props::<SendsLaterProps>().message.text.clone();
    Self {
      has_words: ctx.memo(move || text.with(|text| says_something(text))),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let SendsLaterProps {
      message,
      naming,
      field,
      clock,
      on_send,
    } = ctx.props::<SendsLaterProps>().clone();
    let has_something = !message.pictures.is_empty() || self.has_words.get();
    let counted = naming.counted_in_render(&message.text);
    let hint = has_something && message.delivery.can_steer && counted.is_none() && message.state == State::Ready;
    let can_wait = counted.is_none_or(|counted| counted.can_go && !counted.acts());
    let is_disabled = message.state != State::Ready || !can_wait;
    // lurq takes the focus from what is dimmed, but not from its menu.
    if !has_something || is_disabled && !clock.is_open() {
      goes_on_without_the_clock(ctx, &clock, &field);
    }
    let later = has_something.then(|| SendLater {
      id: message.part("later").into(),
      above: naming.anchor().clone(),
      handle: clock,
      times: match &message.edits {
        Some(Edits::Planned(times)) => Some(times.clone()),
        _ => None,
      },
      is_disabled,
      on_send,
    });
    let row = Row::new()
      .align_items(Alignment::Center)
      .with_children(later.map(Element::from));
    if !hint {
      return row;
    }
    row
      .flex_full(1.0, 1.0, None)
      .min_width(height::ROW)
      .spacing(Space::Sm)
      .child(ctx.mount_keyed::<KeyHint>(
        "steer",
        KeyHintProps {
          id: message.part("steer"),
          says: steers(ctx),
        },
      ))
  }
}

fn steers(ctx: &Ctx) -> Arc<str> {
  let words = Words::of(ctx);
  words.t_args("message_box.steer", [("keys", words.t(CTRL_ENTER))])
}

/// What of the suggestion is still to be written, if it begins with what is.
fn rest_of<'s>(suggested: &'s str, text: &str) -> Option<&'s str> {
  suggested.strip_prefix(text).filter(|rest| !rest.is_empty())
}

#[derive(Clone)]
struct SuggestedProps {
  id: String,
  text: Signal<String>,
  suggested: Arc<str>,
}

impl PartialEq for SuggestedProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.text.id(), &self.suggested) == (&other.id, other.text.id(), &other.suggested)
  }
}

impl SuggestedProps {
  /// The memos of both know only the text and the suggestion they began with.
  fn key(&self, name: &str) -> String {
    format!("{name}-{}-{}", self.text.id(), self.suggested)
  }
}

struct Rest {
  written: Memo<Option<usize>>,
}

impl Component for Rest {
  type Props = SuggestedProps;

  fn create(ctx: &mut Ctx) -> Self {
    let SuggestedProps { text, suggested, .. } = ctx.props::<SuggestedProps>().clone();
    let written = move |text: &String| rest_of(&suggested, text).map(|_| text.len());
    Self {
      written: ctx.memo(move || text.with(&written).filter(|written| *written > 0)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Some(written) = self.written.get() else {
      return Row::new();
    };
    let SuggestedProps { id, suggested, .. } = ctx.props::<SuggestedProps>().clone();
    let (written, rest) = suggested.split_at(written);
    let look = ctx.theme();
    let ink = |color| TextStyle {
      color,
      ..look.typography_style(Type::Body.wrapped())
    };
    // The field breaks its lines without knowing the rest of a word, and so a line may end here as well.
    let spans = [
      RichTextSpan::new(format!("{written}\u{200b}"), ink(Color::new(0, 0, 0, 0))),
      RichTextSpan::new(written_out(rest), ink(look.palette_color(Shade::Soft))),
    ];
    Row::new()
      .width(ALL)
      .padding_right(Space::Sm)
      .pointer_events_none()
      .child(Text::rich(spans).id(id).flex_shrink(1.0))
  }
}

/// By itself, because it goes with the first letter that the suggestion does not have.
struct TakesIt {
  is_possible: Memo<bool>,
}

impl Component for TakesIt {
  type Props = SuggestedProps;

  fn create(ctx: &mut Ctx) -> Self {
    let SuggestedProps { text, suggested, .. } = ctx.props::<SuggestedProps>().clone();
    Self {
      is_possible: ctx.memo(move || text.with(|text| rest_of(&suggested, text).is_some())),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    if !self.is_possible.get() {
      return Row::new();
    }
    let hint = KeyHintProps {
      id: ctx.props::<SuggestedProps>().id.clone(),
      says: Words::of(ctx).t("message_box.takes_suggestion"),
    };
    Row::new()
      .flex_full(1.0, 1.0, None)
      .min_width(0.0)
      .align_items(Alignment::Center)
      .child(ctx.mount::<KeyHint>(hint))
  }
}

#[derive(Clone, PartialEq)]
struct KeyHintProps {
  id: String,
  says: Arc<str>,
}

struct KeyHint {
  space: ElementRef,
  width: Signal<f32>,
}

impl Component for KeyHint {
  type Props = KeyHintProps;

  fn create(_: &mut Ctx) -> Self {
    let space = ElementRef::new();
    let width = Signal::new(0.0);
    space.observe_rect_before_paint({
      let width = width.clone();
      move |rect| set(&width, rect.width)
    });
    Self { space, width }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let KeyHintProps { id, says } = ctx.props::<KeyHintProps>().clone();
    let fits = self.width.get() >= crate::woken::wide(ctx.app_ref(), &says, Type::Caption);
    let label = fits.then(|| crate::rows::noted(&says, Type::Caption, Shade::Soft).id(id));
    Row::new()
      .ref_element(self.space.clone())
      .flex_full(1.0, 1.0, None)
      .min_width(0.0)
      .with_children(label)
  }
}

#[derive(Clone)]
struct GoProps {
  message: MessageBox,
  naming: Naming,
  field: ElementRef,
}

impl PartialEq for GoProps {
  fn eq(&self, other: &Self) -> bool {
    self.message == other.message
  }
}

#[derive(Clone, Copy, PartialEq)]
enum Last {
  Send,
  Stop,
  TakeBack,
}

/// By itself, because it changes with the first letter.
struct Go {
  has_words: Memo<bool>,
  keys: Keys,
  button: ElementRef,
  stop_beside: ElementRef,
  was_square: AtomicBool,
  is_square_pressed: Arc<AtomicBool>,
  after_a_press: Timeout,
  after_its_end: Timeout,
}

impl Component for Go {
  type Props = GoProps;

  fn create(ctx: &mut Ctx) -> Self {
    let text = ctx.props::<GoProps>().message.text.clone();
    let rested = ctx.signal(());
    let mut renders_after = |time| {
      let rested = rested.clone();
      ctx.create_timeout(time, move || rested.set(()))
    };
    Self {
      after_a_press: renders_after(AFTER_A_PRESS),
      after_its_end: renders_after(DOUBLE),
      has_words: ctx.memo(move || text.with(|text| says_something(text))),
      keys: Keys::of(ctx),
      button: ElementRef::new(),
      stop_beside: ElementRef::new(),
      was_square: AtomicBool::new(false),
      is_square_pressed: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let GoProps { message, naming, field } = ctx.props::<GoProps>().clone();
    let is_empty = message.pictures.is_empty() && !self.has_words.get();
    let takes_back = is_empty && message.is_taken_back_when_empty();
    let has_something = !is_empty || takes_back;
    let last = match message.agent_works {
      true if !has_something => Last::Stop,
      false if message.is_locked() => Last::TakeBack,
      _ => Last::Send,
    };
    let sends = last == Last::Send;
    let stops_beside = message.agent_works && sends;
    let has_turned = self.was_square.swap(!sends, Ordering::Relaxed) == sends;
    if has_turned {
      self.turns(sends, message.agent_works);
    }
    // An Enter that is meant for the square must not send. And lurq takes the focus from what is dimmed.
    if has_turned && sends && has_focus(&self.button) {
      ctx.focus(if stops_beside { &self.stop_beside } else { &field });
    }
    if !stops_beside && has_focus(&self.stop_beside) {
      ctx.focus(if last == Last::Stop { &self.button } else { &field });
    }
    let rests = self.after_a_press.is_active() || self.after_its_end.is_active();
    let counted = naming.counted_in_render(&message.text);
    let why_not = counted.as_ref().filter(|_| sends);
    let why_not = why_not.and_then(|counted| naming.why_not(ctx, &counted.counts));
    let can_go = counted.as_ref().is_none_or(|counted| counted.can_go);
    let acts = sends && counted.as_ref().is_some_and(Counted::acts);
    let is_ready = message.state == State::Ready || (acts || takes_back) && !message.stays_as_it_is();
    let can = !sends || is_ready && !rests && has_something && can_go;
    let (name, label, press) = match last {
      Last::Send if takes_back => ("send", "message_box.does_not_send", Press::DoesNotSend),
      Last::Send => ("send", "message_box.send", Press::Send),
      Last::Stop => ("stop", "common.stop", Press::Stop),
      Last::TakeBack => ("take-back", "message_box.take_back", Press::TakeBack),
    };
    let (id, words) = (message.part(name), Words::of(ctx));
    let (control, on_press, text) = (
      self.keys.presses().control(&id),
      message.on(press),
      message.text.clone(),
    );
    let is_square_pressed = self.is_square_pressed.clone();
    let button = round(&words.t(label))
      .id(&*id)
      .ref_element(self.button.clone())
      .disabled(!can)
      .focuses(&field)
      .on_click(move |_| {
        if control.hears() {
          is_square_pressed.store(!sends, Ordering::Relaxed);
          if !(sends && naming.has_acted(&text)) {
            on_press();
          }
        }
      });
    let button = match sends {
      true => button.icon("arrow-up"),
      false => with_a_square(button, Shade::OnStrong),
    };
    let button = match (why_not, message.state) {
      (Some(why_not), _) => button.tooltip(tip(&why_not)),
      (None, State::NoAccount) if sends && !takes_back => button.tooltip(tip(&words.t("common.add_account_first"))),
      (None, _) if sends && !acts && !takes_back && message.delivery.queue_after.is_some() => {
        let agent = message.delivery.queue_after.as_deref().unwrap_or_default();
        button.tooltip(tip(&words.t_args("message_box.queue", [("agent", written_out(agent))])))
      }
      _ => button,
    };
    // It comes and goes, and is mounted after the one that is always there.
    let button = button.mount(ctx);
    let stop = stops_beside.then(|| {
      let id = message.part("stop");
      let button = round(&words.t("common.stop"))
        .variant(ButtonVariant::Secondary)
        .style(ButtonPart::Root, |root| root.background(Shade::Raised2))
        .id(&*id)
        .ref_element(self.stop_beside.clone())
        .focuses(&field)
        .on_click(self.keys.presses().once(&id, message.on(Press::Stop)));
      with_a_square(button, Shade::Text).mount(ctx)
    });
    Row::new().spacing(Space::Sm).with_children(stop).child(button)
  }
}

fn round(label: &str) -> Button {
  Button::new(label)
    .variant(ButtonVariant::Primary)
    .size(ButtonSize::Sm)
    .shape(ButtonShape::Pill)
    .icon_only(true)
}

/// None of the symbols is a filled square. The ground of this one is, and hides its lines.
fn with_a_square(button: Button, shade: Shade) -> Button {
  button.icon("square").style(ButtonPart::Icon, move |mark| {
    mark.square(STOP).radius(STOP_CORNER).background(shade)
  })
}

impl Go {
  fn turns(&self, sends: bool, agent_works: bool) {
    let is_square_pressed = self.is_square_pressed.swap(false, Ordering::Relaxed);
    self.after_a_press.cancel();
    self.after_its_end.cancel();
    match is_square_pressed {
      _ if !sends => {}
      true => self.after_a_press.start(),
      // Somebody has begun to write, so nobody aims at the Stop that was here.
      false if agent_works => {}
      false => self.after_its_end.start(),
    }
  }
}

/// Not asked by the clock as it goes: with the whole page, that would take the focus from where the next one has just put it.
fn goes_on_without_the_clock(ctx: &Ctx, clock: &Handle, field: &ElementRef) {
  if has_focus(clock.button()) || clock.is_open_or_still_drawn() {
    clock.leads_back_to_its_button_no_more();
    ctx.focus(field);
  }
}

fn has_focus(button: &ElementRef) -> bool {
  button.focus_signal().get_untracked()
}

pub fn add_account(ctx: &Ctx, is_needed: bool) -> Button {
  let add = plain(&Words::of(ctx).t("message_box.add_account")).size(ButtonSize::Sm);
  match is_needed {
    true => add.style(ButtonPart::Label, |label| label.foreground(Shade::Attention)),
    false => add,
  }
}

/// What is cut becomes a tooltip only with `.mount(ctx)`.
pub fn agent_picker(agent: &str, model: &str, is_open: bool) -> Button {
  let (symbol, agent, model) = (words::agent_symbol(agent), written_out(agent), written_out(model));
  let (name, label) = (ElementRef::new(), ElementRef::new());
  let symbol = icon(symbol).size(IconSize::Sm).color(Shade::Text);
  let mut begins = Row::new()
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(symbol);
  if !model.is_empty() {
    let name = cut(&agent, Type::Name, &name).color(Shade::Text);
    begins = begins.child(name.max_width(LONGEST_AGENT));
  }
  let (says, of, shade, whole) = match model.is_empty() {
    true => (&agent, Type::Name, Shade::Text, agent.to_string()),
    false => (&model, Type::Label, Shade::Soft, format!("{agent} · {model}")),
  };
  plain(says)
    .size(ButtonSize::Sm)
    .leading(begins)
    .trailing(icon("chevron-down").size(IconSize::Xs).color(Shade::Soft))
    .style(ButtonPart::Root, |root| match is_open {
      true => root.background(Shade::Raised2),
      false => root,
    })
    .style(ButtonPart::Label, |label| label.typography(of).foreground(shade))
    .label_ref(label.clone())
    .tooltip(tip(&whole).when_cut(&name).when_cut(&label))
}

fn cut(text: &str, of: Type, label: &ElementRef) -> Text {
  Text::new(text)
    .variant(of)
    .nowrap()
    .text_overflow(TextOverflow::Elipsis)
    .min_width(0.0)
    .flex_shrink(1.0)
    .ref_element(label.clone())
}
