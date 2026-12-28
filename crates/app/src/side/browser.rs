mod agent;
mod over;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Interval};
use lurq::app::events::{HistoryEvent, KeyboardEvent, MouseEvent, NavigationSource, TouchEvent};
use lurq::components::{Column, Row, Stack};
use lurq::core::{Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::browser::{self, AddressRow, Does, Instead, NewPage, OnTab, Press, Tabs, Who, Why};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::Stroke;
use simpleharness_ui::pane::{Heading, pane};
use simpleharness_ui::theme::Shade;
use simpleharness_ui::words::{address, is_on_this_pc, site};
use url::Url;

use self::agent::{AsksToClose, OfAgent, OverPage};
use self::over::{Beside, Downloads, Over};
use crate::desk::Desk;
use crate::known::{OpenChat, lock};
use crate::place::Pane;
use crate::side::panes::{OnePaneProps, Top};
use crate::web::agent::hands::Hands;
use crate::web::keyboard::Part;
use crate::web::pages::{OfChat, SignInLasts, Tab};
use crate::web::{Missing, Page, Stands};

const ALL: Dimension = Dimension::Pct(100.0);
const TRIES_AGAIN: Duration = Duration::from_secs(3);

pub fn name_of(title: &str, whole_address: &str) -> Option<Arc<str>> {
  if !title.trim().is_empty() {
    return Some(title.trim().into());
  }
  let address = Url::parse(whole_address).map(|page| address(&page)).ok()?;
  (!address.is_empty()).then(|| address.into())
}

/// Whoever calls this in `render` renders again when it changes.
pub fn who_is_in(page: &dyn Page) -> Who {
  let shown = page.hands().shown();
  match (shown.agent.get(), shown.is_shared.get()) {
    (Some(agent), _) => Who::Agent(agent),
    (None, true) => Who::YouAndAgents,
    (None, false) => Who::You,
  }
}

pub struct Browser {
  desk: Desk,
  top: Top,
  of: Arc<OfChat>,
  shown: Ref<Option<u64>>,
  opens: Arc<dyn Fn(Arc<str>) + Send + Sync>,
  is_in: Arc<AtomicBool>,
}

impl Component for Browser {
  type Props = OnePaneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<OnePaneProps>().chat.clone());
    let of = desk.pages.of(&chat);
    let opens = {
      let (desk, of) = (desk.clone(), of.clone());
      move |address: Arc<str>| _ = desk.pages.go(&chat, of.front().get_untracked(), &address)
    };
    Self {
      top: Top::new(&desk, &Pane::Browser),
      desk,
      of,
      shown: ctx.create_ref(None),
      opens: Arc::new(opens),
      is_in: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let words = Words::of(ctx);
    let (tabs, front) = (self.of.tabs().get(), self.of.front().get());
    let tab = tabs.iter().find(|tab| tab.number == front).cloned();
    let keyboard = self.of.keyboard();
    let mut asks_for_focus = keyboard.is_led_to_the_address();
    let shown = tab.as_ref().map(|tab| tab.page_number);
    let before = self.shown.get();
    if before != shown {
      self.shown.set(shown);
      keyboard.has_another_view();
    }
    let is_another = before.is_some() && before != shown;
    // It was in the page that is gone, such as one that has opened this one.
    if is_another && keyboard.is_in_any_part() {
      match tab.as_ref().is_some_and(|tab| tab.page.is_some()) {
        true => ctx.focus(&keyboard.view()),
        false => asks_for_focus = asks_for_focus.or(Some(u64::MAX)),
      }
    }
    // Only this once, or the address would take the focus again whenever somebody comes back to its tab.
    let asks_for_focus = asks_for_focus.unwrap_or_default();
    let heading = Heading {
      adds: Some(words.t("browser.new_page")),
      ..self.top.heading(&props, &words.t("browser.title"), None, None)
    };
    let of_chat = OfChatProps {
      chat: props.chat.clone(),
      of: self.of.clone(),
    };
    let strip = (tabs.len() > 1).then(|| ctx.mount_keyed::<Strip>("tabs", of_chat.clone()));
    let page = tab.as_ref().and_then(|tab| tab.page.clone());
    let row = OnePage {
      number: front,
      is_refused: tab.as_ref().is_some_and(|tab| tab.is_refused),
      is_only_one: tabs.len() == 1,
      lasts: tab.as_ref().map(Tab::lasts).unwrap_or_default(),
      asks_for_focus: 0,
      left_behind: tab.as_ref().and_then(Tab::left_behind),
      page: page.clone(),
      of_chat,
    };
    let page_number = tab.as_ref().map(|tab| tab.page_number).unwrap_or_default();
    let below = match (&page, tab.as_ref().and_then(|tab| tab.not_started.clone())) {
      (Some(_), _) => ctx.mount_keyed::<Shown>(&format!("page-{page_number}"), row.clone()),
      (None, Some(address)) => {
        let opens = self.opens.clone();
        Element::from(Instead {
          why: Why::NotStarted,
          on_press: Arc::new(move |_| opens(address.as_str().into())),
        })
      }
      (None, None) => Element::from(NewPage {
        running: Arc::default(),
        before: Arc::default(),
        has_agents: self.desk.pages.lets_agents_in(),
        on_press: self.opens.clone(),
      }),
    };
    let of_agent = page
      .as_ref()
      .map(|_| ctx.mount_keyed::<OfAgent>(&format!("agent-{page_number}"), row.clone()));
    let address = ctx.mount_keyed::<Address>(&format!("address-{front}"), OnePage { asks_for_focus, ..row });
    let leaves_address = {
      let of = self.of.clone();
      move || of.keyboard().leaves(Part::Address)
    };
    let holds = Column::new()
      .size(ALL, ALL)
      .with_children(strip)
      .child(
        Column::new()
          .width(ALL)
          .flex_shrink(0.0)
          .on_blur(leaves_address)
          .child(address),
      )
      .with_children(of_agent)
      .child(Column::new().width(ALL).flex(1.0).min_height(0.0).child(below));
    let (hears, is_in) = (self.of.clone(), self.is_in.clone());
    let (places, keys) = (self.desk.places.clone(), self.desk.keys.clone());
    let begins = move |event: KeyboardEvent| {
      let keyboard = hears.keyboard();
      if event.focus_within {
        keyboard.comes_into_the_pane();
      }
      is_in.store(keyboard.was_last_in_the_pane(), Ordering::Relaxed);
      let is_ours = event.focus_within && !keyboard.is_in_any_part();
      if is_ours && event.key == "F6" && is_plain(&event) && !keys.is_held() {
        event.stop_propagation();
        event.prevent_default();
        places.to_message_box();
      }
    };
    let is_in = self.is_in.clone();
    // Whoever writes an address or answers a page has not looked at what waits in the chat.
    let allows = Stroke::from("Ctrl+Enter");
    let ends = Row::new()
      .absolute_position(0.0, 0.0)
      .on_key_down(move |event: KeyboardEvent| {
        if is_in.load(Ordering::Relaxed) && allows.is(&event) {
          event.stop_propagation();
          event.prevent_default();
        }
      });
    Column::new()
      .size(ALL, ALL)
      .ref_element(keyboard.pane().clone())
      .on_key_down(begins)
      .child(pane(heading).below(holds))
      .child(ends)
  }
}

