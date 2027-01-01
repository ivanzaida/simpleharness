# Faults of lurq 0.91.0

The references below are to the source of `lurq` and `lurq_browser` 0.91.0.

## What is still there

### A list with an estimate asks about every row whenever one item changes

With `estimate_height`, each change of the items sums all rows up again from the first one, and asks for the estimate of each that was
not measured, also of those whose items are the same. In a chat at work that is every change of its last line. A row that only changes
its height asks about each row below it that was not measured, and about none above it: in each frame while a step opens high up in a
long chat, and not at all at its end.

Where: `prefix_dirty_from(0)` in `change_items`, `src/components/virtualized_list/changes.rs`, and for a height `prefix_dirty_from(row)` in
`src/components/virtualized_list.rs:658`, after which `rebuild_prefix_if_dirty` asks from that row on.

```rust
let list = VirtualizedList::new_shared(ctx, items.get()).estimate_height(move |_| { asked.fetch_add(1, Relaxed); 20.0 });
// Of 10,000 rows only the last item is another one now: `asked` is 9,978.
```

Mend: keep the estimate of a row for as long as its item is the same.

### A text whose first and last line have letters of different sizes gets a wrong height

The height of a rich text is taken from the baseline of its first line to that of its last, plus the height of the last line. This holds
only if both baselines lie equally deep in their lines, and how deep they lie depends on the font and its size. If the last line has
only smaller letters the text is too low, and what holds it cuts that line off at the bottom. If the first one has them, there is empty
room below.

In a message of the person a link is an object in the text, and its span has letters of 1 px, for the sign that lurq puts there comes
from another font and would move the words beside it. If words stand in the first line and nothing but a link to a page or a file in
the last, 4.7 of its 21 px are missing.

Where: `last_line_y - first_line_y + last_line_height` in `measure_buffer`, `src/app/glyph_engine.rs:3661`.

```rust
// Two lines, each 21 high.
let letters = |size: f32| TextStyle { font_size: size, line_height: 21.0 / size, ..TextStyle::default() };
Text::rich([RichTextSpan::new("Ferry\n", letters(14.0)), RichTextSpan::new("Ferry", letters(1.0))])
// It is 36.6 high and not 42. With the two sizes the other way round it is 47.4.
```

Mend: count from the top of the first line to the bottom of the last, `run.line_top + run.line_height` of the last run.

### A hover card that was moved into the window takes the wrong side for its own

`HoverCard` finds out where it was put by comparing its middle with that of its element. With an element higher than the window, in
something that scrolls, a card that is only clamped is then taken for one that has turned to the other side, and the room between the
two, which is the padding of its root, goes to the wrong edge.

Where: `Placed::read` in `src/ui/tip.rs`; the tooltip does the same in `read_placement`, `src/ui/tooltip.rs`.

```rust
// `tall` is 5000 high in a `ScrollVertical` in the middle of the window, which is scrolled to its end.
HoverCard::new().placement(Placement::TopStart).collision(CollisionStrategy::Clamp).offset(40.0).mount(ctx, tall)
// The card stands at the top of the window, and has its 40 above the panel instead of below it.
```

Mend: ask the overlay for the side, which `Overlay::tells_placement` knows, and give `HoverCard` the `.over(frame)` of a `Tooltip`.
The card of a command in an approval does not meet it: it is an `Overlay` that is `clear_of` the approval.

### A drag does not begin beside a text that can be selected

A press on an element with `start_drag_buttons` begins to select a text instead, if one that can be selected stands at the same height
anywhere in the window, and then no `on_drag_start` and no `on_drag_move` comes. So an edge beside a chat, and the divider of a
`Splitter` there as well, can be dragged only at the heights between two texts. 0.91.0 and 0.92.0 have the same code.

Where: `selectable_text_drag_start_endpoint` in `src/app/runtime.rs:15040` takes the nearest text of the window, and `pending_drag` in
line 6889 is there only without a selection that begins.

