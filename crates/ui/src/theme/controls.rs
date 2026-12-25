use std::sync::Arc;

use lurq::app::events::MouseEvent;
use lurq::app::theme::{
  CaretHeight, ControlSize, IconSize, OpacityLevel, PaletteColor, ThemeDefinition, ThemeFocusRing,
};
use lurq::components::{Column, Row, Stack};
use lurq::core::ElementRef;
use lurq::layout::layout_kind::Justify;
use lurq::layout::scrollbar::ScrollBarStyle;
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::border::Border;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, HitTestBehavior};
use lurq::ui::{
  Button, ButtonPart, ButtonSize, ButtonState, ButtonVariant, ButtonView, Field, FieldPart, FieldState, Input,
  InputPart, InputView, Name, PasswordInput, PasswordInputPart, PasswordInputView, Recipe, SegmentedControl,
  SegmentedControlPart, SegmentedControlState, Selector, Switch, SwitchPart, SwitchState, TextBoxState, Textarea,
  TextareaPart, Tooltip, TooltipPart, TooltipState,
};

use super::{NOT_NOW, Radius, Shade, Space, Type, has_symbol, height, icon};
use crate::controls::{CHOOSER, CODE, KEYED, MENU, ON, TIP, edge, edge_in_focus};

const NOTHING: Color = Color::new(0, 0, 0, 0);

const SYMBOL: IconSize = IconSize::Sm;
const CHEVRON: f32 = 12.0;
const KNOB: f32 = 12.0;
const KEY_ON_STRONG: f32 = 0.7;
const SCROLL_THUMB: f32 = 4.0;

pub fn look(look: &mut ThemeDefinition) {
  look.focus_ring = ThemeFocusRing {
    width: 2.0,
    offset: 0.0,
    color: Shade::Focus.into(),
  };
  look.caret = look.caret.with_width(1.0).with_height(CaretHeight::TextBand);
  look.scrollbar = scrollbar();
  look.ui.patch::<Button>(buttons);
  look.ui.set_renderer::<Button>(Arc::new(|view| {
    for name in view.icon.iter().chain(&view.trailing_icon) {
      has_symbol(name);
    }
    match view.loading {
      true => busy(view),
      false => view.render(),
    }
  }));
  look.ui.patch::<Switch>(switches);
  look.ui.patch::<SegmentedControl<()>>(segments);
  look.ui.patch::<Input>(inputs);
  look.ui.set_renderer::<Input>(Arc::new(|view| {
    if let Some(name) = &view.icon {
      has_symbol(name);
    }
    with_symbol(view)
  }));
  look.ui.patch::<Textarea>(growing);
  look
    .ui
    .patch::<PasswordInput>(|rules| rules.base(PasswordInputPart::Mask, |s| s.letter_spacing(0.0)));
  look
    .ui
    .set_renderer::<PasswordInput>(Arc::new(|view| match view.has_toggle() {
      true => view.render(),
      false => locked(view),
    }));
  look.ui.patch::<Field>(fields);
  look.ui.patch::<Tooltip>(tips);
}

