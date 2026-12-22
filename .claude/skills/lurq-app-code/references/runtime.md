# What the runtime does, and where

The facts `SKILL.md` stands on, each with where it is in the source (paths under `crates/lurq/src/`), so a rule can
be checked against the code when the code moves. Line numbers drift: search for the function name.

## A component's own cells subscribe it to every write

`Ctx::signal` (`app/ctx.rs`, `pub fn signal`) makes a `Signal::new(initial)` and calls
`sig.watch(self.dirty_notifier(..))`: the creating context is marked dirty on every notification of that signal.
`Ctx::store` does the same for the store's inner signal. Nothing in either looks at whether the creator reads it.

`Signal::set` and `Signal::update` (`core/signal.rs`) bump the version and notify with no comparison of old and new.

`Ctx::create_context` subscribes its creator, and `consume_context` the consumer, to the reactive context; both are
notified only when the value's hash changes (`core/context.rs`, `ReactiveContext::set`). Each `consume_context` call
adds a subscriber that nothing removes, so it belongs in `create`.

`Signal::new` on its own subscribes nobody. A signal made that way and kept in a component's struct renders only the
components that read it.

## Reads during a render subscribe the reader

`Ctx::begin_render` calls `tracking::start_tracking()`; the end of the render calls `tracking::stop_tracking()` and
subscribes the context to every signal read in between (`render_watch_handles`, replaced on each render, so the
set of dependencies is the last render's). `Signal::get` and `Signal::with` call `track_access`;
`get_untracked` and `with_untracked` do not. Tracking is per thread for the duration of the render, so a builder
called from `render` that reads a signal (`ui::Switch::bind` calls `on.get()`) subscribes the component that builds it.

Handlers, timers and watch callbacks run outside a render and track nothing.

## When a mounted child renders

`Ctx`'s mount path (`app/ctx.rs`, the `needs_render` expression in the mount of a slot) renders a reused child when:
it has slot children, its props changed, the focus or the theme or the direction it renders in changed, an inherited
context it uses changed, it or anything below it is dirty (`any_dirty` reads the subtree's flag), it has no previous
output, or it is coming back from offstage. A component that provided anything in its last render also renders when
the contexts it inherits change (`inherit_contexts`, `provided_in_render`, which `provide_if_changed` sets too).
Otherwise its previous output is cloned and its `render` is not called.

Props are compared with `PartialEq` (`Component::Props: PartialEq`). `Signal` has no `PartialEq`: props holding one
implement it by `Signal::id()` (`crates/gallery/src/pages/data_grid.rs`, `impl PartialEq for MatchesLineProps`).
Closures compare by `Arc::ptr_eq`, which helps only if the `Arc` outlives the parent's render: the gallery's
`DecodedProps` (`crates/gallery/src/pages/engine/backgrounds.rs`) compares that way but its `decoded()` makes a new
`Arc` on every call, so `Decoded` renders with every render of its holder.

`ctx.for_each` items render inside their owner's render (`RenderTrigger::ListItem`). An item has no `create`: its
closure runs on every render of the owner, so a `ctx.signal`, `create_ref` or `on_effect` in it makes a new one each
time. Element refs and mounts in it keep their slots.

An unkeyed `ctx.mount` is matched by its cursor and its type (`mount_inner`): a mount that appears before others
shifts them.

The profiler's names for these causes are `RenderTrigger` (`app/profiler/model.rs`): `Signal` (a signal it created
or read), `Memo`, `Store`, `Context`, `Form`, `Props`, `SlotChildren` ("which always render again"), `Mount`,
`ListItem`, `Unknown`.

## Memos and effects

`Memo::new` (`core/memo.rs`) runs the closure once under tracking and subscribes to what that run read. Later runs
recompute without tracking, so the dependencies stay those of the first run. It writes its output only when the new
value is unequal (`PartialEq`), so its readers render only on a real change. It recomputes at the write of a
source, whether or not anything reads it. `Ctx::memo` does not subscribe the creating context, and without the
`devtools` feature does not keep the memo either: its subscriptions live in the `Memo`, so a memo whose handle is
dropped stops updating. A `Memo` has `get`, `with` and `id`, no untracked read.

`Effect::new` (`core/effect.rs`) tracks on every run: its dependencies follow what the last run read. A write to a
signal it reads runs it again; lurq stops a loop of observers writing their own signal after 100 notifications
with a panic (`docs/src/content/docs/reactivity.md`, "Writes From Callbacks").

## Stores and lenses

`Store` wraps one `Signal<T>` (`core/store.rs`). `Lens::get` is `self.signal.with(|v| getter(v))`: a tracked read of
the whole store. `Lens::set` and `update` write the whole store. A lens narrows what code sees, not what it is
subscribed to.

## Context

`provide` compares nothing: each call is a new providing and the readers of the type render again. A value provided in
`create` lasts the component's lifetime; one provided in `render` lasts that render. `provide_if_changed` keeps the
earlier providing while the value is equal. A type read once (`use_context`, `consume_context`) is remembered for the
component's lifetime. (`app/ctx.rs`, `provide` and `provide_if_changed`; `docs/src/content/docs/ctx.md`, "Context
Values".)

## Seeing why something rendered

- **DevTools** (`devtools` feature, mounted with `tree.mount_devtools(&mut app)`, opened with Ctrl+Shift+F12;
  `docs/src/content/docs/devtools.md`): the Components tab gives each component's *Render count* since it was
  mounted and how long its *Last render* took. The Signals tab lists each `ctx.signal` and `ctx.memo` with its owner,
  a count of its subscribers and its last changes. The count leaves out the owner's own subscription, so a
  `ctx.signal` written often with 0 subscribers is read by no render: a signal one component too high. A signal made
  with `Signal::new` is not listed.
- **A detailed recording** (the Profiler tab with *Components* on, or
  `RecordingOptions { detailed: true, ..Default::default() }`;
  `docs/src/content/docs/profiling.md`, "Detailed recordings"): each component's render is a span with its cause
  (`signal`, `memo`, `store`, `context`, `form`, `props`, `slot_children`, `mount`, `list_item`) and the value's
  type, and a memo's render says what recomputed it. A bounded session over MCP (`lurq_profile_start`) is never
  detailed: it gives the phases of a pass, not the causes.
- **In a test**: count renders with an `Arc<AtomicUsize>` the component bumps at the top of its `render`, drive the
  tree headless, and assert the count after a write, as the runtime's own tests do
  (`crates/lurq/tests/reactivity/dirty_tracking/`, e.g. `parent_signal_does_not_rerender_clean_child.rs`). The
  gallery asserts that every page is built once when it is opened (`crates/gallery/src/opened.rs`). Assert both sides: the component that should render did, and the one that should not did not.