```rust
let edge = Row::new().size(8.0, 200.0).start_drag_buttons(MouseButtonMask::LEFT).on_drag_move(|event: DragEvent| moves(event));
Row::new().child(Text::new("Ferry").selectable(true)).child(edge) // at the height of "Ferry" nothing moves
```

Mend: let an element that is pressed and can be dragged go before a text that only stands nearby. Until then the edge of the side pane
keeps the press to itself and follows the pointer in a layer over the window. Once it is mended, `crates/ui/src/held.rs` goes with its
layer in `window.rs`, and `is_pressed` in `pane/edge.rs` becomes an `on_drag_move`.

### What moves away from a place that fades loses the components in it

A component is mounted elsewhere, its old place leaves with an `exit_animation`, and it gets other props in the same render. The
components that it holds and that have not changed are then missing in the new place, until they render again for another reason.
Found with the details of a chat. The example is what they came down to and was not tried by itself; the cause is read from the code,
which is the same in 0.91.0 and 0.92.0.

Where: `replace_live_component_root` in `src/app/runtime.rs` lets the unchanged ones stand for themselves, and looks for their nodes
in the old tree only after `preserve_ids_from` has moved what leaves out of it, so `take_held_components_from` finds nothing.

```rust
let cards = ctx.mount_keyed::<Cards>("cards", is_over); // `Cards` holds a component that does not change with `is_over`
let (beside, over) = if is_over { (None, Some(cards)) } else { (Some(cards), None) };
let leaves = |cards| Column::new().key("beside").exit_animation(animation).child(cards);
Row::new().child(Row::new().presence().with_children(beside.map(leaves))).with_children(over) // as `is_over` turns true, it is empty
```

Mend: take them from the old tree before what leaves goes over, or make them from their slots if they are not found. Until then the
details beside the chat and over it are two mounts. Once it is mended, `mount_details` in `crates/app/src/frame.rs` mounts one again.

## What is missing in `lurq_browser`

### A touch does not say what was done

`WebPage::touched` counts a turn of the wheel like a press or a letter. Whoever puts the focus back into a page after an agent has worked
there has to know whether the person has led it elsewhere since, and the wheel leads it nowhere.

```rust
tree.scroll(Point::new(40.0, 40.0), 60.0); // over the `WebView`
tree.click(Point::new(40.0, 40.0));
assert_eq!(page.touched().get_untracked(), 2); // which of the two was the press?
```

Mend: a kind with it, such as `At::Pressed`, `At::Scrolled`. Until then the app hears presses and keys around the `WebView`, and an input
method by its script in the page.

## Mended in 0.91.0

### A hidden page gives no picture

lurq hides a page that no view shows, and a hidden page draws nothing, so `Page.captureScreenshot` by `WebPage::cdp` never answered
there: a tab behind another, a chat that is not open, a pane put away, a minimized window. Until 0.90.2 only the tools of a `Desk` could
wake the page. Reported as [lurq#527](https://github.com/ivanzaida/lurq/issues/527). `WebPage::stay_awake()` holds it awake now, and
`picture` in `crates/app/src/web/system/inside.rs` does so until it has the picture.

## Meant so, or no fault

- An unknown icon name leaves an empty place: `ui::Icon` says that it "draws nothing"; a line in the log is a wish.
- Dialogs are stacked in the order they open, not in that of the tree, and so are popups (`src/app/runtime/layer_order.rs`).
- Key handlers hear a key from the root down: `src/app/runtime/keys_first.rs` says so, and `.keys_first(true)` turns it
  around.
- A popup closes for a left press only, and a disabled element hears none: said at `OutsidePress` (`src/app/ctx.rs:218`)
  and at `Node::disabled` (`src/node/node.rs:4185`).
- A `Text` does not move its words by its padding: a test of lurq's own holds it so (`tests/input/text/copy.rs:176`),
  but the documentation of `Text` does not say it.
- A `ScrollArea` needs a height, and `.label(..)` for the keys: both are in its documentation
  (`src/ui/scroll_area.rs:121`, `:225`).
- A dialog does not reach into the title bar: meant so (`src/app/runtime.rs:10542`); `WindowChrome::overlay` covers the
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
