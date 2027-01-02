use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::{iter, mem};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, OutsidePress, Placement};
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::components::{Column, Popup, Row};
use lurq::core::{ElementRef, RectObserver, Ref, Signal};
use lurq::layout::Alignment;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, FocusGroup, HitTestBehavior};
use lurq::ui::{self, MenuEntry, MenuItem, MenuPart, SubmenuOpen};

use super::{BEGINS, DIVIDER, Does, Handle, KEYED, Menu, Offset, Part, Picked, STILL, WIDE};
use crate::controls::Beside;
use crate::keys::{Keys, SignalId};
use crate::menu::Line;
use crate::signals::set;
use crate::theme::{Space, height};

const ALL: Dimension = Dimension::Pct(100.0);
const GAP: f32 = Space::Xs.px();
const AROUND: f32 = Space::Xs.px();
const MARGIN: f32 = Space::Sm.px();
const SEPARATOR: f32 = 2.0 * Space::Xs.px() + DIVIDER;
const BESIDE_THE_BAR: Space = Space::Lg;

type Page = Option<Arc<str>>;

#[derive(Clone, Copy)]
enum Side {
  Above,
  Below,
}

#[derive(Clone)]
struct InMenus(Vec<SignalId>);

pub(super) struct Floats {
  handle: Handle,
  beside: Beside,
  keys: Keys,
  focus: FocusHandle,
  is_in_menu: bool,
  content: Mutex<ElementRef>,
  moved: Signal<f32>,
  watched: Mutex<Option<RectObserver>>,
  shown_before: Mutex<Option<Page>>,
  opened_on: Mutex<Arc<OnceLock<Side>>>,
  back: Arc<Mutex<Option<Does>>>,
  has_focus: Ref<bool>,
}

impl Component for Floats {
  type Props = Menu;

  fn create(ctx: &mut Ctx) -> Self {
    let around = ctx.use_context::<InMenus>();
    let is_in_menu = around.is_some();
    let handle = ctx.props::<Menu>().handle.clone();
    handle.stands_in(around.map(|InMenus(menus)| menus).unwrap_or_default());
    ctx.provide(InMenus(handle.and_around()));
    Self {
      beside: Beside::provide(ctx),
      keys: Keys::of(ctx),
      focus: ctx.focus_handle(),
      is_in_menu,
      content: Mutex::default(),
      moved: Signal::new(0.0),
      watched: Mutex::default(),
      shown_before: Mutex::default(),
      opened_on: Mutex::default(),
      back: Arc::default(),
      has_focus: Ref::new(false),
      handle,
    }
  }

