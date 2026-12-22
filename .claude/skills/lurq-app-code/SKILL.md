---
name: lurq-app-code
description: How to write lurq UI code that renders only what changed - where a Signal lives, what a component reads in render, props, lists, context, memos and effects. Use it whenever you write, refactor or review Rust code that builds UI with lurq (a `Component`, `Ctx`, `ctx.signal`, `ctx.store`, `ctx.memo`, `ctx.mount`, `for_each`, `provide`, a gallery page, DevTools, Orchester or any app on lurq), and whenever a lurq screen renders too often, lags while typing or dragging, or a profile shows components rendering for nothing. Use it even if the task only says "add a component", "add a field" or "make this page".
---

# Writing lurq app code that renders only what changed

lurq keeps a retained tree and rebuilds only the components whose context is dirty. Code that works can still
render a whole page for every keystroke, because the state sits one component too high or a render reads something it
does not show. Such code passes every test and only shows up as lag. This skill is the rules that prevent it, each with
the reason in the runtime, so you can judge a case the rules do not name.

Read `references/runtime.md` when you need the exact behavior and where in the source it is, and
`references/patterns.md` for before/after code of each mistake.

## What makes a component render

A component's `render` runs again when, and only when, one of these happened since its last render:

1. **A signal or store it created was written**: `ctx.signal(..)` and `ctx.store(..)` subscribe their creator to
   every `set` and `update`, whether or not the creator reads the value, and `set` compares nothing. Writing the
   same value renders it again.