fn buttons(rules: Recipe) -> Recipe {
  use ButtonPart::{Icon, Label, Root, Spinner, Trailing};
  let busy = |variant| Selector::new().variant(variant).state(ButtonState::Loading);
  rules
    .base(Root, |s| {
      s.padding_x(Space::Md)
        .gap(Space::Sm)
        .radius(Radius::Lg)
        .cursor(CursorIcon::Pointer)
    })
    .base(Icon, |s| s.square(SYMBOL))
    .base(Spinner, |s| s.square(SYMBOL))
    .variant(ButtonVariant::Ghost, Root, |s| s.foreground(Shade::Soft))
    // Only lurq's own dialogs have one, and it stands there where ours have a quiet one.
    .variant(ButtonVariant::Outline, Root, |s| {
      s.background(Shade::Raised2).border(Border::inside(0.0, NOTHING))
    })
    .when(
      Selector::new().variant(ButtonVariant::Outline).hovered(),
      Root,
      |s| s.background(Shade::QuietHover),
    )
    .size(ButtonSize::Sm, Root, |s| s.padding_x(Space::Sm))
    .state(ButtonState::Pill, Root, |s| s.radius(Radius::Full))
    .state(ButtonState::IconOnly, Root, |s| s.padding_x(0.0))
    .state(ButtonState::IconOnly, Icon, |s| s.square(IconSize::Md))
    .state(ButtonState::IconOnly, Spinner, |s| s.square(IconSize::Md))
    .when(
      Selector::new().size(ButtonSize::Xs).state(ButtonState::IconOnly),
      Icon,
      |s| s.square(SYMBOL),
    )
    .when(
      Selector::new().size(ButtonSize::Xs).state(ButtonState::IconOnly),
      Spinner,
      |s| s.square(SYMBOL),
    )
    .state(ON, Root, |s| s.background(Shade::Raised).foreground(Shade::Text))
    .state(MENU, Root, |s| s.padding_x(Space::Md))
    .when(Selector::new().size(ButtonSize::Xs).state(MENU), Root, |s| {
      s.height(height::PANE_BUTTON)
    })
    .state(MENU, Label, |s| s.typography(Type::Label))
    .state(MENU, Icon, |s| s.square(CHEVRON).foreground(Shade::Soft))
    .state(MENU, Spinner, |s| s.square(CHEVRON).foreground(Shade::Soft))
    .state(KEYED, Trailing, |s| s.foreground(Shade::Soft))
    .when(
      Selector::new().variant(ButtonVariant::Primary).state(KEYED),
      Trailing,
      |s| s.foreground(Shade::OnStrong).opacity(KEY_ON_STRONG),
    )
    .state(CHOOSER, Root, |s| {
      s.padding_x(Space::Md)
        .background(Shade::Frame)
        .border(edge(Shade::Edge))
    })
    .state(CHOOSER, Label, |s| s.typography(Type::Label))
    .state(CHOOSER, Icon, |s| s.square(SYMBOL).foreground(Shade::Soft))
    .state(ButtonState::Loading, Root, |s| {
      s.opacity(1.0).cursor(CursorIcon::Default)
    })
    .when(busy(ButtonVariant::Primary), Root, |s| s.opacity(NOT_NOW))
    .state(ButtonState::Disabled, Root, |s| {
      s.opacity(OpacityLevel::Disabled).cursor(CursorIcon::Default)
    })
    .when(Selector::new().state(ButtonState::Loading).pressed(), Root, |s| {
      s.veil(NOTHING)
    })
    .when(Selector::new().state(CHOOSER).hovered(), Root, |s| {
      s.background(Shade::Frame).veil(PaletteColor::StateHover)
    })
    .when(Selector::new().state(CHOOSER).focus_visible(), Root, |s| {
      s.outline(edge_in_focus(Shade::Focus))
    })
    .when(busy(ButtonVariant::Primary).hovered(), Root, |s| {
      s.background(Shade::Strong)
    })
    .when(busy(ButtonVariant::Secondary).hovered(), Root, |s| {
      s.background(Shade::Raised2)
    })
    .when(busy(ButtonVariant::Ghost).hovered(), Root, |s| {
      s.background(NOTHING).foreground(Shade::Soft)
    })
    .when(busy(ButtonVariant::Ghost).state(ON).hovered(), Root, |s| {
      s.background(Shade::Raised).foreground(Shade::Text)
    })
}

