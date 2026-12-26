use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::ButtonSize;

use super::Press;
use crate::controls::{icon_button, symbol};
use crate::i18n::Words;
use crate::menu::{Handle, Menu, choice, item, menu};
use crate::theme::{Space, Type, height};
use crate::under_box::MODES;

const OF_THE_PAGE: f32 = 240.0;
const PERCENT: f32 = 40.0;

type OnPress = Arc<dyn Fn(Press) + Send + Sync>;

pub(super) fn who_may_work(words: &Words, handle: &Handle, is_shared: bool, on_press: &OnPress) -> Menu {
  let whose = [
    (
      false,
      "user",
      "browser-only-you",
      "browser.who.you",
      "browser.who.you_say",
    ),
    (
      true,
      "users",
      "browser-you-and-agents",
      "browser.who.agents",
      "browser.who.agents_say",
    ),
  ];
  let lines = whose.map(|(shares, sign, id, name, says)| {
    let on_press = on_press.clone();
    choice(sign, &words.t(name), &words.t(says))
      .id(id)
      .checked(shares == is_shared)
      .on_select(move || on_press(Press::Shares(shares)))
  });
  menu(handle)
    .id("browser-who-menu")
    .width(MODES)
    .placement(Placement::BottomEnd)
    .items(lines)
}

pub(super) struct OfPage {
  pub has_page: bool,
  pub zoom: Option<u16>,
  pub can_be_closed: bool,
}

pub(super) fn of_the_page(words: &Words, handle: &Handle, of: &OfPage, on_press: &OnPress) -> Menu {
  let line = |sign: &'static str, id: &'static str, label: &str, press: Press| {
    let on_press = on_press.clone();
    item(label)
      .leading(symbol(sign))
      .id(id)
      .disabled(!of.has_page)
      .on_select(move || on_press(press.clone()))
  };
  let mut menu = menu(handle)
    .id("browser-menu")
    .width(OF_THE_PAGE)
    .placement(Placement::BottomEnd)
    .item(line(
      "external-link",
      "browser-open-outside",
      &words.t("browser.menu.open"),
      Press::OpenOutside,
    ))
    .item(line(
      "copy",
      "browser-copy-address",
      &words.t("browser.menu.copy"),
      Press::CopyAddress,
    ));
  if let Some(percent) = of.zoom {
    let zoom = ZoomLine {
      percent,
      on_press: on_press.clone(),
    };
    menu = menu.child(Element::component_keyed::<Zoom>("browser-zoom", zoom));
  }
  menu = menu.item(line(
    "log-out",
    "browser-sign-out",
    &words.t("browser.menu.sign_out"),
    Press::SignOut,
  ));
  match of.can_be_closed {
    true => menu.item(line(
      "x",
      "browser-close-page",
      &words.t("browser.menu.close"),
      Press::Close,
    )),
    false => menu,
  }
}

#[derive(Clone)]
struct ZoomLine {
  percent: u16,
  on_press: OnPress,
}

impl PartialEq for ZoomLine {
  fn eq(&self, other: &Self) -> bool {
    self.percent == other.percent && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct Zoom;

impl Component for Zoom {
  type Props = ZoomLine;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ZoomLine { percent, on_press } = ctx.props::<ZoomLine>().clone();
    let words = Words::of(ctx);
    // Unlike other buttons these are pressed several times in a row, so each press counts.
    let mut button = |sign: &'static str, id: &'static str, label: &str, press: Press| {
      let on_press = on_press.clone();
      icon_button(sign, label)
        .size(ButtonSize::Xs)
        .id(id)
        .on_click(move |_| on_press(press.clone()))
        .mount(ctx)
    };
    let smaller = button(
      "minus",
      "browser-zoom-out",
      &words.t("browser.menu.zoom_out"),
      Press::ZoomOut,
    );
    let larger = button(
      "plus",
      "browser-zoom-in",
      &words.t("browser.menu.zoom_in"),
      Press::ZoomIn,
    );
    let says = words.t_args("browser.menu.zoom_percent", [("percent", percent)]);
    Row::new()
      .height(height::ROW)
      .padding_left(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(symbol("zoom-in"))
      .child(Text::new(&words.t("browser.menu.zoom")).variant(Type::Label).nowrap())
      .child(Row::new().flex(1.0))
      .child(smaller)
      .child(
        Row::new()
          .width(PERCENT)
          .justify(Justify::Center)
          .child(Text::new(&says).variant(Type::Label).nowrap()),
      )
      .child(larger)
  }
}
