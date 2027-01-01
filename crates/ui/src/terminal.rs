mod above;
mod area;
mod cells;
mod closing;
mod cursor;
mod hands;
mod ink;
#[cfg(feature = "driven")]
mod recorded;
mod rows;
mod screen;
mod strips;
mod typed;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Column;
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::terminal::{Input, Runs, Shell, Size, Types};

use self::above::Above;
use self::area::{Area, TerminalArea};
use self::closing::{Question, TerminalQuestion};
#[cfg(feature = "driven")]
pub use self::recorded::Recorded;
pub use self::screen::Screen;
pub use self::strips::AboveTask;
use self::strips::{Strip, TerminalStrip};
use crate::keys::Stroke;

const ALL: Dimension = Dimension::Pct(100.0);

/// It needs what it fills to have a height, and keeps every key but F6 while the focus is in its screen.
#[derive(Clone)]
pub struct Terminal {
  pub folder: Arc<str>,
  pub shell: Shell,
  pub types: Types,
  pub screen: Screen,
  /// The screen gets the focus when this is another number than before, and never for 0.
  pub asks_for_focus: u64,
  pub closing: Option<Closing>,
  /// Which keys copy and paste: [`IS_A_MAC`](crate::keys::IS_A_MAC), but in a test.
  pub is_a_mac: bool,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

/// The person wants it closed while something still runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closing {
  pub runs: Runs,
  /// The focus goes into the question again when this is another number than before.
  pub asks_for_focus: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
  /// Once as it comes, and then whenever another size has room. Before the first one no terminal can be opened.
  Fits(Size),
  Types(Input),
  /// [`Screen::look`] has another answer than before.
  Looks,
  TakeOver,
  GiveBack,
  StartAgain,
  ToBackground,
  Closes(Closes),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closes {
  InBackground,
  Keep,
  AndEnds,
}

impl PartialEq for Terminal {
  fn eq(&self, other: &Self) -> bool {
    (&self.folder, &self.shell, &self.types, &self.closing)
      == (&other.folder, &other.shell, &other.types, &other.closing)
      && (self.asks_for_focus, self.is_a_mac) == (other.asks_for_focus, other.is_a_mac)
      && self.screen.is(&other.screen)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Terminal> for Element {
  fn from(terminal: Terminal) -> Self {
    Element::component_keyed::<Whole>("terminal", terminal)
  }
}

struct Whole {
  screen: ElementRef,
  asked: Ref<u64>,
  answers: Arc<dyn Fn(Closes) + Send + Sync>,
}

impl Component for Whole {
  type Props = Terminal;

  fn create(ctx: &mut Ctx) -> Self {
    let (screen, focus) = (ElementRef::new(), ctx.focus_handle());
    let on_press = ctx.props::<Terminal>().on_press.clone();
    let answers = {
      let screen = screen.clone();
      move |answer| {
        if answer == Closes::Keep {
          focus.focus(&screen);
        }
        on_press(Does::Closes(answer));
      }
    };
    Self {
      screen,
      asked: ctx.create_ref(0),
      answers: Arc::new(answers),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Terminal {
      folder,
      shell,
      types,
      screen,
      asks_for_focus,
      closing,
      is_a_mac,
      on_press,
    } = ctx.props::<Terminal>().clone();
    if self.asked.get() != asks_for_focus {
      self.asked.set(asks_for_focus);
      if asks_for_focus != 0 && closing.is_none() {
        ctx.focus(&self.screen);
      }
    }
    let runs = match &shell {
      Shell::Works(runs) => Some(runs.clone()),
      _ => None,
    };
    let area = Area {
      screen,
      element: self.screen.clone(),
      works: runs.is_some() && closing.is_none(),
      is_asked: closing.is_some(),
      is_a_mac,
      on_press: on_press.clone(),
    };
    let above = Above {
      folder: folder.clone(),
      runs,
      is_asked: closing.is_some(),
      screen: self.screen.clone(),
      on_press: on_press.clone(),
    };
    let strip = Strip {
      folder,
      shell,
      types,
      screen: self.screen.clone(),
      on_press,
    };
    let strip = strip
      .is_there()
      .then(|| Element::component_keyed::<TerminalStrip>("strip", strip));
    let question = closing.map(|closing| {
      let question = Question {
        closing,
        on_press: self.answers.clone(),
      };
      Element::component_keyed::<TerminalQuestion>("closing", question)
    });
    // Elsewhere in the window Ctrl+Enter sends what is written.
    let keeps = {
      let (screen, sends) = (self.screen.clone(), Stroke::on("Ctrl+Enter", is_a_mac));
      move |event: KeyboardEvent| {
        if event.focus_within && !screen.focused() && sends.is(&event) {
          event.stop_propagation();
        }
      }
    };
    Column::new()
      .id("terminal")
      .size(ALL, ALL)
      .on_key_down(keeps)
      .child(above)
      .with_children(strip)
      .child(
        Column::new()
          .width(ALL)
          .flex(1.0)
          .min_height(0.0)
          .child(Element::component_keyed::<TerminalArea>("area", area))
          .with_children(question),
      )
  }
}
