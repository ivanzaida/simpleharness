mod agent;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Interval};
use lurq::app::events::{HistoryEvent, KeyboardEvent, NavigationSource};
use lurq::components::{Column, Row, Stack};
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::browser::{self, AddressRow, Does, Instead, NewPage, OnTab, Press, Tabs, Who, Why};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::{Covering, Keys};
use simpleharness_ui::pane::{Heading, pane};
use simpleharness_ui::theme::Shade;
use simpleharness_ui::words::{address, is_on_this_pc, site};
use url::Url;

use self::agent::{AsksToClose, OfAgent, OverPage};
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::Pane;
use crate::side::panes::{OnePaneProps, Top};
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
  top: Top,
  of: Arc<OfChat>,
  clock: Clock,
  asked: Ref<Asked>,
  opens: Arc<dyn Fn(Arc<str>) + Send + Sync>,
}

#[derive(Clone, Copy, Default)]
struct Asked {
  tab: u64,
  number: u64,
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
      clock: desk.clock.clone(),
      of,
      asked: ctx.create_ref(Asked::default()),
      opens: Arc::new(opens),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let words = Words::of(ctx);
    let (tabs, front) = (self.of.tabs().get(), self.of.front().get());
    let number = self.of.asks_for_address().get();
    if self.of.is_asked_anew() {
      self.asked.set(Asked { tab: front, number });
    }
    let asked = self.asked.get();
    let tab = tabs.iter().find(|tab| tab.number == front).cloned();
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
      asks_for_focus: if asked.tab == front { asked.number } else { 0 },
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
        has_agents: true,
        on_press: self.opens.clone(),
      }),
    };
    let of_agent = page
      .as_ref()
      .map(|_| ctx.mount_keyed::<OfAgent>(&format!("agent-{page_number}"), row.clone()));
    let address = ctx.mount_keyed::<Address>(&format!("address-{front}"), row);
    let types = {
      let (of, clock) = (self.of.clone(), self.clock.clone());
      move |event: KeyboardEvent| {
        // Not the keys that lead through the row, such as Tab.
        let writes = event.key.chars().count() == 1 || matches!(&*event.key, "Backspace" | "Delete" | "Process");
        if event.focus_within && writes {
          of.is_typed_in(clock.passed());
        }
      }
    };
    let holds = Column::new()
      .size(ALL, ALL)
      .with_children(strip)
      .child(
        Column::new()
          .width(ALL)
          .flex_shrink(0.0)
          .on_key_down(types)
          .child(address),
      )
      .with_children(of_agent)
      .child(Column::new().width(ALL).flex(1.0).min_height(0.0).child(below));
    pane(heading).below(holds)
  }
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
      OnTab::Front(number) => desk.pages.bring_to_front(&chat, number),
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
  of_chat: OfChatProps,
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
      && (self.asks_for_focus, self.lasts, &self.of_chat) == (other.asks_for_focus, other.lasts, &other.of_chat)
  }
}

