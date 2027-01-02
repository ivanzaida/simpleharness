# Faults of lurq 0.93.0

The references below are to the source of `lurq`, `lurq_browser` and `lurq_browser_engine` 0.93.0. All that is still there is reported, with
the whole example in each report. On 1 January 2027 the four were closed as mended for the version after 0.93.0.

## What is still there

### A list with an estimate asks about every row whenever one item changes

With `estimate_height`, each change of the items sums all rows up again from the first one, and asks for the estimate of each that was
not measured, also of those whose items are the same. In a chat at work that is every change of its last line. By reading, a row that
only changes its height asks about each row below it that was not measured, and about none above it: in each frame while a step opens high
up in a long chat, and not at all at its end. Reported as [lurq#563](https://github.com/ivanzaida/lurq/issues/563), with an example that was run with 0.93.0.

Where: `prefix_dirty_from(0)` in `change_items`, `src/components/virtualized_list/changes.rs:71`, and for a height `prefix_dirty_from(row)` in
`src/components/virtualized_list.rs:658`, after which `rebuild_prefix_if_dirty` asks from that row on.

```rust
VirtualizedList::new_shared(ctx, items.get())
  .estimate_height(move |_| { asked.fetch_add(1, Ordering::Relaxed); 20.0 })
  .size(100.0, 300.0)
  .mount_keyed::<Line, _, _, _>(|item| item.key, |item| item.text)
// Of 10,000 rows only the last item is another one now: `asked` is 9,972.
```

Mend: keep the estimate of a row for as long as its item is the same.

### A hover card that was moved into the window takes the wrong side for its own

`HoverCard` finds out where it was put by comparing its middle with that of its element. With an element higher than the window, in
something that scrolls, a card that is only clamped is then taken for one that has turned to the other side, and the room between the
two, which is the padding of its root, goes to the wrong edge: it is drawn right for one frame and then jumps by its offset. That is met
only if the card opens after one has scrolled: one that is open already stays right. Reported as [lurq#562](https://github.com/ivanzaida/lurq/issues/562), with an example that
was run with 0.93.0.

Where: `Placed::read` in `src/ui/tip.rs:153`; by reading, the tooltip does the same in `read_placement`, `src/ui/tooltip.rs:958`.

```rust
// A window of 400 by 300. `state` is scrolled to its end before `shown` turns true.
let card = HoverCard::new()
  .child(Rect::new(40.0, 20.0))
  .placement(Placement::TopStart)
  .collision(CollisionStrategy::Clamp)
  .offset(40.0)
  .force_open(Some(shown.get()))
  .mount(ctx, Column::new().width(200.0).height(5000.0));
ScrollVertical::new(Column::new().child(card)).with_scroll_state(state).width(400.0).height(300.0)
// The panel stands at 0 in the first pass, and at 40 in all later ones.
```

Mend: ask the overlay for the side, which `Overlay::tells_placement` knows.
The card of a command in an approval does not meet it: it is an `Overlay` that is `clear_of` the approval.

## What is missing in `lurq_browser`

### A touch does not say what was done

`WebPage::touched` counts a turn of the wheel like a press or a letter. Whoever puts the focus back into a page after an agent has worked
there has to know whether the person has led it elsewhere since, and the wheel leads it nowhere. By reading, and reported as
[lurq#564](https://github.com/ivanzaida/lurq/issues/564).

Where: `Hands::person_is_in` in `src/hands.rs` has no argument and adds one to `touched`.

```rust
tree.scroll(40.0, 40.0, 0.0, 60.0, ScrollPhase::Scroll); // over the `WebView`
tree.mouse_down(40.0, 40.0, MouseButton::Left);
// `page.touched()` has grown by both, and nothing says which of them was the press.
```

Mend: the kind of the last touch with it. Until then the app hears presses and keys around the `WebView`, and an input method by its
script in the page.

### On a Mac a form is sent again from a place in the page that it led to

`WebPage::reload` asks by `Request::Resend` before it sends a form once more, but not if the address of the page names a place in it. Then
the form is sent at once, and nobody is asked. That was seen with 0.91.0; 0.92.0 and 0.93.0 have the same code, by reading. On Windows it asks
there as well. Reported as [lurq#561](https://github.com/ivanzaida/lurq/issues/561).

Where: `goes` in `src/mac/asks.rs:147` of `lurq_browser_engine` allows all for which `stays` holds before it looks for
`FormResubmitted`, and `stays` leaves out only `Reload`.

```rust
page.go("http://localhost:8080/form");
page.eval("document.forms[0].submit()"); // the POST is answered with a redirect, or a link then leads to `#in`
// The page is at `/stays#in` now, and a form has led to it.
page.reload(); // `on_request` hears of no `Request::Resend`, and the server gets a second POST
```

Mend: leave `FormResubmitted` out in `stays` as well. Until then what an agent loads again there goes to the address without its place,
by `may_send_a_form_unasked` in `crates/app/src/web/system/engine/mac.rs`. A person's own reload is not kept from it,
so `browser_real_loads_a_place_again_without_sending_the_form_again` is ignored on a Mac.

## Meant so, or no fault

- An unknown icon name leaves an empty place: `ui::Icon` says that it "draws nothing"; a line in the log is a wish.
- Dialogs are stacked in the order they open, not in that of the tree, and so are popups (`src/app/runtime/layer_order.rs`).
- Key handlers hear a key from the root down: `src/app/runtime/keys_first.rs` says so, and `.keys_first(true)` turns it
  around.
- A popup closes for a left press only, and a disabled element hears none: said at `OutsidePress` (`src/app/ctx.rs:236`)
  and at `Node::disabled` (`src/node/node.rs:4185`).
- A `Text` does not move its words by its padding: a test of lurq's own holds it so (`tests/input/text/copy.rs:176`),
  but the documentation of `Text` does not say it.
- A `ScrollArea` needs a height, and `.label(..)` for the keys: both are in its documentation
  (`src/ui/scroll_area.rs:121`, `:225`).
- A dialog does not reach into the title bar: meant so (`src/app/runtime.rs:10550`); `WindowChrome::overlay` covers the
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