/// The spinner takes the place of the symbol, or of the words where there is none, so that nothing beside the button
/// moves.
fn busy(mut view: ButtonView) -> Element {
  let root = view
    .root()
    .describe("a11y_name", view.label.clone())
    .describe("a11y_busy", "true")
    // Or whatever the button stands in would take the press.
    .on_click(|event: MouseEvent| event.stop_propagation());
  let spinner = view.spinner();
  if view.icon_only {
    return root.child(spinner).into();
  }
  let says = match view.description() {
    Some(more) => Column::new().spacing(Space::Xxs).child(view.label()).child(more).into(),
    None => view.label(),
  };
  let words = Row::new()
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .flex_full(if view.fill_label { 1.0 } else { 0.0 }, 1.0, None)
    .min_width(0.0)
    .with_children(view.leading.take())
    .child(says)
    .with_children(view.trailing.take());
  match (view.icon, view.trailing_icon) {
    (Some(_), _) => root
      .child(spinner)
      .child(words)
      .with_children(view.trailing_icon())
      .into(),
    (None, Some(_)) => root.child(words).child(spinner).into(),
    (None, None) => root
      .child(
        Stack::new()
          .stack_align(StackAlignment::Center)
          .flex_shrink(1.0)
          .min_width(0.0)
          .child(words.opacity(0.0))
          .child(spinner),
      )
      .into(),
  }
}

fn switches(rules: Recipe) -> Recipe {
  use SwitchPart::{Label, Thumb, Track};
  let on = || Selector::new().state(SwitchState::On);
  rules
    .base(Track, |s| s.width(28.0).height(16.0).padding_x(Space::Xxs))
    .base(Thumb, |s| s.square(KNOB).background(Shade::Soft))
    .base(Label, |s| s.typography(Type::Label))
    .state(SwitchState::On, Thumb, |s| s.background(Shade::OnStrong))
    .hovered(Track, |s| s.veil(PaletteColor::StateHover))
    .pressed(Track, |s| s.veil(PaletteColor::StatePressed))
    .when(on().hovered(), Track, |s| s.background(Shade::StrongHover))
    .when(on().pressed(), Track, |s| s.background(Shade::Strong))
}

fn segments(rules: Recipe) -> Recipe {
  use SegmentedControlPart::{Root, Segment, Thumb};
  let over_the_thumb = Selector::new()
    .state(SegmentedControlState::Selected)
    .state(SegmentedControlState::Thumb);
  rules
    .base(Root, |s| {
      s.height(ControlSize::Lg)
        .padding_x(Space::Xxs)
        .padding_y(Space::Xxs)
        .gap(Space::Xxs)
        .radius(Radius::Lg)
        .background(Shade::Frame)
    })
    .base(Segment, |s| {
      s.padding_x(Space::Md).radius(Radius::Md).cursor(CursorIcon::Pointer)
    })
    .base(Thumb, |s| s.radius(Radius::Md).background(Shade::Raised2))
    .state(SegmentedControlState::Selected, Segment, |s| {
      s.background(Shade::Raised2)
    })
    .when(over_the_thumb, Segment, |s| s.background(NOTHING))
    .state(SegmentedControlState::Disabled, Segment, |s| {
      s.cursor(CursorIcon::Default)
    })
    .pressed(Segment, |s| s.veil(PaletteColor::StatePressed))
}

fn inputs(rules: Recipe) -> Recipe {
  use InputPart::{Control, Icon};
  boxes(rules, Control)
    .base(Control, |s| s.typography(Type::Label))
    .base(Icon, |s| s.square(SYMBOL).foreground(Shade::Soft))
    .state(CODE, Control, |s| s.typography(Type::Code))
}

fn growing(rules: Recipe) -> Recipe {
  use TextareaPart::Control;
  boxes(rules, Control).base(Control, |s| {
    s.typography(Type::Label.wrapped())
      .padding_y(Space::Sm)
      .min_height(ControlSize::Lg)
  })
}

fn boxes(rules: Recipe, control: impl Into<Name>) -> Recipe {
  let control = control.into();
  let wrong = || Selector::new().state(TextBoxState::Invalid);
  rules
    .base(control, |s| s.radius(Radius::Lg).background(Shade::Frame))
    .hovered(control, |s| s.border(edge(Shade::Edge)))
    .focus_visible(control, |s| s.outline(edge_in_focus(Shade::Focus)))
    .state(TextBoxState::Invalid, control, |s| s.border(edge(Shade::Attention)))
    .when(wrong().hovered(), control, |s| s.border(edge(Shade::Attention)))
    .when(wrong().focus_visible(), control, |s| {
      s.outline(edge_in_focus(Shade::Attention))
    })
    .state(TextBoxState::ReadOnly, control, |s| {
      s.background(NOTHING).border(edge(Shade::Edge)).foreground(Shade::Soft)
    })
}

