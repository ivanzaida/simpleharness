use std::collections::HashSet;
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{
  DragEvent, EditCommand, ImeEvent, KeyboardEvent, MouseButton, MouseEvent, PasteEvent, ScrollEvent,
};
use lurq::app::window::WindowHandle;
use lurq::core::{ElementRef, Signal};
use simpleharness_link::terminal::{Input, Mouse};

use super::Does;
use super::rows::{Grid, HIGH};
use super::screen::{At, By, Screen};
use super::typed::{Held, Pointer, arrows, pointed, typed};
use crate::keys::{Keys, Stroke};
use crate::signals::set;
use crate::theme::Space;

type KeyCode = String;

const NOTCH: f32 = 40.0;
const LINES_OF_A_NOTCH: f32 = 3.0;

pub(super) struct Hands {
  pub screen: Screen,
  pub element: ElementRef,
  pub grid: Grid,
  pub composed: Signal<String>,
  pub works: AtomicBool,
  pub is_a_mac: bool,
  does: Arc<dyn Fn(Does) + Send + Sync>,
  keys: Keys,
  focus: FocusHandle,
  window: WindowHandle,
  /// Only what went down here counts while it is held: another one still was for what had the focus before.
  down: Mutex<HashSet<KeyCode>>,
  has_copied: Mutex<Option<KeyCode>>,
  pointer: Mutex<Pressed>,
  /// Less than a whole line, from a touchpad.
  wheel: Mutex<f32>,
}

#[derive(Default)]
struct Pressed {
  by_program: Option<(u8, Held)>,
  selects: bool,
  at: Option<(u16, u16)>,
  y: f32,
  x: f32,
}

impl Hands {
  pub fn new(
    ctx: &mut Ctx,
    (screen, element, grid): (Screen, ElementRef, Grid),
    is_a_mac: bool,
    does: Arc<dyn Fn(Does) + Send + Sync>,
  ) -> Self {
    Self {
      screen,
      element,
      grid,
      composed: Signal::new(String::new()),
      works: AtomicBool::new(false),
      is_a_mac,
      does,
      keys: Keys::of(ctx),
      focus: ctx.focus_handle(),
      window: ctx
        .use_context::<WindowHandle>()
        .expect("lurq gives every component its window"),
      down: Mutex::default(),
      has_copied: Mutex::default(),
      pointer: Mutex::default(),
      wheel: Mutex::default(),
    }
  }

  pub fn goes_down(&self, event: &KeyboardEvent) {
    let is_of_windows = !self.is_a_mac && event.alt && event.key == "F4";
    if !event.focus_within || event.key == "F6" || is_of_windows || event.composing {
      return;
    }
    let works = self.works.load(Ordering::Relaxed);
    if !works && event.key == "Tab" {
      return;
    }
    event.stop_propagation();
    event.prevent_default();
    let was_for_another = match event.repeat {
      true => !lock(&self.down).contains(&event.code),
      false => {
        *lock(&self.has_copied) = None;
        lock(&self.down).insert(event.code.clone());
        self.keys.is_held()
      }
    };
    // What is selected has gone with the copy, and while the key is held it would interrupt.
    if was_for_another || lock(&self.has_copied).as_ref() == Some(&event.code) {
      return;
    }
    let is = |written: &str| Stroke::on(written, self.is_a_mac).is(event);
    if is("Ctrl+C")
      && let Some(text) = self.screen.selected()
    {
      // Of blank cells alone there is nothing to copy.
      if !text.is_empty() {
        self.window.copy_to_clipboard(text);
      }
      *lock(&self.has_copied) = Some(event.code.clone());
      self.screen.forget_selection();
      return;
    }
    if is("Ctrl+V") {
      if !event.repeat {
        self.window.edit(EditCommand::Paste);
      }
      return;
    }
    if let Some(text) = typed(event, self.screen.modes(), self.is_a_mac) {
      self.types(Input::Typed(text));
    }
  }

  pub fn comes_up(&self, event: &KeyboardEvent) {
    lock(&self.down).remove(&event.code);
  }

  pub fn leaves(&self) {
    lock(&self.down).clear();
  }

  pub fn composes(&self, event: ImeEvent) {
    match event {
      ImeEvent::Preedit { text, .. } => set(&self.composed, text),
      ImeEvent::Commit(text) => {
        set(&self.composed, String::new());
        self.types(Input::Typed(text));
      }
      ImeEvent::Enabled | ImeEvent::Disabled => {}
    }
  }

  pub fn pastes(&self, event: &PasteEvent) {
    if let Some(text) = event.text().filter(|text| !text.is_empty()) {
      event.prevent_default();
      event.stop_propagation();
      self.types(Input::Pasted(text.to_owned()));
    }
  }

  fn types(&self, input: Input) {
    if !self.works.load(Ordering::Relaxed) {
      return;
    }
    self.screen.forget_selection();
    self.looks_if(self.screen.follow());
    (self.does)(Does::Types(input));
  }

  fn looks_if(&self, is_elsewhere: bool) {
    if is_elsewhere {
      (self.does)(Does::Looks);
    }
  }

  pub fn presses(&self, event: &MouseEvent) {
    self.focus.focus(&self.element);
    let Some(at) = self.at(event.x, event.y) else {
      return;
    };
    let held = held(event.shift, event.alt, event.ctrl);
    let button = match event.button {
      MouseButton::Left => 0,
      MouseButton::Middle => 1,
      MouseButton::Right => 2,
      _ => return,
    };
    let is_for_program = self.is_for_program(event.shift);
    let pressed = Pressed {
      by_program: is_for_program.then_some((button, held)),
      selects: !is_for_program && button == 0,
      at: Some((at.column, at.row)),
      x: event.x,
      y: event.y,
    };
    let selects = pressed.selects;
    *lock(&self.pointer) = pressed;
    if is_for_program {
      self.points(Pointer::Down(button), at, held);
    } else if selects {
      self.screen.begin(at, By::clicks(event.click_count));
    }
  }