  fn on_unmounted(&self) {
    self.handle.closes_as_it_goes();
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = ctx.props::<Menu>().clone();
    let handle = menu.handle.clone();
    let heights = handle.heights.get_or_init(Heights::new);
    let side = lock(&self.opened_on).get().copied();
    let placement = match side {
      Some(Side::Above) => Placement::TopStart,
      Some(Side::Below) => Placement::BottomStart,
      None => menu.placement.unwrap_or(Placement::BottomStart),
    };
    let leaves_focus = menu.leaves_focus;
    let lets_presses_by = leaves_focus || menu.lets_presses_by;
    let offset = menu.offset.unwrap_or(Offset {
      // One over another menu is flush with its edge, which is beside the button by what the menu has around its lines.
      beyond: if self.is_in_menu { GAP } else { 0.0 },
      away: GAP,
    });
    let is_open = handle.open.get();
    handle.is_drawn.store(is_open, Ordering::Relaxed);
    if !is_open {
      // lurq forgets which line the keys were on when it draws the menu closed, and only then.
      let _ = Element::from(menu.within(0.0, Free::NOTHING, heights, false));
      *lock(&self.shown_before) = None;
      *lock(&self.opened_on) = Arc::default();
      *lock(&self.watched) = None;
      // Opened from elsewhere, it leads back there, which lurq does.
      if handle.was_closed_with_esc() && handle.is_pressed.swap(false, Ordering::Relaxed) {
        ctx.focus(&handle.button);
      }
      return popup(&handle, placement, offset, Column::new())
        .takes_focus(!leaves_focus)
        .outside_press(presses(lets_presses_by))
        .switch_on_anchor_press(!lets_presses_by);
    }
    let before = lock(&self.shown_before).replace(menu.page.clone());
    let begins = before.is_none();
    if begins && menu.stays_on_its_side {
      *lock(&self.content) = self.content_that_tells_its_side();
    }
    if before.is_some_and(|before| before != menu.page) {
      ctx.focus(menu.begins_at.as_ref().unwrap_or(&lock(&self.content)));
    }
    lock(&self.back).clone_from(&menu.back);
    let hides_the_ring =
      (begins && menu.back.is_some() && menu.keys.is_none()).then(|| self.hides_the_ring(menu.begins_at.clone()));
    // An element cuts off what reaches beyond it, and that is the shadow of the menu.
    let content = match leaves_focus || !menu.stops.is_empty() {
      // Without it a press on what is no line takes the focus from where it is.
      true => Column::new().focusable(false),
      false => Column::new(),
    };
    let content = content
      .on_key_down(self.hears_first(&menu))
      .overflow_visible()
      .align_items(Alignment::Stretch)
      .ref_element(lock(&self.content).clone())
      .on_mouse_down({
        let handle = handle.clone();
        move |event: MouseEvent| {
          handle.keys.pressed(&event, &handle.and_around());
          if event.button == MouseButton::Left {
            set(&handle.is_typed_in, false);
          }
        }
      })
      .on_key_down({
        let (back, keys, has_focus) = (menu.back.clone(), self.keys.clone(), self.has_focus.clone());
        move |event: KeyboardEvent| {
          has_focus.set(event.focus_within);
          let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
          let is_for_page = event.focus_within && !event.text_input_focused && !event.default_prevented();
          if let Some(back) = &back
            && is_plain
            && is_for_page
            && event.key == "ArrowLeft"
          {
            event.stop_propagation();
            event.prevent_default();
            if !keys.is_held() {
              back();
            }
          }
        }
      });
    let free = Free::of(ctx);
    let room = self.room(free, &handle, offset.away, side).min(menu.highest);
    let lines = Column::new()
      .align_items(Alignment::Stretch)
      .overflow_visible()
      .ref_element(self.beside.frame())
      .child(menu.within(room, free, heights, begins));
    let content = content
      .child(lines)
      // Without a key it would be another one whenever the page mounts more or less than the one before.
      .child(Element::component_keyed::<GoesBackWhenClosed>("goes-back", Back(self.back.clone())))
      .child(self.closes(&handle))
      .with_children(hides_the_ring);
    popup(&handle, placement, offset, content)
      .takes_focus(!leaves_focus)
      .outside_press(presses(lets_presses_by))
      .switch_on_anchor_press(!lets_presses_by)
  }
}

impl Handle {
  /// lurq leaves a menu open that is taken away. Nobody would see it, and it would keep every key to itself.
  fn closes_as_it_goes(&self) {
    self.is_drawn.store(false, Ordering::Relaxed);
    self.close();
  }

  fn takes_what_the_keys_have_gone_to(&self, picks: &[Picked]) {
    if !self.has_moved_by_keys.load(Ordering::Relaxed) {
      return;
    }
    // With the Tab that is heard here, lurq shows the focus wherever it is.
    let has_focus = |pick: &&Picked| pick.element.focus_visible_within_signal().get_untracked();
    if let Some(pick) = picks.iter().find(has_focus) {
      (pick.takes)();
    }
  }
}