/// One that a program types has no place on the keyboard.
fn key_of(event: &KeyboardEvent) -> &str {
  if event.code.is_empty() { &event.key } else { &event.code }
}

fn is_plain(event: &KeyboardEvent) -> bool {
  !(event.ctrl || event.alt || event.shift || event.meta)
}

fn writes(event: &KeyboardEvent) -> bool {
  const COMMANDS: [&str; 4] = ["Ctrl+V", "Ctrl+Shift+V", "Shift+Insert", "Ctrl+X"];
  let is_letter = event.key.chars().count() == 1 && event.ctrl == event.alt && !event.meta;
  is_letter
    || matches!(event.key.as_str(), "Backspace" | "Delete")
    || COMMANDS.iter().any(|keys| Stroke::from(*keys).is(event))
}

#[derive(Clone)]
struct OfChatProps {
  chat: OpenChat,
  of: Arc<OfChat>,
}

impl PartialEq for OfChatProps {
  fn eq(&self, other: &Self) -> bool {
    self.chat == other.chat && Arc::ptr_eq(&self.of, &other.of)
  }
}

/// By itself, because it renders with the title of each page.
struct Strip {
  on_press: Arc<dyn Fn(OnTab) + Send + Sync>,
}

impl Component for Strip {
  type Props = OfChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<OfChatProps>().chat.clone());
    let on_press = move |press| match press {
      OnTab::Front(number) => {
        desk.pages.bring_to_front(&chat, number);
        desk.pages.of(&chat).leads_the_keyboard_back();
      }
      OnTab::Close(number) => _ = desk.pages.closes_unless_it_is_used(&chat, number, false),
    };
    Self {
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<OfChatProps>().of.clone();
    let tabs = of.tabs().get();
    let shown = tabs.iter().map(|Tab { number, page, .. }| browser::Tab {
      number: *number,
      name: page
        .as_ref()
        .and_then(|page| name_of(&page.title().get(), &page.address().get())),
      who: page.as_ref().map_or(Who::You, |page| who_is_in(&**page)),
    });
    Tabs {
      tabs: shown.collect(),
      front: of.front().get(),
      on_press: self.on_press.clone(),
    }
  }
}