/// By itself, because it renders with wherever the page goes.
struct Address {
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Address {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, focus) = (Desk::of(ctx), ctx.focus_handle());
    let OnePage { number, of_chat, .. } = ctx.props::<OnePage>().clone();
    let on_press = move |press: Press| {
      let page = || {
        let tabs = of_chat.of.tabs().get_untracked();
        tabs.iter().find(|tab| tab.number == number)?.page.clone()
      };
      match (press, page()) {
        (Press::Go(text), _) => {
          if desk.pages.go(&of_chat.chat, number, &text) {
            focus.focus(of_chat.of.before_the_page());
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
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OnePage {
      page,
      is_refused,
      is_only_one,
      asks_for_focus,
      ..
    } = ctx.props::<OnePage>().clone();
    let page = page.as_ref();
    AddressRow {
      address: page.map(|page| page.address().get().into()).unwrap_or_default(),
      can_go_back: page.is_some_and(|page| page.can_go_back().get()),
      can_go_forward: page.is_some_and(|page| page.can_go_forward().get()),
      loads: page.is_some_and(|page| page.loads().get()),
      is_refused,
      is_shared: page.map(|page| page.hands().shown().is_shared.get()),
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
  focus: FocusHandle,
  view: ElementRef,
  _yields: Option<Covering>,
}

impl Component for Shown {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let (keys, page) = (Keys::of(ctx), ctx.props::<OnePage>().page.clone());
    let yields = page.map(|page| {
      // One that is waited for hangs on without its box, and then the focus is back in the window.
      keys.yields_while(move |has_ours_the_focus| page.asks() || (page.is_stuck() && !has_ours_the_focus))
    });
    Self {
      desk: Desk::of(ctx),
      is_in: Arc::default(),
      focus: ctx.focus_handle(),
      view: ElementRef::new(),
      _yields: yields,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OnePage {
      number, page, of_chat, ..
    } = ctx.props::<OnePage>().clone();
    let Some(page) = page else { return Stack::new() };
    let begins = {
      let (page, is_in, of) = (page.clone(), self.is_in.clone(), of_chat.of.clone());
      move |event: KeyboardEvent| {
        is_in.store(event.focus_within, Ordering::Relaxed);
        let is_plain = !(event.ctrl || event.alt || event.shift || event.meta);
        if !event.focus_within || !is_plain {
          return;
        }
        match event.key.as_str() {
          "F6" => of.to_address(),
          "F5" => page.load_again(),
          "Escape" if page.leaves_full_screen() => {}
          _ => return,
        }
        event.stop_propagation();
        event.prevent_default();
      }
    };
    let is_in = self.is_in.clone();
    let ends = Row::new()
      .absolute_position(0.0, 0.0)
      .on_key_down(move |event: KeyboardEvent| {
        if is_in.load(Ordering::Relaxed) {
          event.stop_propagation();
        }
      });
    let missing = ctx.mount_keyed::<InPlaceOfPage>("instead", PageProps(page.clone()));
    // The page itself is no stop of Tab.
    let leads_in = {
      let (focus, view) = (self.focus.clone(), self.view.clone());
      Row::new()
        .size(0.0, 0.0)
        .tab_index(0)
        .ref_element(of_chat.of.before_the_page().clone())
        .on_focus(move || focus.focus(&view))
    };
    // lurq leads the side buttons of the mouse to what the pointer is over, but a key also to here while the focus is in a
    // dialog or nowhere.
    let steps = |goes: fn(&dyn Page)| {
      let (page, is_in) = (page.clone(), self.is_in.clone());
      move |event: HistoryEvent| match event.source() != NavigationSource::Key || is_in.load(Ordering::Relaxed) {
        true => goes(&*page),
        false => event.pass_on(),
      }
    };
    let touched = || {
      let hands = page.hands().clone();
      move || hands.is_touched()
    };
    let (presses, turns, begins_to_touch, touches, drops) = (touched(), touched(), touched(), touched(), touched());
    let (types, lets_go) = (touched(), touched());
    let over = ctx.mount_keyed::<OverPage>("over", PageProps(page.clone()));
    let is_asked_about = of_chat.of.are_to_be_closed().iter().any(|tab| tab.number == number);
    let asks_to_close = is_asked_about.then(|| ctx.mount_keyed::<AsksToClose>("closing", of_chat.clone()));
    let page = Column::new()
      .id("browser-page")
      // The next Tab would lead into the page below the question, which keeps all keys.
      .inert(is_asked_about)
      .size(ALL, ALL)
      .on_history_back(steps(|page| page.back()))
      .on_history_forward(steps(|page| page.forward()))
      .on_key_down(begins)
      .child(leads_in)
      .child(
        Stack::new()
          .size(ALL, ALL)
          .child(
            // lurq_browser knows by itself when somebody does something in the page, but tells nobody.
            Row::new()
              .size(ALL, ALL)
              .ref_element(self.view.clone())
              .on_mouse_down(move |_| presses())
              .on_wheel(move |_| turns())
              .on_touch_start(move |_| begins_to_touch())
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
              .child(page.view()),
          )
          .child(missing)
          .child(over),
      )
      .child(ends);
    // Beside the page and not in it: a key for the question is none for the page.
    Stack::new().size(ALL, ALL).child(page).with_children(asks_to_close)
  }

  fn on_unmounted(&self) {
    self.desk.pages.left_the_screen().update(|left| *left += 1);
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
  type Props = PageProps;

  fn create(ctx: &mut Ctx) -> Self {
    let PageProps(page) = ctx.props::<PageProps>().clone();
    Self {
      on_press: Arc::new(move |_| page.load_again()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PageProps(page) = ctx.props::<PageProps>().clone();
    let over = |holds: Option<Element>| {
      Column::new()
        .absolute(0.0, 0.0, ALL, ALL)
        .background(Shade::Panel)
        .with_children(holds)
    };
    let missing = match page.stands().get() {
      Stands::Shown => return Column::new().absolute_position(0.0, 0.0),
      Stands::Covered(_) => return over(None),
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