fn with_symbol(view: InputView) -> Element {
  let Some(symbol) = view.icon() else {
    return view.render();
  };
  let text = ElementRef::new();
  Stack::new()
    .stack_align(StackAlignment::CenterStart)
    .part(&view.part(InputPart::Root))
    .child(view.control().ref_element(text.clone()))
    .child(leads_to(&text, symbol))
    .into()
}

/// lurq lets the pointer through to the text, and would show the cursor of a text over what is none.
fn leads_to(text: &ElementRef, symbol: Row) -> Row {
  symbol
    .hit_test(HitTestBehavior::Auto)
    .cursor(CursorIcon::Default)
    .focuses(text)
    // Or the text would lose the focus until the button is let go.
    .focusable(false)
}

fn locked(view: PasswordInputView) -> Element {
  let symbol = view.theme().icon_size_value(SYMBOL);
  let text = ElementRef::new();
  let control = view
    .control()
    .padding_end(Space::Md.px() + symbol + Space::Sm.px())
    .ref_element(text.clone());
  let lock = Row::new()
    .width(Dimension::Pct(100.0))
    .padding_end(Space::Md)
    .align_items(Alignment::Center)
    .justify(Justify::End)
    .hit_test(HitTestBehavior::ContentOnly)
    .child(leads_to(
      &text,
      Row::new().child(icon("lock").size(SYMBOL).color(Shade::Soft)),
    ));
  Stack::new()
    .stack_align(StackAlignment::CenterStart)
    .part(&view.input.part(InputPart::Root))
    .child(control)
    .child(lock)
    .into()
}

fn fields(rules: Recipe) -> Recipe {
  use FieldPart::{Body, Description, Label, Optional, Root};
  rules
    .base(Root, |s| s.gap(Space::Sm))
    .base(Body, |s| s.gap(Space::Sm))
    .base(Label, |s| s.gap(Space::Sm))
    .base(Optional, |s| s.typography(Type::Label))
    .base(Description, |s| s.typography(Type::Caption.wrapped()))
    .state(FieldState::Invalid, Description, |s| s.foreground(Shade::Attention))
}

fn tips(rules: Recipe) -> Recipe {
  use TooltipPart::{Label, Note, Panel, Shortcut};
  rules
    .base(Panel, |s| {
      s.background(Shade::Raised)
        .foreground(Shade::Text)
        .border(edge(Shade::Edge))
        .radius(Radius::Md)
        .padding_x(Space::Sm)
        .padding_y(Space::Xs)
        .gap(Space::Sm)
        .max_width(TIP)
    })
    .base(Label, |s| s.typography(Type::Caption))
    .state(TooltipState::Multiline, Label, |s| {
      s.typography(Type::Caption.wrapped())
    })
    .base(Note, |s| s.typography(Type::Caption.wrapped()).foreground(Shade::Soft))
    .base(Shortcut, |s| {
      s.typography(Type::Caption)
        .padding_x(0.0)
        .background(NOTHING)
        .foreground(Shade::Soft)
    })
}

/// The bar is wider than what is seen of it, for four pixels are hard to catch.
fn scrollbar() -> ScrollBarStyle {
  let around = Space::Xxs.px();
  ScrollBarStyle {
    width: SCROLL_THUMB + 2.0 * around,
    thumb_inset: around,
    padding: around,
    thumb_radius: SCROLL_THUMB / 2.0,
    thumb_role: Some(Shade::Edge.into()),
    thumb_hovered_color: Some(Shade::Soft.into()),
    ..ScrollBarStyle::default()
  }
}
