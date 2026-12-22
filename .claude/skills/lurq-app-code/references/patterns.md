# Patterns: what goes wrong, and what to write instead

Each pattern names the rule of `SKILL.md` it breaks. The fixes marked with a commit are lurq's own, from the gallery
and `lurq::ui`, with what they measured.

## 1. A signal owned one component too high

The page owns the query only so that it can hand it to the search box. Every keystroke writes it, and the page, with
its table and its sidebar, renders on each one (rule 1: the creator is subscribed to every write).

```rust
// Before
struct ProjectsPage { query: Signal<String>, rows: Signal<Vec<Project>> }

fn create(ctx: &mut Ctx) -> Self {
  Self { query: ctx.signal(String::new()), rows: ctx.signal(load()) }
}

fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
  Column::new()
    .child(TextInput::new(self.query.clone()).placeholder("Search"))
    .child(ctx.mount::<ProjectTable>(TableProps { rows: self.rows.clone(), query: self.query.clone() }))
}
```

If the table filters by the query it has to read it, so the query is the table's input and the page only carries it.
The page does not show the query: it should not be subscribed to it.

```rust
// After: the page carries the signal and is not subscribed to it
fn create(ctx: &mut Ctx) -> Self {
  Self {
    // Made with no component to render when it is written: the search box and the table read it.
    query: Signal::new(String::new()),
    rows: ctx.signal(load()),
  }
}
```

The table reads `query` in its own render and renders alone. This holds because `TextInput::new` takes its signal
untracked (`Node::text_input_styled` reads it with `get_untracked`). A builder that reads the value tracked
(`ui::SearchField` reads it to know whether it is filled, `Switch::bind` to draw the thumb) subscribes whatever
builds it: put such a control in a small component of its own (`SearchBox`) that the page mounts. If only the search box used it, the search box would
own it with `ctx.signal` and the page would not hold it at all.

## 2. Measurement written into the measurer's own state (lurq c352bd3d)

The playground wrote the size it measured during layout into signals the page had made with `ctx.signal`. The write
dirtied the page in the pass that laid it out, so each page was built, laid out and built again: 193 of 198 pages.

```rust
// Before (the page)
measured: ctx.signal(Size::ZERO),
// ...in a layout callback:
measured.set(rect.size);
```

```rust
// After: no component owns the cell; a small component shows it
measured: Signal::new(Size::ZERO),
// ...
.child(ctx.mount::<SizeLine>(SizeLineProps { size: self.measured.clone() }))
```

Data Grid's heaviest pass went from 113 ms to 85 ms. The same holds for anything a render or a layout learns: it goes
into a `Ref`, or into a cell only a leaf reads.

## 3. Props with a signal, compared by its identity (lurq c352bd3d)

`Signal` has no `PartialEq`, so props holding one cannot derive it. Compare the signal's identity: the child is
subscribed to the value by reading it, and its props only change if it is given another signal.

```rust
#[derive(Clone, lurq::DevtoolsInspectable)]
struct MatchesLineProps { found: Signal<SearchMatches> }

impl PartialEq for MatchesLineProps {
  fn eq(&self, other: &Self) -> bool { self.found.id() == other.found.id() }
}
```

Closures: `Arc::ptr_eq`, with the `Arc` made once in `create` and kept, not made by the parent's render. The
gallery's `DecodedProps` (`crates/gallery/src/pages/engine/backgrounds.rs`) is the half-right case: its `eq` compares
`Arc::ptr_eq(&self.build, &other.build)`, but the function that mounts it wraps `build` in a new `Arc` on every call,
so the comparison is always false and the component renders with every render of its holder.

```rust
// create: the closure is made once and kept
let build: Arc<dyn Fn() -> Element + Send + Sync> = Arc::new(|| heavy_scene());
Self { build, ready }

// render: the same Arc each time, so equal props skip the child
ctx.mount::<Decoded>(DecodedProps { ready: self.ready.clone(), build: self.build.clone() })
```

Not this, which renders the child with every render of the parent, or never updates it:

