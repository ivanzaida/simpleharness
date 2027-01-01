use std::collections::HashMap;
use std::mem;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::{CursorIcon, Element, FocusGroup};
use lurq::ui::{ButtonPart, ButtonSize, Recipe};

use super::choices::Choice;
use super::{ALL, in_one_line, line};
use crate::controls::{Tipped, focus, icon_button, plain, symbol, tip};
use crate::dot::Dot;
use crate::i18n::Words;
use crate::keys::{Keys, Stroke};
use crate::menu::{Handle, Line, item, menu};
use crate::rows::{Tip, cut};
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, height};

const WIDEST: f32 = 160.0;
const SYMBOL: f32 = 14.0;
const ABOVE_THE_SYMBOL: f32 = (height::ROW - SYMBOL) / 2.0;
const CROSS: f32 = 14.0;
const AROUND_THE_NAME: f32 = 4.0 * Space::Sm.px() + SYMBOL + CROSS;
const BUTTON: f32 = height::ROW;
const MORE: f32 = 40.0;
const BESIDE_THE_TABS: f32 = 3.0 * BUTTON + 2.0 * Space::Xs.px() + Space::Md.px();
const ROOM_BEFORE_THE_FIRST_FRAME: f32 = 520.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
  pub key: Arc<str>,
  pub symbol: &'static str,
  pub name: Arc<str>,
  pub whole: Option<Arc<str>>,
  /// Else it goes on to the chat, and allows what waits there.
  pub keeps_ctrl_enter: bool,
  pub dot: Option<Dot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Front(Arc<str>),
  CloseTab(Arc<str>),
  Add(Arc<str>),
  Enlarge,
  Close,
}

#[derive(Clone)]
pub struct PaneTabs {
  pub id: Arc<str>,
  pub tabs: Arc<[Tab]>,
  pub front: Option<Arc<str>>,
  pub adds: Arc<[Choice]>,
  pub is_large: bool,
  /// Else the tab in front takes it over from one that goes.
  pub focus_goes_elsewhere: bool,
  /// Made once, in `create`: a new one in each `render` would render the tabs each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for PaneTabs {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.tabs, &self.front) == (&other.id, &other.tabs, &other.front)
      && (&self.adds, self.is_large) == (&other.adds, other.is_large)
      && self.focus_goes_elsewhere == other.focus_goes_elsewhere
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<PaneTabs> for Element {
  fn from(tabs: PaneTabs) -> Self {
    Element::component_keyed::<Drawn>(tabs.id.clone(), tabs)
  }
}

type FocusIsIn = Arc<Mutex<Option<Focused>>>;

#[derive(Clone)]
struct Focused {
  key: Arc<str>,
  keeps_ctrl_enter: bool,
}

const THE_OTHERS: &str = "";

struct Drawn {
  keys: Keys,
  row: ElementRef,
  width: Signal<f32>,
  more: Handle,
  adds: Handle,
  focus_is_in: FocusIsIn,
  places: Mutex<HashMap<Arc<str>, ElementRef>>,
}

impl Drawn {
  fn places(&self, tabs: &[Tab]) -> HashMap<Arc<str>, ElementRef> {
    let mut places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
    let mut before = mem::take(&mut *places);
    *places = tabs
      .iter()
      .map(|tab| (tab.key.clone(), before.remove(&tab.key).unwrap_or_default()))
      .collect();
    places.clone()
  }

  fn has_lost_the_focus(&self, is_there: impl Fn(&str) -> bool) -> bool {
    let mut focus_is_in = self.focus_is_in.lock().unwrap_or_else(PoisonError::into_inner);
    let gone = focus_is_in.take_if(|focused| !is_there(&focused.key));
    // Ctrl can be down already, and its Enter would go on to the chat from wherever the focus is now.
    if gone.as_ref().is_some_and(|gone| gone.keeps_ctrl_enter) {
      self.keys.have_lost_what_they_were_for();
    }
    gone.is_some()
  }
}

impl Component for Drawn {
  type Props = PaneTabs;