impl Floats {
  /// lurq tells a menu of a key before what stands in it, and one below another before that one.
  fn hears_first(&self, menu: &Menu) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let seconds: Vec<&Menu> = menu
      .parts
      .iter()
      .filter_map(|part| match part {
        Part::Opens(_, second) => Some(&**second),
        _ => None,
      })
      .collect();
    let all = iter::once(menu).chain(seconds.iter().copied());
    let hears: Vec<_> = all.filter_map(|menu| menu.hears_first.clone()).collect();
    let seconds = seconds.into_iter().map(|second| {
      let picks = second.parts.iter().filter_map(|part| match part {
        Part::Picks(picks) => Some(picks.iter().map(|(_, picked)| picked.clone())),
        _ => None,
      });
      (second.handle.clone(), picks.flatten().collect())
    });
    let seconds: Vec<(Handle, Vec<Picked>)> = seconds.collect();
    let (stops, focus) = (menu.stops.clone(), self.focus.clone());
    let (by_key, handle, keys) = (menu.by_key.clone(), menu.handle.clone(), self.keys.clone());
    move |event: KeyboardEvent| {
      hears.iter().for_each(|hears| hears(&event));
      let is_for_a_line =
        event.focus_within && !event.text_input_focused && !event.composing && !event.default_prevented();
      if is_for_a_line && let Some(line) = by_key.iter().find(|line| line.stroke.is(&event)) {
        // Else lurq goes to a line that begins with this letter, or writes it into the field that the line leads to.
        event.stop_propagation();
        event.prevent_default();
        if !keys.is_held() && handle.open.get_untracked() {
          if !line.keeps_open {
            handle.close();
          }
          (line.does)();
        }
        return;
      }
      if stops.is_empty() || event.ctrl || event.alt || event.meta || event.default_prevented() {
        return;
      }
      if event.key != "Tab" {
        let moves = matches!(&*event.key, "ArrowUp" | "ArrowDown" | "Home" | "End") || event.key.chars().count() == 1;
        if moves && let Some((second, _)) = seconds.iter().find(|(second, _)| second.open.get_untracked()) {
          second.has_moved_by_keys.store(true, Ordering::Relaxed);
        }
        return;
      }
      let open = seconds.iter().find(|(second, _)| second.open.get_untracked());
      if !event.focus_within && open.is_none() {
        return;
      }
      event.stop_propagation();
      event.prevent_default();
      let from = stops.iter().position(|stop| match open {
        Some((second, _)) => is_same(stop, &second.button),
        None => stop.focus_signal().get_untracked(),
      });
      let last = stops.len() - 1;
      let to = match (from, event.shift) {
        (None, false) => 0,
        (Some(at), false) if at == last => 0,
        (Some(at), false) => at + 1,
        (None | Some(0), true) => last,
        (Some(at), true) => at - 1,
      };
      if let Some((second, picks)) = open {
        second.takes_what_the_keys_have_gone_to(picks);
        second.close();
      }
      focus.focus(&stops[to]);
    }
  }

  /// By itself lurq gives the first Esc to a tooltip of what stands in the menu. It tells one element after the other of a key,
  /// so this is the last one, after a field that has a use for it.
  fn closes(&self, handle: &Handle) -> Row {
    let (has_focus, handle) = (self.has_focus.clone(), handle.clone());
    Row::new().on_key_down(move |event: KeyboardEvent| {
      if event.key != "Escape" || !has_focus.get() || event.composing {
        return;
      }
      let is_free = !event.default_prevented();
      // The keys of a search have closed the menu by now.
      if is_free || !handle.open.get_untracked() {
        handle.with_esc.store(true, Ordering::Relaxed);
      }
      if is_free {
        event.stop_propagation();
        event.prevent_default();
        handle.close();
      }
    })
  }

  /// lurq rings what gets the focus as a menu opens, also after a press, and that is the button of a page that leads back. This
  /// gets it instead, unless a line is chosen, and what then asks for it is ringed only after a key.
  fn hides_the_ring(&self, begins_at: Option<ElementRef>) -> Row {
    // Focusing the outer column would follow autofocus back to this row.
    let content = begins_at.unwrap_or_else(|| self.beside.frame());
    let focus = self.focus.clone();
    Row::new()
      .tab_index(-1)
      .autofocus(true)
      .on_focus(move || focus.focus(&content))
  }

  /// With the reference of the last time lurq would say nothing of a menu that opens again where it was.
  fn content_that_tells_its_side(&self) -> ElementRef {
    let content = ElementRef::new();
    let (button, opened_on) = (self.handle.button.clone(), lock(&self.opened_on).clone());
    content.observe_rect(move |content| {
      opened_on.get_or_init(|| match content.y < button.y() {
        true => Side::Above,
        false => Side::Below,
      });
    });
    content
  }

  fn room(&self, free: Free, handle: &Handle, away: f32, side: Option<Side>) -> f32 {
    if handle.at.get().is_some() {
      return free.whole();
    }
    // What is around the button can move it, such as a message that grows, without anything else telling the menu.
    self.moved.get();
    lock(&self.watched).get_or_insert_with(|| {
      let moved = self.moved.clone();
      handle
        .button
        .add_rect_observer_before_paint(move |button| set(&moved, button.y))
    });
    match side {
      Some(Side::Above) => free.above(&handle.button, away),
      Some(Side::Below) => free.below(&handle.button, away),
      None => free.beside(&handle.button, away),
    }
  }
}

