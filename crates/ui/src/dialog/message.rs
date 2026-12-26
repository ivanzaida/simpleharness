use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Row};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{MessageBoxRole, MessageBoxView};

use crate::controls::{main, plain, quiet};
use crate::theme::Space;

const ALL: Dimension = Dimension::Pct(100.0);

/// lurq begins with the button that says yes. A page can ask at the moment in which somebody presses Enter, so here the focus
/// is on what changes nothing.
pub(crate) fn draw_message(view: &MessageBoxView) -> Element {
  let cancel = view.find(MessageBoxRole::Cancel);
  let begins = cancel.or(view.find(MessageBoxRole::Default)).unwrap_or_default();
  let has_default = view.find(MessageBoxRole::Default).is_some();
  // The one that is recommended stands last.
  let mut order: Vec<usize> = (0..view.answers.len()).collect();
  order.sort_by_key(|index| match view.answers[*index].role {
    MessageBoxRole::Plain => 0,
    MessageBoxRole::Cancel if has_default => 1,
    MessageBoxRole::Destructive => 2,
    MessageBoxRole::Cancel | MessageBoxRole::Default => 3,
  });
  let buttons = order.into_iter().map(|index| {
    let (answer, press) = (&view.answers[index], view.press(index));
    let button = match answer.role {
      MessageBoxRole::Default => main(&answer.label),
      MessageBoxRole::Cancel => quiet(&answer.label),
      MessageBoxRole::Plain | MessageBoxRole::Destructive => plain(&answer.label),
    };
    let button = Element::from(button.on_click(move |_| press()));
    match index == begins {
      true => Element::component_with::<Begins>((), vec![button]),
      false => button,
    }
  });
  let buttons = Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .justify(Justify::End)
    .with_children(buttons.collect::<Vec<_>>());
  // One that only says something has no answer that changes nothing, and lurq then does not hear Esc.
  let closes = (cancel.is_none() && view.answers.len() == 1).then(|| view.press(0));
  let content = Column::new()
    .width(ALL)
    .spacing(Space::Lg)
    .on_key_down(move |event: KeyboardEvent| {
      if event.key == "Escape"
        && let Some(closes) = &closes
      {
        event.stop_propagation();
        event.prevent_default();
        closes();
      }
    })
    .child(view.text())
    .with_children(view.checkbox())
    .child(buttons);
  view.dialog(content)
}

struct Begins {
  button: ElementRef,
}

impl Component for Begins {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let button = ElementRef::new();
    ctx.focus(&button);
    Self { button }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Row::new()
      .ref_element(self.button.clone())
      .with_children(ctx.children().to_vec())
  }
}
