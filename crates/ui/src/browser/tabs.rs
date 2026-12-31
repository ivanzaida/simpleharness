use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{self, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::{CursorIcon, Element, FocusGroup};
use lurq::ui::{ButtonPart, ButtonSize, Recipe};

use super::{ALL, line};
use crate::controls::{focus, icon_button, plain, symbol, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::menu::{Handle, item, menu};
use crate::pane::in_one_line;
use crate::rows::cut;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::agent_symbol;

const HIGH: f32 = 40.0;
const WIDEST: f32 = 208.0;
const SYMBOL: f32 = 14.0;
const CROSS: f32 = 14.0;
const AROUND_THE_NAME: f32 = 4.0 * Space::Sm.px() + SYMBOL + CROSS;
const MORE: f32 = 52.0;
const ROOM_BEFORE_THE_FIRST_FRAME: f32 = 520.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
  You,
  YouAndAgents,
  Agent(Arc<str>),
}

impl Who {
  pub(crate) fn symbol(&self) -> &'static str {
    match self {
      Self::You => "user",
      Self::YouAndAgents => "users",
      Self::Agent(agent) => agent_symbol(agent),
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
  pub number: u64,
  /// `None` for one that goes nowhere yet.
  pub name: Option<Arc<str>>,
  pub who: Who,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnTab {
  Front(u64),
  Close(u64),
}

#[derive(Clone)]
pub struct Tabs {
  pub tabs: Arc<[Tab]>,
  pub front: u64,
  /// Made once, in `create`: a new one in each `render` would render the tabs each time.
  pub on_press: Arc<dyn Fn(OnTab) + Send + Sync>,
}

impl PartialEq for Tabs {
  fn eq(&self, other: &Self) -> bool {
    (&self.tabs, self.front) == (&other.tabs, other.front) && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Tabs> for Element {
  fn from(tabs: Tabs) -> Self {
    Element::component_keyed::<Drawn>("browser-tabs", tabs)
  }
}

struct Drawn {
  row: ElementRef,
  width: Signal<f32>,
  more: Handle,
}

impl Component for Drawn {
  type Props = Tabs;

  fn create(ctx: &mut Ctx) -> Self {
    let (row, width) = (ElementRef::new(), ctx.signal(ROOM_BEFORE_THE_FIRST_FRAME));
    row.observe_rect_before_paint({
      let width = width.clone();
      move |rect| set(&width, rect.width)
    });
    Self {
      row,
      width,
      more: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Tabs { tabs, front, on_press } = ctx.props::<Tabs>().clone();
    let words = Words::of(ctx);
    let names: Vec<Arc<str>> = tabs
      .iter()
      .map(|tab| match &tab.name {
        Some(name) => in_one_line(name).into(),
        None => words.t("browser.new_page"),
      })
      .collect();
    let scale = ctx.theme().text_scale();
    let widths = names.iter().map(|name| {
      let text = ctx.app_ref().measure_text(name, &Type::Label.style()).width;
      (text * scale + AROUND_THE_NAME).ceil().min(WIDEST)
    });
    let widths: Vec<f32> = widths.collect();
    let at = tabs.iter().position(|tab| tab.number == front).unwrap_or_default();
    let shown = that_fit(&widths, at, self.width.get() - 2.0 * Space::Sm.px(), MORE);
    let drawn = shown.iter().map(|at| {
      let shown = Shown {
        tab: tabs[*at].clone(),
        name: names[*at].clone(),
        is_front: tabs[*at].number == front,
        on_press: on_press.clone(),
      };
      Element::component_keyed::<OneTab>(shown.tab.number.to_string(), shown)
    });
    let drawn = Row::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .focus_group(FocusGroup::horizontal().one_stop(true))
      .describe("a11y_role", "tablist")
      .describe("a11y_name", words.t("browser.tabs.pages"))
      .with_children(drawn.collect::<Vec<_>>());
    let hidden: Vec<usize> = (0..tabs.len()).filter(|at| !shown.contains(at)).collect();
    let row = Row::new()
      .id("browser-tabs")
      .ref_element(self.row.clone())
      .width(ALL)
      .height(HIGH)
      .flex_shrink(0.0)
      .padding_horizontal(Space::Sm)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .border_bottom(line())
      .child(drawn);
    if hidden.is_empty() {
      self.more.close();
      return row;
    }
    let label = words.t_count("browser.tabs.more", hidden.len());
    let button = plain(&words.number(hidden.len()))
      .size(ButtonSize::Sm)
      .leading(symbol("chevrons-right").size(IconSize::Sm))
      .style(ButtonPart::Label, |label| label.typography(Type::Label))
      .rules(&Recipe::new().describe("a11y_name", label.clone()))
      .tooltip(tip(&label));
    let button = self.more.on(button).id("browser-more-pages").mount(ctx);
    let lines = hidden.iter().map(|at| {
      let (tab, on_press) = (&tabs[*at], on_press.clone());
      let number = tab.number;
      item(&names[*at])
        .leading(symbol(tab.who.symbol()))
        .id(format!("browser-page-{number}"))
        .on_select(move || on_press(OnTab::Front(number)))
    });
    let menu = menu(&self.more)
      .id("browser-pages")
      .grows()
      .placement(Placement::BottomEnd)
      .lines(lines);
    row.child(button).child(menu)
  }
}

/// In their order. The one in front is always among them.
pub(crate) fn that_fit(widths: &[f32], front: usize, room: f32, more: f32) -> Vec<usize> {
  let gap = Space::Xs.px();
  let needs = |these: &[usize]| these.iter().map(|at| widths[*at] + gap).sum::<f32>() - gap;
  let all: Vec<usize> = (0..widths.len()).collect();
  if needs(&all) <= room {
    return all;
  }
  let room = room - more - gap;
  let mut shown = vec![front];
  for at in all.into_iter().filter(|at| *at != front) {
    shown.push(at);
    if needs(&shown) > room {
      shown.pop();
      break;
    }
  }
  shown.sort_unstable();
  shown
}

#[derive(Clone)]
struct Shown {
  tab: Tab,
  name: Arc<str>,
  is_front: bool,
  on_press: Arc<dyn Fn(OnTab) + Send + Sync>,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    (&self.tab, &self.name, self.is_front) == (&other.tab, &other.name, other.is_front)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct OneTab;

impl Component for OneTab {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown {
      tab: Tab { number, who, .. },
      name,
      is_front,
      on_press,
    } = ctx.props::<Shown>().clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let id = format!("browser-tab-{number}");
    let once = |id: &str, press: OnTab| {
      let on_press = on_press.clone();
      keys.presses().once(id, move || on_press(press))
    };
    let cross = {
      let id = format!("browser-close-{number}");
      let closes = once(&id, OnTab::Close(number));
      icon_button("x", &words.t_args("browser.tabs.close", [("page", &name)]))
        .size(ButtonSize::Xs)
        .style(ButtonPart::Root, |root| root.square(CROSS).radius(Radius::Sm))
        .on_click(closes)
        .id(id)
        .mount(ctx)
    };
    let cross = Row::new()
      .cursor(CursorIcon::Default)
      .on_click(|event: MouseEvent| event.stop_propagation())
      .child(cross);
    let of_the_name = if is_front { Shade::Text } else { Shade::Soft };
    let tab = components::Button::empty()
      .id(id.clone())
      .describe("a11y_role", "tab")
      .describe("a11y_name", name.clone())
      .describe("a11y_selected", if is_front { "true" } else { "false" })
      .tab_index(0)
      .focus_entry(is_front)
      .stops_inside(true)
      .focus_visible(|style| style.outline(focus()))
      .hovered(|style| style.background(Shade::Raised2))
      .cursor(CursorIcon::Pointer)
      .max_width(WIDEST)
      .flex_shrink(1.0)
      .min_width(0.0)
      .height(height::ROW)
      .padding_horizontal(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .rounded(Radius::Md)
      .on_click(once(&id, OnTab::Front(number)))
      .on_mouse_click(MouseButton::Middle, {
        let on_press = on_press.clone();
        move |_: MouseEvent| on_press(OnTab::Close(number))
      })
      .child(symbol(who.symbol()).size(IconSize::Sm).color(of_the_name))
      .child(cut(&name, Type::Label).color(of_the_name))
      .child(cross);
    match is_front {
      true => tab.background(Shade::Raised2),
      false => tab,
    }
  }
}
