use std::sync::Arc;

use lurq::app::theme::{BorderSize, ThemeDefinition};
use lurq::node::border::Border;
use lurq::ui::{Dialog, DialogPart, Length, MessageBox, MessageBoxPart, Recipe};

use super::{Radius, Shade, Space, Type, height};
use crate::dialog;

pub fn look(look: &mut ThemeDefinition) {
  look.ui.set_recipe::<Dialog>(sheet());
  look.ui.set_renderer::<Dialog>(Arc::new(dialog::draw_dialog));
  look.ui.patch::<MessageBox>(messages);
  look
    .ui
    .set_renderer::<MessageBox>(Arc::new(|view| dialog::draw_message(&view)));
}

/// What a page of the browser asks.
fn messages(rules: Recipe) -> Recipe {
  use MessageBoxPart::{Description, Detail, DetailLabel, Panel, Text, Title};
  rules
    .base(Panel, |s| s.width(dialog::NARROW).padding_x(0.0).padding_y(0.0))
    .base(Text, |s| s.gap(Space::Sm))
    .base(Title, |s| s.typography(Type::Title.wrapped()))
    .base(Description, |s| s.typography(Type::Label.wrapped()))
    .base(DetailLabel, |s| s.typography(Type::Label).foreground(Shade::Soft))
    .base(Detail, |s| {
      s.typography(Type::Code.wrapped())
        .background(Shade::Raised)
        .foreground(Shade::Soft)
    })
}

fn sheet() -> Recipe {
  Recipe::new()
    .base(DialogPart::Veil, |s| s.background(Shade::Scrim))
    .base(DialogPart::Panel, |s| {
      s.width(dialog::WIDTH)
        .background(Shade::Panel)
        .foreground(Shade::Text)
        .border(Border::inside(BorderSize::Sm, Shade::Line))
        .radius(Radius::Xxl)
    })
    .base(DialogPart::Header, |s| {
      s.gap(Space::Sm)
        .padding_x(Space::Xl)
        .padding_top(Space::Xl)
        .padding_bottom(Space::Lg)
    })
    // One line of the title is level with the cross.
    .base(DialogPart::Text, |s| s.padding_top((height::ROW - Type::Title.wrapped_line()) / 2.0))
    .base(DialogPart::Title, |s| s.typography(Type::Title.wrapped()))
    .base(DialogPart::Body, |s| s.gap(Space::Lg).padding_x(Space::Xl))
    .base(DialogPart::Separator, |s| {
      s.width(Length::Fill).height(1.0).background(Shade::Line)
    })
    .base(DialogPart::Footer, |s| {
      s.gap(Space::Sm)
        .padding_x(Space::Xl)
        .padding_top(Space::Lg)
        .padding_bottom(Space::Xl)
    })
    .state(dialog::QUESTION, dialog::asks(), |s| s.opacity(1.0))
}
