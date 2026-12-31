use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::asks::AskSheet;
use crate::look::{BAR, MARGIN};
use crate::made_up::{Chat, Project};
use crate::parts::ALL;
use crate::parts::bar::{screen, with_title};
use crate::parts::buttons::round_glass;
use crate::parts::message_box::{AT_REST, MessageBox, UNDER};
use crate::parts::talk::Talk;
use crate::phone::Phone;
use crate::stubs::Stub;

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
}

impl Component for ChatScreen {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let scrolled = ScrollState::new();
    scrolled.set_sticks_to_end(true);
    let shown = ctx.props::<Shown>();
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
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let words = Words::of(ctx);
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
    let more = round_glass(ctx, "more", words.t("talk.more"), "ellipsis", || {
      Stub::ChatMenu.stands_in();
    });
    let (project, chat) = shown.chat();
    let top = with_title(ctx, Shade::Panel, &chat.title, Some(&project.name), Some(more));
    let bottom = Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(self.bottom.clone())
      .child(ctx.mount::<MessageBox>(shown.clone()));
    let sheet = ctx.mount::<AskSheet>(shown);
    Column::new()
      .size(ALL, ALL)
      .child(screen(Shade::Panel, talk, top, Some(bottom.into())))
      .child(sheet)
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