#[derive(Clone)]
struct OnePage {
  number: u64,
  page: Option<Arc<dyn Page>>,
  lasts: SignInLasts,
  is_refused: bool,
  is_only_one: bool,
  asks_for_focus: u64,
  left_behind: Option<String>,
  of_chat: OfChatProps,
}

impl OnePage {
  fn has_box(&self) -> bool {
    self.left_behind.is_some() || self.page.as_ref().is_some_and(|page| page.asks().with(Option::is_some))
  }
}

impl PartialEq for OnePage {
  fn eq(&self, other: &Self) -> bool {
    let is_same = match (&self.page, &other.page) {
      (Some(own), Some(other)) => Arc::ptr_eq(own, other),
      (None, None) => true,
      _ => false,
    };
    is_same
      && (self.number, self.is_refused, self.is_only_one) == (other.number, other.is_refused, other.is_only_one)
      && (self.asks_for_focus, self.lasts, &self.left_behind) == (other.asks_for_focus, other.lasts, &other.left_behind)
      && self.of_chat == other.of_chat
  }
}

/// By itself, because it renders with wherever the page goes.
struct Address {
  lets_agents_in: bool,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Address {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let lets_agents_in = desk.pages.lets_agents_in();
    let OnePage { number, of_chat, .. } = ctx.props::<OnePage>().clone();
    let on_press = move |press: Press| {
      let page = || {
        let tabs = of_chat.of.tabs().get_untracked();
        tabs.iter().find(|tab| tab.number == number)?.page.clone()
      };
      match (press, page()) {
        (Press::IsIn, _) => {
          let keyboard = of_chat.of.keyboard();
          keyboard.comes_into(Part::Address);
          keyboard.is_in_the_address_of(number, true);
        }
        (Press::Go(text), _) => {
          if desk.pages.go(&of_chat.chat, number, &text) {
            of_chat.of.leads_the_keyboard_to_the_page();
          }
        }
        (Press::GiveUp, _) => desk.pages.gives_up_what_was_refused(&of_chat.chat, number),
        (Press::Close, _) => {
          let is_pinned = desk.side.pinned().iter().any(|open| open.pane == Pane::Browser);
          let is_closed = desk.pages.closes_unless_it_is_used(&of_chat.chat, number, !is_pinned);
          if is_closed && !is_pinned {
            desk.side.close(&Pane::Browser);
            desk.places.to_message_box();
          }
        }
        (_, None) => {}
        (Press::Shares(shares), Some(_)) => desk.pages.shares(&of_chat.chat, number, shares),
        (press @ (Press::Back | Press::Forward | Press::Reload | Press::StopLoading | Press::SignOut), Some(page)) => {
          // It is the person who leads the page then, as with a press in it.
          page.hands().is_touched();
          match press {
            Press::Back => page.back(),
            Press::Forward => page.forward(),
            Press::Reload => page.load_again(),
            Press::StopLoading => page.stop(),
            _ => page.sign_out(),
          }
        }
        (Press::OpenOutside, Some(page)) => {
          if let Ok(address) = Url::parse(&page.address().get_untracked()) {
            desk.show(&address);
          }
        }
        (Press::CopyAddress, Some(page)) => {
          desk.window.copy_to_clipboard(page.address().get_untracked());
        }
        (Press::ZoomIn | Press::ZoomOut, Some(_)) => {}
      }
    };
    Self {
      lets_agents_in,
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OnePage {
      page,
      is_refused,
      is_only_one,
      asks_for_focus,
      of_chat,
      ..
    } = ctx.props::<OnePage>().clone();
    let page = page.as_ref();
    AddressRow {
      field: of_chat.of.keyboard().address().clone(),
      address: page.map(|page| page.address().get().into()).unwrap_or_default(),
      can_go_back: page.is_some_and(|page| page.can_go_back().get()),
      can_go_forward: page.is_some_and(|page| page.can_go_forward().get()),
      loads: page.is_some_and(|page| page.loads().get()),
      is_refused,
      is_shared: page
        .filter(|_| self.lets_agents_in)
        .map(|page| page.hands().shown().is_shared.get()),
      zoom_percent: None,
      can_be_closed: is_only_one && page.is_some(),
      asks_for_focus,
      on_press: self.on_press.clone(),
    }
  }
}

/// No key that is pressed in a page is for the window around it: a page can ask for one that allows something there. But
/// with F6 one comes out of it again, and F5 and the Esc of a full screen are ours, for the browser is told of keys only what
/// a page may know.
struct Shown {
  desk: Desk,
  is_in: Arc<AtomicBool>,
  /// One that is held since before has another meaning here, such as Enter in the address.
  down: Arc<Mutex<HashSet<String>>>,
}

impl Component for Shown {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      is_in: Arc::default(),
      down: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePage>().clone();
    let Some(page) = props.page.clone() else {
      return Stack::new();
    };
    let is_in = self.is_in.clone();
    let ends = Row::new()
      .absolute_position(0.0, 0.0)
      .on_key_down(move |event: KeyboardEvent| {
        if is_in.load(Ordering::Relaxed) {
          event.stop_propagation();
        }
      });
    // lurq leads the side buttons of the mouse to what the pointer is over, but a key also to here while the focus is in a
    // dialog or nowhere.
    let steps = |goes: fn(&dyn Page)| {
      let (page, is_in) = (page.clone(), self.is_in.clone());
      move |event: HistoryEvent| match event.source() != NavigationSource::Key || is_in.load(Ordering::Relaxed) {
        true => {
          page.hands().is_touched();
          goes(&*page);
        }
        false => event.pass_on(),
      }
    };
    let over = Stack::new()
      .width(ALL)
      .flex(1.0)
      .min_height(0.0)
      .child(ctx.mount_keyed::<InPlaceOfPage>("instead", props.clone()))
      .child(ctx.mount_keyed::<OverPage>("agent", PageProps(page.clone())))
      .child(ctx.mount_keyed::<Beside>("beside", props.clone()))
      .child(ctx.mount_keyed::<Over>("over", props.clone()));
    let of = &props.of_chat.of;
    let is_asked_about = of.are_to_be_closed().iter().any(|tab| tab.number == props.number);
    let asks_to_close = is_asked_about.then(|| ctx.mount_keyed::<AsksToClose>("closing", props.of_chat.clone()));
    let page = Column::new()
      .id("browser-page")
      // The next Tab would lead into the page below the question, which keeps all keys.
      .inert(is_asked_about)
      .size(ALL, ALL)
      .on_history_back(steps(|page| page.back()))
      .on_history_forward(steps(|page| page.forward()))
      .on_key_down(self.hears(&page, of))
      .on_key_up(self.lets_go(&page, of))
      .child(ctx.mount_keyed::<Downloads>("downloads", props))
      .child(over)
      .child(ends);
    // Beside the page and not in it: a key for the question is none for the page.
    Stack::new().size(ALL, ALL).child(page).with_children(asks_to_close)
  }

