use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::app::theme::IconSize;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::border::Border;
use lurq::node::{Element, Outline};
use lurq::ui::{Input, InputPart, MenuKeys, Recipe};

use crate::signals::set;
use crate::theme::{Shade, Space, Type, height};

#[derive(Clone)]
#[must_use = "it is an element once it is put into one"]
pub struct Search {
  id: Option<Arc<str>>,
  placeholder: Arc<str>,
  text: Signal<String>,
  keys: MenuKeys,
}

impl Search {
  pub(super) fn new(placeholder: &str, text: &Signal<String>, keys: &MenuKeys) -> Self {
    Self {
      id: None,
      placeholder: placeholder.into(),
      text: text.clone(),
      keys: keys.clone(),
    }
  }

  pub fn id(mut self, id: &str) -> Self {
    self.id = Some(id.into());
    self
  }
}

impl From<Search> for Element {
  fn from(search: Search) -> Self {
    Element::component_keyed::<Field>("search", search)
  }
}

impl PartialEq for Search {
  fn eq(&self, other: &Self) -> bool {
    let of = |search: &Self| (search.text.id(), search.keys.field().focus_signal().id());
    (&self.id, &self.placeholder) == (&other.id, &other.placeholder) && of(self) == of(other)
  }
}

struct Field {
  text: Signal<String>,
}

impl Component for Field {
  type Props = Search;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      text: ctx.props::<Search>().text.clone(),
    }
  }

  fn on_unmounted(&self) {
    set(&self.text, String::new());
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Search {
      id, placeholder, keys, ..
    } = ctx.props::<Search>().clone();
    let mut field = Input::new(self.text.clone())
      .label(&placeholder)
      .placeholder(&placeholder)
      .icon("search")
      .full_width(true)
      .rules(&without_box());
    if let Some(id) = id {
      field = field.id(id);
    }
    Column::new()
      .on_key_down(move |event: KeyboardEvent| {
        if !event.focus_within || keys.key_down(&event) {
          return;
        }
        // With no line to choose it would reach the field, which gives the focus away with it.
        if event.key == "Enter" && !event.composing {
          event.prevent_default();
        }
      })
      .child(field)
  }
}

fn without_box() -> Recipe {
  let none = || Border::inside(0.0, Shade::Raised);
  Recipe::new()
    .base(InputPart::Root, |s| s.gap(Space::Sm))
    .base(InputPart::Icon, |s| s.square(IconSize::Md))
    .base(InputPart::Control, |s| {
      s.height(height::ROW)
        .padding_x(Space::Sm)
        .background(Shade::Raised)
        .border(none())
        .typography(Type::Label)
    })
    .hovered(InputPart::Control, |s| s.border(none()))
    .focus_visible(InputPart::Control, |s| {
      s.border(none()).outline(Outline::new(0.0, Shade::Raised))
    })
}
