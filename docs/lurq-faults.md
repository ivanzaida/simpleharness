# Faults of lurq 0.90.2

The references below are to the source of `lurq` 0.90.2. `lurq_browser` 0.90.2 has the source of 0.90.0.

## What is still there

### A list cuts what a row draws past its lower edge

`VirtualizedList` puts each row into a `Column` of its own, which cuts what reaches out of it, also where the row and all in it are
`overflow_visible()`. An app cannot reach that column.

Where: `let mut wrapper = Column::new()` in `src/components/virtualized_list.rs:1054`.

```rust
// A row 20 high, in a list of several.
let reaches_out = Row::new().absolute_position(0.0, 10.0).size(30.0, 30.0).background(RED);
Row::new().height(20.0).overflow_visible().child(reaches_out) // the lower 20 of the 30 are not drawn
```

Mend: a way to let rows draw past their edges, such as `.rows_overflow_visible()`. Until then a line has the room inside its own row.

### A list with an estimate asks about every row whenever one item changes

With `estimate_height`, each change of the items sums all rows up again from the first one, and asks for the estimate of each that was
not measured, also of those whose items are the same. In a chat at work that is every change of its last line. A row that only changes
its height asks about each row below it that was not measured, and about none above it: in each frame while a step opens high up in a
long chat, and not at all at its end.

Where: `prefix_dirty_from(0)` in `change_items`, `src/components/virtualized_list/changes.rs`, and for a height `prefix_dirty_from(row)` in
`src/components/virtualized_list.rs:649`, after which `rebuild_prefix_if_dirty` asks from that row on.

```rust
let list = VirtualizedList::new_shared(ctx, items.get()).estimate_height(move |_| { asked.fetch_add(1, Relaxed); 20.0 });
// Of 10,000 rows only the last item is another one now: `asked` is 9,978.
```

Mend: keep the estimate of a row for as long as its item is the same.

### A text whose first and last line have letters of different sizes gets a wrong height

The height of a rich text is taken from the baseline of its first line to that of its last, plus the height of the last line. This holds
only if both baselines lie equally deep in their lines, and how deep they lie depends on the font and its size. If the last line has
only smaller letters the text is too low, and what holds it cuts that line off at the bottom. If the first one has them, there is empty
room below. 0.90.0 has the same code.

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

## What `lurq_browser` is missing for agents

Found while agents were let into the pages beside a chat. Paths are those of the crate `lurq_browser`. The first two were tried
with WebView2 and 0.87.0, in a page with one password field in which a person has typed `Skerry-7731`; the code of 0.90.2 for them is the
same. `desk` is a `Desk` with that page.

### An agent reads in a page while the person has it

Only acts wait for the person. `page_read`, `page_look`, `page_wait`, `page_log` and `page_list` answer at any time, also between two
letters and after `take_over`.

```rust
page.take_over();
assert!(desk.call("page_read", json!({})).await.is_err()); // answers with the page
```

Mend: hold the reads back like the acts, or say so by an option. Until then the app reads by itself, with `page.cdp`.

### An agent gets the password that somebody has typed

`page_read` shows dots for a password field, but the clear text once the page has made it an ordinary field, once somebody has pressed
the eye that Edge puts into it, for a one-time code, and where the page writes it elsewhere. `page_look` shows all of these too. Edge's
eye leaves no trace in the document: `type` stays `password` and `-webkit-text-security` stays `disc`. `page_wait` tells whether a
password is right, and `page_log` and every address hand on what the page puts there.

```rust
page.eval("document.querySelector('input').type = 'text'").await?;
let read = desk.call("page_read", json!({})).await?;
assert!(!format!("{read:?}").contains("Skerry-7731")); // it is in there
```

Mend: keep what was typed into such a field, from the first script of a document on, and leave it out of every answer.

### Nobody can tell that a person is in a page

The crate knows it from presses, keys, the wheel, fingers and an input method (`src/hands.rs`), and says it to nobody. Handlers around
the `WebView` hear most of it, but nothing of an input method or of a drag that has begun.

```rust
let element = Row::new().on_key_down(|_| touched()).child(WebView::new(&page));
tree.ime(ImeEvent::Commit("Ä".into())); // the page has it, and `touched` is not called
```

Mend: `page.touched() -> &Signal<u64>`, or `page.is_persons(rest)`.

### A navigation does not say whether somebody has pressed for it

`Request::Window` has `by_person`, `Request::Navigate` has not, although WebView2 says `IsUserInitiated` of both. So where a page goes
by itself just after a person has scrolled in it cannot be told from a link that they have pressed. By reading alone.

```rust
let on_request: OnRequest = Arc::new(|request| match request {
  Request::Navigate { address, reply } => decides(&address, reply), // by the person or by the page?
  other => Some(other),
});
```

Mend: `by_person` for `Request::Navigate` as well.

### An act does not say why it was not done, nor where it will press

Whether the person was in the way can be told only from the words of the error, "a person is working in this page". And whoever shows a
cursor of their own has to find the point before the press by themselves.

```rust
let failed = desk.call("page_click", json!({"x": 10, "y": 10})).await.unwrap_err();
assert!(failed.starts_with("a person is working")); // there is nothing else to compare
```

Mend: an error with a variant for it, and a call that gives the point of an element without pressing.

### Loading a page again can send its form a second time

`page_go` with `reload` calls `page.reload()` (`src/agent/acts.rs:75`). After a form that was sent with POST that sends it once more,
and nobody is asked.

```rust
desk.call("page_go", json!({"address": "reload"})).await?; // the server hears the POST twice
```

Mend: ask with a `Request` of its own, or load the address with GET.

### A page that has wanted to close can never say so again

`WebPage::close_wanted` becomes true with the first `close()` and stays so (`src/lib.rs:368`), also once somebody has sent the page
elsewhere instead. The next page in it then closes itself without a word. By reading alone.

```rust
page.eval("close()").await?;
page.go("https://example.com/next");
assert!(!page.close_wanted().get_untracked()); // still true, and the `close()` of the next page changes nothing
```

Mend: set it back once another document has come. Until then the app writes `false` into the signal.

### A page that comes back in another view says so to nobody

If a page's process ends and the browser does not bring the page back within ten seconds, the engine makes it anew in another view
(`does_not_come` in `lurq_browser_engine`, `src/win/coming.rs`). That one runs the `start_scripts` again, but knows nothing of what the
app has asked with `page.cdp`: scripts for each document in a world of their own, `Runtime.enable`. The journal has told only of the
fall of `Part::Page`, after which all of this stays as a rule. Tried with 0.89.0, and read again in 0.90.2.

```rust
page.cdp("Page.addScriptToEvaluateOnNewDocument", json!({"source": "globalThis.isHere = true"})).await?;
// The page's process ends, and the next one that the browser starts stands still.
assert_eq!(page.eval("globalThis.isHere").await?, json!(true)); // it is `null`
```

Mend: say that the view is another one, or let a start script name its world. Until then the app looks in each document whether its
script is there.

### A temporary profile leaves an empty page behind

For each profile the engine keeps a page of its own, so that its data can be reached, until the browser ends. An app that gives each page
of an agent a profile of its own gathers one for every page that was ever open. The app uses their names again for that reason.

Mend: let go of it with the last page of a temporary profile.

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
