use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Interval};
use lurq::app::events::{ImeCursorArea, TextComposer};
use lurq::components::{Column, Text};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::{TextStyle, TextUnderline};
use lurq::node::Element;
use simpleharness_link::terminal::{Cursor, Ink, Shape};

use super::cells::{Cell, cell_at};
use super::ink::Paints;
use super::rows::{Grid, HIGH, alone, styled};
use super::screen::Screen;
use crate::controls::edge;
use crate::keys::Keys;
use crate::signals::set;
use crate::theme::{Shade, Space};

const BLINKS: Duration = Duration::from_millis(530);
/// A block is a little lower than the line, so that two of them below each other are two.
const BLOCK: f32 = 15.0;
const THIN: f32 = 2.0;

#[derive(Clone)]
pub(super) struct CursorView {
  pub screen: Screen,
  pub element: ElementRef,
  pub composer: TextComposer,
  pub composed: Signal<String>,
  pub grid: Grid,
  /// It looks as if it had the focus, for it gets it back.
  pub is_asked: bool,
}

impl PartialEq for CursorView {
  fn eq(&self, other: &Self) -> bool {
    self.screen.is(&other.screen)
      && self.composer == other.composer
      && self.grid == other.grid
      && self.is_asked == other.is_asked
  }
}

pub(super) struct TerminalCursor {
  /// That which has blinked away. Once it is elsewhere it is there at once.
  away: Signal<Option<Cursor>>,
  blinks: Interval,
  was: Ref<Option<Cursor>>,
  keys: Keys,
}

impl Component for TerminalCursor {
  type Props = CursorView;

  fn create(ctx: &mut Ctx) -> Self {
    let away = ctx.signal(None);
    let blinks = ctx.create_interval(BLINKS, {
      let (away, screen) = (away.clone(), ctx.props::<CursorView>().screen.clone());
      move || {
        let cursor = screen.cursor().get_untracked();
        let was_there = away.with_untracked(|away| *away != cursor);
        set(&away, cursor.filter(|_| was_there));
      }
    });
    Self {
      away,
      blinks,
      was: ctx.create_ref(None),
      keys: Keys::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let CursorView {
      screen,
      element,
      composer,
      composed,
      grid,
      is_asked,
    } = ctx.props::<CursorView>().clone();
    let (cursor, composed) = (screen.cursor().get(), composed.get());
    let has_focus = element.focus_signal().get() && self.keys.has_the_window_in_front();
    let all = Column::new().absolute(Space::Lg.px(), Space::Md.px(), 0.0, 0.0).overflow_visible();
    let Some(cursor) = cursor else {
      self.blinks.stop();
      return all;
    };
    composer.set_caret(ImeCursorArea {
      x: Space::Lg.px() + grid.at(cursor.column),
      y: Space::Md.px() + f32::from(cursor.row) * HIGH,
      width: grid.cell,
      height: HIGH,
    });
    let may_blink = cursor.blinks && has_focus && composed.is_empty() && !ctx.theme().reduced_motion();
    if may_blink && self.was.get() != Some(cursor) {
      self.blinks.restart();
    } else if !may_blink {
      self.blinks.stop();
    }
    self.was.set(may_blink.then_some(cursor));
    let all = all.absolute(
      Space::Lg.px(),
      Space::Md.px() + f32::from(cursor.row) * HIGH,
      0.0,
      HIGH,
    );
    let paints = Paints::of(ctx);
    if !composed.is_empty() {
      let style = styled(&Ink::default(), paints.ink(&Ink::default(), false).letters);
      let style = TextStyle {
        underline: Some(TextUnderline::new()),
        ..style
      };
      return all.child(
        Text::rich([RichTextSpan::new(composed, style)])
          .id("terminal-composed")
          .nowrap()
          .absolute_position(grid.at(cursor.column), 0.0)
          .height(HIGH)
          .background(Shade::Panel),
      );
    }
    if may_blink && self.away.get() == Some(cursor) {
      return all;
    }
    let lines = screen.lines().get();
    let line = lines.get(usize::from(cursor.row)).map(Signal::get).unwrap_or_default();
    let cell = cell_at(&line.row, cursor.column);
    let wide = grid.at(cell.map_or(1, |cell| cell.wide));
    let at = grid.at(cell.map_or(cursor.column, |cell| cell.at));
    let space = (HIGH - BLOCK) / 2.0;
    let block = Column::new().absolute(at, space, wide, BLOCK);
    let drawn = match (has_focus || is_asked, cursor.shape) {
      (false, _) => block.border(edge(Shade::Text)),
      (true, Shape::Block) => block.background(Shade::Text),
      (true, Shape::Line) => Column::new()
        .absolute(at, space + BLOCK - THIN, wide, THIN)
        .background(Shade::Text),
      (true, Shape::Bar) => Column::new().absolute(at, space, THIN, BLOCK).background(Shade::Text),
    };
    let covers = (has_focus || is_asked) && cursor.shape == Shape::Block;
    let letter = cell.filter(|cell| covers && !cell.ink.hidden && !cell.text.trim().is_empty());
    let letter = letter.map(|cell: Cell<'_>| alone(&grid, &cell, paints.under_the_cursor()));
    all.child(drawn.id("terminal-cursor")).children(letter)
  }
}
