# Faults of lurq 0.89.0

Found while the window of simpleharness was built. Files and lines are those of the crate `lurq` 0.89.0. Each example is
the inside of a test that fails today and says beside it what lurq gives instead; the imports and the small `Window`
they use are under [The window of the examples](#the-window-of-the-examples).

0.89.0 has mended all that stood here but for these.

## What a person sees or loses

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

### Enter with Ctrl or Shift takes the focus out of a field of one line

Where Enter alone means something, such as "open" in an address, the handler of the field takes it. Ctrl+Enter it leaves to the
window, and lurq then takes the focus out of the field: the next letters go nowhere, and the next Ctrl+Enter is for whatever
hears it in the window. The focus should stay for each Enter that no form is sent with.

Where: `blur_focused_text_input_on_key` in `src/app/runtime.rs:7159` asks for the key and not for what is held with it.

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

### A tooltip that is turned off by the press takes the press from its field

Where the tooltip of a field is `disabled` as soon as the field has the focus, the press that brings the focus is lost: the caret
goes to the end, and a drag selects nothing. Only the release puts the caret where the pointer is. With a tooltip that stays the
same example passes.

Where: `TooltipHost::render` gives a disabled tooltip's element back as it is (`src/ui/tooltip.rs:1103`) and puts a row around it
else (`holds_children`, `:1318`), for a field holds no children. Under another parent the field is another node with a state of its
own, and `current_input_state` (`src/app/runtime.rs:11227`) no longer finds the one that the drag began in.

```rust
let (text, is_in) = (Signal::new("harbour".to_owned()), Signal::new(false));
let (shown, seen) = (text.clone(), is_in.clone());
let mut window = Window::of(200, 30, move |ctx| {
  let comes = seen.clone();
  let field = TextInput::new(shown.clone()).id("field").width(200.0).height(30.0);
  let field = field.on_focus(move || comes.set(true));
  ui::Tooltip::new("Where to").disabled(seen.get()).mount(ctx, field)
});
window.tree.mouse_move(1.0, 15.0);
window.tree.mouse_down(1.0, 15.0, MouseButton::Left);
window.turn();
window.tree.keyboard_insert("!");
assert_eq!(text.get_untracked(), "!harbour"); // today "harbour!"
```

Mend: put the row around it in both cases.

In simpleharness the tip of the address goes while somebody is in it. So a drag that leads into the address selects nothing, and all
of it stays selected.

## What is missing

### A program cannot hear a press on its title bar and leave the window to be dragged

Since 0.89.0 `ChromeTitleBar` lets go of each press that something in it hears, so that a button there is pressed. A row across the
bar with an `on_mouse_down`, which only wants to know of the press, holds the window as well. simpleharness closes its menus and its
search that way, and so it drags the window and makes it large by itself.

Where: `takes_press` in `src/app/runtime/taken_press.rs:9` counts every `on_mouse_down` but those of lurq's own tooltips
(`press_watchers`). `EventControl::press_taken` and `Ctx::window_following`, which a bar of the program's own would need, are
`pub(crate)`.

```rust
let mut window = Window::of(600, 300, |ctx| {
  let holds = Row::new().width(400.0).height(20.0).on_mouse_down(|_: MouseEvent| {});
  WindowChrome::new().title_bar(ChromeTitleBar::new().leading(holds)).content(Column::new()).mount(ctx)
});
let asked = Arc::new(AtomicUsize::new(0));
let count = asked.clone();
window.tree.set_canvas_waker(move || {
  count.fetch_add(1, Ordering::Relaxed);
});
window.tree.mouse_down(200.0, 10.0, MouseButton::Left);
assert_eq!(asked.load(Ordering::Relaxed), 1); // today 0
```

Mend: a handler that watches a press and does not take it, or both of the above for everybody.

### A press of the right button or the wheel leaves the focus where it was

A field that is pressed with the right button gets no focus, while in Windows it does. Whoever pastes into it with a menu, or
goes on writing, does so in the field that had the focus before.

Where: `src/app/runtime.rs:6503` looks for what takes the focus only where `is_left_down` holds.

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

### What `Ctx::window` does stands at another function

"Current window geometry/state plus platform window commands. Reading this subscribes ..." is written over `window_untracked`
(`src/app/ctx.rs:2949`), and `window` (`:2956`) has nothing.

## In the pane of the browser

Files and lines are those of the crates `lurq_browser` and `lurq_browser_engine` 0.89.0. In the examples `page` is a `WebPage` at a
site of the test, shown by a `WebView` in a window past every screen, as in `tests/over.rs` of the crate, with a field `beside`
next to it. `wait` lets the window run on for a moment.

### A page that falls sends its form a second time

A page that a form has led to is loaded again after a crash with its address alone, so that nothing is sent twice. That goes by the
entry of the history it is at. Whoever has followed a link to a place in that page, `#there`, is at another entry: it says `link`, but
the browser keeps the form with it, and loads the page again by sending that. An order is placed a second time, and nobody is asked.
Each further fall sends it once more, and so does `WebPage::reload` for a page that stays crashed. In 0.87.0 the same lines decide it.

Where: `Hosted::come` in `win/alive.rs:289` looks at the entry the page is at and at no other.

```rust
// The page answers a POST with a link to `#there`.
page.eval("document.forms[0].submit(); 1").wait().unwrap();
wait(500);
page.eval("location.hash = 'there'; 1").wait().unwrap();
page.cdp("Page.crash", json!({}));
wait(5000);
assert_eq!(site.posts(), 1); // today 2
```

Mend: go back from the entry to the one that led to this document, over those that have the same address but for its `#`, as
`where_a_form_led` of simpleharness does (`crates/app/src/web/system.rs`), and load by the address where that is a form's. With
`pushState` nothing is sent again: there the browser forgets the form.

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

Where: `has_focus(true)` in `win/plan.rs:226`, and again whenever the page is seen again in `win/alive.rs:339`; `on_blur` in
`src/view.rs:235` only closes lists.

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

Where: `SetZoomFactor` in `win/plan.rs:189` is the only call.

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

Where: `Page::caret` in `src/page.rs:197` goes through `evaluate` in `win/hosted.rs:123`, which has `"userGesture": true`.

```rust
page.go(&site); // setTimeout(() => document.title = open('about:blank') ? 'opened' : 'refused', 3000)
window.focus_the_page_with_a_key();
wait(3500);
assert_eq!(page.title().get(), "refused"); // today "opened"
```

Mend: ask for the caret without it.

## What `lurq_browser` is missing for agents

Found while agents were let into the pages beside a chat. Paths are those of the crate `lurq_browser`. The first two were tried
with WebView2 and 0.87.0, in a page with one password field in which a person has typed `Skerry-7731`; 0.89.0 does the same by
reading. `desk` is a `Desk` with that page.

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

`WebPage::close_wanted` becomes true with the first `close()` and stays so (`src/lib.rs:336`), also once somebody has sent the page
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
fall of `Part::Page`, after which all of this stays as a rule. Tried with 0.89.0.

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
  and at `Node::disabled` (`src/node/node.rs:4159`).
- A `Text` does not move its words by its padding: a test of lurq's own holds it so (`tests/input/text/copy.rs:176`),
  but the documentation of `Text` does not say it.
- A `ScrollArea` needs a height, and `.label(..)` for the keys: both are in its documentation
  (`src/ui/scroll_area.rs:121`, `:225`).
- A dialog does not reach into the title bar: meant so (`src/app/runtime.rs:10472`); `WindowChrome::overlay` covers the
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
use std::sync::atomic::{AtomicUsize, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::runtime::ClipboardWriter;
use lurq::app::{App, Tree};
use lurq::components::{Button, ChromeTitleBar, Column, Popup, Row, TextInput, WindowChrome};
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui;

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
}

impl Window {
  fn of(width: u32, height: u32, draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let (mut app, mut tree) = (App::new(), Tree::new());
    tree.resize(width, height);
    tree.set_clipboard_writer(Some(Arc::new(NoClipboard)));
    tree.mount_root::<Page>(&mut app, Draws(Arc::new(draws)));
    let mut window = Self { app, tree };
    window.turn();
    window
  }

  fn turn(&mut self) {
    for _ in 0..3 {
      self.tree.pass_headless(&mut self.app);
    }
  }

  fn click_at(&mut self, x: f32, y: f32) {
    self.tree.mouse_move(x, y);
    self.tree.mouse_down(x, y, MouseButton::Left);
    self.turn();
    self.tree.mouse_up(x, y, MouseButton::Left);
    self.turn();
  }

  fn key(&mut self, key: &str) {
    self.tree.key_down(key.into(), key.into(), false, false, false);
    self.tree.key_up(key.into(), key.into(), false, false, false);
    self.turn();
  }

  fn focus(&self) -> Option<String> {
    self.tree.focused_element()?.id().map(str::to_owned)
  }
}
```