  fn on_unmounted(&self) {
    self.desk.pages.left_the_screen().update(|left| *left += 1);
  }
}

impl Shown {
  fn hears(&self, page: &Arc<dyn Page>, of: &Arc<OfChat>) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let (page, of, is_in) = (page.clone(), of.clone(), self.is_in.clone());
    let (keys, down) = (self.desk.keys.clone(), self.down.clone());
    move |event: KeyboardEvent| {
      is_in.store(event.focus_within, Ordering::Relaxed);
      if !event.focus_within {
        return;
      }
      let (keyboard, is_held) = (of.keyboard(), keys.is_held());
      let is_in_view = keyboard.is_in(Part::View);
      if is_in_view && !is_held {
        lock(&down).insert(key_of(&event).to_owned());
      }
      let began_elsewhere = is_in_view && !lock(&down).contains(key_of(&event));
      let is_plain = is_plain(&event);
      match event.key.as_str() {
        _ if began_elsewhere => {}
        "F6" if is_plain => {
          if !is_held {
            keyboard.leads_to_the_address();
          }
        }
        "F5" if is_plain => {
          if !is_held {
            page.load_again();
          }
        }
        "Escape" if is_plain && is_in_view && page.leaves_full_screen() => {}
        _ => {
          if is_in_view && writes(&event) {
            page.hears_typing();
          }
          return;
        }
      }
      event.stop_propagation();
      event.prevent_default();
    }
  }

  fn lets_go(&self, page: &Arc<dyn Page>, of: &Arc<OfChat>) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let (page, of, down) = (page.clone(), of.clone(), self.down.clone());
    move |event: KeyboardEvent| {
      let began_here = lock(&down).remove(key_of(&event));
      if !of.keyboard().is_in(Part::View) {
        return;
      }
      // Of a word of an input method nothing else is heard here.
      if event.composing {
        page.hears_typing();
      } else if !began_here {
        event.stop_propagation();
      }
    }
  }
}