2. **A signal or memo it read during its last render changed**: `get()` and `with()` inside `render` (and inside
   builders called from `render`) subscribe the reader. Reads in a handler, a timer or an effect do not;
   `get_untracked()` and `with_untracked()` never do (a `Memo` has no untracked read: a handler that needs its
   value reads the memo's sources untracked).
3. **Its props compare unequal** (`PartialEq`) to the ones it last rendered with.
4. **It was given slot children** (`mount_with`): those always count as new, so it renders with every render of its
   parent.
5. **A context type it ever read was provided anew** (`provide` compares nothing), or a reactive context it consumes
   changed its hash, or **it provides anything in its own `render`** (even with `provide_if_changed`) and any context
   above it changed.
6. **It is a `for_each` item**: items render with their owner's every render.

(Rarer causes, which app code does not choose: the theme, the direction or the focus it renders in changed, or it
comes back from offstage.)

When a component renders, every plain element its `render` builds is built again and reconciled. Mounted children
whose props, slot children and context are unchanged and with nothing dirty below them are skipped and keep their
output. A child with a dirty descendant is rendered whole when its parent renders, so a handler that writes a page's
state and a leaf's state at once renders every component between the two. So the cost of one render is that
component's own element building, plus every child that rules 3–6 or a dirty descendant pull in.

Everything below follows from these six lines.

## Where a piece of state lives

Put each signal in the **lowest component that renders with it**. Walk it through:

- Only one component reads or writes it: that component creates it in `create`. Do not lift it "in case a sibling
  needs it later".
- Several components read it: the owner is their nearest common ancestor, and the ancestor passes the `Signal` down
  (not its value). The readers subscribe themselves by reading it in their own render.
- That ancestor never shows the value itself (it only passes the signal on, or only a handler of it writes it): do
  not use `ctx.signal` there, because rule 1 would render the ancestor and rebuild all its elements on every write.
  Create it with `Signal::new(..)` in `create`, keep it in the struct, and pass it down. Only the components that
  read it render. Write a comment saying so; the gallery does exactly this
  (`crates/gallery/src/pages/data_grid.rs`, `found: Signal::new(..)`, "Made with no component to render when it is
  written"). The cost: DevTools' Signals tab does not list that signal at all. It stays unsubscribed only while
  nothing in the owner's render reads it tracked: a builder that reads it (`SearchField`, `Switch::bind`) subscribes
  the owner again.
- A value many distant components read and that changes on events (the selected item, the signed-in user): `provide`
  a `Signal<T>` once in `create` of the provider and let the readers `use_context::<Signal<T>>()` and read it. Only
  the readers render. Do not re-`provide` a fresh value on every change, and do not thread it through five levels of
  props.

A text input is the usual offender: `TextInput::new(self.query.clone())` with `query` made by `ctx.signal` in a
page renders the page on every keystroke. Keep the query in the component that has the input, or make it with
`Signal::new` when a parent must own it and only children read it. (`TextInput::new` takes the signal untracked;
`ui::SearchField` reads it tracked, so the component that builds a `SearchField` renders with each keystroke
whoever owns the signal: build it in a small component of its own.)

## What a render reads

- **Read in `render` only what the render shows.** A value used only by a click handler is read inside the handler:
  `move |_| { let v = sig.get_untracked(); .. }`. Reading it at the top of `render` to capture it subscribes the
  component to a value it does not draw.
- **Hand down the `Signal`, not `.get()`**, when a child shows the value and the parent does not. `.get()` in the
  parent subscribes the parent; the child reading the signal subscribes only the child.
- **A builder bound to a signal reads it where it is built.** `Switch::new(..).bind(sig)`, `.on(sig.get())`, a
  slider's or a select's bound value are read in the render that builds the control. A control whose value changes
  continuously (a slider being dragged, a value fed by a timer) belongs in a small component of its own, not in the
  render of a page.
- **Do not write state in `render`, nor a parent's state in `create`.** A write there dirties its owner at once, so
  the same pass renders it again: a page whose layout wrote what it measured into its own `ctx.signal` was built
  twice on every opening (193 of the gallery's 198 pages, lurq commit c352bd3d). What a render learns (a measurement,
  a seed, a "canceled" flag) goes into a `Ref`, or into a `Signal::new` that only a small component reads, or is
  written by the handler that caused it.
- **Do not create state in `render`.** `ctx.signal`, `ctx.store`, `ctx.memo`, `ctx.create_ref`, `ctx.on_effect`,
  `ctx.watch`, `ctx.create_context`, `ctx.consume_context`, `ctx.create_interval` and `ctx.create_timeout` make a new
  cell, timer or subscription on every call, and the old ones are not dropped: they go in `create`, and the handle
  in the struct. (`ctx.future`, `ctx.stream`, `ctx.query`, `ctx.mount*` and element refs keep their own call slots and
  are called in `render`.)
- **Keep what `create` made.** A `ctx.memo` lives only as long as its handle: one not kept in the struct stops
  updating without a word.

## Splitting a component

Split a piece of a render into a component of its own when it reads something that changes more often than the rest
of the render, or when it is a row of a list. A component boundary is what lets lurq skip work: an element-building
function (`fn row(..) -> Element`) is rebuilt with its caller every time, a mounted component is not.

Many components of `lurq::ui` are rendered again with every render of what holds them, because their props hold
elements or closures a render makes anew and so are never equal: `Tooltip`, `Table`, `DataGrid`, `Sidebar`, `Tabs`,
`TreeView`, `DatePicker` and some sixty others (search `crates/lurq/src/ui/` for `fn eq(&self, _: &Self) -> bool`).
A component that holds one of them pays for it on each of its renders, so it should render rarely: what changes
often around such a component goes into a small component beside it. Where a `ui` component takes a `Signal` for
what changes (`Sidebar::selected(Signal<String>)`, a bound value), give it the signal rather than the value: it then
renders only the items that changed, not itself and its holder (opening a gallery page went from 6.0 ms to 2.9 ms
that way, lurq commit 17509173).

Do not split for nothing: a component that renders with its parent anyway (rules 4 and 6, or props that differ every
time) adds a context and saves nothing. A long render also costs stack: in a debug build every builder's
temporaries of one render share one frame, and a page has overflowed the 1 MB main thread that way. Big pages build
each section in a function of its own or in components.

## Props

- **Props must compare equal when nothing changed**, or rule 3 renders the child every time. Derive `PartialEq` on
  plain data. Props with a `Signal` cannot derive it (`Signal` has no `PartialEq`): implement it by the signal's
  identity, `self.value.id() == other.value.id()` (a `Memo` the same way, by `memo.id()`). Closures in props are `Arc<dyn Fn ..>` compared with
  `Arc::ptr_eq`, and that only works if the closure is made once (in `create`, kept in the struct), not built anew in
  every render of the parent.
- **Never write an `eq` that returns `false`** (always render) or `true` (never update) to make it compile.
- **Large collections**: pass an `Arc<[T]>` or `Arc<Vec<T>>` that is replaced when the data changes, and compare it
  by `Arc::ptr_eq` or by a version number, rather than cloning a `Vec` into the props of every render and comparing
  it element by element.
- **Read props in `render`** (`ctx.props::<Self::Props>()`); a copy taken in `create` keeps the first value.
- **Slot children make the child render with its parent** (rule 4). For a child that should stay still when its parent
  renders, pass data in props and let the child build its content.

## Lists

- **An unkeyed `ctx.mount` is matched by its place among the mounts and its type.** A mount behind an `if` before
  other mounts shifts them: the ones after it are created again and lose their state, or one takes the state of
  another of its type. Mounts that come and go are keyed, or come after the fixed ones.
- A list that can change order or length mounts rows with `ctx.mount_keyed::<Row>(&item.id, props)` (or
  `Element::component_keyed`). The key is the item's own id, never its index: with the index, removing the first row
  hands every row the next one's state.
- A row's props carry that row's data. Unchanged rows then compare equal and are skipped. Do not give every row the
  whole list's signal to read: rule 2 would render every row for any change to any row.
- `ctx.for_each` items render with their owner every time (rule 6), and the closure has no `create`: it runs again
  on each of those renders. It may mount components and take element refs; it never makes state (`ctx.signal`,
  `create_ref`, `on_effect`, `watch`), which would pile up a new cell per render. Read what the rows need in the
  owner's render and give it to them. A row with state of its own, or an expensive one, is a keyed component.

## Derived values, effects, stores

- **A value computed from signals is a `ctx.memo`**, made in `create`. A memo publishes only when its value changed,
  so a reader of `memo(|| items.with(|v| v.len()))` renders when the count changes and not on every edit of an item.
  A memo's dependencies are what its **first** run read: read every signal it depends on unconditionally, before
  any `if`, or a branch taken later will never update it. A memo recomputes at every write to its sources, read or
  not: a costly memo over a signal written on every pointer move costs on every move. A memo cannot see props (they
  are not signals): compute from props in `render`.
- **A lens is not a narrower subscription.** `lens.get()` reads the whole store, so every field's write renders every
  lens reader. State whose parts change at different rates is several signals, or a store with a `memo` per field for
  the readers that care about one field.
- **Effects are for the world outside the tree** (a log, a file, a system call), not for keeping one signal in step
  with another: that is a memo. An effect that writes a signal it reads runs again; one that writes without comparing
  never settles, and lurq panics after 100 rounds. Compare before writing.
- **Compare before `set`** when the new value may equal the old one and the write comes often (a pointer move, a
  scroll, a measurement, a timer): `if sig.with_untracked(|v| *v != next) { sig.set(next) }`. `set` itself never
  compares, so an equal write still renders its owner and its readers.
- **What does not draw is a `Ref`.** A handle, a cached measurement, a counter, the last position of a drag: a
  `ctx.create_ref`, whose writes render nothing.
- **Timers and frame callbacks** that write state every tick render whoever owns and reads that state at the tick
  rate. Keep such state in the smallest component that shows it (the clock, the progress bar), not in the page.

## Context

- `provide` in `create` provides for the component's lifetime. `provide` in `render` provides anew on every render,
  and every reader of that type renders with it. A root that provides its services in `render` and owns a signal
  written on every navigation renders every reader of every service on every navigation. Provide handles (services,
  `Signal`s) once in `create`; a value computed in `render` is provided with `ctx.provide_if_changed(..)`, which keeps
  the old providing while the value is equal.
- `ctx.create_context(..)` subscribes its creator: the provider renders on every change of the value's hash (an equal
  value is stored without a notification). For a value the provider does not show, provide a `Signal<T>` made with
  `Signal::new` instead. `consume_context` is called once, in `create`: each call adds a subscriber that is never
  removed.
- A component that provides in `render` renders again for every change of a context above it (rule 5): provide in
  `create` wherever the value is a handle.
- A type read once stays read for the component's lifetime: don't `use_context` "just to check" in a component that
  does not need it.

## When you are done: check it

Before you call the code done, go through the checklist in `references/checklist.md` for every component you wrote
or changed. When a screen already exists and renders too much, find out *why* each component rendered before
changing anything. DevTools' Components tab gives each component's *Render count*; its Signals tab gives each
`ctx.signal`'s owner and how many renders, memos and effects read it, and a signal written often that nobody reads
(0 subscribers: the owner's own subscription is not counted) is rule 1 at work. A detailed recording names the cause
of every render (`signal`, `memo`, `store`, `context`, `form`, `props`, `slot_children`, `list_item`, `mount`). `references/runtime.md` says how to get each, and how to count renders in a test. A fix is
proven by the count of renders falling, not by the code looking cleaner.