```rust
impl PartialEq for RowProps { fn eq(&self, _: &Self) -> bool { false } }
```

## 4. The root reads where the app is (lurq 8dd79c7b)

The gallery's root read which tab was shown, to mark it in the side bar and to label the tab, so every page opened
rendered the header, the search and the side bar.

The fix: the side bar and the tab strip are components of their own and read the location themselves. Opening a small
page went from 8.6 ms to 6.0 ms. The root reads nothing that changes on navigation.

## 5. A selection as a prop of a long list (lurq 17509173)

Which item is selected was a prop of the sidebar, so every navigation built its 198 items again. Now
`Sidebar::selected(Signal<String>)`: each item is a component that reads whether it is the selected one, and a change
renders the item that was selected and the one that is. 6.0 ms became 2.9 ms.

For your own lists: give each row its own data in props, and the selection as a signal (or a memo per row,
`selected.with(|id| id == &row.id)`) that only the rows read, not a value the list's owner reads and passes to all.

## 6. Props that are never equal (lurq ff1891ef)

`ui::Picture`'s props were never equal, so a render of a parent of 500 thumbnails rendered all 500: 4.8 ms. With
props compared by what a picture is made of: 2.1 ms. Many `lurq::ui` components still compare unequal by design
(their props hold elements or closures): keep their holders rendering rarely.

## 7. A value computed in every render (lurq 89f862cd)

Data Grid's summaries were recomputed on each render. In app code that is a `ctx.memo` made in `create` over the
signals it uses, read in `render`:

```rust
// create
let total = ctx.memo({
  let rows = rows.clone();
  move || rows.with(|rows| rows.iter().map(|r| r.amount).sum::<i64>())
});
```

The readers of `total` render when the sum changes, not when a row's name does.

## 8. A memo whose dependency hides behind an `if`

```rust
// Wrong: on the first run `archived` is false, so `old` is never a dependency
ctx.memo(move || if archived.get() { old.get().len() } else { live.get().len() })

// Right: every dependency is read on every run
ctx.memo(move || {
  let (archived, old, live) = (archived.get(), old.with(|v| v.len()), live.with(|v| v.len()));
  if archived { old } else { live }
})
```

## 9. A ticker high in the tree

A container holding a 1 Hz ticker to update one time in a tooltip renders its whole rail, every chip and every
tooltip each second. The tick belongs to a leaf that shows the time (a `Ticking` text that owns its interval), and the
container never hears it. A view that refreshes "every 30 s" by rendering the whole screen has the same fix: refresh
the cell that is stale.

## 10. A drag that renders the board

```rust
// Board::create
pointer: ctx.signal((0.0, 0.0)),   // the board owns it...
// card's on_mouse_move
state.pointer.set((event.x, event.y));   // ...so every move renders the board, its columns and its cards
```

The pointer is read only by the lifted card that follows it. Create it in that card, or with `Signal::new`, and let
the board hear only what it shows: which column the card is over, as a memo or a compared write.

## 11. Context provided in render

```rust
// Before: every render of the root provides anew, and every reader of every service renders
fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
  ctx.provide(self.services.clone());
  ctx.provide(self.navigation.clone());
  // ...
}
```

```rust
// After: provided once; what changes is a signal inside, read by those that show it
fn create(ctx: &mut Ctx) -> Self {
  let services = Services::new();
  ctx.provide(services.clone());
  // ...
}
```

A value that is derived in `render` and must be provided there: `ctx.provide_if_changed(value)`.

## 12. A write in render

```rust
// Before: the board renders, sets the flag, and renders again in the same pass
fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
  if self.drag_was_canceled() { self.state.canceled_now.set(true); }
  // ...
}
```

Set it in the handler that cancels the drag, or keep it in a `Ref` if nothing draws it.

## 13. Counting renders in a test

The runtime's own tests show the shape (`crates/lurq/tests/reactivity/dirty_tracking/`,
`parent_signal_does_not_rerender_clean_child.rs`): a counter in an `Arc<AtomicUsize>` that `render` bumps, a write,
a pass, and the count asserted for the component that should render and for the one that should not.
