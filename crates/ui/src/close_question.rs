use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Text};
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use lurq::ui::{Button, ButtonSize};

use crate::browser::small_box::{buttons, card, over_the_page};
use crate::controls::{main, quiet};
use crate::keys::Keys;
use crate::theme::{Space, Type};

/// It needs what it fills to have a height, and takes the focus as it comes.
pub(crate) struct CloseQuestion {
  first: ElementRef,
  asked: Ref<Option<u64>>,
  keys: Keys,
}

pub(crate) struct Asked<A> {
  pub id: &'static str,
  pub says: Arc<str>,
  pub answers: Answers<A>,
  /// What Esc answers.
  pub keeps: A,
  /// The focus goes into it again when this is another number than before.
  pub asks_for_focus: u64,
  pub on_press: Arc<dyn Fn(A) + Send + Sync>,
}

pub(crate) struct Choice<A> {
  pub id: &'static str,
  pub says: Arc<str>,
  pub answer: A,
  /// The button that has the focus, so Enter answers this.
  pub is_main: bool,
}

pub(crate) enum Answers<A> {
  Beside([Choice<A>; 2]),
  Below { width: f32, choices: [Choice<A>; 3] },
}

impl<A: Copy> Answers<A> {
  fn main(&self) -> Option<A> {
    let choices: &[Choice<A>] = match self {
      Self::Beside(choices) => choices,
      Self::Below { choices, .. } => choices,
    };
    choices.iter().find(|choice| choice.is_main).map(|choice| choice.answer)
  }
}

impl CloseQuestion {
  pub fn create(ctx: &mut Ctx) -> Self {
    Self {
      first: ElementRef::new(),
      asked: ctx.create_ref(None),
      keys: Keys::of(ctx),
    }
  }

  pub fn drawn<A: Copy + Send + Sync + 'static>(&self, ctx: &Ctx, asked: Asked<A>) -> Column {
    if self.asked.get() != Some(asked.asks_for_focus) {
      self.asked.set(Some(asked.asks_for_focus));
      ctx.focus(&self.first);
    }
    let button = |choice: Choice<A>| -> Button {
      let (on_press, answer) = (asked.on_press.clone(), choice.answer);
      let presses = self.keys.presses().once(choice.id, move || on_press(answer));
      let button = match choice.is_main {
        true => main(&choice.says).ref_element(self.first.clone()),
        false => quiet(&choice.says),
      };
      button.size(ButtonSize::Sm).id(choice.id).on_click(presses)
    };
    let on_key = {
      let (keys, on_press) = (self.keys.clone(), asked.on_press.clone());
      let (keeps, main) = (asked.keeps, asked.answers.main());
      move |event: KeyboardEvent| {
        let is_plain = !(event.ctrl || event.alt || event.shift || event.meta);
        let answer = match &*event.key {
          "Escape" => Some(keeps),
          "Enter" if is_plain && !event.focus_takes_enter => main,
          _ => None,
        };
        if let Some(answer) = answer.filter(|_| event.focus_within && !keys.is_held()) {
          event.stop_propagation();
          event.prevent_default();
          on_press(answer);
        }
      }
    };
    let says = Text::new(&asked.says).variant(Type::Label.wrapped());
    let card = card(asked.id, asked.says.clone()).child(says);
    let card = match asked.answers {
      Answers::Beside(choices) => card.child(buttons(choices.map(|choice| Element::from(button(choice))))),
      Answers::Below { width, choices } => {
        let choices = choices.map(|choice| Element::from(button(choice).full_width(true)));
        let below = Column::new().spacing(Space::Sm).with_children(choices);
        card.width(width).child(below)
      }
    };
    // Wherever one presses in it, it has the keys from then on.
    over_the_page()
      .focusable(true)
      .tab_stop(false)
      .padding(Space::Lg)
      .on_key_down(on_key)
      .child(card)
  }
}
