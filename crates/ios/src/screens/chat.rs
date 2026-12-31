use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;
use lurq::node::Element;
use simpleharness_ui::theme::Shade;

use super::asks::AskSheet;
use super::chat_menu::{Bar, Menu, OverTheChat};
use super::delete_chat::DeleteSheet;
use crate::look::{BAR, MARGIN};
use crate::made_up::{Chat, Project};
use crate::parts::ALL;
use crate::parts::bar::screen;
use crate::parts::message_box::{AT_REST, MessageBox, UNDER};
use crate::parts::talk::Talk;
use crate::phone::Phone;

#[derive(Clone, PartialEq)]
pub struct Shown {
  pub phone: Phone,
  pub id: String,
}

impl Shown {
  #[track_caller]
  pub fn chat(&self) -> (&Project, &Chat) {
    self
      .phone
      .world
      .chat(&self.id)
      .expect("only a chat that is there is opened")
  }
}

pub struct ChatScreen {
  scrolled: ScrollState,
  bottom: ElementRef,
  covered: Signal<f32>,
  menu: Menu,
}

impl Component for ChatScreen {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let scrolled = ScrollState::new();
    scrolled.set_sticks_to_end(true);
    let shown = ctx.props::<Shown>();
    let menu = Menu::new(shown);
    let (sent, follows) = (shown.phone.live(&shown.id).sent.clone(), scrolled.clone());
    ctx.on_effect(move || {
      sent.with(|_| ());
      follows.scroll_to_bottom_pending();
    });
    let bottom = ElementRef::new();
    let covered = Signal::new(AT_REST + UNDER);
    let (tells, follows) = (covered.clone(), scrolled.clone());
    bottom.observe_rect_before_paint(move |rect| {
      if tells.get_untracked() != rect.height {
        // A talk that was shorter than the screen does not stick to its end by itself.
        follows.stick_to_bottom_if_near_end(1.0);
        tells.set(rect.height);
      }
    });
    Self {
      scrolled,
      bottom,
      covered,
      menu,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let safe = ctx.safe_area();
    let talk = Column::new()
      .width(ALL)
      .padding_top(safe.top + BAR + MARGIN)
      .padding_horizontal(MARGIN)
      .child(ctx.mount::<Talk>(shown.clone()))
      .child(ctx.mount::<Room>(Covered(self.covered.clone())));
    let talk = ScrollVertical::new(talk)
      .with_scroll_state(self.scrolled.clone())
      .id("talk")
      .size(ALL, ALL);
    let menu = &self.menu;
    let top = ctx.mount::<Bar>(menu.clone());
    let bottom = Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(self.bottom.clone())
      .child(ctx.mount::<MessageBox>(menu.clone()));
    let both = Stack::new()
      .size(ALL, ALL)
      .child(screen(Shade::Panel, talk, top, Some(bottom.into())))
      .child(ctx.mount::<OverTheChat>(menu.clone()));
    Column::new()
      .size(ALL, ALL)
      .child(both)
      .child(ctx.mount::<AskSheet>(shown))
      .child(ctx.mount::<DeleteSheet>(menu.clone()))
  }
}

#[derive(Clone)]
struct Covered(Signal<f32>);

impl PartialEq for Covered {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

/// Below the talk, so that its end comes out from under the message box however high that is.
struct Room;

impl Component for Room {
  type Props = Covered;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let covered = ctx.props::<Covered>().0.get();
    Row::new().id("room").height(covered + MARGIN)
  }
}