struct Sight {
  has_focus: Signal<bool>,
}

impl Component for Sight {
  type Props = OnePage;

  fn create(_: &mut Ctx) -> Self {
    Self {
      has_focus: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePage>();
    let has_box = props.has_box();
    let OnePage {
      number, page, of_chat, ..
    } = props.clone();
    let of = of_chat.of;
    let Some(page) = page else { return Row::new() };
    let keyboard = of.keyboard();
    let view = keyboard.view();
    let focus = ctx.focus_handle();
    // A question waits for a pause in typing. Tab goes past the page even during that pause.
    let waits = has_box && self.has_focus.get();
    let inert = has_box && !waits;
    let comes = {
      let has_focus = self.has_focus.clone();
      let (page, of) = (page.clone(), of.clone());
      move || {
        has_focus.set(true);
        of.keyboard().comes_into(Part::View);
        of.keyboard().is_in_the_address_of(number, false);
        page.has_the_keyboard(true);
        page
          .hands()
          .is_come_to_with_the_keyboard(|| page.leads_the_focus_back());
      }
    };
    let leaves = {
      let has_focus = self.has_focus.clone();
      let (page, of) = (page.clone(), of.clone());
      move || {
        has_focus.set(false);
        of.keyboard().leaves(Part::View);
        page.has_the_keyboard(of.keyboard().is_with_the_page());
        page.hands().is_left_by_the_keyboard();
      }
    };
    let row = Row::new().size(ALL, ALL).inert(inert);
    let row = if waits {
      let focus = focus.clone();
      row.on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && event.key == "Tab" && !(event.ctrl || event.alt || event.meta || event.composing) {
          event.prevent_default();
          event.stop_propagation();
          if event.shift {
            focus.tab(true);
          } else {
            of.keyboard().leads_to_the_page();
          }
        }
      })
    } else {
      row
    };
    let hears = |of_what: fn(&Hands)| {
      let hands = page.hands().clone();
      move || of_what(&hands)
    };
    let (turns, touches, drops) = (
      hears(Hands::is_touched),
      hears(Hands::is_touched),
      hears(Hands::is_touched),
    );
    let (presses, begins_to_touch) = (
      hears(Hands::is_pressed_or_written_in),
      hears(Hands::is_pressed_or_written_in),
    );
    let (types, lets_go) = (
      hears(Hands::is_pressed_or_written_in),
      hears(Hands::is_pressed_or_written_in),
    );
    // lurq_browser knows by itself when somebody does something in the page, but tells nobody.
    let heard = Row::new()
      .size(ALL, ALL)
      .on_mouse_down(move |_: MouseEvent| presses())
      .on_wheel(move |_| turns())
      .on_touch_move(move |_| touches())
      .on_file_drop(move |_| drops())
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within {
          types();
        }
      })
      .on_key_up(move |event: KeyboardEvent| {
        if event.focus_within {
          lets_go();
        }
      })
      .child(page.view());
    row
      // WebView consumes the finger before lurq can turn it into a focusing press.
      .on_touch_start(move |_: TouchEvent| {
        begins_to_touch();
        focus.focus(&view);
      })
      .on_focus(comes)
      .on_blur(leaves)
      .child(heard)
  }
}

