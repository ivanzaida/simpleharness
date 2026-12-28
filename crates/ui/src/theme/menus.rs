use std::sync::Arc;

use lurq::animation::{Keyframes, KeyframesId};
use lurq::app::theme::{BorderSize, IconSize, MotionDuration, MotionEasing, ShadowStyle, ThemeDefinition};
use lurq::node::CursorIcon;
use lurq::node::border::Border;
use lurq::ui::{
  FADE_OUT, Length, Menu, MenuItem, MenuItemPart, MenuItemState, MenuPart, PartAnimation, Recipe, Selector,
};

use super::{NOT_NOW, Radius, Shade, Space, Type, height};
use crate::menu;

const GROWS: KeyframesId = KeyframesId::new(1);

pub fn grows() -> Keyframes {
  Keyframes::new(GROWS)
    .frame(0.0, |frame| {
      frame.opacity(0.0).scale(0.97);
    })
    .frame(1.0, |frame| {
      frame.opacity(1.0).scale(1.0);
    })
}

pub fn look(look: &mut ThemeDefinition) {
  look.ui.set_recipe::<Menu>(surface());
  look.ui.set_recipe::<MenuItem>(line());
  look.ui.set_renderer::<MenuItem>(Arc::new(menu::draw_line));
}

fn surface() -> Recipe {
  Recipe::new()
    .base(MenuPart::Panel, |s| {
      s.padding_x(Space::Xs)
        .padding_y(Space::Xs)
        .gap(Space::Xxs)
        .radius(Radius::Xl)
        .background(Shade::Raised)
        .foreground(Shade::Text)
        .border(Border::inside(BorderSize::Sm, Shade::Line))
        .shadow(ShadowStyle::Md)
        .enter(PartAnimation::new(GROWS, MotionDuration::Base, MotionEasing::Enter))
        .exit(PartAnimation::new(FADE_OUT, MotionDuration::Fast, MotionEasing::Exit))
        .reduced_enter(None)
        .reduced_exit(None)
    })
    .base(MenuPart::Separator, |s| s.padding_x(Space::Sm).padding_y(Space::Xs))
    .base(MenuPart::SeparatorLine, |s| {
      s.height(menu::DIVIDER).background(Shade::Raised2)
    })
    .base(MenuPart::Label, |s| {
      s.padding_x(Space::Sm)
        .padding_y((height::ROW - Type::Label.line()) / 2.0)
        .typography(Type::Label)
        .foreground(Shade::Soft)
    })
    .base(MenuPart::Scroll, |s| s.gap(Space::Xxs))
}

fn line() -> Recipe {
  let recipe = Recipe::new()
    .base(MenuItemPart::Root, |s| {
      s.height(height::ROW)
        .padding_x(Space::Sm)
        .gap(Space::Sm)
        .radius(Radius::Md)
        .foreground(Shade::Text)
        .cursor(CursorIcon::Pointer)
    })
    .base(MenuItemPart::Icon, |s| s.square(IconSize::Md).foreground(Shade::Soft))
    .base(MenuItemPart::Label, |s| s.typography(Type::Label))
    .base(MenuItemPart::Detail, |s| s.typography(Type::Label).foreground(Shade::Soft))
    .base(MenuItemPart::Shortcut, |s| {
      s.typography(Type::Label).foreground(Shade::Soft)
    })
    .state(menu::QUIET, MenuItemPart::Label, |s| s.foreground(Shade::Soft))
    .state(menu::CODE, MenuItemPart::Label, |s| s.typography(Type::Code))
    .state(menu::TROUBLE, MenuItemPart::Detail, |s| s.foreground(Shade::Attention))
    .when(
      Selector::new().state(menu::HELPS).state(menu::QUIET),
      MenuItemPart::Label,
      |s| s.foreground(Shade::Text),
    )
    .when(
      Selector::new().state(menu::HELPS).state(menu::QUIET),
      MenuItemPart::Detail,
      |s| s.foreground(Shade::Soft),
    )
    .state(menu::CHOICE, MenuItemPart::Root, |s| {
      s.height(Length::Auto).padding_y(Space::Sm)
    })
    .hovered(MenuItemPart::Root, |s| s.background(Shade::Raised2))
    .focus_visible(MenuItemPart::Root, |s| s.background(Shade::Raised2))
    // The keys can have left the line that the pointer still rests on, and then Enter does not choose that one.
    .when(
      Selector::new().state(menu::KEYED).hovered(),
      MenuItemPart::Root,
      |s| s.background(Shade::Raised),
    )
    .state(MenuItemState::Active, MenuItemPart::Root, |s| s.background(Shade::Raised2))
    .when(
      Selector::new().state(MenuItemState::Active).hovered(),
      MenuItemPart::Root,
      |s| s.background(Shade::Raised2),
    )
    .state(MenuItemState::Disabled, MenuItemPart::Root, |s| s.cursor(CursorIcon::Default))
    .when(
      Selector::new().state(MenuItemState::Disabled).hovered(),
      MenuItemPart::Root,
      |s| s.background(Shade::Raised),
    );
  let recipe = [MenuItemPart::Icon, MenuItemPart::Leading, MenuItemPart::Label]
    .into_iter()
    .fold(recipe, |recipe, part| {
      let dimmed = recipe.state(MenuItemState::Disabled, part, |s| s.opacity(NOT_NOW));
      let reads_well = Selector::new().state(menu::NOT_DIMMED).state(MenuItemState::Disabled);
      dimmed.when(reads_well, part, |s| s.opacity(1.0))
    });
  menu::TOLD.into_iter().fold(recipe, |recipe, state| {
    recipe.state(state, menu::told(state), |s| s.opacity(1.0))
  })
}