  fn create(ctx: &mut Ctx) -> Self {
    let (row, width) = (ElementRef::new(), ctx.signal(ROOM_BEFORE_THE_FIRST_FRAME));
    row.observe_rect_before_paint({
      let width = width.clone();
      move |rect| set(&width, rect.width)
    });
    Self {
      keys: Keys::of(ctx),
      row,
      width,
      more: Handle::new(ctx),
      adds: Handle::new(ctx),
      focus_is_in: Arc::default(),
      places: Mutex::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PaneTabs {
      id,
      tabs,
      front,
      adds,
      is_large,
      focus_goes_elsewhere,
      on_press,
    } = ctx.props::<PaneTabs>().clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let names: Vec<Arc<str>> = tabs.iter().map(|tab| in_one_line(&tab.name).into()).collect();
    let scale = ctx.theme().text_scale();
    let widths = names.iter().map(|name| {
      let text = ctx.app_ref().measure_text(name, &Type::Label.style()).width;
      (text * scale + AROUND_THE_NAME).ceil().min(WIDEST)
    });
    let widths: Vec<f32> = widths.collect();
    let room = self.width.get() - 2.0 * Space::Sm.px() - BESIDE_THE_TABS;
    let at = tabs.iter().position(|tab| Some(&tab.key) == front.as_ref());
    let shown = match tabs.is_empty() {
      true => Vec::new(),
      false => that_fit(&widths, at.unwrap_or_default(), room, MORE),
    };
    let hidden: Vec<usize> = (0..tabs.len()).filter(|at| !shown.contains(at)).collect();

    let places = self.places(&tabs);
    let is_there = |key: &str| match key {
      THE_OTHERS => !hidden.is_empty(),
      key => shown.iter().any(|at| &*tabs[*at].key == key),
    };
    if self.has_lost_the_focus(is_there)
      && !focus_goes_elsewhere
      && let Some(at) = at
    {
      ctx.focus(&places[&tabs[at].key]);
    }

    let drawn = shown.iter().map(|at| {
      let shown = Shown {
        tab: tabs[*at].clone(),
        name: names[*at].clone(),
        is_front: Some(&tabs[*at].key) == front.as_ref(),
        place: places[&tabs[*at].key].clone(),
        focus_is_in: self.focus_is_in.clone(),
        on_press: on_press.clone(),
      };
      Element::component_keyed::<OneTab>(shown.tab.key.clone(), shown)
    });
    let drawn = Row::new()
      .min_width(0.0)
      .flex_shrink(1.0)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .focus_group(FocusGroup::horizontal().one_stop(true))
      .describe("a11y_role", "tablist")
      .describe("a11y_name", words.t("pane.tabs.name"))
      .with_children(drawn.collect::<Vec<_>>());

    let others = match hidden.is_empty() {
      true => {
        self.more.close();
        None
      }
      false => {
        let label = words.t_count("pane.tabs.more", hidden.len());
        let dot = hidden.iter().filter_map(|at| tabs[*at].dot).min();
        let rules = Recipe::new().describe("a11y_name", label.clone());
        let rules = match dot {
          Some(dot) => rules.describe("a11y_description", words.t(dot.says())),
          None => rules,
        };
        let arrows = symbol("chevrons-right").size(IconSize::Sm);
        let button = plain(&words.number(hidden.len()))
          .size(ButtonSize::Sm)
          .leading(arrows)
          .style(ButtonPart::Root, |root| root.padding_x(Space::Xs))
          .style(ButtonPart::Label, |label| label.typography(Type::Label))
          .rules(&rules)
          .tooltip(tip(&label));
        let button = self.more.on(button).id(format!("more-{id}")).mount(ctx);
        let dot = dot.map(|dot| dot.over_symbol((Space::Xs.px(), ABOVE_THE_SYMBOL), SYMBOL));
        let button = Row::new().flex_shrink(0.0).child(button).with_children(dot);
        let others = Focused {
          key: THE_OTHERS.into(),
          keeps_ctrl_enter: false,
        };
        Some(tells_where_the_focus_is(button, &self.focus_is_in, &others).key("others"))
      }
    };
    let lines = hidden.iter().map(|at| {
      let (tab, on_press) = (&tabs[*at], on_press.clone());
      let key = tab.key.clone();
      item(&names[*at])
        .leading(symbol(tab.symbol))
        .dotted(tab.dot)
        .id(format!("hidden-{key}"))
        .on_select(move || on_press(Press::Front(key.clone())))
    });
    let others_menu = (!hidden.is_empty()).then(|| {
      menu(&self.more)
        .id(format!("others-of-{id}"))
        .grows()
        .placement(Placement::BottomEnd)
        .lines(lines)
    });

    let plus = icon_button("plus", &words.t("pane.tabs.add")).size(ButtonSize::Xs);
    let plus = self.adds.on(plus).id(format!("add-to-{id}")).mount(ctx);
    let choices = adds.iter().map(|choice| {
      let (on_press, key) = (on_press.clone(), choice.key.clone());
      choice.in_menu().on_select(move || on_press(Press::Add(key.clone())))
    });
    let choices = menu(&self.adds).id(format!("choices-of-{id}")).items(choices);

    let mut button = |press: Press, does: &str, symbol, label: &str| {
      let (on_press, id) = (on_press.clone(), format!("{does}-{id}"));
      icon_button(symbol, label)
        .size(ButtonSize::Xs)
        .on_click(keys.presses().once(&id, move || on_press(press.clone())))
        .id(id)
        .mount(ctx)
    };
    let (sized, size) = match is_large {
      true => ("minimize-2", "pane.smaller"),
      false => ("maximize-2", "pane.larger"),
    };
    let buttons = Row::new()
      .flex_shrink(0.0)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .child(button(Press::Enlarge, "enlarge", sized, &words.t(size)))
      .child(button(Press::Close, "close", "x", &words.t("pane.close")));
    Row::new()
      .id(format!("tabs-of-{id}"))
      .ref_element(self.row.clone())
      .width(ALL)
      .height(height::TITLE_BAR)
      .flex_shrink(0.0)
      .padding_horizontal(Space::Sm)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .border_bottom(line())
      .child(drawn)
      .with_children(others)
      .with_children(others_menu.map(Element::from))
      .child(Row::new().key("plus").flex_shrink(0.0).child(plus))
      .child(choices)
      .child(Column::new().key("between").flex(1.0))
      .child(buttons.key("buttons"))
  }

  fn on_unmounted(&self) {
    self.has_lost_the_focus(|_| false);
  }
}

fn that_fit(widths: &[f32], front: usize, room: f32, more: f32) -> Vec<usize> {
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

fn tells_where_the_focus_is(row: Row, focus_is_in: &FocusIsIn, here: &Focused) -> Row {
  let [comes, goes] = [(); 2].map(|()| (focus_is_in.clone(), here.clone()));
  row
    .on_focus(move || {
      let (focus_is_in, here) = &comes;
      *focus_is_in.lock().unwrap_or_else(PoisonError::into_inner) = Some(here.clone());
    })
    .on_blur(move || {
      let (focus_is_in, here) = &goes;
      let mut focus_is_in = focus_is_in.lock().unwrap_or_else(PoisonError::into_inner);
      // The next one may have said already that it has it.
      focus_is_in.take_if(|now| now.key == here.key);
    })
}

#[derive(Clone)]
struct Shown {
  tab: Tab,
  name: Arc<str>,
  is_front: bool,
  place: ElementRef,
  focus_is_in: FocusIsIn,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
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
      tab:
        Tab {
          key,
          symbol: sign,
          whole,
          keeps_ctrl_enter,
          dot,
          ..
        },
      name,
      is_front,
      place,
      focus_is_in,
      on_press,
    } = ctx.props::<Shown>().clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let id = format!("tab-{key}");
    let once = |id: &str, press: Press| {
      let on_press = on_press.clone();
      keys.presses().once(id, move || on_press(press.clone()))
    };
    let cross = {
      let id = format!("close-{key}");
      let closes = once(&id, Press::CloseTab(key.clone()));
      icon_button("x", &words.t_args("pane.tabs.close", [("tab", &name)]))
        .size(ButtonSize::Xs)
        .style(ButtonPart::Root, |root| root.square(CROSS).radius(Radius::Sm))
        .on_click(closes)
        .id(id)
        .mount(ctx)
    };
    // The arrows go from tab to tab, and Tab goes on to the cross.
    let cross = Row::new()
      .focus_group(FocusGroup::none())
      .flex_shrink(0.0)
      .cursor(CursorIcon::Default)
      .on_click(|event: MouseEvent| event.stop_propagation())
      .child(cross);
    let of_the_name = if is_front { Shade::Text } else { Shade::Soft };
    let tip_of_the_name = if whole.is_some() { Tip::Never } else { Tip::WhenCut };
    let closes = {
      let (on_press, key) = (on_press.clone(), key.clone());
      move || on_press(Press::CloseTab(key.clone()))
    };
    let closes_by_key = closes.clone();
    let ctrl_enter = Stroke::from("Ctrl+Enter");
    let tab = components::Button::empty()
      .id(id.clone())
      .ref_element(place)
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
      .on_click(once(&id, Press::Front(key.clone())))
      .on_mouse_click(MouseButton::Middle, move |_: MouseEvent| closes())
      .on_key_down(move |event: KeyboardEvent| {
        // It hears every key of the window.
        if !event.focus_within {
          return;
        }
        let is_delete = event.key == "Delete";
        if is_delete || (keeps_ctrl_enter && ctrl_enter.is(&event)) {
          event.stop_propagation();
          event.prevent_default();
        }
        // The focus goes on to the next tab, and a key that is held would close that as well.
        if is_delete && !event.repeat {
          closes_by_key();
        }
      })
      .child(symbol(sign).size(IconSize::Sm).color(of_the_name))
      .child(cut(&name, Type::Label).color(of_the_name).tip(tip_of_the_name))
      .child(cross);
    let tab = match is_front {
      true => tab.background(Shade::Raised2),
      false => tab,
    };
    let tab = match dot {
      Some(dot) => tab
        .describe("a11y_description", words.t(dot.says()))
        .child(dot.over_symbol((0.0, ABOVE_THE_SYMBOL), SYMBOL)),
      None => tab,
    };
    let tab: Element = match whole {
      Some(whole) => {
        let tip = Tipped::of(&in_one_line(&whole));
        tip.on(tab.describe("a11y_description", whole))
      }
      None => tab.into(),
    };
    let around = Row::new().flex_shrink(1.0).min_width(0.0).max_width(WIDEST);
    tells_where_the_focus_is(around, &focus_is_in, &Focused { key, keeps_ctrl_enter }).child(tab)
  }
}