#[derive(Clone)]
struct PageProps(Arc<dyn Page>);

impl PartialEq for PageProps {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

struct InPlaceOfPage {
  on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

impl Component for InPlaceOfPage {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let page = ctx.props::<OnePage>().page.clone().expect("Shown has a page");
    let on_press = move |does| {
      page.hands().is_touched();
      match does {
        Does::Stop => page.stop(),
        _ => page.load_again(),
      }
    };
    Self {
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePage>().clone();
    let page = props.page.clone().expect("Shown has a page");
    let of = props.of_chat.of.clone();
    let keyboard = of.keyboard();
    let stands = page.stands().get();
    let shown = stands == Stands::Shown;
    let covered = !shown && props.has_box();
    // Keep the keyboard in the pane during navigation without sending keys to the hidden page.
    if (!shown && !covered && keyboard.is_in(Part::View)) || (shown && keyboard.is_in(Part::Instead)) {
      ctx.focus(&keyboard.view());
    }
    let sight = ctx.mount_keyed::<Sight>("sight", props);
    let mut stack = Stack::new()
      .size(ALL, ALL)
      .ref_element(keyboard.view())
      .child(Row::new().size(ALL, ALL).inert(!shown).child(sight));
    if !shown {
      let comes = of.clone();
      let cover = self
        .cover(ctx, page, stands)
        .inert(covered)
        .focusable(true)
        .tab_stop(false)
        .on_focus(move || comes.keyboard().comes_into(Part::Instead))
        .on_blur(move || of.keyboard().leaves(Part::Instead));
      stack = stack.child(cover);
    }
    stack
  }
}

impl InPlaceOfPage {
  fn cover(&self, ctx: &mut Ctx, page: Arc<dyn Page>, stands: Stands) -> Column {
    let over = |holds: Option<Element>| {
      Column::new()
        .absolute(0.0, 0.0, ALL, ALL)
        .background(Shade::Panel)
        .with_children(holds)
    };
    let missing = match stands {
      Stands::Shown => unreachable!(),
      Stands::Covered(_) => return over(None),
      Stands::Stuck => {
        let instead = Instead {
          why: Why::Stuck,
          on_press: self.on_press.clone(),
        };
        return over(Some(instead.into()));
      }
      Stands::Missing(missing) => missing,
    };
    let address = Url::parse(&page.address().get()).ok();
    let is_here = address.as_ref().is_some_and(is_on_this_pc);
    let site: Arc<str> = address.as_ref().map(site).unwrap_or_default().into();
    let why = match missing {
      Missing::NoInternet => Why::NoInternet,
      Missing::NoSuchSite => Why::NotThere { site },
      Missing::NoAnswer => Why::NoAnswer {
        site,
        is_here,
        was_of: None,
      },
      Missing::NoBrowser => Why::NotStarted,
      Missing::Other => Why::NotLoaded,
    };
    let is_waited_for = missing == Missing::NoInternet || (missing == Missing::NoAnswer && is_here);
    let tries = is_waited_for.then(|| ctx.mount_keyed::<TriesAgain>("tries", PageProps(page)));
    let instead = Instead {
      why,
      on_press: self.on_press.clone(),
    };
    over(Some(instead.into())).with_children(tries)
  }
}

struct TriesAgain {
  _interval: Interval,
}

impl Component for TriesAgain {
  type Props = PageProps;

  fn create(ctx: &mut Ctx) -> Self {
    let PageProps(page) = ctx.props::<PageProps>().clone();
    let interval = ctx.create_interval(TRIES_AGAIN, move || page.tries_again());
    interval.start();
    Self { _interval: interval }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new().absolute_position(0.0, 0.0)
  }
}
