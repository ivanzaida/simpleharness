pub mod focus;
pub mod over;
pub mod sliding;

use std::mem;
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Column;
use lurq::core::{Effect, ElementRef, Memo, RectObserver, Signal};
use lurq::node::Element;
use simpleharness_ui::presses::NEAR;
use simpleharness_ui::sidebar;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::title_bar::Press;

use crate::chat::asking::has_a_card;
use crate::computers::Computers;
use crate::desk::Desk;
use crate::frame::room::focus::{Focus, Leaving, OpenedBy, lock};
use crate::frame::room::sliding::Sliding;
use crate::known::{OpenChat, Opening};
use crate::place::{Led, NARROWEST_PANES, PANES, Pane, Place, Room, Side, Width};
use crate::way::Way;

pub const DETAILS: f32 = 300.0;
pub const GAP: f32 = Space::Sm.px();
const CHAT: f32 = 440.0;
const CHAT_BESIDE_SIDEBAR: f32 = 560.0;
const NEW_CHAT_BESIDE_LARGE: f32 = 560.0;
const NARROWEST_LARGE: f32 = 480.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
  NothingYet,
  /// This computer, by another device.
  Removed,
  Settings,
  NoProject,
  NewChat,
  Chat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panes {
  Closed,
  Open,
  OpenedByItself,
  Large,
}

/// The sidebar and the details can have a place and be closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
  pub sidebar: bool,
  pub details: bool,
  /// A pane lies over them, and they keep their place below it.
  pub covers_details: bool,
  pub panes: Option<Stands>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stands {
  Beside(f32),
  Over { is_large: bool },
}

fn room_for_panes(panel: f32) -> f32 {
  panel - GAP - CHAT
}