/// lurq opens no menu over the title bar, and turns it to the other side instead.
#[derive(Clone, Copy)]
struct Free {
  top: f32,
  bottom: f32,
}

impl Free {
  const NOTHING: Self = Self { top: 0.0, bottom: 0.0 };

  /// Whoever asks is rendered whenever the window is moved.
  fn of(ctx: &Ctx) -> Self {
    let window = ctx.window();
    Self {
      top: window.title_bar_inset() + MARGIN,
      bottom: window.logical_height() - MARGIN,
    }
  }

  fn whole(self) -> f32 {
    self.bottom - self.top
  }

  fn beside(self, button: &ElementRef, away: f32) -> f32 {
    let (above, below) = (self.above(button, away), self.below(button, away));
    above.max(below).min(self.whole())
  }

  fn above(self, button: &ElementRef, away: f32) -> f32 {
    button.bounds().y - away - self.top
  }

  fn below(self, button: &ElementRef, away: f32) -> f32 {
    let button = button.bounds();
    self.bottom - button.y - button.height - away
  }
}

pub(crate) fn is_same(one: &ElementRef, other: &ElementRef) -> bool {
  one.focus_signal().id() == other.focus_signal().id()
}

fn presses(are_let_by: bool) -> OutsidePress {
  match are_let_by {
    true => OutsidePress::PassThrough,
    false => OutsidePress::Consume,
  }
}

fn popup(handle: &Handle, placement: Placement, offset: Offset, content: Column) -> Popup {
  let popup = Popup::new(handle.button.clone(), content)
    .open(handle.open.clone())
    .placement(placement)
    // By itself a popup of lurq hears no press, only what stands in it does.
    .hit_test(HitTestBehavior::Auto);
  let aside = match placement {
    Placement::TopEnd | Placement::BottomEnd => offset.beyond,
    _ => -offset.beyond,
  };
  match handle.at.get() {
    Some(at) => popup.at(Some(at)),
    None => popup.offset(aside, offset.away),
  }
}

