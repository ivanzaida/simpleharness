# Faults of lurq 0.90.0

The faults listed for 0.89.0 are fixed in 0.90.0. The references below are to the source of `lurq` 0.90.0.

## Meant so, or no fault

- An unknown icon name leaves an empty place: `ui::Icon` says that it "draws nothing"; a line in the log is a wish.
- Dialogs are stacked in the order they open, not in that of the tree, and so are popups (`src/app/runtime/layer_order.rs`).
- Key handlers hear a key from the root down: `src/app/runtime/keys_first.rs` says so, and `.keys_first(true)` turns it
  around.
- A popup closes for a left press only, and a disabled element hears none: said at `OutsidePress` (`src/app/ctx.rs:218`)
  and at `Node::disabled` (`src/node/node.rs:4182`).
- A `Text` does not move its words by its padding: a test of lurq's own holds it so (`tests/input/text/copy.rs:176`),
  but the documentation of `Text` does not say it.
- A `ScrollArea` needs a height, and `.label(..)` for the keys: both are in its documentation
  (`src/ui/scroll_area.rs:121`, `:225`).
- A dialog does not reach into the title bar: meant so (`src/app/runtime.rs:10515`); `WindowChrome::overlay` covers the
  bar.
- A `HoverCard` without a title gives no description: it does not hold, its description alone is given
  (`src/ui/hover_card.rs:928`); only a card with neither has none.
- The pointer takes the focus out of a field that is typed in: `follow_pointer` says that the focus follows the pointer;
  an exception for a text field is a wish.
- A menu with `keeps_focus` goes back to its first item when a name changes: said there; an item with a `.key(..)` keeps
  its place.
- A tooltip shows by itself for what opens under a resting pointer: hover is meant so, as in a browser; to wait for a
  move is a wish.
- A press within 4 pixels of a scroll bar is the bar's: `SCROLLBAR_HIT_SLOP` says why (`src/layout/scrollbar.rs:362`).
- A wrapped text is only as wide as its longest line: chosen so; the width that it was given is a wish.
- Ligatures of a code font are not drawn: they are, in a picture with JetBrains Mono; the theme of simpleharness turns
  them off.
