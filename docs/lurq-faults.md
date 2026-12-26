# Faults of lurq 0.87.0

Found while the window of simpleharness was built. Files and lines are those of the crate `lurq` 0.87.0. Each example is
the inside of a test that fails today and says beside it what lurq gives instead; the imports and the small `Window`
they use are under [The window of the examples](#the-window-of-the-examples).

## What can hang or crash a program

### Changing the language hangs the program

`I18n::set_locale`, `set_fallback_locale`, `add_resource` and `add_resources` (and so the two that read JSON) never come
back when a memo or an effect reads a text with `t`. They should come back, and the memo should have the new text.

Where: `src/app/i18n.rs:56`, `:71`, `:81` and `:101` hold the lock for writing while `bump_version` (`:191`) sets the
signal. That runs the memo at once, on the same thread, and `t_ns_args` waits for the lock at `:176`.

```rust
let i18n = I18n::new();
let read = i18n.clone();
let hello = Memo::new(move || read.t("hello"));
i18n.set_locale("de"); // never comes back
assert_eq!(&*hello.get(), "hello");
```

Mend: let the lock go before the signal is set, as `Theme::mutate_inner` does (`src/app/theme/mod.rs:1059`).

### The Delete key crashes the program when `on_input` shortens the text

A field whose `on_input` clears or shortens its own value panics on Delete: "range start index 4 out of range".
Backspace in the same field is fine. Delete should then remove nothing more.

Where: `delete` in `src/node/node_kind/text_input/editing.rs:258` works out the caret, calls the handler, and uses the
old caret on the new text at `:296-298`. `backspace` puts the caret right inside the `update` (`:242`).

```rust
let value = Signal::new("hello".to_owned());
let text = value.clone();
let mut window = Window::of(300, 30, move |_| {
  let clears = text.clone();
  let field = TextInput::new(text.clone()).id("field").width(300.0).height(30.0);
  field.on_input(move |_: TextInputEvent| clears.set(String::new())).into()
});
window.click("field");
window.key("ArrowLeft");
window.key("Delete"); // panics
assert_eq!(value.get_untracked(), "");
```

Mend: bring the caret into the text inside `update`, as `backspace` does.

### Typing crashes the program while another thread writes the same text

A key that comes while another thread sets the value of the field panics: "range end index 760 out of range for slice of
length 0". The key should go into whatever text there is by then. A test with two threads needs a few tries.

Where: `replace_selection_with` in `src/node/node_kind/text_input/editing.rs:120` reads the value, works out the range
from it, and replaces that range in `value.update` at `:157`, when the value may be another. `delete` (`:258`) and
`delete_selection_if_present` (`src/node/node_kind/text_input/mod.rs:566`) do the same.

```rust
let long = "a word and another ".repeat(40);
let value = Signal::new(long.clone());
let text = value.clone();
let mut window = Window::of(300, 30, move |_| {
  TextInput::new(text.clone()).id("field").width(300.0).height(30.0).into()
});
window.click("field");
thread::spawn(move || {
  for _ in 0..200_000 {
    value.set(String::new());
    value.set(long.clone());
  }
});
for _ in 0..500 {
  window.tree.key_down("End".into(), "End".into(), false, false, false);
  window.tree.keyboard_insert("x"); // panics
}
```

Mend: work out the range inside `update`, from the text that is replaced.

### Changing the theme on one thread while another builds an input hangs both

`InputView::text_start` keeps the lock on the theme's spacing and asks for it a second time. When another thread waits
to write between the two, the second read waits for the writer and the writer for the first read. Neither ever goes on.
Every `ui::Input` is built this way, with an icon or without.

Where: `src/ui/input.rs:452`: `theme.spacing()` is held over `self.padding(..)`, which reads it again (`:587`). The same
is done at `src/ui/token_input.rs:794`, `highlight.rs:458`, `listbox.rs:1368`, `find_bar.rs:1037`, `time_picker.rs:905`,
`steps.rs:505` and `:950`, and with the palette at `rich_text_editor.rs:2474` and `:2505`: a guard is alive while the
theme is read once more.

```rust
let theme = Theme::new();
let written = theme.clone();
thread::spawn(move || {
  for _ in 0..200_000 {
    written.set_spacing_value(SpacingSize::Md, 12.0);
    thread::sleep(Duration::from_micros(50));
  }
});
for _ in 0..50_000 {
  drop(ui::Input::new(Signal::new(String::new())).build(&theme)); // stands still after some hundred rounds
}
```

Mend: copy the spacing and let the guard go, or keep the theme in a lock whose reads may be nested, as `read_recursive`
of parking_lot allows.

### Writing a signal inside its own `with` hangs, and nothing says so

`Signal::with` holds the value's lock while the closure runs, so setting the same signal in it waits for ever. The same
holds for anything the closure calls. That may be the price of `with`, but its documentation is empty.

Where: `src/core/signal.rs:184`.

```rust
let value = Signal::new(1);
value.with(|_| value.set(2)); // never comes back
assert_eq!(value.get_untracked(), 2);
```

Mend: say it in the documentation, and panic with a clear message in a debug build.

## What a person sees or loses

### A key that is held as the window comes to the front presses a button in it

On Windows and X11 winit reports every key that is already down when the window gets the focus as pressed, and marks
these events with `is_synthetic`. lurq drops the mark. A person who presses Enter in another program and is brought to
the window while it is down has pressed the focused button, perhaps "Allow" or "Delete". Such a press should do nothing.

Where: `src/app/winit_shell.rs:1488` and `:2172` match `WindowEvent::KeyboardInput { event, .. }`. By reading alone: it
needs a real window.

Mend: leave out a pressed key with `is_synthetic`, and keep the released ones, which end a key that went down before.

### A click goes to an element that came under the pointer only after the press

When what was pressed is replaced before the release, the click goes to whatever is there by then. "Stop" that turns
into "Send" under the pointer sends. A browser gives such a click to the nearest element that holds both, never to the
new one.

Where: `take_matching_click_press` in `src/app/runtime.rs:5953` answers `ClickDispatchTarget::CurrentHit` (`:5979`) when
only an outer element is the same and the pointer has not moved; `synthesize_click` (`:5076`) then clicks what is hit
now.

```rust
let (stopped, sent) = (Signal::new(false), Signal::new(0));
let (now, count) = (stopped.clone(), sent.clone());
let mut window = Window::of(200, 100, move |_| {
  let (stop, count) = (now.clone(), count.clone());
  let button = match now.get() {
    false => Button::new("Stop").key("stop").on_mouse_down(move |_: MouseEvent| stop.set(true)),
    true => Button::new("Send").key("send").on_click(move |_: MouseEvent| count.update(|count| *count += 1)),
  };
  Row::new().child(button.id("button").width(100.0).height(40.0)).into()
});
window.click("button");
assert_eq!(sent.get_untracked(), 0); // today 1
```

Mend: give the click to the innermost element that was under both the press and the release.

### The engine's close button closes the window without asking

`components::WindowControls` calls `on_close` and then closes the window whatever the handler did. The handler of the
window's `on_close_requested` is not asked either, so a program cannot say "you have unsaved work". `ui::WindowControls`
asks.

Where: `render_windows` and `render_macos` in `src/components/window_controls.rs:289` and `:316` call `close()`, which
is "unconditionally, without invoking the close handler" (`src/app/window/handle.rs:116`). By reading alone.

Mend: call `request_close()` there, as `src/ui/window_chrome.rs:1003` does.

### A click into a field with `select_on_focus` selects half of its text, and typing deletes it

The press selects everything, as it should. The release then moves the end of that selection to the pointer: "hello " of
"hello world" stays selected, and the next letter replaces it. All of it should stay selected, as in the address bar of
a browser. With the Tab key it is right.

Where: the press begins a selection by drag in `src/app/runtime.rs:6535` and gives the focus; `set_focused` in
`src/node/node_kind/text_input/geometry.rs:584` then puts the anchor at 0; the release updates the drag from there
(`src/app/runtime.rs:6198`). The click that should set the caret is held back, because there is a selection.

```rust
let value = Signal::new("hello world".to_owned());
let text = value.clone();
let mut window = Window::of(200, 30, move |_| {
  let field = TextInput::new(text.clone()).select_on_focus(true);
  field.id("field").width(200.0).height(30.0).into()
});
window.click_at(40.0, 15.0);
window.tree.keyboard_insert("X");
assert_eq!(value.get_untracked(), "X"); // today "Xworld"
```

Mend: let a press that brings the focus to such a field begin no drag until the pointer has moved a few pixels.

### Enter with Ctrl or Shift takes the focus out of a field of one line

Where Enter alone means something, such as "open" in an address, the handler of the field takes it. Ctrl+Enter it leaves to the
window, and lurq then takes the focus out of the field: the next letters go nowhere, and the next Ctrl+Enter is for whatever
hears it in the window. The focus should stay for each Enter that no form is sent with.

Where: `blur_focused_text_input_on_key` in `src/app/runtime.rs:7112` asks for the key and not for what is held with it.

```rust
let text = Signal::new(String::new());
let mut window = Window::of(200, 30, move |_| {
  TextInput::new(text.clone()).single_line().id("field").width(200.0).height(30.0).into()
});
window.click_at(40.0, 15.0);
window.tree.key_down("Enter".into(), "Enter".into(), false, true, false);
assert!(window.tree.focused_element().is_some()); // today None
```

Mend: only for Enter alone.

### A memo can keep an old result for good

When two threads write two signals that one memo reads, the slower computation may end last and put its old result over
the newer one. The memo is then wrong until one of the signals changes again. It should always end with the newest
values.

Where: `Memo::new` in `src/core/memo.rs:18`: `recompute` (`:28`) computes and sets with nothing between two threads.

```rust
let (one, two) = (Signal::new(0), Signal::new(0));
let slow = Arc::new(AtomicBool::new(false));
let sum = Memo::new({
  let (one, two, slow) = (one.clone(), two.clone(), slow.clone());
  move || {
    let sum = one.get() + two.get();
    if slow.swap(false, Ordering::SeqCst) {
      thread::sleep(Duration::from_millis(400));
    }
    sum
  }
});
slow.store(true, Ordering::SeqCst);
let other = thread::spawn(move || one.set(1));
thread::sleep(Duration::from_millis(100));
two.set(10);
other.join().unwrap();
assert_eq!(sum.get(), 11); // today 1
```

Mend: let one computation run at a time and begin again if a signal changed meanwhile, as `Effect` does with its
`NotifyLoop`.

### What another thread writes can stay undrawn

A component does not render again after a signal it reads was written on another thread, if the window renders something
near it at that moment. The new value shows only once something else changes in the same place, which can be never. It
is rare: 140 of 134,224 writes in 50 seconds, while the window rendered without a pause.

Where: `mark_dirty_targets` in `src/app/ctx.rs:2119` marks each component above the one that reads in two steps, first
`subtree_dirty` and then its place in `dirty_child_slots`. Between them `update_subtree_dirty_from_children` (`:2173`),
which `refresh_dirty_subtrees` (`:4288`) calls at its end, finds no place and takes the first mark back. The next pass
then takes the place out of the list and passes over the component, for `any_dirty` (`:4167`) reads only the mark.

```rust
#[derive(Clone)]
struct Given {
  deep: usize,
  written: Signal<u64>,
  beside: Signal<u64>,
  drawn: Arc<AtomicU64>,
}
impl PartialEq for Given {
  fn eq(&self, other: &Self) -> bool {
    self.deep == other.deep
  }
}
struct Nested;
impl Component for Nested {
  type Props = Given;
  fn create(_: &mut Ctx) -> Self {
    Self
  }
  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let given = ctx.props::<Given>().clone();
    let within: &[usize] = match given.deep {
      0 => {
        given.beside.get();
        &[]
      }
      1 => {
        given.drawn.store(given.written.get(), Ordering::SeqCst);
        &[]
      }
      2 => &[1, 0],
      deep => &[deep - 1],
    };
    let within = within.iter().map(|deep| ctx.mount::<Nested>(Given { deep: *deep, ..given.clone() }));
    Column::new().with_children(within.collect::<Vec<_>>())
  }
}
let (written, beside, drawn) = (Signal::new(0), Signal::new(0), Arc::new(AtomicU64::new(0)));
let given = Given { deep: 14, written: written.clone(), beside: beside.clone(), drawn: drawn.clone() };
let mut window = Window::of(200, 200, move |ctx| ctx.mount::<Nested>(given.clone()));
let is_written = Arc::new(AtomicU64::new(0));
let (asks, asked) = mpsc::channel();
let says = is_written.clone();
thread::spawn(move || {
  for round in asked {
    written.set(round);
    says.store(round, Ordering::SeqCst);
  }
});
let (began, mut lost) = (Instant::now(), 0);
for round in 1.. {
  asks.send(round).unwrap();
  while is_written.load(Ordering::SeqCst) != round {
    beside.update(|times| *times += 1);
    window.tree.pass_headless(&mut window.app);
  }
  window.turn();
  lost += u32::from(drawn.load(Ordering::SeqCst) != round);
  if began.elapsed() > Duration::from_secs(20) {
    break;
  }
}
assert_eq!(lost, 0); // today about 25
```

Mend: set the mark and the place under the one lock of `dirty_child_slots`, and take the mark back under it as well.

### An effect follows what the memos read that it makes run

An effect that writes a signal runs again with everything that a memo of this signal reads, although the effect itself
reads none of it. In the example an effect that asks for something once, as a menu opens, asks again whenever somebody
scrolls.

Where: `recompute` in `src/core/memo.rs:28` calls the closure of the memo without `start_tracking`, on the thread that
writes. The effect still tracks what is read there (`src/core/effect.rs:45`), so the memo's reads count as its own.

```rust
let (is_open, asked, scrolled) = (Signal::new(false), Signal::new(0), Signal::new(0));
let (last, down) = (asked.clone(), scrolled.clone());
let _shown = Memo::new(move || last.get() + down.get());
let (opens, asks) = (is_open.clone(), asked.clone());
let _effect = Effect::new(move || {
  if opens.get() {
    asks.update(|times| *times += 1);
  }
});
is_open.set(true);
scrolled.set(100);
assert_eq!(asked.get(), 1); // today 2
```

Mend: put `start_tracking` and `stop_tracking` around `compute()` in `recompute`, and drop what they gathered.

### A button in the engine's title bar hears no click

A press on a `Button` in a `ChromeTitleBar` also starts to move the window. The system then owns the press, and lurq
ends it without a click. The documentation of `draw` says that the bar drags "from wherever nothing else takes the
press"; a button with an `on_click` takes it. `ui::WindowChrome` is not touched by this: it stops the presses of the
app's elements itself.

Where: `ChromeTitleBar::render` in `src/components/window_chrome.rs:468` calls `start_drag()` (`:501`) for any left
press that reaches it, and `src/app/winit_shell.rs:957` then calls `Tree::mouse_press_taken_by_os`, which "produces no
click". The example shows that the press asks something of the window; that no click follows then was shown with a test
that calls `mouse_press_taken_by_os` as the shell does, and not in a real window.

```rust
let mut window = Window::of(600, 300, |ctx| {
  let menu = Button::new("Menu").id("menu").on_click(|_: MouseEvent| {});
  WindowChrome::new().title_bar(ChromeTitleBar::new().leading(menu)).content(Column::new()).mount(ctx)
});
let asked = Arc::new(AtomicUsize::new(0));
let count = asked.clone();
window.tree.set_canvas_waker(move || {
  count.fetch_add(1, Ordering::Relaxed);
});
let (x, y) = window.middle("menu");
window.tree.mouse_down(x, y, MouseButton::Left);
assert_eq!(asked.load(Ordering::Relaxed), 0); // today 1
```

Mend: start no drag where an element with `on_click` or `on_mouse_down` was hit, or put `leading`, `center` and
`trailing` into a row that stops the press, as `ui::WindowChrome::own` does (`src/ui/window_chrome.rs:894`).

### Focus that is asked for inside an open popup or dialog is lost

A new content of an open layer is in the tree only after the next pass, but a request for the focus is carried out
before it, on the old content. Three things a person meets have this one cause, and outside a popup or dialog all three
work:

- `ctx.focus(&content)` as one page takes the place of another in a `Popup` with the same `ElementRef`: nothing has the
  focus.
- `event.focus_key(..)` to an element that the same key brings, such as the first day of the next month in a calendar:
  the focus does not go there, though the documentation says "once … what they changed is rendered".
- `ctx.focus(&field)` in the render in which the field of a `ui::Dialog` becomes enabled: the old one is still disabled.

Where: `apply_reactive_updates_after_event` in `src/app/runtime.rs:8243` calls `apply_focus_request` (`:7287`), and
`key_down` calls `focus_keyed_in_group` (`src/app/runtime/keyed_focus.rs:33`), before `sync_overlay_host_from_layout`
(`:9066`) has put the new content in. `focus_target_of_ref` (`:12265`) finds the old one, and the request is used up.

```rust
let page = Signal::new(0);
let now = page.clone();
let (anchor, content) = (ElementRef::new(), ElementRef::new());
let mut window = Window::of(400, 400, move |ctx| {
  let page = now.get();
  if page == 1 {
    ctx.focus(&content);
  }
  let go = Button::new("Go").id(format!("go-{page}")).tab_index(0);
  let go = Row::new().key(format!("page-{page}")).ref_element(content.clone()).child(go);
  let begins = Row::new().ref_element(anchor.clone()).width(50.0).height(20.0);
  Column::new().child(begins).child(Popup::new(anchor.clone(), go)).into()
});
window.click("go-0");
page.set(1);
window.turn();
assert_eq!(window.focus().as_deref(), Some("go-1")); // today None
```

Mend: carry out these requests after the layers are brought up to date, or keep one that did not move the focus for the
pass.

### A menu gets no focus while a hover card shows on the same element

A `Popup` with `takes_focus(true)`, and so `ui::Menu`, leaves the focus where it is if the `HoverCard` of its anchor is
open as it opens. With the keyboard that is always so, for the focus on the element opens the card at once: Enter shows the
menu, and the arrows do nothing in it. Without the card the same example passes.

Where: a `HoverCard` is an overlay with `tab_after_anchor(true)` (`src/ui/hover_card.rs:859`), and that one is counted
among `overlay_focus_movers` by its anchor alone. `opened_overlay_focus` (`src/app/runtime/overlay_layers.rs:278`) passes
over each overlay whose anchor was there in the last layout, so the menu is taken for one that was open before.
`focused_overlay_closed` (`:181`) compares by the anchor as well.

```rust
let (open, row) = (Signal::new(false), ElementRef::new());
let is_open = open.clone();
let mut window = Window::of(400, 400, move |ctx| {
  let own = Button::new("Row").id("row").tab_index(0).ref_element(row.clone());
  let own = ui::HoverCard::new().description("All of a long name").mount(ctx, own);
  let go = Button::new("Go").id("go").tab_index(0);
  let menu = Popup::new(row.clone(), go).takes_focus(true).open_when(is_open.get());
  Column::new().child(own).child(menu).into()
});
window.key("Tab"); // the card opens with the focus
open.set(true);
window.turn();
assert_eq!(window.focus().as_deref(), Some("go")); // today Some("row")
```

Mend: compare the overlays that take the focus with those of the last layout that took it, and not with all that Tab
reaches; or tell them apart by the node that declares them, as `anchor_before` does.

In simpleharness the menu of a branch hangs from a column around its row for this (`Handle::on_row` in
`crates/ui/src/menu.rs`), and can hang from the row again once this is mended.

### `ctx.focus` on a container does nothing when its first control is disabled

The focus should go to the first control that can take it, as Tab does. It goes nowhere.

Where: `focus_target_of_ref` in `src/app/runtime.rs:12265` takes the first node that is focusable, and `focus_node_as`
(`:7343`) then finds it disabled and gives up.

```rust
let mut window = Window::of(400, 100, |ctx| {
  let row = ElementRef::new();
  ctx.focus(&row);
  let off = Button::new("Off").id("off").tab_index(0).disabled(true);
  Row::new().ref_element(row).child(off).child(Button::new("On").id("on").tab_index(0)).into()
});
window.turn();
assert_eq!(window.focus().as_deref(), Some("on")); // today None
```

Mend: pass by what is disabled, inert or dropped while looking for the control.

### Selected text in a `VirtualizedList` is lost by scrolling

A person selects some lines, scrolls on to read and copies: nothing is copied, for the row where the selection began has
been unmounted. The same happens while the mouse is still pressed, so nothing much longer than the view can be selected.
The part about row state in the documentation does not name the selection.

Where: a selection is kept in the text nodes themselves (`set_selectable_text_range`, `src/app/runtime.rs:14922`, and
`collect_selected_selectable_text`, `:14761`); `VirtualizedList` drops the rows that leave
(`src/components/virtualized_list.rs`).

```rust
struct Line;
impl Component for Line {
  type Props = usize;
  fn create(_: &mut Ctx) -> Self {
    Self
  }
  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let line = *ctx.props::<usize>();
    Text::new(&format!("line {line}")).id(format!("line-{line}")).selectable(true).nowrap().height(20.0)
  }
}
let mut window = Window::of(300, 200, |ctx| {
  let list = VirtualizedList::new(ctx, (0..1000).collect::<Vec<usize>>());
  list.width(300.0).height(200.0).mount_keyed::<Line, _, _, _>(|line| *line, |line| *line)
});
let (from, to) = (window.bounds("line-1"), window.bounds("line-4"));
window.drag((from.x + 1.0, from.y + 10.0), (to.x + to.width - 1.0, to.y + 10.0));
for _ in 0..20 {
  window.tree.scroll(100.0, 100.0, 0.0, -40.0, ScrollPhase::Scroll);
  window.turn();
}
assert_eq!(window.tree.selected_text().as_deref(), Some("line 1\nline 2\nline 3\nline 4")); // today None
```

Mend: keep the rows of a selection mounted, or keep its two ends by row key and ask the list for the text between them.

### Code is copied twice when a selection runs over two `Markdown`s

From one reply into the next, each block of code in the first is in the copy two times. Within one `Markdown` it is
there once.

Where: the document copies its code itself (`document_copy`, `src/node/node_kind/text_input/styled.rs:1251`), and the
block that is drawn for it is selectable too (`src/components/markdown/mounted_code.rs:96`,
`src/components/markdown/document.rs:575`). `collect_selected_selectable_text` in `src/app/runtime.rs:14761` takes both.

```rust
let mut window = Window::of(400, 500, |ctx| {
  let reply = |words: &str, code: &str| {
    MarkdownProps::new(format!("{words}\n\n```\n{code}\n```\n")).selectable(true).width(300.0)
  };
  let one = ctx.mount_keyed::<Markdown>("one", reply("First words", "code of one"));
  let two = ctx.mount_keyed::<Markdown>("two", reply("Last words", "code of two"));
  Column::new().child(Row::new().id("one").child(one)).child(Row::new().id("two").child(two)).into()
});
let (one, two) = (window.bounds("one"), window.bounds("two"));
window.drag((one.x + 1.0, one.y + 5.0), (two.x + 60.0, two.y + 8.0));
let copied = window.tree.selected_text().unwrap();
assert_eq!(copied.matches("code of one").count(), 1); // today 2
```

Mend: do not go into the children of a selected document.

### An empty line is left out of a copy

Lines that are texts of their own, as in a diff or a log, come out of the clipboard without the empty ones between them.

Where: `collect_selected_selectable_text` in `src/app/runtime.rs:14761` keeps only texts with something selected in
them, so `join_selected_text` (`src/app/runtime/selected_text_lines.rs:36`) never hears of an empty one.

```rust
let mut window = Window::of(200, 200, |_| {
  let line = |id: &'static str, text: &str| Text::new(text).id(id).selectable(true).nowrap().height(20.0);
  let lines = Column::new().align_items(Alignment::Start);
  lines.child(line("a", "first")).child(line("b", "")).child(line("c", "third")).into()
});
let (from, to) = (window.bounds("a"), window.bounds("c"));
window.drag((from.x + 0.5, from.y + 10.0), (to.x + to.width + 5.0, to.y + 10.0));
assert_eq!(window.tree.selected_text().as_deref(), Some("first\n\nthird")); // today "first\nthird"
```

Mend: keep an empty text that lies between the two ends as a fragment without words.

### The focus follows the pointer to the outermost element

In a group with `follow_pointer(true)` a button in a row that takes the focus too is never focused by the pointer: the
row is. The documentation of the function says "the innermost one that takes the focus".

Where: `pointer_focus` in `src/app/runtime/hover.rs:184`: the hits come innermost first, and `.rev()` (`:193`) turns
them around.

```rust
let mut window = Window::of(400, 200, |_| {
  let inner = Button::new("Inner").id("inner").tab_index(0);
  let outer = Row::new().id("outer").tab_index(0).width(200.0).height(40.0).child(inner);
  let first = Button::new("First").id("first").tab_index(0);
  Column::new().focus_group(FocusGroup::vertical().follow_pointer(true)).child(first).child(outer).into()
});
window.key("Tab");
let (x, y) = window.middle("inner");
window.tree.mouse_move(x, y);
window.turn();
assert_eq!(window.focus().as_deref(), Some("inner")); // today "outer"
```

Mend: leave out the `.rev()`.

### A row that comes to lie under a resting pointer is marked, and Enter takes it

A menu that leaves the focus in the app's field (`Menu::keeps_focus` with `MenuKeys`) marks the item under the pointer
even if nobody has moved it. One types `/new` while the mouse lies above the field: the menu opens and is filtered under
it, and Enter takes the item that happens to lie there and not the first match. Only a pointer that moves should mark.
The arrow keys have it too: where the items scroll (`Menu::scrolling`), Down brings another one under the pointer and
the mark jumps back to that, so that eight presses go four items on.

`CommandPalette`, `Mentions` and the offers of a `LinkTrigger` in a `RichTextEditor` do the same: they open with the row
under the pointer marked, and Enter takes it. In `Combobox` and `MultiSelect` it takes the first match, wherever the
pointer lies.

Where: the item marks itself in `on_mouse_enter` (`src/ui/menu.rs:1939`, `point` in `src/ui/menu/keys.rs:215`), and so
do `src/ui/command_palette.rs:967`, `src/ui/mentions.rs:885` and `src/ui/rich_text_editor.rs:2859`. After a layout
(`src/app/runtime.rs:3660`, `:8238`) `refresh_hover_at_pointer` in `src/app/runtime/hover.rs:97` runs that handler for
what has come under a pointer that holds still. `hover_held_by_keys` would keep it from that, but only the keys that
move the focus in a group with `follow_pointer` set it (`src/app/runtime.rs:5562`), and such a menu is no group.

```rust
let (typed, chosen, field) = (Signal::new("new".to_owned()), Signal::new(String::new()), ElementRef::new());
let (text, takes, keys) = (typed.clone(), chosen.clone(), ui::MenuKeys::new(field.clone()));
let mut window = Window::of(300, 200, move |_| {
  let letters = text.get();
  let mut menu = ui::Menu::controlled(!letters.is_empty(), field.clone(), |_| {}).keeps_focus(&keys);
  for name in ["new", "renew", "release"].into_iter().filter(|name| name.contains(&*letters)) {
    let takes = takes.clone();
    menu = menu.item(ui::MenuItem::new(name).id(name).on_select(move || takes.set(name.to_owned())));
  }
  let input = TextInput::new(text.clone()).id("field").width(300.0).height(30.0);
  Column::new().child(input.ref_element(field.clone())).child(menu).into()
});
let (x, y) = window.middle("renew");
window.click("field");
typed.set(String::new());
window.turn();
window.tree.mouse_move(x, y); // nothing is there yet, and the pointer moves no more
window.turn();
window.tree.keyboard_insert("new");
window.turn();
window.key("Enter");
assert_eq!(chosen.get_untracked(), "new"); // today "renew"
```

Mend: mark in `on_mouse_move`, which no layout runs, in all four. Let typing and the keys of the list also hold the
hover until the pointer moves, as the keys of such a group do. Else the item under the resting pointer stays lit as
hovered (`src/ui/menu.rs:2220`) beside the marked one, as it does today after an arrow key.

### `focus_visible_within` is false although the focus is within

When an element with `on_focus` or `on_blur` stands around the focused control, every `ElementRef` between the two says
that the focus is not in it, and so does the control's own. What shows a ring or a tooltip by it shows none.

Where: `src/app/runtime.rs:9741` walks `event_path`, the way to the element whose handlers hear of the focus
(`focus_event_id`, `src/app/runtime/tab_navigation.rs:392`), and not `input_path`, the way to the control.

```rust
let inner = ElementRef::new();
let row = inner.clone();
let mut window = Window::of(400, 100, move |_| {
  let button = Button::new("Go").id("go").tab_index(0);
  Row::new().on_focus(|| {}).child(Row::new().ref_element(row.clone()).child(button)).into()
});
window.key("Tab");
assert!(inner.focus_visible_within()); // today false
```

Mend: take the refs along `input_path`.

### A popup that was opened last can lie under one that was open before

Dialogs are stacked in the order in which they open. Popups and overlays keep the order of the tree, so of two open ones
the new one is covered when it stands earlier in the page.

Where: `build_overlays_from_layout_index` in `src/app/runtime.rs:10103` goes through the layers in the order of the
tree; `stack_modals_in_open_order` (`src/app/runtime/modal_focus.rs:75`) sorts only the dialogs.

```rust
let (red, blue) = (Color::new(255, 0, 0, 255), Color::new(0, 0, 255, 255));
let (first, second) = (Signal::new(false), Signal::new(false));
let (is_first, is_second, anchor) = (first.clone(), second.clone(), ElementRef::new());
let mut window = Window::of(400, 400, move |_| {
  let popup = |open: &Signal<bool>, color: Color| {
    let content = Row::new().width(100.0).height(100.0).background(color);
    Popup::new(anchor.clone(), content).open(open.clone())
  };
  let begins = Row::new().ref_element(anchor.clone()).width(50.0).height(20.0);
  Column::new().child(begins).child(popup(&is_first, red)).child(popup(&is_second, blue)).into()
});
second.set(true);
window.turn();
first.set(true);
window.turn();
assert!(window.painted(red) > window.painted(blue)); // today the red one, opened last, is painted first
```

Mend: sort the open layers by when they opened too, or give `Overlay` an order that the app can set.

### A scroll area that gets another `ScrollState` goes on with the old one

An area drawn again at the same place with the state of another page keeps moving the first page's state, and the second
one stays at 0 with a height of 0. It should use the state it is given; a `.key(..)` that differs helps until then.

Where: `Node::preserve_runtime_state_and_layout_signature_from` in `src/node/node.rs:6744` puts the old state over the
new one (`:6809`) and does not ask whether the app gave it.

```rust
let which = Signal::new(0);
let states = [ScrollState::new(), ScrollState::new()];
let (now, given) = (which.clone(), states.clone());
let mut window = Window::of(100, 100, move |_| {
  let area = ScrollVertical::new(Column::new().width(100.0).height(1000.0));
  area.with_scroll_state(given[now.get()].clone()).width(100.0).height(100.0).into()
});
which.set(1);
window.turn();
window.tree.scroll(50.0, 50.0, 0.0, -40.0, ScrollPhase::Scroll);
window.turn();
assert_eq!(states.each_ref().map(|state| state.scroll_y()), [0.0, 40.0]); // today [40.0, 0.0]
```

Mend: keep the old state only where the new node has one that lurq made itself.

### Two elements that are scrolled to in one frame are both missed

Each request is worked out from the layout before the first of them was carried out, so the ways add up. The same happens
to an element that takes the focus while another one is scrolled to.

Where: `Tree::resolve_pending_scroll_into_view` in `src/app/runtime/scroll_into_view.rs:84` gives every target the same
`layout`, while `scroll_part_into_view` has moved the `ScrollState` already.

```rust
let (asks, state) = (Signal::new(false), ScrollState::new());
let (asked, scrolls, refs) = (asks.clone(), state.clone(), [ElementRef::new(), ElementRef::new()]);
let mut window = Window::of(100, 100, move |ctx| {
  let mut rows = Column::new().width(100.0);
  for place in 0..50 {
    let row = Row::new().size(100.0, 20.0);
    rows = rows.child(match refs.get((place as usize).wrapping_sub(10)) {
      Some(wanted) => row.ref_element(wanted.clone()),
      None => row,
    });
  }
  if asked.get() {
    refs.iter().for_each(|row| ctx.scroll_into_view(row));
  }
  ScrollVertical::new(rows).with_scroll_state(scrolls.clone()).size(100.0, 100.0).into()
});
asks.set(true);
window.turn();
assert_eq!(state.scroll_y(), 140.0); // today 260, and neither of the two is in view
```

Mend: take off from each target what its containers have moved since the layout.

### What is looked at before paint is a frame late after a scroll into view

`observe_rect_before_paint` promises that what the observer changes is shown in the same frame. An element that has moved
because something was scrolled into view is told so, but what it writes is rendered only in the next frame. A list that
builds only the rows in view shows empty room for one frame.

Where: `src/app/runtime.rs:3645-3657`. The layouts that follow what is observed come first, and after
`resolve_pending_scroll_into_view` there is a single `update_layout`.

```rust
let (asks, below, y) = (Signal::new(false), ElementRef::new(), Signal::new(0.0));
let (asked, wanted, seen, drawn) = (asks.clone(), below.clone(), y.clone(), Arc::new(AtomicU64::new(0)));
below.observe_rect_before_paint(move |rect| {
  if y.get_untracked() != rect.y {
    y.set(rect.y);
  }
});
let draws = drawn.clone();
let mut window = Window::of(100, 100, move |ctx| {
  draws.store(seen.get() as u64, Ordering::Relaxed);
  if asked.get() {
    ctx.scroll_into_view(&wanted);
  }
  let rows = Column::new().child(Row::new().size(100.0, 1000.0));
  let rows = rows.child(Row::new().size(100.0, 20.0).ref_element(wanted.clone()));
  ScrollVertical::new(rows).size(100.0, 100.0).into()
});
asks.set(true);
window.tree.pass_headless(&mut window.app);
assert_eq!((below.y(), drawn.load(Ordering::Relaxed)), (80.0, 80)); // today (80.0, 1000)
```

Mend: go through the layouts for what is observed once more after a scroll.

### A slow pull with the wheel held down does not leave the end of a list that sticks to it

Where the content sticks to its end (`set_sticks_to_end`), `middle_button_autoscroll` moves nothing as long as a step is
no longer than 2 pixels: 27 pixels from the mark with 60 frames a second, 45 with 144. The turn of a wheel leaves the end
however small it is.

Where: `ScrollState::update_layout_with_container` in `src/layout/layout_kind.rs:1558-1566` puts an offset within 2 pixels
of the end back to it. A wheel's scroll is let go by `wheel_y.is_none()`, that of `step_autoscroll`
(`src/app/runtime/autoscroll.rs:386`) is not.

```rust
let state = ScrollState::new();
state.set_sticks_to_end(true);
state.scroll_to_bottom_pending();
let scrolls = state.clone();
let mut window = Window::of(200, 200, move |_| {
  let lines = ScrollVertical::new(Column::new().width(150.0).height(1000.0));
  let lines = lines.with_scroll_state(scrolls.clone()).middle_button_autoscroll(true);
  lines.width(200.0).height(200.0).into()
});
window.tree.mouse_down(80.0, 100.0, MouseButton::Middle);
window.tree.mouse_move(80.0, 80.0);
for _ in 0..60 {
  window.now += Duration::from_millis(16);
  window.tree.set_animation_clock(Some(window.now));
  window.tree.pass_headless(&mut window.app);
}
assert!(state.scroll_y() < 750.0); // today 800, the end
```

Mend: while an autoscroll moves the container away from its end, do not hold it there.

### The Esc that ends a scroll with the wheel is heard after all when it is held

The first press of Esc ends the scroll and nothing else, as it should. If the key stays down, the system repeats it, and
from the second time on it reaches the program, which cannot know that it is the same press and closes a dialog with it.

Where: `dispatch_key_down` in `src/app/runtime.rs:5236` returns for the first press alone and does not remember that the
key is down.

```rust
let heard = Arc::new(AtomicUsize::new(0));
let hears = heard.clone();
let mut window = Window::of(200, 200, move |_| {
  let hears = hears.clone();
  let lines = ScrollVertical::new(Column::new().width(150.0).height(1000.0)).middle_button_autoscroll(true);
  let page = Column::new().child(lines.width(200.0).height(200.0));
  page.on_key_down(move |_: KeyboardEvent| _ = hears.fetch_add(1, Ordering::Relaxed)).into()
});
window.tree.mouse_down(80.0, 100.0, MouseButton::Middle);
for _ in 0..3 {
  window.tree.key_down("Escape".into(), "Escape".into(), false, false, false);
}
assert_eq!(heard.load(Ordering::Relaxed), 0); // today 2
```

Mend: swallow the key until it is released, as `swallowed_press` does with the button.

### A tooltip that shows nothing hides the one around it

A row has a tooltip, and a name in it has one with `when_cut`. As the pointer rests on a name that is not cut, the row's
tooltip goes away and nothing comes in its place. It should stay, for the inner one has nothing to say.

Where: `TooltipHost::create` in `src/ui/tooltip.rs:1040-1042` and `enter` at `:1204` call `take_turn`, which hides the
one that shows, without asking `waits_for_cut` (`:353`).

```rust
let mut window = Window::of(400, 200, |ctx| {
  let name = ElementRef::new();
  let words = Row::new().child(Text::new("It fits").id("name").nowrap().ref_element(name.clone()));
  let words = Tooltip::new("It fits, whole").when_cut(&name).mount(ctx, words);
  let row = Row::new().width(300.0).height(40.0).child(words);
  let row = Tooltip::new("All about the row").mount(ctx, row);
  Column::new().child(Row::new().height(60.0)).child(row).into()
});
window.tree.mouse_move(290.0, 80.0);
window.wait(1000);
assert!(window.shows("All about the row"));
let (x, y) = window.middle("name");
window.tree.mouse_move(x, y);
window.wait(1000);
assert!(window.shows("All about the row"), "it went"); // today it went
```

Mend: take the turn only when the tooltip shows something.

### A tooltip changes which text is cut first

`Tooltip::mount` puts a `Text` into a row of its own. The row shrinks by its own rule, and the text's `shrink_order` and
`shrink_limit` count only inside it. The name that should keep its width until the detail is gone is cut together with
it.

Where: `holds_children` in `src/ui/tooltip.rs:1304`.

```rust
let width_of_the_name = |with_tooltip: bool| {
  let mut window = Window::of(400, 100, move |ctx| {
    let cut = |id: &'static str, order: i32, words: &str| {
      let text = Text::new(words).nowrap().text_overflow(TextOverflow::Elipsis).id(id);
      text.min_width(0.0).flex_shrink(1.0).shrink_order(order)
    };
    let name = cut("name", 1, "A name that is long enough");
    let name: Element = match with_tooltip {
      true => Tooltip::new("A name").mount(ctx, name),
      false => name.into(),
    };
    Row::new().width(260.0).child(name).child(cut("detail", 0, "And a detail that is long too")).into()
  });
  window.bounds("name").width
};
assert_eq!(width_of_the_name(true), width_of_the_name(false)); // today about 130 and 172
```

Mend: give the row the factors, the least width, the order and the limit of the element, as `ui::WindowChrome::own`
does.

### The tooltip of a link that breaks lies over the link's second row

It is put under the first row. It should be put under the last one, or beside the row the pointer is on.

Where: `placed_link` in `src/layout/layout_engine/inline_links.rs:667` ("its box is its first row's"), which
`src/components/markdown/tooltip.rs:199` takes as the anchor.

```rust
let mut window = Window::of(800, 300, |ctx| {
  let props = MarkdownProps::new("<https://a.example/timetables/2026/12>").width(140.0);
  let props = props.link_presentation(|link| MarkdownLinkPresentation::link().tooltip(link.destination()));
  Column::new().child(Row::new().id("document").child(ctx.mount::<Markdown>(props))).into()
});
let height = window.bounds("document").height;
window.key("Tab");
let tooltip = window.painted_texts()[0];
assert!(tooltip.y >= height, "{} {height}", tooltip.y); // today 26 and 36
```

Mend: anchor the tooltip to the box around all rows of the link.

### The tooltip of a link in `Markdown` is as wide as the window lets it

A long address is one line that goes from edge to edge. `ui::Tooltip` wraps the same text at 180 pixels.

Where: `src/components/markdown/tooltip.rs:192-199` builds the panel with no greatest width, and `MarkdownBlockStyle`
(`src/app/theme/markdown.rs:134`) has no field to give it one.

```rust
let address = "https://a.example/timetables/of-all-the-lines-that-go-to-the-sea-and-back-again-on-the-same-day";
let mut window = Window::of(1600, 300, move |ctx| {
  let props = MarkdownProps::new(format!("Read [this]({address}) first")).width(300.0);
  let props = props.link_presentation(|link| MarkdownLinkPresentation::link().tooltip(link.destination()));
  Column::new().child(ctx.mount::<Markdown>(props)).into()
});
window.key("Tab");
let widest = window.painted_texts().iter().map(|text| text.width).fold(0.0, f32::max);
assert!(widest <= 300.0, "{widest}"); // today 489.6
```

Mend: give the panel the greatest width of `ui::Tooltip`, or a field in the theme.

### The copy button of short code in `Markdown` never says that it copied

A block of 400 lines or more, or one that folds, shows "Copied" after the press. A shorter one copies and shows nothing,
so a person presses again. For a `CodeBlock` alone the documentation says that it needs `.mount(ctx)`; in `Markdown`
nobody can choose.

Where: `MountedCode::render` in `src/components/markdown/mounted_code.rs:85-89` mounts only the long ones and builds the
others.

```rust
let mut window = Window::of(400, 300, |ctx| {
  let props = MarkdownProps::new("```rust\nlet one = 1;\n```\n").width(300.0);
  let props = props.code_blocks(|block, _| block.id("code"));
  Column::new().child(ctx.mount::<Markdown>(props)).into()
});
window.click("code-copy");
assert_eq!(window.said("code-copy", "a11y_name").as_deref(), Some("Copied")); // today "Copy code"
```

Mend: keep in `MountedCode` that it was copied, and give it to the block that is built.

### Some colors stay old after the theme changed

`Theme::density`, `icons` and `icon` make a component render again when the theme changes; `palette_color` and
`typography_style` do not, and nothing says so. `ctx.theme()` does, `ui::current_theme()` does not. A component that
takes its color by `current_theme().palette_color(..)` keeps the old one until something else renders it.

Where: `src/app/theme/mod.rs:329` and `:887` do not call `track_access`, `:545` does; `src/ui/theme.rs:647`.

```rust
let renders = Arc::new(AtomicUsize::new(0));
let count = renders.clone();
let mut window = Window::of(100, 100, move |_| {
  count.fetch_add(1, Ordering::Relaxed);
  Row::new().background(ui::current_theme().palette_color(PaletteColor::Primary)).into()
});
let before = renders.load(Ordering::Relaxed);
window.app.theme().set_palette_color(PaletteColor::Primary, Color::new(255, 0, 0, 255));
window.turn();
assert_eq!(renders.load(Ordering::Relaxed), before + 1); // today before
```

Mend: call `track_access` in all of them, or in none and say at each how one follows the theme.

### The last letter of a text can lose its right edge

A text that may be cut and begins at half a pixel is painted one pixel further to the right than its clip allows for: of
the "r" at the end of this one the last two columns are missing. At 20, 20.25 and 20.75 it is whole. Measured in a
picture of this line at 13 px.

Where: `push_glyph_cmd` in `src/app/glyph_engine.rs:3176` puts the glyphs at `x.round()`, and the clip ends at
`ceil(x + width)`: `scissor_rect` in `src/app/dx12_render/mod.rs:2119` and `src/app/wgpu_render/mod.rs:5603`.

```rust
Row::new().padding_left(20.5).child(Text::new("Waiting for your browser").nowrap())
```

Mend: begin the clip of a text at the same rounded place as its glyphs.

### Texts of some sizes stand one pixel too high

The baseline of Inter at 13 px in a line of 16 is at 12.73, and the letters are drawn on 12 where 13 is the nearest. At
16 px in a line of 24 it is at 17.82, and they are drawn on 17. At 12, 14 and 15 px they are right. Icons are rounded
and stand right, so a label and its icon do not agree. Measured in a picture.

Where: `HintedFonts::physical` in `src/app/glyph_engine/hinted.rs:62` rounds `line_y` for hinted faces only. The others
go through `LayoutGlyph::physical` of cosmic-text, which cuts the fraction off (`truncf`).

Mend: round `line_y` before it is given to `glyph.physical`, for every face.

### In Japanese the kana are much lighter than the kanji

"日本語の漢字とカタカナ" is drawn from two fonts: the kana from Yu Gothic, the kanji from Microsoft YaHei UI, which is a Chinese
font and heavier. Seen in a picture, on a Windows that is not in Japanese.

Where: `script_fallback` in cosmic-text 0.19, `src/font/fallback/windows.rs`, chooses the font for Han by the language
of the system alone; lurq uses that `PlatformFallback` as it is (`GlyphEngine::new`, `src/app/glyph_engine.rs:562`).

Mend: a `Fallback` of lurq's own, as it has for iOS, that takes the Japanese font for Han in a text with kana, or by a
language that the text is given.

### The edge of an element with a background image is painted under the image

`border_inside` on a row with a `background_image` is hidden by the picture. With any child in the row it is seen.
`Image` with an edge is fine.

Where: `defer_border_to_overlay` in `src/layout/layout_engine.rs:1589` puts the edge on top only for a node with
children, a canvas or an inner shadow; the picture is pushed at `:2172`, after the quad that carries the edge.

```rust
let mut window = Window::of(100, 100, |_| {
  let blue = ImageData::from_rgba([0, 0, 255, 255].repeat(16), 4, 4);
  let row = Row::new().width(40.0).height(40.0).background_image(blue);
  row.border_inside(4.0, Color::new(255, 0, 0, 255)).into()
});
window.turn();
let quads = window.tree.painted_quads();
let edge = quads.iter().position(|quad| quad.border.is_some());
let picture = quads.iter().position(|quad| matches!(quad.content, QuadContent::Image { .. }));
assert!(edge > picture); // today the edge is 0 and the picture 1
```

Mend: count a background image among the reasons to put the edge on top.

### The line around a window ends before its rounded corners

`ChromeBorderPolicy::Visible`, and `PlatformDefault` on Windows, draw four straight strips along the edges. Windows 11
rounds a window with `with_rounded_corners(true)` by 8 pixels at a scale of 100%, and so cuts off both ends of each strip:
the curve has no line. The strips are also drawn in a maximized window, where they should not be.

Where: `border_layers` in `src/components/window_chrome.rs:581` is told nothing of `Window::corner_radius`, and does not ask
for `is_maximized` and `is_full_screen` as `resize_handle_layers` does.

```rust
let color = Color::new(255, 0, 0, 255);
let window = Window::of(600, 300, move |ctx| {
  ctx.window().set_rounded_corners(true);
  let border = ChromeBorderPolicy::Visible { size: 1.0, color: color.into() };
  WindowChrome::new().title_bar(ChromeTitleBar::new()).border(border).content(Column::new()).mount(ctx)
});
let quads = window.tree.painted_quads();
let is_line = |quad: &&Quad| quad.border.is_some_and(|border| border.top.is_some_and(|top| top.color == color));
let lines: Vec<_> = quads.iter().filter(is_line).filter_map(|quad| quad.border_radius).collect();
assert_eq!(lines, [BorderRadius::all(8.0)]); // today there is none, but four strips without a radius
```

To see it, give the same chrome to a `WinitWindow` with `.with_decorations(false).with_rounded_corners(true)`.

Mend: draw one box over the whole window, its border inside and its corners as round as the window is, and none while the
window fills the screen. The corners have to be square where Windows leaves them so: beside another window
(`IsWindowArranged`) and on Windows 10. `screenshot_window_clip` in `src/app/runtime.rs:12421` cuts 10 pixels off a corner,
which is right on macOS only.

## What makes too much work

### A list mounts every row when its beginning changes

When a row before the first visible one is removed or added in a `VirtualizedList`, the list mounts and measures all
rows that were never measured, 256 in each render. Of 5000 rows 4942 were mounted where a dozen are in view, and the
place in the list is only settled after the last. A long chat whose oldest message is dropped stutters each time a list
is new.

Where: `rows` in `src/components/virtualized_list.rs:1127-1134` adds `MEASURE_CHUNK` rows as long as there is a
`pending_anchor` (set at `:1040`), and `after_layout` (`:636`) restores it only when all have a height.

```rust
static MOUNTED: AtomicUsize = AtomicUsize::new(0);
struct Line;
impl Component for Line {
  type Props = usize;
  fn create(_: &mut Ctx) -> Self {
    MOUNTED.fetch_add(1, Ordering::Relaxed);
    Self
  }
  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Row::new().height(20.0)
  }
}
let first = Signal::new(0);
let state = ScrollState::new();
let (now, scrolled) = (first.clone(), state.clone());
let mut window = Window::of(300, 200, move |ctx| {
  let list = VirtualizedList::new(ctx, (now.get()..5000).collect::<Vec<usize>>());
  let list = list.width(300.0).height(200.0).with_scroll_state(scrolled.clone());
  list.mount_keyed::<Line, _, _, _>(|line| *line, |line| *line)
});
state.set_scroll(0.0, 50_000.0);
window.turn();
let before = MOUNTED.load(Ordering::Relaxed);
first.set(1);
for _ in 0..20 {
  window.turn();
}
let mounted = MOUNTED.load(Ordering::Relaxed) - before;
assert!(mounted < 100, "{mounted}"); // today 4942
```

Mend: measure only what lies above the anchor, or none: keep the anchor by the estimate, as `kept_row` does for other
changes.

### A component with the engine's chrome renders with every move of the window

`WindowChrome::mount` reads the whole state of the window in the render of the component that calls it, which is usually
the root of the app. That one then renders again for every step in which the window is moved or resized.

Where: `src/components/window_chrome.rs:211`, `ctx.window()`.

```rust
let renders = Arc::new(AtomicUsize::new(0));
let count = renders.clone();
let mut window = Window::of(600, 300, move |ctx| {
  count.fetch_add(1, Ordering::Relaxed);
  WindowChrome::new().title_bar(ChromeTitleBar::new()).content(Column::new()).mount(ctx)
});
let before = renders.load(Ordering::Relaxed);
for x in 1..=10 {
  window.tree.set_window_position(x, 0);
  window.turn();
}
assert_eq!(renders.load(Ordering::Relaxed), before); // today before + 10
```

Mend: mount the bar as a component of its own that reads the window, or read only full screen, maximized and in front
here.

## What is missing

### Nobody can tell a held key from a pressed one

`KeyboardEvent` has no mark for a repeat, so a shortcut that should run once runs again and again while it is held.
winit says it in `event.repeat`.

Where: `src/app/winit_shell.rs:1488` and `:2172` do not pass it on; `src/app/events/keyboard_event.rs:7` has no field
for it. By reading alone.

Mend: a field `repeat` in `KeyboardEvent`.

### `ui::Button` takes no description for a screen reader

`.description(..)` is a second line that is seen, and tooling is not told of it as a description. There is no `describe`
on a `ui::Button`; only a tooltip gives it an `a11y_description`.

Where: `src/ui/button.rs:276`, and `:740`, where the button describes itself.

```rust
let mut window = Window::of(400, 100, |_| {
  let send = ui::Button::new("Send").description("Sends it now").id("send");
  Row::new().child(send).into()
});
assert_eq!(window.said("send", "a11y_description").as_deref(), Some("Sends it now")); // today None
```

Mend: describe the button by its second line, and a `describe` as on other elements.

### Much that scrolls cannot be told to scroll with the wheel held down

`middle_button_autoscroll` is on `ScrollVertical`, `ScrollHorizontal`, `ScrollBoth` and `VirtualizedList` alone.
`ui::ScrollArea` does not have it, and a renderer of a program's own cannot add it, for a `ScrollAreaView` keeps its
`ScrollState` for itself. Nor is there a way to switch it on in what lurq scrolls itself: the body of a dialog, a drawer
and a sheet, a menu, a listbox, the command palette and a text field of several lines.

Where: `src/ui/scroll_area.rs:133` and `:361`; `src/ui/dialog.rs:980`, `src/ui/drawer.rs:394`, `src/ui/sheet.rs:750`,
`src/ui/menu.rs:1110`, `src/ui/listbox.rs:732` and `src/ui/command_palette.rs:1083` make a `ScrollVertical` without it.

```rust
let mut window = Window::of(200, 200, |_| {
  ui::ScrollArea::new().height(200.0).child(Column::new().width(150.0).height(1000.0)).into()
});
window.tree.mouse_down(80.0, 100.0, MouseButton::Middle);
assert!(window.tree.is_autoscrolling()); // today false
```

Mend: the same method on `ScrollArea`, and one switch for a whole `Tree` or in the theme.

### The mark of a scroll with the wheel takes no color of the theme

Where the wheel was pressed stands a white disc with a grey dot, in a dark window as well.

Where: `push_autoscroll_mark` in `src/app/runtime/autoscroll.rs:442` has its colors and sizes written out. By reading
alone.

Mend: a style in the theme, as `ScrollBarStyle` is one.

### `on_click` cannot tell the second click of a double click from a single one

Both clicks of a double click come as the same event. `on_dblclick` helps, but it holds back every single click until
the time for a second one is over. The web has `event.detail` for it.

Where: `MouseEvent` in `src/app/events/mouse_event.rs` has no count, and its `time` is not public. `synthesize_click` in
`src/app/runtime.rs:5076` knows both.

Mend: a field with the number of the click.

### A program cannot ask which monitors there are

`with_position` puts a window where it was the last time, and nothing says whether a monitor is still there. A window
that was on a second screen opens where nobody sees it.

Where: `src/app/winit_shell.rs:177`; lurq asks for monitors only for itself (`src/app/winit_shell/cursor.rs:51`,
`src/app/winit_shell/frame_pacing.rs:152`). By reading alone.

Mend: a list of monitors with their places and scales, or a `with_position` that keeps the window on a screen.

### A press of the right button or the wheel leaves the focus where it was

A field that is pressed with the right button gets no focus, while in Windows it does. Whoever pastes into it with a menu, or
goes on writing, does so in the field that had the focus before.

Where: `src/app/runtime.rs:6462` looks for what takes the focus only where `is_left_down` holds.

```rust
let text = Signal::new(String::new());
let mut window = Window::of(200, 30, move |_| {
  TextInput::new(text.clone()).id("field").width(200.0).height(30.0).into()
});
window.tree.mouse_down(40.0, 15.0, MouseButton::Right);
assert!(window.tree.focused_element().is_some()); // today None
```

Mend: the focus for each button, as with the left one.

### A reference never says that its element is gone

`ElementRef::is_attached` stays `true` once the element was laid out, also after it has left the tree, and `bounds` say where it was.
Whoever asks it whether a row is still there, to lead the focus into it, leads it nowhere.

Where: `attached` in `src/core/element_ref.rs` is set to `false` only by `detach_canvas` (line 246), so only for a canvas.

```rust
let (is_there, row) = (Signal::new(true), ElementRef::new());
let (shown, own) = (is_there.clone(), row.clone());
let mut window = Window::of(200, 30, move |_| {
  let row = shown.get().then(|| Row::new().size(10.0, 10.0).ref_element(own.clone()));
  Column::new().with_children(row).into()
});
is_there.set(false);
window.turn();
assert!(!row.is_attached()); // today true
```

Mend: `attached` to `false` as the element is taken out of the tree.

### Two descriptions stand at the wrong functions

What `with_start_without_focus` does is written over `with_orientations` (`src/app/winit_shell.rs:291-296`), and what
`request_close` does over `haptic` (`src/app/window/handle.rs:73-75`). Both functions they belong to have none.

## In the pane of the browser

Files and lines are those of the crates `lurq_browser` and `lurq_browser_engine` 0.87.0. In the examples `page` is a `WebPage` at a
site of the test, shown by a `WebView` in a window past every screen, as in `tests/over.rs` of the crate, with a field `beside`
next to it. `wait` lets the window run on for a moment.

### What a page asks takes the keyboard out of the rest of the window

A `prompt` or a sign-in of HTTP comes up as a dialog over the whole window and takes the focus, also in the middle of a sentence in
another field: the rest of it stands in the dialog, and Enter sends it to the site. A list and a picker do the same with
`showPicker()`, up to five seconds after a press in the page. While one of them is open, the first press beside it only closes it,
and the focus goes back to the page. simpleharness answers these requests itself and is no longer hit by it, but for one that an
app cannot take over: that a page does not react is always said in such a dialog.

Where: `MessageBox` and `Dialog` in `src/over/question.rs:381` and `:447`, `src/over/rest.rs:62`; `.takes_focus(true)` without
`OutsidePress::PassThrough` in `src/over/list.rs:64` and `src/over/picker.rs:154`.

```rust
window.press("beside");
page.eval("setTimeout(() => prompt('Your name?'), 300); 1").wait().unwrap();
for _ in 0..12 {
  window.key("d");
  wait(100);
}
assert_eq!(window.value("beside"), "dddddddddddd"); // today "dddd", and the others stand in the dialog
```

Mend: draw them over the page and not over the window, give them the focus only while the page has it, let the first press beside
a list or a picker through, and a way to switch off what is said of a page that hangs.

### A page is not told that the keyboard has left it

`WebView` tells the page nothing as it loses the focus. The text cursor of the page blinks on beside that of the field in which one
writes, `document.hasFocus()` stays true, and what a page closes when it is left stays open. `Emulation.setFocusEmulationEnabled`
with `false`, which an app can send itself, helps only until the first press in the page: with that press WebView2 gives the page
the focus on its own, and nothing takes it back.

Where: `has_focus(true)` in `win/plan.rs:216`, and again whenever the page is seen again in `win/alive.rs:285`; `on_blur` in
`src/view.rs:230` only closes lists.

```rust
window.press_page(50.0, 20.0); // a field
window.press("beside");
wait(200);
assert_eq!(page.eval("document.hasFocus()").wait(), Ok(json!(false))); // today true
```

Mend: tell the page in `on_focus` and `on_blur`, and take the focus of WebView2 away as well.

### The size of an open page cannot be changed

`PageOptions::zoom` counts only as the page is opened. Ctrl with the wheel changes the size, for WebView2 does that by itself, but
nobody can read it, and no key leads back to 100 percent. No method of the DevTools protocol does it: `Input.dispatchMouseEvent`
with Ctrl changes nothing, and `Emulation.setPageScaleFactor` only magnifies, so that the page no longer fits.

Where: `SetZoomFactor` in `win/plan.rs:179` is the only call.

```rust
let ctrl = Modifiers { ctrl: true, ..Default::default() };
page.press_key("+", "Equal", ctrl);
wait(300);
assert!(page.eval("devicePixelRatio").wait().unwrap().as_f64() > Some(1.0)); // today 1.0
```

Mend: `WebPage::zoom()`, a signal, and `WebPage::set_zoom(..)`. For want of them Ctrl+0, Ctrl+plus and Ctrl+minus do nothing in
simpleharness.

### Tab never leaves a page, and nobody is told

At its last stop a page gives the focus back, and WebView2 asks the app with `MoveFocusRequested` where it is to go. Nobody hears
that, so it begins at the first stop again. Nor can the app lead into a page from one of its ends, as `MoveFocus` with
`NEXT` and `PREVIOUS` would.

simpleharness asks the page itself, after each Tab, whether it still has the focus. That is right for most pages, but one can answer
as it likes, and at the end of a frame the answer can come too late: then Tab goes round once more.

Where: neither is called anywhere in `lurq_browser_engine`.

```rust
// Three buttons, and the focus is on the last.
window.key("Tab");
wait(200);
assert_eq!(page.eval("document.activeElement.id").wait(), Ok(json!(""))); // today the first button
```

Mend: a signal or a request for it, and a way to enter a page from either end.

### The keyboard alone gives a page the rights of a press

Whenever a page gets the focus, and after each key, `WebView` asks it where its caret is, and does so as if a person had pressed
something. The page may then do what a browser allows only after a press: open a window, which comes with `by_person: true`, or a
picker. An address that is typed is enough, for the focus goes to its page.

Where: `Page::caret` in `win/page.rs:192` goes through `evaluate` in `win/hosted.rs:114`, which has `"userGesture": true`.

```rust
page.go(&site); // setTimeout(() => document.title = open('about:blank') ? 'opened' : 'refused', 3000)
window.focus_the_page_with_a_key();
wait(3500);
assert_eq!(page.title().get(), "refused"); // today "opened"
```

Mend: ask for the caret without it.

### A frame of another site has the theme of Windows

A page can be told the theme of the app with `Emulation.setEmulatedMedia`, but a frame in it that is of another site runs in a
process of its own and hears nothing of it. With a light app in a dark Windows such a frame is dark.

Where: `WebPage::cdp` speaks only to the page itself; `PreferredColorScheme` of the profile of WebView2, which holds for all, is not
set in `win/profile.rs`.

```rust
let light = json!({ "features": [{ "name": "prefers-color-scheme", "value": "light" }] });
page.cdp("Emulation.setEmulatedMedia", light).wait().unwrap();
assert_eq!(dark_in_the_frame(&page), false); // today true, where Windows is dark
```

Mend: the scheme as a value of `Profile` or `EngineOptions` that can be changed while pages are open.

## What `lurq_browser` 0.87.0 is missing

Found while agents were let into the pages beside a chat. Paths are those of the crate `lurq_browser`. The first two were tried
with WebView2, in a page with one password field in which a person has typed `Skerry-7731`; `desk` is a `Desk` with that page.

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

`page_go` with `reload` calls `page.reload()` (`src/agent/acts.rs:74`), and a page that has crashed is loaded again by itself. After a
form that was sent with POST both send it once more, and nobody is asked. By reading alone for the crash.

```rust
desk.call("page_go", json!({"address": "reload"})).await?; // the server hears the POST twice
```

Mend: ask with a `Request` of its own, or load the address with GET.

### A page that has wanted to close can never say so again

`WebPage::close_wanted` becomes true with the first `close()` and stays so (`src/lib.rs:332`), also once somebody has sent the page
elsewhere instead. The next page in it then closes itself without a word. By reading alone.

```rust
page.eval("close()").await?;
page.go("https://example.com/next");
assert!(!page.close_wanted().get_untracked()); // still true, and the `close()` of the next page changes nothing
```

Mend: set it back once another document has come. Until then the app writes `false` into the signal.

### A temporary profile leaves an empty page behind

For each profile the engine keeps a page of its own, so that its data can be reached, until the browser ends. An app that gives each page
of an agent a profile of its own gathers one for every page that was ever open. The app uses their names again for that reason.

Mend: let go of it with the last page of a temporary profile.

## Meant so, or no fault

- An unknown icon name leaves an empty place: `ui::Icon` says that it "draws nothing"; a line in the log is a wish.
- Dialogs are stacked in the order they open, not in that of the tree (`src/app/runtime/modal_focus.rs:72`).
- Key handlers hear a key from the root down: `src/app/runtime/keys_first.rs` says so, and `.keys_first(true)` turns it
  around.
- A popup closes for a left press only, and a disabled element hears none: said at `OutsidePress` (`src/app/ctx.rs:216`)
  and at `Node::disabled` (`src/node/node.rs:4148`).
- A `Text` does not move its words by its padding: a test of lurq's own holds it so (`tests/input/text/copy.rs:173`),
  but the documentation of `Text` does not say it.
- A `ScrollArea` needs a height, and `.label(..)` for the keys: both are in its documentation
  (`src/ui/scroll_area.rs:121`, `:215`).
- A dialog does not reach into the title bar: meant so (`src/app/runtime.rs:10397`); `WindowChrome::overlay` covers the
  bar.
- A `HoverCard` without a title gives no description: it does not hold, its description alone is given
  (`src/ui/hover_card.rs:927`); only a card with neither has none.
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

## The window of the examples

```rust
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent, ScrollPhase, TextInputEvent};
use lurq::app::i18n::I18n;
use lurq::app::runtime::ClipboardWriter;
use lurq::app::theme::{PaletteColor, SpacingSize, Theme};
use lurq::app::{App, Tree};
use lurq::components::{
  Button, ChromeBorderPolicy, ChromeTitleBar, Column, Markdown, MarkdownLinkPresentation, MarkdownProps, Popup, Row,
  ScrollVertical, Text, TextInput, TextOverflow, VirtualizedList, WindowChrome,
};
use lurq::core::{Effect, ElementRect, ElementRef, Memo, Signal};
use lurq::images::ImageData;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ScrollState;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::border::BorderRadius;
use lurq::node::color::Color;
use lurq::node::{Element, FocusGroup};
use lurq::ui::{self, Tooltip};

#[derive(Clone)]
struct Draws(Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>);

impl PartialEq for Draws {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

struct Page;

impl Component for Page {
  type Props = Draws;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let draws = ctx.props::<Draws>().clone();
    (draws.0)(ctx)
  }
}

struct NoClipboard;

impl ClipboardWriter for NoClipboard {
  fn write_text(&self, _: &str) -> bool {
    true
  }
}

struct Window {
  app: App,
  tree: Tree,
  now: Instant,
}

impl Window {
  fn of(width: u32, height: u32, draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let (mut app, mut tree, now) = (App::new(), Tree::new(), Instant::now());
    tree.resize(width, height);
    tree.set_timer_clock(Some(now));
    tree.set_clipboard_writer(Some(Arc::new(NoClipboard)));
    tree.mount_root::<Page>(&mut app, Draws(Arc::new(draws)));
    let mut window = Self { app, tree, now };
    window.turn();
    window
  }

  fn turn(&mut self) {
    for _ in 0..3 {
      self.tree.pass_headless(&mut self.app);
    }
  }

  fn wait(&mut self, milliseconds: u64) {
    self.turn();
    self.now += Duration::from_millis(milliseconds);
    self.tree.set_timer_clock(Some(self.now));
    self.tree.tick_timers_at(self.now);
    self.turn();
  }

  fn bounds(&mut self, id: &str) -> ElementRect {
    self.tree.get_element_by_id_mut(id).unwrap().bounds().unwrap()
  }

  fn middle(&mut self, id: &str) -> (f32, f32) {
    let bounds = self.bounds(id);
    (bounds.x + bounds.width / 2.0, bounds.y + bounds.height / 2.0)
  }

  fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
    self.tree.mouse_move(from.0, from.1);
    self.tree.mouse_down(from.0, from.1, MouseButton::Left);
    self.turn();
    if from != to {
      self.tree.mouse_move(to.0, to.1);
      self.turn();
    }
    self.tree.mouse_up(to.0, to.1, MouseButton::Left);
    self.turn();
  }

  fn click_at(&mut self, x: f32, y: f32) {
    self.drag((x, y), (x, y));
  }

  fn click(&mut self, id: &str) {
    let (x, y) = self.middle(id);
    self.click_at(x, y);
  }

  fn key(&mut self, key: &str) {
    self.tree.key_down(key.into(), key.into(), false, false, false);
    self.tree.key_up(key.into(), key.into(), false, false, false);
    self.turn();
  }

  fn focus(&self) -> Option<String> {
    self.tree.focused_element()?.id().map(str::to_owned)
  }

  fn said(&mut self, id: &str, name: &str) -> Option<String> {
    self.tree.get_element_by_id_mut(id)?.description(name)
  }

  fn shows(&mut self, text: &'static str) -> bool {
    self.tree.find_element(move |element| element.text_content() == Some(text)).is_some()
  }

  fn painted(&self, color: Color) -> Option<usize> {
    let quads = self.tree.painted_quads();
    quads.iter().position(|quad| matches!(&quad.content, QuadContent::Rect { color: it, .. } if *it == color))
  }

  fn painted_texts(&self) -> Vec<ElementRect> {
    let quads = self.tree.painted_quads();
    let texts = quads.iter().filter(|quad| matches!(quad.content, QuadContent::Text { .. }));
    let place = |quad: &Quad| ElementRect {
      x: quad.x,
      y: quad.y,
      relative_x: quad.x,
      relative_y: quad.y,
      width: quad.width,
      height: quad.height,
    };
    texts.map(place).collect()
  }
}
```