impl Menu {
  fn within(self, room: f32, free: Free, measured: &Heights, begins: bool) -> ui::Menu {
    let is_open = self.handle.open.get();
    let (width, grows, around) = (self.width, self.grows, self.around_what_it_holds());
    let mut drawn = ui::Menu::new(self.handle.open.clone(), self.handle.button.clone())
      .submenus(SubmenuOpen::Press)
      .style(MenuPart::Panel, |style| match grows {
        true => style.min_width(width).max_width(width.max(WIDE)),
        false => style.width(width),
      })
      .style(MenuPart::Panel, |style| style.padding_x(around).padding_y(around))
      .inline(true);
    if let Some(id) = self.id {
      drawn = drawn.id(id);
    }
    if let Some(keys) = &self.keys {
      drawn = drawn.keeps_focus(keys);
    }
    if !is_open {
      return drawn;
    }
    let is_keyed = self.keys.is_some();
    // Unless a search keeps it, lurq moves the focus with the pointer, out of a field as well.
    let is_still = self.handle.is_typed_in.get() && !is_keyed;
    let begins = (begins || measured.lines.no_longer_fit()) && !is_keyed;
    let set_up = |item: MenuItem| {
      // The tip that lurq has for it would lie over the menu where the window is narrow.
      let item = item.tooltip_when_cut(false).label_ref(ElementRef::new());
      let item = item.state(KEYED, is_keyed).state(STILL, is_still);
      item.state(BEGINS, begins)
    };
    let line = |entry: MenuEntry| match entry {
      MenuEntry::Item(item) => MenuEntry::Item(set_up(item)),
      entry => entry,
    };
    let parts = with_lines(self.parts);
    let mut takes = 2.0 * around + Space::Xxs.px() * parts.len().saturating_sub(1) as f32;
    let mut elements = 0;
    let mut ready = Vec::new();
    for part in parts {
      ready.push(match part {
        Part::Lines(lines) => MenuEntry::Scroll {
          entries: lines.into_iter().map(line).chain([measured.lines.ruler()]).collect(),
          max_height: 0.0,
        },
        Part::Picks(picks) => {
          let picks = picks.into_iter().map(|(item, picked)| {
            let line = Column::new()
              .align_items(Alignment::Stretch)
              .ref_element(picked.element)
              .child(set_up(item));
            let has_moved = self.handle.has_moved_by_keys.clone();
            // lurq gives the focus to a line that the pointer comes to. One that rests while the arrows move on is not told of.
            let line = match picked.can_be {
              true => line.on_mouse_enter(move || has_moved.store(false, Ordering::Relaxed)),
              false => line,
            };
            MenuEntry::Element(line.into())
          });
          MenuEntry::Scroll {
            entries: picks.chain([measured.lines.ruler()]).collect(),
            max_height: 0.0,
          }
        }
        Part::Fills(fills) => MenuEntry::Element(fills(room.max(height::ROW))),
        Part::Opens(item, second) => {
          takes += height::ROW;
          second.handle.stands_in(self.handle.and_around());
          let second = second.over(room, free);
          line(item.quiet().submenu(second).into())
        }
        Part::Stays(entry) | Part::Entry(entry) => match entry {
          MenuEntry::Element(element) => {
            elements += 1;
            let mut held = Column::new()
              .align_items(Alignment::Stretch)
              .ref_element(measured.at(elements - 1))
              .child(element);
            if is_still {
              // The pointer never takes the focus into such a group from outside of it.
              held = held.focus_group(FocusGroup::none().follow_pointer(true));
            }
            MenuEntry::Element(held.into())
          }
          entry => {
            takes += match entry {
              MenuEntry::Separator => SEPARATOR,
              _ => height::ROW,
            };
            line(entry)
          }
        },
      });
    }
    let most = (room - takes - measured.of(elements)).max(height::ROW);
    for entry in &mut ready {
      if let MenuEntry::Scroll { max_height, .. } = entry {
        *max_height = most;
      }
    }
    if measured.lines.scroll_in(most) {
      drawn = drawn.style(MenuPart::Scroll, |style| style.padding_end(BESIDE_THE_BAR));
    }
    ready.into_iter().fold(drawn, ui::Menu::entry)
  }

  fn around_what_it_holds(&self) -> f32 {
    match self.parts.iter().any(|part| matches!(part, Part::Fills(_))) {
      true => 0.0,
      false => AROUND,
    }
  }

  fn over(self, room: f32, free: Free) -> ui::Menu {
    let (handle, button) = (self.handle.clone(), &self.handle.button);
    let key = format!("closes-{:?}", handle.open.id());
    let closes = Element::component_keyed::<ClosesWhenGone>(key, handle.clone());
    let around = self.around_what_it_holds();
    let room = match button.is_attached() {
      true if free.above(button, GAP) >= self.enough_above => free.above(button, GAP).min(room),
      true => free.beside(button, GAP).min(room),
      false => room,
    };
    let room = room.min(self.highest);
    let placement = self.placement.unwrap_or(Placement::TopEnd);
    let is_open = handle.open.get();
    let begins = !handle.is_drawn.swap(is_open, Ordering::Relaxed) && is_open;
    if begins {
      handle.has_moved_by_keys.store(false, Ordering::Relaxed);
    }
    self
      .within(room, free, handle.heights.get_or_init(Heights::new), begins)
      .inline(false)
      .placement(placement)
      // lurq takes what this one has around its lines for what lies between the line and the edge of the menu that it is in.
      .offset(AROUND - around)
      .cross_offset(AROUND + around)
      // lurq gives a second menu no handler of its own. Lying over its lines this hears each press on them, and so do they.
      .child(
        Row::new()
          .absolute_position(0.0, 0.0)
          .size(ALL, ALL)
          .on_mouse_down(move |event: MouseEvent| handle.keys.pressed(&event, &handle.and_around()))
          .child(closes),
      )
  }
}