fn room_beside_details(room: f32) -> Option<f32> {
  Some(room - DETAILS).filter(|room| *room >= NARROWEST_PANES)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wants {
  pub sidebar: bool,
  pub details: bool,
  pub width: Width,
}

pub fn fit(window: f32, view: View, panes: Panes, wants: Wants) -> Fit {
  let has_sidebar = wants.sidebar;
  let alone = window - 2.0 * GAP;
  let beside_sidebar = window - sidebar::WIDTH - GAP;
  let has_room = |panel: f32, beside: f32| panel - beside >= CHAT;
  let without_panes = {
    let sidebar = beside_sidebar >= CHAT_BESIDE_SIDEBAR;
    let panel = if has_sidebar && sidebar { beside_sidebar } else { alone };
    Fit {
      sidebar,
      details: view == View::Chat && has_room(panel, DETAILS),
      covers_details: false,
      panes: None,
    }
  };
  let large = |stands| Fit {
    sidebar: false,
    details: false,
    covers_details: false,
    panes: Some(stands),
  };
  match (view, panes) {
    (View::NothingYet | View::Removed | View::Settings | View::NoProject, _) | (_, Panes::Closed) => without_panes,
    (View::Chat, Panes::Large) => large(Stands::Over { is_large: true }),
    (View::NewChat, Panes::Large) if alone - GAP - NEW_CHAT_BESIDE_LARGE >= NARROWEST_LARGE => {
      let as_wanted = wants.width.wanted.min(room_for_panes(alone));
      large(Stands::Beside((alone - GAP - NEW_CHAT_BESIDE_LARGE).max(as_wanted)))
    }
    // Large it would lie over the message box of a new chat as well.
    (_, Panes::Open | Panes::OpenedByItself | Panes::Large) => {
      let sidebar = room_for_panes(beside_sidebar) >= NARROWEST_PANES;
      let panel = if has_sidebar && sidebar { beside_sidebar } else { alone };
      let room = room_for_panes(panel);
      let (stands, details) = if room >= NARROWEST_PANES {
        let Width {
          wanted,
          details_give_way,
        } = wants.width;
        let beside_details =
          room_beside_details(room).filter(|room| view == View::Chat && (wanted <= *room || !details_give_way));
        let room = beside_details.filter(|_| wants.details).unwrap_or(room);
        (Stands::Beside(wanted.min(room)), beside_details.is_some())
      } else {
        (Stands::Over { is_large: false }, false)
      };
      // Nobody has asked for it, so nothing moves for it.
      let stays = panes == Panes::OpenedByItself && !matches!(stands, Stands::Beside(_));
      Fit {
        sidebar,
        details,
        covers_details: stays && without_panes.details,
        panes: Some(stands),
      }
    }
  }
}

fn fit_without_panes(window: f32, view: View, has_sidebar: bool) -> Fit {
  let wants = Wants {
    sidebar: has_sidebar,
    details: true,
    width: Width::default(),
  };
  fit(window, view, Panes::Closed, wants)
}

/// A further change comes into the same tab, and nobody has opened that.
fn whichever_change(shown: &Pane) -> Pane {
  match shown {
    Pane::Proposed { .. } => Pane::Proposed { question: 0 },
    shown => shown.clone(),
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
  Sidebar,
  Details,
  Panes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct AroundLines {
  above: f32,
  below: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ReckonedFor {
  window: f32,
  page: ShownPage,
  panes: Panes,
  wide: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ShownPage {
  view: View,
  chat: u64,
  is_told: bool,
}

impl ReckonedFor {
  fn is_resized_from(&self, before: &Self) -> bool {
    let is_there = self.panes != Panes::Closed && before.panes != Panes::Closed;
    let is_enlarged = (self.panes == Panes::Large) != (before.panes == Panes::Large);
    self.window != before.window || is_there && (is_enlarged || self.wide != before.wide)
  }
}

#[derive(Clone)]
pub struct Layout(Arc<Inner>);

struct Inner {
  was_removed: Signal<bool>,
  way: Way,
  sidebar: Signal<bool>,
  in_front: Signal<Arc<InFront>>,
  room_for_panes: Signal<f32>,
  reckoned_for: Mutex<Option<ReckonedFor>>,
  sliding: Sliding,
  fit: Signal<Fit>,
  laid_over: Signal<Option<Part>>,
  made_small: Signal<bool>,
  page: ElementRef,
  panel: ElementRef,
  over_anchor: ElementRef,
  around_lines: Signal<AroundLines>,
  pressed_in: Mutex<Option<Part>>,
  asks_at_press: Mutex<Option<u64>>,
  last_press: Mutex<(f32, f32)>,
  _measuring: [RectObserver; 2],
  _turning: Effect,
}

/// What goes by the computer of which the window shows a page.
struct InFront {
  desk: Desk,
  has_project: Memo<bool>,
  panes: Memo<Panes>,
  focus: Arc<Focus>,
  _choosing: Effect,
}

impl PartialEq for InFront {
  fn eq(&self, other: &Self) -> bool {
    self.desk == other.desk
  }
}

impl InFront {
  fn new(
    desk: &Desk,
    handle: &FocusHandle,
    fit: &Signal<Fit>,
    laid_over: &Signal<Option<Part>>,
    made_small: &Signal<bool>,
  ) -> Self {
    let side = &desk.side;
    let has_project = {
      let settings = desk.known.settings().clone();
      Memo::new(move || settings.with(|settings| !settings.projects.is_empty()))
    };
    let panes = {
      let (opened, large) = (side.opened().clone(), side.large().clone());
      let opened_by_itself = side.opened_by_itself().clone();
      Memo::new(move || {
        let is_closed = opened.with(|opened| !opened.is_open);
        match (is_closed, large.get(), opened_by_itself.get()) {
          (true, ..) => Panes::Closed,
          (false, true, _) => Panes::Large,
          (false, false, true) => Panes::OpenedByItself,
          (false, false, false) => Panes::Open,
        }
      })
    };
    let choosing = {
      let (places, dialogs) = (desk.places.clone(), desk.dialogs.clone());
      let (laid_over, made_small) = (laid_over.clone(), made_small.clone());
      let panes = {
        let opened = side.opened().clone();
        Memo::new(move || opened.with(|opened| (opened.is_open, opened.shown().map(whichever_change))))
      };
      let opened = side.asks().clone();
      Effect::new(move || {
        let _ = (places.now().get(), places.asks().get(), places.message_box().get());
        let _ = (panes.get(), opened.get(), dialogs.all().get());
        set(&laid_over, None);
        set(&made_small, false);
      })
    };
    Self {
      desk: desk.clone(),
      has_project,
      panes,
      focus: Arc::new(Focus::new(handle, desk, fit)),
      _choosing: choosing,
    }
  }
}

impl Layout {
  pub fn new(ctx: &mut Ctx, computers: &Computers) -> Self {
    let (page, over_anchor, around_lines) = (
      ElementRef::new(),
      ElementRef::new(),
      Signal::new(AroundLines::default()),
    );
    let measuring = [&page, &over_anchor].map(|watched| {
      let (page, anchor, around) = (page.clone(), over_anchor.clone(), around_lines.clone());
      watched.add_rect_observer_before_paint(move |_| {
        let (page, anchor) = (page.bounds(), anchor.bounds());
        let above = (anchor.y - page.y).max(0.0);
        let below = (page.height - above - anchor.height).max(0.0);
        set(&around, AroundLines { above, below });
      })
    });
    let (laid_over, made_small) = (Signal::new(None), Signal::new(false));
    let fits = Signal::new(fit_without_panes(0.0, View::NothingYet, true));
    let comes_to_front = {
      let (fits, handle) = (fits.clone(), ctx.focus_handle());
      let (laid_over, made_small) = (laid_over.clone(), made_small.clone());
      move |desk: &Desk| Arc::new(InFront::new(desk, &handle, &fits, &laid_over, &made_small))
    };
    let front = computers.front().clone();
    let in_front = Signal::new(comes_to_front(&front.get_untracked()));
    let turning = {
      let in_front = in_front.clone();
      Effect::new(move || {
        let desk = front.get();
        if in_front.with_untracked(|before| before.desk != desk) {
          in_front.set(comes_to_front(&desk));
        }
      })
    };
    Self(Arc::new(Inner {
      way: computers.way().clone(),
      was_removed: computers.was_removed().clone(),
      sidebar: computers.here().side.sidebar().clone(),
      in_front,
      room_for_panes: Signal::new(PANES),
      reckoned_for: Mutex::default(),
      sliding: Sliding::new(ctx),
      fit: fits,
      laid_over,
      made_small,
      page,
      panel: ElementRef::new(),
      over_anchor,
      around_lines,
      pressed_in: Mutex::new(None),
      asks_at_press: Mutex::new(None),
      last_press: Mutex::default(),
      _measuring: measuring,
      _turning: turning,
    }))
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the outermost component provides the layout")
  }

  /// Of which the window shows a page. Whoever reads it in a `render` is rendered with the next one.
  pub fn desk(&self) -> Desk {
    self.0.in_front.with(|in_front| in_front.desk.clone())
  }

  fn side(&self) -> Side {
    self.0.in_front.with(|in_front| in_front.desk.side.clone())
  }

  pub fn view(&self) -> View {
    let in_front = self.0.in_front.get();
    let desk = &in_front.desk;
    if !desk.known.has_begun().get() {
      View::NothingYet
    } else if self.0.was_removed.get() {
      View::Removed
    } else if desk.places.now().with(|place| matches!(place, Place::Settings(_))) {
      View::Settings
    } else if !in_front.has_project.get() {
      View::NoProject
    } else if desk.known.shown().get().number.get().is_none() {
      View::NewChat
    } else {
      View::Chat
    }
  }

  pub fn fit(&self) -> &Signal<Fit> {
    &self.0.fit
  }

  pub fn laid_over(&self) -> &Signal<Option<Part>> {
    &self.0.laid_over
  }

  pub fn focus(&self) -> Arc<Focus> {
    self.0.in_front.with(|in_front| in_front.focus.clone())
  }

  pub fn sliding(&self) -> &Sliding {
    &self.0.sliding
  }

  pub fn window(&self) -> f32 {
    lock(&self.0.reckoned_for).map_or(0.0, |reckoned_for| reckoned_for.window)
  }

  /// The runner's thread can lead to another chat before what fits beside it is reckoned anew.
  pub fn is_reckoned_for(&self, view: View, chat: &OpenChat) -> bool {
    let reckoned_for = *lock(&self.0.reckoned_for);
    reckoned_for.is_some_and(|now| now.page.view == view && now.page.chat == chat.identity)
  }

  pub fn page(&self) -> &ElementRef {
    &self.0.page
  }

  pub fn panel(&self) -> &ElementRef {
    &self.0.panel
  }

  pub fn over_anchor(&self) -> &ElementRef {
    &self.0.over_anchor
  }

  pub fn covers_the_lines(&self) -> bool {
    self.0.fit.get().panes == Some(Stands::Over { is_large: true })
  }

  /// Ctrl+Enter answers a question wherever the focus is, so nothing may cover one.
  fn panes_cover_the_box(&self) -> bool {
    let lie_over = self.0.fit.get().panes == Some(Stands::Over { is_large: false });
    lie_over && !has_a_card(&self.desk().known.shown().get())
  }

  pub fn has_sidebar(&self) -> bool {
    self.0.fit.get().sidebar && self.side().sidebar().get()
  }

  pub fn has_details(&self) -> bool {
    self.0.fit.get().details && self.side().details().get()
  }

  pub fn covers_details(&self) -> bool {
    self.0.fit.get().covers_details && self.side().details().get()
  }

  pub fn shows_chats(&self) -> Memo<bool> {
    let (fit, laid_over) = (self.0.fit.clone(), self.0.laid_over.clone());
    let (now, sidebar) = (self.0.way.now().clone(), self.0.sidebar.clone());
    Memo::new(move || {
      let (has_place, is_wanted, laid_over) = (fit.get().sidebar, sidebar.get(), laid_over.get());
      let is_settings = now.with(|now| matches!(now, Place::Settings(_)));
      !is_settings && ((has_place && is_wanted) || laid_over == Some(Part::Sidebar))
    })
  }

  pub fn press(&self, part: Part, press: &Press) {
    let (fit, side) = (self.0.fit.get_untracked(), self.side());
    let (has_place, wanted) = match part {
      Part::Sidebar => (fit.sidebar, side.sidebar()),
      Part::Details => (fit.details, side.details()),
      Part::Panes => return self.turns_panes(press),
    };
    if self.0.laid_over.get_untracked() == Some(part) {
      set(&self.0.laid_over, None);
    } else if has_place {
      wanted.update(|wanted| *wanted = !*wanted);
    } else {
      set(&self.0.laid_over, Some(part));
      self.focus().opens(part, press);
    }
  }

  fn turns_panes(&self, press: &Press) {
    let side = self.side();
    if side.opened().with_untracked(|opened| opened.is_open) {
      side.put_away();
    } else {
      side.bring_back();
      self.focus().opens(Part::Panes, press);
    }
  }

  pub fn close(&self, part: Part) {
    let side = self.side();
    match part {
      Part::Panes => side.put_away(),
      Part::Sidebar | Part::Details => set(&self.0.laid_over, None),
    }
  }

  /// Whoever has opened it with the mouse goes on writing, where there is something to write in. All others get the focus back
  /// at the button, as it goes.
  fn hears_esc(&self, part: Part) -> bool {
    let (focus, side) = (self.focus(), self.side());
    if part == Part::Panes && side.large().get_untracked() {
      side.enlarge(false);
      set(&self.0.made_small, true);
      return true;
    }
    let is_in = focus.keeps_whether_it_is_in(part);
    let led = side.led().get_untracked().filter(|_| part == Part::Panes);
    let is_from_details = led.as_ref().is_some_and(Led::is_from_details);
    let closes_only = led.filter(|_| !self.are_panes_in_the_way());
    if closes_only.is_some() && !is_in {
      return false;
    }
    let has_others = side.opened().with_untracked(|opened| opened.tabs.len() > 1);
    let others_stay = has_others && closes_only.as_ref().is_some_and(Led::leaves_another_tab);
    let has_message_box = matches!(self.view(), View::NewChat | View::Chat);
    let goes_back = match focus.opened_by_key(part) {
      Some(OpenedBy {
        button_of_title_bar: None,
        ..
      }) if is_from_details => {
        let stand_beside = self.0.fit.get_untracked().details && side.details().get_untracked();
        stand_beside || !others_stay && self.has_details_without_panes()
      }
      opened_by => opened_by.is_some(),
    };
    let writes = has_message_box && is_in && !goes_back;
    if others_stay && self.leaves(part) {
      focus.was_led_back();
    }
    match closes_only {
      Some(led) => side.leaves(&led),
      None => self.close(part),
    }
    if writes {
      self.desk().places.to_message_box();
    }
    true
  }

  fn has_details_without_panes(&self) -> bool {
    self.fit_without_panes(self.view()).details && self.side().details().get_untracked()
  }

  fn fit_without_panes(&self, view: View) -> Fit {
    let has_sidebar = self.side().sidebar().get_untracked();
    fit_without_panes(self.window(), view, has_sidebar)
  }

  fn leaves(&self, part: Part) -> bool {
    let has_sidebar = self.side().sidebar().get_untracked();
    let leaving = Leaving {
      panes_lie_over: self.panes_lie_over(),
      has_entry: has_sidebar && self.fit_without_panes(View::Settings).sidebar,
    };
    self.focus().leaves(part, leaving)
  }

  fn panes_hear_esc(&self) -> bool {
    let is_led = self.side().led().get().is_some();
    self.are_panes_in_the_way() || is_led
  }

  /// Beside the chat a pane is in nobody's way, but the next Esc after the one that has made it small closes it there as well.
  fn are_panes_in_the_way(&self) -> bool {
    let side = self.side();
    let (fit, is_large, made_small) = (self.0.fit.get(), side.large().get(), self.0.made_small.get());
    matches!(fit.panes, Some(Stands::Over { .. })) || is_large || made_small
  }

  fn panes_lie_over(&self) -> bool {
    matches!(self.0.fit.get_untracked().panes, Some(Stands::Over { .. }))
  }

  fn is_pressed_in(&self, part: Part) {
    *lock(&self.0.pressed_in) = Some(part);
  }

  /// Has to hear of a press after what it was in. A menu that something laid over has opened lies beside it on the screen, and
  /// is still in it.
  pub fn is_pressed(&self, at: (f32, f32)) {
    let (x, y) = mem::replace(&mut *lock(&self.0.last_press), at);
    if (x - at.0).abs() <= NEAR && (y - at.1).abs() <= NEAR {
      self.focus().leads_on_after_a_second_press();
    }
    let (pressed_in, side) = (lock(&self.0.pressed_in).take(), self.side());
    let laid_over = self.0.laid_over.get_untracked();
    let around_panes = match self.panes_cover_the_box() {
      true => &self.0.panel,
      false => side.lines(),
    };
    let is_beside_panes = laid_over.is_none() && self.panes_lie_over() && around_panes.hovered();
    *lock(&self.0.asks_at_press) = is_beside_panes.then(|| side.asks().get_untracked());
    if let Some(part) = laid_over.filter(|part| pressed_in != Some(*part)) {
      self.close(part);
    }
    if pressed_in != Some(Part::Panes) {
      set(&self.0.made_small, false);
    }
  }

  /// Without the pane the sidebar can have a place again. Closed by the press alone, what was pressed would lie elsewhere when
  /// the button comes up, and hear of no click. It has heard of it before this, and the pane that it has opened stays.
  pub fn is_clicked(&self) {
    let asks_at_press = lock(&self.0.asks_at_press).take();
    if asks_at_press == Some(self.side().asks().get_untracked()) {
      self.close(Part::Panes);
    }
  }

  fn wants(side: &Side) -> Wants {
    Wants {
      sidebar: side.sidebar().get(),
      details: side.details().get(),
      width: side.width().get(),
    }
  }

  fn widens(&self, width: f32) {
    let beside_details = room_beside_details(self.0.room_for_panes.get_untracked());
    let details_give_way = beside_details.is_some_and(|room| width > room);
    self.side().widen(width, details_give_way);
  }

  fn measure(&self, window: f32) {
    let desk = self.desk();
    let (side, known) = (&desk.side, &desk.known);
    let (view, panes, chat) = (
      self.view(),
      self.0.in_front.with(|in_front| in_front.panes.clone()).get(),
      known.shown().get(),
    );
    let page = ShownPage {
      view,
      chat: chat.identity,
      is_told: known.remembered().is_read.get() && chat.opening.get() != Opening::Reading,
    };
    let wants = Self::wants(side);
    let now = ReckonedFor {
      window,
      page,
      panes,
      wide: wants.width.wanted,
    };
    let before = lock(&self.0.reckoned_for).replace(now);
    if before.is_none_or(|before| before.page != page) {
      self.0.sliding.comes_to_another_page();
    }
    if before.is_some_and(|before| now.is_resized_from(&before)) {
      self.0.sliding.is_resized();
    }
    let fit = fit(window, view, panes, wants);
    if wants.width.details_give_way && fit.details && matches!(fit.panes, Some(Stands::Beside(_))) {
      side.widen(wants.width.wanted, false);
    }
    set(&self.0.fit, fit);
    let left = if wants.sidebar && fit.sidebar {
      sidebar::WIDTH
    } else {
      GAP
    };
    set(&self.0.room_for_panes, room_for_panes(window - left - GAP));
    let has_room_beside = room_for_panes(window - 2.0 * GAP) >= NARROWEST_PANES;
    set(side.has_room_beside(), has_room_beside);
    let room = Room {
      sidebar: fit.sidebar,
      details: fit.details,
      pane: !matches!(fit.panes, Some(Stands::Over { .. })),
    };
    set(side.room(), room);
    // Large it covers all of them, and one would press what nobody sees.
    let are_covered = fit.panes == Some(Stands::Over { is_large: true });
    side.lines().mutable().set_inert(are_covered);
    let has_place_again = match self.0.laid_over.get_untracked() {
      Some(Part::Sidebar) => fit.sidebar,
      Some(Part::Details) => fit.details,
      Some(Part::Panes) | None => false,
    };
    if has_place_again {
      set(&self.0.laid_over, None);
    }
  }
}

/// By itself, because it renders with whatever happens to the window.
pub struct Measure {
  layout: Layout,
}

impl Component for Measure {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      layout: Layout::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    self.layout.measure(ctx.window().info().logical_width());
    Column::new()
  }

  fn after_layout(&self) {
    self.layout.sliding().is_laid_out();
  }
}