  /// Whether the pointer is above or below while one selects, so that the lines have to go on by themselves.
  pub fn drags(&self, event: &DragEvent) -> bool {
    let Some(at) = self.at(event.x, event.y) else {
      return false;
    };
    let (by_program, selects, is_elsewhere) = {
      let mut pointer = lock(&self.pointer);
      let is_elsewhere = pointer.at.replace((at.column, at.row)) != Some((at.column, at.row));
      (pointer.x, pointer.y) = (event.x, event.y);
      (pointer.by_program, pointer.selects, is_elsewhere)
    };
    if let Some((button, held)) = by_program
      && is_elsewhere
    {
      self.points(Pointer::Moves(Some(button)), at, held);
    }
    if !selects {
      return false;
    }
    self.looks_if(self.screen.select_to(at));
    self.lines_beyond(event.y) != 0
  }

  pub fn lets_go(&self, event: &DragEvent) {
    let pressed = mem::take(&mut *lock(&self.pointer));
    if let (Some((button, held)), Some(at)) = (pressed.by_program, self.at(event.x, event.y)) {
      self.points(Pointer::Up(button), at, held);
    }
    if pressed.selects {
      self.looks_if(self.screen.end());
    }
  }

  pub fn moves(&self, event: &MouseEvent) {
    if !self.is_for_program(event.shift) {
      return;
    }
    let Some(at) = self.at(event.x, event.y) else {
      return;
    };
    let is_elsewhere = {
      let mut pointer = lock(&self.pointer);
      let is_pressed = pointer.by_program.is_some() || pointer.selects;
      !is_pressed && pointer.at.replace((at.column, at.row)) != Some((at.column, at.row))
    };
    if is_elsewhere {
      self.points(Pointer::Moves(None), at, held(event.shift, event.alt, event.ctrl));
    }
  }

  pub fn goes_on(&self) {
    let (x, y) = {
      let pointer = lock(&self.pointer);
      (pointer.x, pointer.y)
    };
    if !self.screen.is_selecting() || self.screen.is_waiting() {
      return;
    }
    if let Some(at) = self.at(x, y) {
      let holds = self.screen.select_to(at);
      let scrolls = self.screen.scroll(self.lines_beyond(y));
      self.looks_if(holds || scrolls);
    }
  }

  pub fn wheels(&self, event: &ScrollEvent) {
    if event.delta_y == 0.0 {
      return;
    }
    event.prevent_default();
    event.stop_propagation();
    let lines = match event.notched {
      true => -event.delta_y / NOTCH * LINES_OF_A_NOTCH,
      false => -event.delta_y / HIGH,
    };
    let is_for_program = self.is_for_program(event.shift);
    let unit = if is_for_program { LINES_OF_A_NOTCH } else { 1.0 };
    let steps = {
      let mut wheel = lock(&self.wheel);
      if *wheel * lines < 0.0 {
        *wheel = 0.0;
      }
      *wheel += lines;
      let steps = (*wheel / unit).trunc();
      *wheel -= steps * unit;
      steps as i64
    };
    let modes = self.screen.modes();
    if is_for_program {
      if let Some(at) = self.at(event.x, event.y) {
        let wheel = Pointer::Wheel { is_up: steps < 0 };
        for _ in 0..steps.unsigned_abs() {
          self.points(wheel, at, held(event.shift, event.alt, event.ctrl));
        }
      }
    } else if modes.fills_screen && modes.wheel_is_arrows {
      if steps != 0 && self.works.load(Ordering::Relaxed) {
        (self.does)(Does::Types(Input::Typed(arrows(steps, modes))));
      }
    } else {
      self.looks_if(self.screen.scroll(steps));
    }
  }

  /// With Shift one selects also where a program hears the pointer.
  fn is_for_program(&self, shift: bool) -> bool {
    !shift && self.works.load(Ordering::Relaxed) && self.screen.mouse() != Mouse::None
  }

  fn points(&self, pointer: Pointer, at: At, held: Held) {
    if let Some(code) = pointed(pointer, (at.column, at.row), held, self.screen.mouse()) {
      (self.does)(Does::Types(Input::Typed(code)));
    }
  }

  fn at(&self, x: f32, y: f32) -> Option<At> {
    let size = self.screen.size()?;
    let of = self.element.bounds();
    let across = (x - of.x - Space::Lg.px()) / self.grid.cell;
    let row = ((y - of.y - Space::Md.px()) / HIGH).clamp(0.0, f32::from(size.rows.max(1) - 1));
    let last = f32::from(size.columns.max(1) - 1);
    Some(At {
      column: across.clamp(0.0, last) as u16,
      row: row as u16,
      across: (across - across.clamp(0.0, last).trunc()).clamp(0.0, 1.0),
    })
  }

  fn lines_beyond(&self, y: f32) -> i64 {
    let of = self.element.bounds();
    let (top, bottom) = (of.y + Space::Md.px(), of.y + of.height - Space::Md.px());
    match y {
      y if y < top => -1 - ((top - y) / HIGH) as i64,
      y if y > bottom => 1 + ((y - bottom) / HIGH) as i64,
      _ => 0,
    }
  }
}

fn held(shift: bool, alt: bool, ctrl: bool) -> Held {
  Held { shift, alt, ctrl }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