fn with_lines(parts: Vec<Part>) -> Vec<Part> {
  if parts.iter().any(|part| matches!(part, Part::Lines(_))) {
    return parts;
  }
  let is_item = |part: &Part| matches!(part, Part::Entry(MenuEntry::Item(_)));
  let Some(begins) = parts.iter().position(is_item) else {
    return parts;
  };
  let mut before = parts;
  let mut lines = before.split_off(begins);
  let ends = lines.iter().position(|part| !matches!(part, Part::Entry(_)));
  let mut ends = ends.unwrap_or(lines.len());
  while ends < lines.len() && !is_item(&lines[ends - 1]) {
    ends -= 1;
  }
  let after = lines.split_off(ends);
  let lines = lines.into_iter().filter_map(|part| match part {
    Part::Entry(entry) => Some(entry),
    _ => None,
  });
  before.push(Part::Lines(lines.collect()));
  before.extend(after);
  before
}

/// lurq gives the bar no room of its own, and tells nobody whether there is one.
struct Lines {
  all: ElementRef,
  height: Ref<f32>,
  room: Ref<f32>,
  do_scroll: Ref<bool>,
  changed: Signal<u32>,
}

impl Lines {
  fn new() -> Self {
    let lines = Self {
      all: ElementRef::new(),
      height: Ref::new(0.0),
      room: Ref::new(0.0),
      do_scroll: Ref::new(false),
      changed: Signal::new(0),
    };
    lines.all.observe_rect_before_paint({
      let (height, room) = (lines.height.clone(), lines.room.clone());
      let (do_scroll, changed) = (lines.do_scroll.clone(), lines.changed.clone());
      move |all| {
        height.set(all.height);
        if is_more(all.height, room.get()) != do_scroll.get() {
          changed.update(|changed| *changed += 1);
        }
      }
    });
    lines
  }

  fn ruler(&self) -> MenuEntry {
    let ruler = Row::new()
      .absolute_position(0.0, 0.0)
      .size(ALL, ALL)
      .hit_test(HitTestBehavior::None)
      .ref_element(self.all.clone());
    MenuEntry::Element(ruler.into())
  }

  /// They are drawn once more then, and lurq brings nothing into view that has been drawn anew since it was asked.
  fn no_longer_fit(&self) -> bool {
    is_more(self.height.get(), self.room.get()) && !self.do_scroll.get()
  }

  fn scroll_in(&self, room: f32) -> bool {
    self.changed.get();
    self.room.set(room);
    self.do_scroll.set(is_more(self.height.get(), room));
    self.do_scroll.get()
  }
}

fn is_more(height: f32, room: f32) -> bool {
  height > room + 0.5
}

pub(super) struct Heights {
  lines: Lines,
  elements: Mutex<Vec<ElementRef>>,
  heights: Arc<Mutex<Vec<f32>>>,
  sum: Signal<f32>,
}

impl Heights {
  fn new() -> Self {
    Self {
      lines: Lines::new(),
      elements: Mutex::default(),
      heights: Arc::default(),
      sum: Signal::new(0.0),
    }
  }

  fn at(&self, index: usize) -> ElementRef {
    let mut elements = lock(&self.elements);
    while elements.len() <= index {
      let (element, at) = (ElementRef::new(), elements.len());
      let (heights, sum) = (self.heights.clone(), self.sum.clone());
      lock(&heights).push(height::ROW);
      element.observe_rect_before_paint(move |element| {
        let all = {
          let mut heights = lock(&heights);
          heights[at] = element.height;
          heights.iter().sum()
        };
        set(&sum, all);
      });
      elements.push(element);
    }
    elements[index].clone()
  }

  fn of(&self, used: usize) -> f32 {
    self.sum.get();
    lock(&self.heights).iter().take(used).sum()
  }
}

struct GoesBackWhenClosed {
  back: Back,
}

#[derive(Clone)]
struct Back(Arc<Mutex<Option<Does>>>);

impl PartialEq for Back {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Component for GoesBackWhenClosed {
  type Props = Back;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      back: ctx.props::<Back>().clone(),
    }
  }

  fn on_unmounted(&self) {
    let back = mem::take(&mut *lock(&self.back.0));
    if let Some(back) = back {
      back();
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

struct ClosesWhenGone(Handle);

impl Component for ClosesWhenGone {
  type Props = Handle;

  fn create(ctx: &mut Ctx) -> Self {
    Self(ctx.props::<Handle>().clone())
  }

  fn on_unmounted(&self) {
    self.0.closes_as_it_goes();
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
