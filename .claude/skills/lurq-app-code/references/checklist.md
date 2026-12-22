# Checklist for a component you wrote or changed

Go through it for each component before you call the work done. A "no" is either fixed or has a comment in the code
that says why it is so.

## State

- [ ] Every `ctx.signal` / `ctx.store` is in `create`, and its owner is the lowest component that renders with it.
- [ ] No component owns a signal it never reads in `render`, unless writing it should render that component. If an
      owner only passes the signal down or only writes it from a handler, it is `Signal::new` with a comment.
- [ ] A text input's, a slider's or a timer's fast-changing value is owned by (or read only in) a small component,
      not a page.
- [ ] Values that change at different rates are not in one signal or store.
- [ ] Writes that may repeat the same value (pointer, scroll, measurement, tick) compare before `set`.
- [ ] What does not draw is a `Ref`, not a signal.

## Render

- [ ] `render` reads (`get` / `with`) only what it draws. Values for handlers are read inside the handlers, untracked.
- [ ] A signal a child shows is passed down as the `Signal`, not as `.get()`.
- [ ] No `ctx.signal`, `ctx.store`, `ctx.memo`, `ctx.create_ref`, `ctx.on_effect`, `ctx.watch`,
      `ctx.create_context`, `ctx.consume_context`, `ctx.create_interval` or `ctx.create_timeout` in `render` or in a
      `for_each` closure.
- [ ] Every memo's handle is kept in the struct.
- [ ] No builder in a render reads tracked a signal the component made with `Signal::new` to stay unsubscribed.
- [ ] Derived values are memos made in `create`, and each memo reads all its dependencies on its first run.
- [ ] No effect keeps a signal in step with another (that is a memo); every effect that writes compares first.

## Children and props

- [ ] Each part that changes more often than its surroundings, and each row of a list, is a mounted component.
- [ ] Props derive `PartialEq`, or implement it by `Signal::id()` and `Arc::ptr_eq`; no `eq` that is always `true`
      or always `false`.
- [ ] Closures in props are made once (in `create`), not in every render of the parent.
- [ ] Large data in props is an `Arc` compared by pointer or by a version.
- [ ] Changing props are read in `render`, not copied in `create`.
- [ ] `mount_with` (slot children) is used only where the child may render with its parent every time.

## Lists

- [ ] Rows of a list that can change are `mount_keyed` by the item's id, never by index.
- [ ] Each row gets its own data in props, not the whole list's signal.
- [ ] `for_each` only for light rows with no state; rows with state or expensive rows are keyed components.
- [ ] No unkeyed `ctx.mount` behind an `if` before other mounts.

## Context

- [ ] `provide` in `render` only through `provide_if_changed`, and only where the value is computed there; handles
      and state that changes on events (a `Signal<T>`) are provided once in `create`.
- [ ] No `use_context` of a type the component does not need.

## Proof

- [ ] For a change made to cut renders, a test or a recording shows the count of renders before and after, for the
      component that should render and for its parent and siblings that should not.
