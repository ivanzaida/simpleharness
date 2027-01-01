use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{ClipboardContent, ClipboardImage, ImeEvent, MouseButton};
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::layout::quad::Quad;
use lurq::node::color::Color;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::settings::Theme;
use simpleharness_link::turn::Image;
use simpleharness_ui::file_menu::Names;
use simpleharness_ui::message_box::{Drops, Edits, MessageBox, Press, SameBox, State, add_account, agent_picker};
use simpleharness_ui::motion::OPENS;
use simpleharness_ui::picture::Attached;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::{DELETES_WORD_AFTER, DELETES_WORD_BEFORE, REDO, STEERS};
use simpleharness_ui::theme::{Shade, Space};

use crate::controls::{Paper, rgb};
use crate::drawn::symbols;
use crate::parts::alone;
use crate::support::Screen;

const WIDTH: u32 = 656;
const LINE: f32 = 21.0;
const REST: Duration = Duration::from_millis(600);
const TIMETABLE: &[u8] = include_bytes!("../../../../designs/pictures/timetable-page-after.png");

type Agent = Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>;
type OnPress = Arc<dyn Fn(Press) + Send + Sync>;

#[derive(Clone)]
struct Draft {
  text: Signal<String>,
  taken: Signal<u64>,
  pictures: Signal<Vec<Attached>>,
  sees_none: Signal<bool>,
  state: Signal<State>,
  works: Signal<bool>,
  delivery: simpleharness_ui::message_box::Delivery,
  suggestion: Signal<Option<Arc<str>>>,
  edits: Signal<Option<Edits>>,
  focus: Signal<u64>,
  names: Signal<Option<Names>>,
  agent: (String, String),
  pressed: Arc<Mutex<Vec<Press>>>,
}

impl Draft {
  fn new(text: &str, pictures: usize) -> Self {
    let draft = Self {
      text: Signal::new(text.to_owned()),
      taken: Signal::new(0),
      pictures: Signal::new(Vec::new()),
      sees_none: Signal::new(false),
      state: Signal::new(State::Ready),
      works: Signal::new(false),
      delivery: Default::default(),
      suggestion: Signal::new(None),
      edits: Signal::new(None),
      focus: Signal::new(0),
      names: Signal::new(None),
      agent: ("Codex".to_owned(), "GPT-6.3-Astra Medium".to_owned()),
      pressed: Arc::default(),
    };
    draft.attach(pictures);
    draft
  }

  fn attach(&self, more: usize) {
    for _ in 0..more {
      let id: Arc<str> = format!("picture-{}", self.pictures.with_untracked(Vec::len)).into();
      let on_remove = {
        let (pictures, id) = (self.pictures.clone(), id.clone());
        Arc::new(move || pictures.update(|pictures| pictures.retain(|picture| picture.id != id)))
      };
      let picture = Attached {
        id,
        image: Image {
          media_type: "image/png".to_owned(),
          bytes: TIMETABLE.into(),
        },
        label: "timetable.png".to_owned(),
        is_refused: false,
        is_being_prepared: false,
        on_open: Arc::new(|| {}),
        on_remove,
      };
      self.pictures.update(|pictures| pictures.push(picture));
    }
  }

  fn taken(&self) -> Vec<Press> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }

  fn written(&self) -> String {
    self.text.get_untracked()
  }

  fn agent(&self) -> Agent {
    let (agent, model) = self.agent.clone();
    Arc::new(move |ctx| {
      agent_picker(&agent, &model, false)
        .id("agent")
        .on_click(|_| {})
        .mount(ctx)
    })
  }

  fn on_press(&self) -> OnPress {
    let pressed = self.pressed.clone();
    Arc::new(move |press| pressed.lock().unwrap().push(press))
  }

  fn message(&self, text: Signal<String>, agent: &Agent, on_press: &OnPress) -> MessageBox {
    MessageBox {
      id: "message".into(),
      text,
      hint: "Ask for a follow-up".to_owned(),
      suggestion: self.suggestion.get(),
      edits: self.edits.get(),
      pictures: self.pictures.get().into(),
      sees_no_pictures: self.sees_none.get(),
      state: self.state.get(),
      delivery: self.delivery.clone(),
      agent_works: self.works.get(),
      focus: self.focus.clone(),
      caret: Signal::new(None),
      names_files: true,
      names: self.names.clone(),
      agent: agent.clone(),
      on_press: on_press.clone(),
    }
  }

  fn shown(&self, size: (u32, u32)) -> Screen {
    let (own, agent, on_press) = (self.clone(), self.agent(), self.on_press());
    let same = SameBox::new(self.taken.clone());
    let mut screen = Screen::of(size, move |ctx| {
      ctx.provide(same.clone());
      own.message(own.text.clone(), &agent, &on_press).into()
    });
    screen.settle();
    screen
  }

  fn screen(&self) -> Screen {
    self.shown((WIDTH, 700))
  }
}

fn pixels() -> ClipboardImage {
  ClipboardImage::from_rgba(2, 1, vec![255; 8]).unwrap()
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  screen.text(id).replace(is_symbol, "").trim().to_owned()
}

#[track_caller]
fn about(is: f32, drawn: f32, what: &str) {
  assert!((is - drawn).abs() <= 1.0, "{what} is {is} and drawn {drawn}");
}

#[test]
fn message_box_is_as_large_as_drawn() {
  let _alone = alone();
  for (pictures, height) in [(0, 77.0), (1, 145.0), (11, 209.0)] {
    let mut screen = Draft::new("", pictures).screen();
    about(screen.bounds("message").height, height, "the box");
    let send = screen.bounds("message-send");
    assert_eq!((send.width, send.height), (28.0, 28.0));
    about(send.x + send.width, WIDTH as f32 - 8.0, "the end of the button");
    about(send.y + send.height, height - 8.0, "the bottom of the button");
    let agent = screen.bounds("agent");
    about(agent.x + agent.width, send.x - 8.0, "the end of the agent");
    about(screen.bounds("message-text").x, 12.0, "the text");
    let plus = screen.bounds("message-attach");
    about(plus.center().0, 12.0 + 8.0, "the plus");
    if pictures > 0 {
      let first = screen.bounds("picture-0");
      assert_eq!((first.x, first.y), (12.0, 12.0));
    }
  }
  let mut screen = Draft::new("", 11).screen();
  let (tenth, last) = (screen.bounds("picture-9"), screen.bounds("picture-10"));
  assert_eq!((tenth.x, tenth.y), (12.0 + 9.0 * 64.0, 12.0));
  assert_eq!((last.x, last.y), (12.0, 12.0 + 64.0));
}

#[test]
fn message_box_that_edits_a_message_says_so_as_drawn() {
  let _alone = alone();
  for (pictures, height) in [(0, 105.0), (1, 173.0)] {
    let draft = Draft::new("Run all tests.", pictures);
    let mut screen = draft.shown((760, 700));
    let before = screen.bounds("message").height;
    draft.edits.set(Some(Edits::Earlier));
    screen.settle();
    about(before + 28.0, height, "a box that has a line more");
    about(screen.bounds("message").height, height, "the box");
    let pencil = symbols(&mut screen, "message-editing");
    assert_eq!(
      (pencil[0].left, pencil[0].size, pencil[0].color),
      (12.0, 14.0, Shade::Soft.value(Theme::Dark))
    );
    let cross = screen.bounds("message-stop-editing");
    about(cross.center().0, 760.0 - 12.0 - 7.0, "the cross");
    about(cross.center().1, 12.0 + 8.0, "the cross from above");
    let below = match pictures {
      0 => screen.bounds("message-text").y + 2.0,
      _ => screen.bounds("picture-0").y,
    };
    about(below, 12.0 + 16.0 + 12.0, "what stands below the line");
  }
  let draft = Draft::new("Run all tests.", 0);
  draft.edits.set(Some(Edits::Earlier));
  let mut screen = draft.shown((320, 700));
  assert!(screen.sticks_out_of("message").is_empty());
  assert!(screen.bounds("message").height > 120.0, "the line wraps");
}

#[test]
fn message_box_ends_editing_with_esc_and_the_cross() {
  let draft = Draft::new("Run all tests.", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.key("Escape");
  assert_eq!(draft.taken(), [], "there is nothing to end");
  draft.edits.set(Some(Edits::Earlier));
  screen.settle();
  screen.click("message-text");
  screen.key("Escape");
  assert_eq!(draft.taken(), [Press::StopsEditing]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.click("agent");
  screen.hold("Escape", 5);
  assert_eq!(
    draft.taken(),
    [Press::StopsEditing],
    "from anywhere in the box, and once"
  );
  assert_eq!(screen.label("message-stop-editing"), "Stop editing");
  screen.click("message-stop-editing");
  assert_eq!(draft.taken(), [Press::StopsEditing]);

  screen.click("message-text");
  screen.compose(ImeEvent::Preedit {
    text: "にほん".to_owned(),
    cursor: Some((9, 9)),
  });
  screen.key("Escape");
  assert_eq!(draft.taken(), [], "it ends the word");
  screen.compose(ImeEvent::Commit("日本".to_owned()));

  draft.state.set(State::OnItsWay);
  screen.settle();
  screen.key("Escape");
  screen.click("message-stop-editing");
  assert_eq!(draft.taken(), [], "it is on its way");
}

#[test]
fn message_box_grows_with_its_text_and_then_scrolls() {
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  let one = screen.bounds("message").height;
  for more in 1..10 {
    screen.key("Shift+Enter");
    about(
      screen.bounds("message").height,
      one + more as f32 * LINE,
      "the box with more lines",
    );
  }
  let most = screen.bounds("message").height;
  screen.key("Shift+Enter");
  screen.write("the last line");
  assert_eq!(screen.bounds("message").height, most);
  assert!(draft.written().ends_with("\n\nthe last line"));
  draft.text.set(String::new());
  screen.settle();
  assert_eq!(screen.bounds("message").height, one);
}

#[test]
fn message_box_gives_way_where_there_is_less_room() {
  let _alone = alone();
  let draft = Draft::new(&"One more line\n".repeat(12), 40);
  let mut screen = draft.shown((WIDTH, 300));
  let whole = screen.bounds("message").height;
  assert!(whole <= 300.0, "{whole}");
  let send = screen.bounds("message-send");
  assert!(send.y + send.height <= 300.0, "{send:?}");
  assert!(screen.bounds("message-text").height >= LINE);
}

#[test]
fn message_box_takes_a_press_on_its_ground() {
  let mut screen = Draft::new("", 0).screen();
  assert_eq!(screen.focus(), None);
  let (plus, agent) = (screen.bounds("message-attach"), screen.bounds("agent"));
  let between = (plus.x + plus.width + agent.x) / 2.0;
  screen.click_at(between, agent.center().1, MouseButton::Left, 1);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.click("agent");
  assert_eq!(screen.focus().as_deref(), Some("agent"));
  screen.click_at(3.0, 40.0, MouseButton::Left, 1);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn message_box_shows_the_cursor_of_a_text_only_where_one_writes() {
  let _alone = alone();
  let draft = Draft::new("", 2);
  let mut screen = draft.screen();
  let (whole, text) = (screen.bounds("message"), screen.bounds("message-text"));
  let (plus, agent, send) = (
    screen.bounds("message-attach"),
    screen.bounds("agent"),
    screen.bounds("message-send"),
  );
  let (first, second) = (screen.bounds("picture-0"), screen.bounds("picture-1"));
  let middle = whole.center().0;
  let line = agent.center().1;
  for (x, y, cursor, place) in [
    (text.x + 2.0, text.center().1, CursorIcon::Text, "the words"),
    (whole.x + 3.0, text.center().1, CursorIcon::Text, "the room before them"),
    (middle, text.y - 2.0, CursorIcon::Text, "the room above them"),
    (middle, plus.y - 1.0, CursorIcon::Text, "the room below them"),
    (
      (plus.x + plus.width + agent.x) / 2.0,
      line,
      CursorIcon::Default,
      "between the controls",
    ),
    (
      (agent.x + agent.width + send.x) / 2.0,
      line,
      CursorIcon::Default,
      "before the last control",
    ),
    (
      middle,
      whole.y + whole.height - 2.0,
      CursorIcon::Default,
      "below the controls",
    ),
    (
      (first.x + first.width + second.x) / 2.0,
      first.center().1,
      CursorIcon::Default,
      "between the pictures",
    ),
    (plus.center().0, line, CursorIcon::Pointer, "the plus"),
    (agent.center().0, line, CursorIcon::Pointer, "who answers"),
    (send.center().0, line, CursorIcon::Pointer, "what sends"),
    (first.center().0, first.center().1, CursorIcon::Pointer, "a picture"),
  ] {
    screen.hover_at(x, y);
    assert_eq!(screen.cursor(), cursor, "{place}");
  }

  draft.pictures.set(Vec::new());
  screen.settle();
  screen.hover("message-send");
  assert_eq!(screen.cursor(), CursorIcon::Default, "there is nothing to send");
}

#[test]
fn message_box_takes_the_focus_when_it_is_asked_for() {
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  assert_eq!(screen.focus(), None);
  let renders = screen.renders(|_| draft.focus.set(1));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert!(renders.keys().all(|name| *name == "Asked"), "{renders:?}");

  screen.click("agent");
  draft.works.set(true);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("agent"), "nobody has asked again");

  let asked_before = Draft::new("", 0);
  asked_before.focus.set(7);
  assert_eq!(asked_before.screen().focus().as_deref(), Some("message-text"));
}

#[test]
fn message_box_has_an_empty_last_line_for_the_keys_and_the_pointer() {
  let _alone = alone();
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.write("Look here");
  screen.key("Shift+Enter");
  screen.key("ArrowUp");
  screen.write("! ");
  assert_eq!(draft.written(), "! Look here\n", "from the beginning of the last line");
  let text = screen.bounds("message-text");
  let last_line = text.y + text.height - LINE / 2.0;
  screen.click_at(text.center().0, last_line, MouseButton::Left, 1);
  screen.write("Now");
  assert_eq!(draft.written(), "! Look here\nNow");
}

#[test]
fn message_box_sends_with_enter() {
  let _alone = alone();
  let mut draft = Draft::new("", 0);
  draft.delivery.card_has_enter = true;
  let mut screen = draft.screen();
  let page = Arc::new(Mutex::new(0));
  let _listens = screen.keys.listen("Ctrl+Enter", {
    let page = page.clone();
    move || {
      *page.lock().unwrap() += 1;
      true
    }
  });
  screen.click("message-text");
  screen.key("Enter");
  screen.write("  ");
  screen.key("Enter");
  assert_eq!((draft.taken(), draft.written()), (vec![], "  ".to_owned()));

  screen.write("Fix it");
  for other in ["Ctrl+Enter", "Alt+Enter", "Ctrl+Shift+Enter"] {
    screen.key(other);
    assert_eq!(
      (draft.taken(), draft.written()),
      (vec![], "  Fix it".to_owned()),
      "{other}"
    );
  }
  assert_eq!(*page.lock().unwrap(), 1);
  screen.key("Shift+Enter");
  assert_eq!((draft.taken(), draft.written()), (vec![], "  Fix it\n".to_owned()));

  screen.key("Enter");
  assert_eq!(
    (draft.taken(), draft.written()),
    (vec![Press::Send], "  Fix it\n".to_owned())
  );
  screen.hold("Enter", 5);
  assert_eq!(draft.taken(), [Press::Send], "a held one sends once");

  let held = Draft::new("Written before", 0);
  let mut screen = held.screen();
  let _opens = screen.keys.listen("Enter", {
    let focus = held.focus.clone();
    move || {
      focus.set(1);
      true
    }
  });
  screen.hold("Enter", 5);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert_eq!(held.taken(), [], "it was pressed for something else");
  assert_eq!(held.written(), "Written before");
  screen.key("Enter");
  assert_eq!(held.taken(), [Press::Send]);

  let picture = Draft::new("", 1);
  let mut screen = picture.screen();
  screen.click("message-text");
  screen.key("Enter");
  assert_eq!(picture.taken(), [Press::Send], "a picture needs no words");
}

#[test]
fn message_box_leaves_the_enter_that_ends_a_word_alone() {
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.write("17:20 ");
  screen.compose(ImeEvent::Preedit {
    text: "にほん".to_owned(),
    cursor: Some((9, 9)),
  });
  screen.key("Enter");
  assert_eq!((draft.taken(), draft.written()), (vec![], "17:20 ".to_owned()));
  screen.compose(ImeEvent::Commit("日本".to_owned()));
  assert_eq!((draft.taken(), draft.written()), (vec![], "17:20 日本".to_owned()));
  screen.key("Enter");
  assert_eq!(
    (draft.taken(), draft.written()),
    (vec![Press::Send], "17:20 日本".to_owned())
  );
}

#[test]
fn message_box_has_nothing_to_send_when_it_is_empty() {
  let draft = Draft::new(" \n ", 0);
  let mut screen = draft.screen();
  screen.click("message-send");
  assert_eq!(draft.taken(), []);
  draft.text.set("Fix it".to_owned());
  screen.settle();
  screen.click("message-send");
  assert_eq!(draft.taken(), [Press::Send]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  draft.state.set(State::CannotSend);
  screen.settle();
  screen.click("message-send");
  screen.key("Enter");
  screen.write("!");
  assert_eq!(
    (draft.taken(), draft.written()),
    (vec![], "Fix it!".to_owned()),
    "nobody would take it"
  );
  screen.click("message-attach");
  assert_eq!(draft.taken(), []);
  screen.click("message-text");
  screen.paste(ClipboardContent::image(pixels()));
  assert_eq!(draft.taken(), [Press::Pasted(pixels())]);
}

#[test]
fn message_box_takes_pictures_before_it_is_known_who_answers() {
  let draft = Draft::new("Fix it", 0);
  draft.state.set(State::NotYet);
  let mut screen = draft.screen();
  screen.click("message-send");
  screen.click("message-text");
  screen.key("Enter");
  assert_eq!((draft.taken(), draft.written()), (vec![], "Fix it".to_owned()));
  screen.click("message-attach");
  assert_eq!(draft.taken(), [Press::Attach]);
}

#[test]
fn message_box_offers_to_add_an_account() {
  let pressed: Arc<Mutex<usize>> = Arc::default();
  for theme in [Theme::Dark, Theme::Light] {
    let own = pressed.clone();
    let mut screen = Screen::in_theme(theme, (WIDTH, 100), move |ctx| {
      let both = [("add", false), ("add-needed", true)].map(|(id, is_needed)| {
        let own = own.clone();
        let add = add_account(ctx, is_needed).id(id);
        add.on_click(move |_| *own.lock().unwrap() += 1).mount(ctx)
      });
      Column::new().with_children(both).into()
    });
    screen.hold_still();
    let mut paper = Paper(screen);
    for (id, shade) in [("add", Shade::Soft), ("add-needed", Shade::Attention)] {
      assert_eq!(says(&paper.0, id), "Add an account");
      assert_eq!(paper.ink(id), rgb(shade, theme), "{id}");
      paper.click(id);
      assert_eq!(std::mem::take(&mut *pressed.lock().unwrap()), 1);
    }
  }
}

#[test]
fn message_box_says_that_an_account_is_needed_instead_of_sending() {
  let draft = Draft::new("", 0);
  draft.state.set(State::NoAccount);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.key("Enter");
  assert_eq!(draft.taken(), [], "there is nothing to send");
  screen.write("Fix it");
  screen.hold("Enter", 5);
  assert_eq!(
    (draft.taken(), draft.written()),
    (vec![Press::SendWithoutAccount], "Fix it".to_owned())
  );
  screen.click("message-send");
  assert_eq!(draft.taken(), []);
  screen.hover("message-send");
  screen.wait(REST);
  assert!(screen.shows("Add an account first") && !screen.shows("Send"));
  assert_eq!(screen.label("message-send"), "Send");
}

#[test]
fn message_box_goes_on_in_the_text_when_the_clock_goes() {
  for how in ["it is empty", "another draft", "an earlier message", "dimmed"] {
    for is_open in [false, true].into_iter().filter(|is_open| how != "dimmed" || !is_open) {
      let draft = Draft::new("Look at the log.", 0);
      let texts = [draft.text.clone(), Signal::new("Of the other".to_owned())];
      let (shown, is_there) = (Signal::new(0), Signal::new(true));
      let mut screen = {
        let (own, shown, is_there) = (draft.clone(), shown.clone(), is_there.clone());
        let (agent, on_press) = (own.agent(), own.on_press());
        Screen::of((WIDTH, 700), move |_| {
          let message = own.message(texts[shown.get()].clone(), &agent, &on_press);
          Column::new()
            .with_children(is_there.get().then(|| Element::from(message)))
            .into()
        })
      };
      screen.settle();
      screen.click("message-text");
      while screen.focus().as_deref() != Some("message-later") {
        screen.key("Tab");
      }
      if is_open {
        screen.key("Enter");
        screen.awaits_id("message-later-menu");
      }
      match how {
        "it is empty" => draft.text.set(String::new()),
        "another draft" => shown.set(1),
        "an earlier message" => draft.edits.set(Some(Edits::Earlier)),
        _ => draft.state.set(State::OnItsWay),
      }
      screen.settle();
      assert!(!screen.is_there("message-later-menu"), "{how}, {is_open}");
      assert_eq!(screen.focus().as_deref(), Some("message-text"), "{how}, {is_open}");
    }
  }
}

#[test]
fn message_box_goes_on_in_the_text_when_the_clock_was_dimmed_under_its_menu() {
  for by_key in [false, true] {
    for is_at_another in [false, true] {
      let draft = Draft::new("Look at the log.", 0);
      let mut screen = draft.screen();
      let presses = |screen: &mut Screen, id: &str| {
        while by_key && screen.focus().as_deref() != Some(id) {
          screen.key("Down");
        }
        match by_key {
          true => screen.key("Enter"),
          false => screen.click(id),
        }
        screen.settle();
      };
      screen.click("message-text");
      while by_key && screen.focus().as_deref() != Some("message-later") {
        screen.key("Tab");
      }
      presses(&mut screen, "message-later");
      if is_at_another {
        presses(&mut screen, "message-later-another");
      }
      draft.state.set(State::CannotSend);
      screen.settle();
      assert!(screen.is_there("message-later-menu"));
      screen.key("Esc");
      screen.settle();
      let how = format!("by a key: {by_key}, at another time: {is_at_another}");
      assert!(!screen.is_there("message-later-menu"), "{how}");
      assert_eq!(screen.focus().as_deref(), Some("message-text"), "{how}");
    }
  }
}

#[test]
fn message_box_has_stop_alone_until_something_is_in_it() {
  let _alone = alone();
  let draft = Draft::new("", 0);
  draft.works.set(true);
  let mut screen = draft.screen();
  let place = screen.bounds("message-stop");
  assert_eq!((place.width, place.height), (28.0, 28.0));
  assert_eq!(place.x + place.width, WIDTH as f32 - 8.0);
  assert!(!screen.is_there("message-send"));
  screen.click("message-text");
  screen.key("Enter");
  screen.click("message-stop");
  assert_eq!(draft.taken(), [Press::Stop]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  screen.write("Then the tests");
  let (send, stop) = (screen.bounds("message-send"), screen.bounds("message-stop"));
  assert_eq!((send.x, send.y), (place.x, place.y));
  assert_eq!((stop.x + stop.width, stop.y), (send.x - 8.0, send.y));
  let agent = screen.bounds("agent");
  about(agent.x + agent.width, stop.x - 8.0, "the end of the agent");
  screen.key("Enter");
  screen.click("message-stop");
  assert_eq!(draft.taken(), [Press::Send, Press::Stop]);
  assert_eq!(draft.written(), "Then the tests");
  screen.wait(Duration::from_secs(1));
  screen.click("message-send");
  assert_eq!(draft.taken(), [Press::Send]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  draft.text.set(" ".to_owned());
  screen.settle();
  assert!(!screen.is_there("message-send"), "blanks are nothing to send");
  draft.attach(1);
  screen.settle();
  assert!(screen.is_there("message-send") && screen.is_there("message-stop"));
}

#[test]
fn message_box_can_send_with_the_first_letter_while_the_agent_works() {
  let draft = Draft::new("", 0);
  draft.works.set(true);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.write("T");
  screen.click("message-send");
  assert_eq!(draft.taken(), [Press::Send]);
}

#[test]
fn message_box_can_stop_the_agent_while_it_cannot_send() {
  for state in [State::CannotSend, State::NotYet, State::OnItsWay] {
    let draft = Draft::new("Then the tests", 0);
    draft.works.set(true);
    draft.state.set(state);
    let mut screen = draft.screen();
    screen.click("message-send");
    screen.click("message-text");
    screen.key("Enter");
    assert_eq!(draft.taken(), [], "{state:?}");
    assert!(!screen.is_there("message-take-back"));
    screen.click("message-stop");
    assert_eq!(draft.taken(), [Press::Stop], "{state:?}");
  }
}

type Turns = fn(&Draft, bool);

fn works_with_an_empty_box(draft: &Draft, is: bool) {
  draft.works.set(is);
  draft.text.set(if is { "" } else { "Then the tests" }.to_owned());
}

fn is_on_its_way(draft: &Draft, is: bool) {
  draft.state.set(if is { State::OnItsWay } else { State::Ready });
}

const SQUARES: [(Turns, &str, Press); 2] = [
  (works_with_an_empty_box, "message-stop", Press::Stop),
  (is_on_its_way, "message-take-back", Press::TakeBack),
];

#[test]
fn message_box_sends_nothing_with_a_second_press_on_stop() {
  for (turns, square, press) in SQUARES {
    let draft = Draft::new("Then the tests", 0);
    let mut screen = draft.screen();
    turns(&draft, true);
    screen.settle();
    screen.click(square);
    turns(&draft, false);
    screen.settle();
    screen.click("message-send");
    screen.wait(Duration::from_millis(900));
    screen.click("message-send");
    assert_eq!(draft.taken(), [press]);
    screen.key("Enter");
    assert_eq!(draft.taken(), [Press::Send], "with Enter in the box, after {square}");
    screen.wait(Duration::from_millis(100));
    screen.click("message-send");
    assert_eq!(draft.taken(), [Press::Send], "a second after {square}");
  }
}

#[test]
fn message_box_hears_a_press_on_send_as_soon_as_it_looks_so() {
  const JUST_BEFORE: Duration = Duration::from_millis(10);
  let is_dimmed = |screen: &Screen| screen.drawn().layers.iter().any(|layer| layer.opacity < 1.0);
  for (is_stopped, rests) in [(true, Duration::from_secs(1)), (false, DOUBLE)] {
    let draft = Draft::new("Then the tests", 0);
    let mut screen = draft.screen();
    screen.hold_still();
    works_with_an_empty_box(&draft, true);
    screen.settle();
    if is_stopped {
      screen.click("message-stop");
      assert_eq!(draft.taken(), [Press::Stop]);
    }
    works_with_an_empty_box(&draft, false);
    screen.settle();
    screen.wait(rests - JUST_BEFORE);
    assert!(is_dimmed(&screen), "{rests:?}");
    screen.click("message-send");
    assert_eq!(draft.taken(), [], "{rests:?}");
    screen.wait(JUST_BEFORE);
    screen.click("message-send");
    assert_eq!(draft.taken(), [Press::Send], "{rests:?}");
    screen.rest();
    assert!(!is_dimmed(&screen), "{rests:?}");
  }
}

#[test]
fn message_box_keeps_the_focus_when_the_agent_ends_on_whose_stop_it_is() {
  let draft = Draft::new("Then the tests", 0);
  draft.works.set(true);
  let mut screen = draft.screen();
  let to_stop = |screen: &mut Screen| {
    screen.click("message-text");
    while screen.focus().as_deref() != Some("message-stop") {
      screen.key("Tab");
    }
  };
  to_stop(&mut screen);
  draft.works.set(false);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  draft.works.set(true);
  screen.settle();
  to_stop(&mut screen);
  for text in ["", "Then the tests", ""] {
    draft.text.set(text.to_owned());
    screen.settle();
    assert_eq!(
      screen.focus().as_deref(),
      Some("message-stop"),
      "it stands elsewhere now"
    );
  }
  screen.key("Enter");
  assert_eq!(draft.taken(), [Press::Stop]);
  draft.works.set(false);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn message_box_stops_nothing_with_a_second_press_on_send() {
  for (turns, square, press) in SQUARES {
    let draft = Draft::new("Then the tests", 0);
    let mut screen = draft.screen();
    screen.click("message-send");
    turns(&draft, true);
    screen.settle();
    screen.click(square);
    assert_eq!(draft.taken(), [Press::Send]);
    screen.wait(DOUBLE);
    screen.click(square);
    assert_eq!(draft.taken(), [press]);
  }
}

#[test]
fn message_box_goes_through_the_messages_from_its_first_and_last_row() {
  let _alone = alone();
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.key("Up");
  screen.click("agent");
  screen.key("Up");
  assert_eq!(draft.taken(), [], "the caret is not in it");
  screen.click("message-text");
  for other in ["Shift+Up", "Ctrl+Up", "Alt+Up", "Shift+Down", "Ctrl+Down"] {
    screen.key(other);
    assert_eq!(draft.taken(), [], "{other}");
  }
  for works in [false, true] {
    draft.works.set(works);
    screen.settle();
    screen.hold("Up", 5);
    assert_eq!(draft.taken(), [Press::GoesBack(0)], "a held one does it once");
    screen.key("Down");
    assert_eq!(draft.taken(), [Press::GoesForward(0)]);
  }

  screen.write(&"night bus ".repeat(12));
  screen.key("Shift+Enter");
  screen.write("last");
  screen.key("Up");
  assert_eq!(draft.taken(), [], "it goes one line up");
  screen.key("Down");
  assert_eq!(draft.taken(), []);
  screen.key("Down");
  assert!(matches!(draft.taken()[..], [Press::GoesForward(_)]));
  let mut ups = 0;
  while draft.taken().is_empty() {
    ups += 1;
    assert!(ups < 6, "it never comes to the first row");
    screen.key("Up");
  }
  assert_eq!(ups, 3, "two rows of the first line and one of the last");
  screen.key("Ctrl+A");
  screen.key("Up");
  assert_eq!(draft.taken(), [], "something is selected");
}

#[test]
fn message_box_puts_the_caret_where_it_is_told_in_another_draft() {
  let _alone = alone();
  for (caret, expected) in [(Some(0), "x1\n2"), (Some(1), "1x\n2"), (None, "1\n2x")] {
    let (draft, agent) = (Draft::new("before", 0), Draft::new("", 0).agent());
    let on_press = draft.on_press();
    let (other, shown) = (Signal::new("1\n2".to_owned()), Signal::new(false));
    let caret_goes_to = Signal::new(None);
    let mut screen = {
      let (own, other, shown, caret) = (draft.clone(), other.clone(), shown.clone(), caret_goes_to.clone());
      Screen::of((WIDTH, 700), move |_| {
        let text = if shown.get() { other.clone() } else { own.text.clone() };
        let message = MessageBox {
          caret: caret.clone(),
          ..own.message(text, &agent, &on_press)
        };
        message.into()
      })
    };
    screen.settle();
    screen.click("message-text");
    caret_goes_to.set(caret);
    shown.set(true);
    screen.settle();
    screen.write("x");
    assert_eq!(other.get_untracked(), expected);
    assert_eq!(caret_goes_to.get_untracked(), None);
  }
}

#[test]
fn message_box_takes_a_waiting_message_back_with_its_button_and_with_nothing_in_it() {
  let _alone = alone();
  let draft = Draft::new("Run all tests.", 0);
  let mut screen = draft.screen();
  for (edits, is_there) in [
    (None, false),
    (Some(Edits::Earlier), false),
    (Some(Edits::Sent), false),
    (Some(Edits::Waiting), true),
  ] {
    draft.edits.set(edits.clone());
    screen.settle();
    assert_eq!(screen.is_there("message-does-not-send"), is_there, "{edits:?}");
  }
  assert_eq!(screen.label("message-does-not-send"), "Don’t send");
  let (button, cross) = (
    screen.bounds("message-does-not-send"),
    screen.bounds("message-stop-editing"),
  );
  assert!(button.x + button.width <= cross.x);
  about(button.center().1, cross.center().1, "the middle of the button");
  screen.click("message-does-not-send");
  assert_eq!(draft.taken(), [Press::DoesNotSend]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  draft.text.set("  ".to_owned());
  for works in [false, true] {
    draft.works.set(works);
    screen.settle();
    for key in ["Enter", "Ctrl+Enter"] {
      screen.key(key);
      assert_eq!(draft.taken(), [Press::DoesNotSend], "{key}");
    }
    screen.wait(DOUBLE);
    assert_eq!(screen.label("message-send"), "Don’t send");
    screen.click("message-send");
    assert_eq!(draft.taken(), [Press::DoesNotSend]);
  }
  draft.attach(1);
  screen.settle();
  screen.click("message-text");
  screen.key("Enter");
  assert_eq!(draft.taken(), [Press::Send], "a picture is something as well");

  let draft = Draft::new("Run all tests.", 0);
  draft.edits.set(Some(Edits::Waiting));
  let mut screen = draft.shown((320, 700));
  assert!(screen.sticks_out_of("message").is_empty());
}

#[test]
fn message_box_with_a_copy_says_that_it_goes_again() {
  let draft = Draft::new("Run all tests.", 0);
  draft.edits.set(Some(Edits::Sent));
  let mut screen = draft.screen();
  assert_eq!(
    says(&screen, "message-editing"),
    "Sent before. Enter sends it again as a new message."
  );
  assert_eq!(
    screen.label("message-stop-editing"),
    "Back to what you were writing, Esc"
  );
  screen.click("message-text");
  screen.key("Enter");
  screen.key("Escape");
  assert_eq!(draft.taken(), [Press::Send, Press::StopsEditing]);
}

#[test]
fn message_box_that_changes_a_waiting_message_says_that_it_is_not_sent_yet() {
  let draft = Draft::new("Run all tests.", 0);
  draft.edits.set(Some(Edits::Waiting));
  draft.works.set(true);
  let mut screen = draft.screen();
  let banner = says(&screen, "message-editing");
  assert!(banner.starts_with("Changing a message that waits. It isn’t sent until you are done."));
  assert_eq!(screen.label("message-stop-editing"), "Leave it as it was, Esc");
  screen.click("message-stop-editing");
  screen.click("message-text");
  screen.key("Escape");
  screen.key("Enter");
  assert_eq!(draft.taken(), [Press::StopsEditing, Press::StopsEditing, Press::Send]);
}

#[test]
fn message_box_only_lets_one_write_while_the_message_is_on_its_way() {
  let _alone = alone();
  let draft = Draft::new("Where does it get lost?", 2);
  let mut screen = draft.screen();
  screen.click("message-text");
  draft.state.set(State::OnItsWay);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert_eq!(says(&screen, "message-note"), "Preparing 2 pictures");
  assert_eq!(screen.ids("picture-"), ["picture-0", "picture-1"], "no cross is there");
  screen.key("Ctrl+End");
  screen.write(" x");
  screen.key("Enter");
  screen.key("Shift+Enter");
  screen.paste(ClipboardContent::text("More"));
  screen.paste(ClipboardContent::image(pixels()));
  screen.click("message-attach");
  screen.click("picture-0");
  screen.drop_files("message", [PathBuf::from("map.png")]);
  assert_eq!(
    (draft.taken(), draft.written()),
    (vec![], "Where does it get lost? x\nMore".to_owned())
  );
  draft.works.set(true);
  screen.settle();
  assert!(
    !screen.is_there("message-send"),
    "the agent has it, and it is still in the box"
  );
  screen.click("message-take-back");
  assert_eq!(draft.taken(), [Press::TakeBack]);

  draft.pictures.set(Vec::new());
  screen.settle();
  assert!(!screen.is_there("message-note"));
}

#[test]
fn message_box_holds_the_place_of_a_picture_that_is_still_being_read() {
  let _alone = alone();
  let draft = Draft::new("", 1);
  draft
    .pictures
    .update(|pictures| pictures[0].image.bytes = Arc::default());
  let mut screen = draft.screen();
  let is_broken = |screen: &mut Screen| {
    let says = screen.said("picture-0", "a11y_description");
    says.is_some_and(|says| says.contains("can’t be shown"))
  };
  assert!(is_broken(&mut screen), "it could not be read");

  draft.pictures.update(|pictures| pictures[0].is_being_prepared = true);
  screen.settle();
  assert!(!is_broken(&mut screen));
  assert_eq!(screen.ids("picture-"), ["picture-0"]);
  let place = screen.bounds("picture-0");
  assert_eq!((place.width, place.height), (56.0, 56.0));
  screen.click("message-text");
  screen.key("Enter");
  assert_eq!(
    draft.taken(),
    [Press::Send],
    "whoever is told of it can wait for the picture"
  );
}

#[test]
fn message_box_scrolls_its_pictures_after_three_rows() {
  let _alone = alone();
  let draft = Draft::new("", 30);
  let mut screen = draft.screen();
  let three = 3.0 * 56.0 + 2.0 * 8.0;
  assert_eq!(screen.bounds("message-pictures").height, three);
  assert!(screen.in_view("picture-0"));
  draft.attach(1);
  screen.settle();
  assert_eq!(screen.bounds("message-pictures").height, three);
  assert!(screen.in_view("picture-30"), "what has just come is seen");
  assert!(!screen.in_view("picture-0"));
}

#[test]
fn message_box_scrolls_its_pictures_with_the_wheel_held_down() {
  let draft = Draft::new("Compare them", 60);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.drag_wheel("message-pictures", (0.0, 60.0));
  assert!(!screen.in_view("picture-0"));
  screen.drag_wheel("message-pictures", (0.0, -200.0));
  assert!(screen.in_view("picture-0"));
  assert_eq!(draft.taken(), []);
  assert_eq!(draft.pictures.with_untracked(Vec::len), 60);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn message_box_says_what_is_to_be_attached() {
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-attach");
  assert_eq!(draft.taken(), [Press::Attach]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  screen.paste(ClipboardContent::image(pixels()));
  assert_eq!(draft.taken(), [Press::Pasted(pixels())]);
  let files = [PathBuf::from("C:/maps/map.png"), PathBuf::from("C:/maps/timetable.pdf")];
  screen.paste(ClipboardContent::files(files.clone()));
  assert_eq!(draft.taken(), [Press::Files(files.to_vec())]);
  screen.paste(ClipboardContent::text("Kvitsøy"));
  assert_eq!((draft.taken(), draft.written()), (vec![], "Kvitsøy".to_owned()));

  assert!(screen.drop_files("message", files.clone()));
  assert_eq!(draft.taken(), [Press::Files(files.to_vec())]);
}

struct Around(Drops);

impl Component for Around {
  type Props = MessageBox;

  fn create(ctx: &mut Ctx) -> Self {
    let drops = Drops::default();
    ctx.provide(drops.clone());
    Self(drops)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let message = ctx.props::<MessageBox>().clone();
    let above = Row::new().height(300.0).id("above");
    self.0.on(Column::new()).child(above).child(Element::from(message))
  }
}

#[track_caller]
fn edge(screen: &mut Screen) -> Color {
  let place = screen.bounds("message");
  let is_there = |quad: &&Quad| (quad.x, quad.y, quad.width) == (place.x, place.y, place.width);
  let quads = screen.painted();
  let edge = quads
    .iter()
    .filter(is_there)
    .find_map(|quad| Some(quad.border?.top?.color));
  edge.expect("the box has an edge")
}

#[test]
fn message_box_takes_what_is_dropped_around_it() {
  let _alone = alone();
  let file = || [PathBuf::from("map.png")];
  let [line, focus] = [Shade::Line, Shade::Focus].map(|shade| shade.value(Theme::Dark));
  for has_around in [true, false] {
    let draft = Draft::new("", 0);
    let (own, agent, on_press) = (draft.clone(), draft.agent(), draft.on_press());
    let mut screen = Screen::of((WIDTH, 700), move |ctx| {
      let message = own.message(own.text.clone(), &agent, &on_press);
      match has_around {
        true => ctx.mount::<Around>(message),
        false => Column::new()
          .child(Row::new().height(300.0).id("above"))
          .child(Element::from(message))
          .into(),
      }
    });
    screen.settle();
    let (above, inside) = ((100.0, 100.0), screen.bounds("message").center());
    assert_eq!(edge(&mut screen), line);
    screen.drag_files_to(above, file());
    assert_eq!(edge(&mut screen), if has_around { focus } else { line });
    screen.drag_files_to(inside, file());
    assert_eq!(edge(&mut screen), focus);
    screen.drag_files_away();
    assert_eq!(edge(&mut screen), line);

    for (at, is_taken) in [(above, has_around), (inside, true)] {
      screen.drop_files_at(at, file());
      let expected: &[_] = if is_taken {
        &[Press::Files(file().to_vec())]
      } else {
        &[]
      };
      assert_eq!(draft.taken(), expected, "{at:?}, {has_around}");
      assert_eq!(edge(&mut screen), line);
    }

    screen.drag_files_to(inside, file());
    draft.state.set(State::OnItsWay);
    screen.settle();
    assert_eq!(edge(&mut screen), line, "it takes nothing now");
    screen.drop_files_at(inside, file());
    assert_eq!(draft.taken(), []);
    draft.state.set(State::Ready);
    screen.settle();
    assert_eq!(edge(&mut screen), line, "there are no files over it any more");
  }
}

#[test]
fn message_box_takes_the_words_of_what_was_copied_with_its_picture() {
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.paste(ClipboardContent::image(pixels()).with_text("17:20\t19:05"));
  assert_eq!((draft.taken(), draft.written()), (vec![], "17:20\t19:05".to_owned()));
}

#[test]
fn message_box_says_that_the_model_sees_no_pictures() {
  let _alone = alone();
  let draft = Draft::new("", 0);
  draft.sees_none.set(true);
  let mut screen = draft.screen();
  assert!(!screen.is_there("message-note"));
  draft.attach(1);
  screen.settle();
  assert_eq!(says(&screen, "message-note"), "This model can’t see pictures");
  draft.sees_none.set(false);
  screen.settle();
  assert!(!screen.is_there("message-note"));
}

#[test]
fn message_box_goes_on_in_the_text_when_a_picture_is_taken_away() {
  let _alone = alone();
  let draft = Draft::new("", 3);
  let mut screen = draft.screen();
  screen.click("picture-1-remove");
  screen.settle();
  assert_eq!(screen.ids("picture-").len(), 4);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("picture-2-remove"));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  for elsewhere in ["agent", "message-send", "message-attach"] {
    draft.attach(1);
    screen.settle();
    screen.click("agent");
    while screen.focus().as_deref() != Some(elsewhere) {
      screen.key("Tab");
    }
    draft.pictures.update(|pictures| drop(pictures.pop()));
    screen.settle();
    assert_eq!(
      screen.focus().as_deref(),
      Some(elsewhere),
      "whoever is elsewhere stays there"
    );
  }
}

#[test]
fn message_box_goes_on_while_pictures_come() {
  let _alone = alone();
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.write("Look here");
  screen.key("Home");
  for more in [1, 2, 20] {
    draft.attach(more);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("message-text"));
  }
  screen.write("! ");
  assert_eq!(draft.written(), "! Look here", "the caret is where it was");
  screen.key("Ctrl+Z");
  assert_eq!(draft.written(), "Look here");
}

#[test]
fn message_box_keeps_the_focus_and_the_draft_after_esc() {
  let _alone = alone();
  for (state, works) in [
    (State::Ready, false),
    (State::Ready, true),
    (State::OnItsWay, false),
    (State::OnItsWay, true),
  ] {
    let draft = Draft::new("", 1);
    draft.works.set(works);
    let mut screen = draft.screen();
    screen.click("message-text");
    screen.write("Look here");
    screen.key("Home");
    draft.state.set(state);
    screen.settle();
    for _ in 0..2 {
      screen.key("Esc");
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some("message-text"), "{state:?}");
    }
    assert_eq!((draft.written().as_str(), draft.taken()), ("Look here", vec![]));
    draft.state.set(State::Ready);
    screen.settle();
    screen.write("! ");
    assert_eq!(draft.written(), "! Look here", "the caret is where it was");
  }
}

#[test]
fn message_box_is_gone_through_with_tab() {
  let _alone = alone();
  let mut screen = Draft::new("Fix it", 1).screen();
  let mut passed = Vec::new();
  for _ in 0..7 {
    screen.key("Tab");
    passed.extend(screen.focus());
  }
  let expected = [
    "picture-0",
    "picture-0-remove",
    "message-text",
    "message-attach",
    "message-later",
    "agent",
    "message-send",
  ];
  assert_eq!(passed, expected);
}

#[test]
fn message_box_keeps_a_file_inside_an_address_as_part_of_the_address() {
  let _alone = alone();
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  let url = "https://example.org/(@src/a.rs)";
  screen.write(url);
  assert!(draft.taken().is_empty());
  screen.paste(ClipboardContent::text(" @src/b.rs"));
  screen.hold_still();
  assert_eq!(
    crate::coloured::painted_in(&screen, Shade::Link),
    url.len() + "@src/b.rs".len()
  );
  assert_eq!(draft.written(), format!("{url} @src/b.rs"));
}

#[test]
fn message_box_marks_only_addresses_without_rendering_while_typing() {
  let _alone = alone();
  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  let url = "https://example.org/a_(b)";
  let plain = format!("ftp://example.org https:// @src/a.rs ({url}), ");
  screen.paste(ClipboardContent::text(&plain));
  screen.picture("message-box-addresses");
  screen.hold_still();
  assert_eq!(
    crate::coloured::painted_in(&screen, Shade::Link),
    url.len() + "@src/a.rs".len()
  );
  screen.key("Ctrl+Z");
  assert_eq!(draft.written(), "");
  screen.key(REDO);
  assert_eq!(draft.written(), plain);
  screen.compose(ImeEvent::Commit("日本".to_owned()));
  assert_eq!(draft.written(), format!("{plain}日本"));
  let long = format!("{} https://example.org/", "x".repeat(20_000));
  screen.paste(ClipboardContent::text(&long));
  screen.settle();
  let renders = screen.renders(|screen| screen.write("тест"));
  assert!(renders.is_empty(), "{renders:?}");
  screen.key("Enter");
  assert_eq!(draft.taken(), [Press::Send]);
  assert_eq!(draft.written(), format!("{plain}日本{long}тест"));
}

#[test]
fn message_box_renders_nothing_else_while_one_writes() {
  let _alone = alone();
  let with_pictures = Draft::new("", 2);
  let mut screen = with_pictures.screen();
  screen.click("message-text");
  let first = screen.renders(|screen| screen.write("F"));
  assert!(first.is_empty(), "it could be sent before: {first:?}");

  let draft = Draft::new("", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  let first = screen.renders(|screen| screen.write("F"));
  assert_eq!(
    first.into_iter().collect::<Vec<_>>(),
    [
      ("Floats", 1),
      ("Go", 1),
      ("Later", 1),
      ("SendsLater", 1),
      ("TooltipHost", 1)
    ],
    "only the two buttons"
  );
  let next = screen.renders(|screen| screen.write("ix it and add a test"));
  assert!(next.is_empty(), "{next:?}");
  draft.works.set(true);
  screen.settle();
  let more = screen.renders(|screen| screen.write(", and then the next"));
  assert!(more.is_empty(), "{more:?}");
}

#[test]
fn message_box_forgets_the_draft_before() {
  let mut draft = Draft::new("Of the first chat", 0);
  draft.focus.set(1);
  let second = Signal::new(String::new());
  let texts = [draft.text.clone(), second.clone()];
  draft.text = Signal::new(String::new());
  let shown = Signal::new(0);
  let mut screen = {
    let (own, shown) = (draft.clone(), shown.clone());
    let agent = own.agent();
    let on_press = own.on_press();
    Screen::of((WIDTH, 300), move |_| {
      let text = texts[shown.get()].clone();
      own.message(text, &agent, &on_press).into()
    })
  };
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.write("! ");
  screen.click("agent");
  shown.set(1);
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("agent"),
    "nobody has asked for the focus again"
  );
  draft.focus.set(2);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.key("Ctrl+Z");
  assert_eq!(screen.value("message-text"), "");
  screen.click("message-send");
  assert_eq!(draft.taken(), []);
  screen.write("Of the second");
  assert_eq!(second.get_untracked(), "Of the second");
  screen.click("message-send");
  assert_eq!(draft.taken(), [Press::Send]);
}

#[test]
fn message_box_fits_where_there_is_little_room() {
  let _alone = alone();
  let mut draft = Draft::new(&"W".repeat(300), 40);
  draft.sees_none.set(true);
  let long = "Harbour".repeat(12);
  for (agent, model) in [
    ("Codex", "GPT-6.3-Astra Medium"),
    ("Codex", ""),
    (&*long, &*long),
    (&*long, ""),
  ] {
    draft.agent = (agent.to_owned(), model.to_owned());
    for width in [320, 400, WIDTH] {
      let mut screen = draft.shown((width, 700));
      for state in [State::Ready, State::OnItsWay] {
        draft.state.set(state);
        screen.settle();
        let out = screen.sticks_out_of("message");
        assert!(out.is_empty(), "{agent} {model} at {width}: {out:#?}");
        let (whole, note) = (screen.bounds("message"), screen.bounds("message-note"));
        assert!(note.width >= 14.0, "{note:?}");
        assert!(screen.bounds("agent").x >= note.x + note.width);
        assert_eq!(whole.width, width as f32);
      }
    }
  }
}

#[test]
fn message_box_says_whole_what_it_cuts() {
  let _alone = alone();
  let long = "Ollama on the workstation in the studio";
  for (agent, model, width, says) in [
    (
      long,
      "gpt-5",
      WIDTH,
      Some("Ollama on the workstation in the studio · gpt-5"),
    ),
    ("Codex", "gpt-5", WIDTH, None),
    (
      "Codex",
      long,
      320,
      Some("Codex · Ollama on the workstation in the studio"),
    ),
    (
      "Ollama in the studio",
      "qwen3-coder:30b",
      320,
      Some("Ollama in the studio · qwen3-coder:30b"),
    ),
  ] {
    let mut draft = Draft::new("", 0);
    draft.agent = (agent.to_owned(), model.to_owned());
    let mut screen = draft.shown((width, 300));
    let whole = format!("{agent} · {model}");
    assert!(!screen.shows(&whole), "{whole} is there without the pointer");
    screen.hover("agent");
    screen.wait(REST);
    assert_eq!(screen.shows(&whole).then_some(&*whole), says);
  }

  let draft = Draft::new("", 1);
  draft.sees_none.set(true);
  let note = "This model can’t see pictures";
  for (width, times) in [(320, 2), (WIDTH, 1)] {
    let mut screen = draft.shown((width, 300));
    screen.hover("message-note");
    screen.wait(REST);
    assert_eq!(screen.texts().matches(note).count(), times, "at {width}");
  }
}

#[test]
fn message_box_shows_the_agent_it_was_given() {
  let mut screen = Screen::of((400, 200), |ctx| {
    let picker =
      |id: &'static str, agent: &str, model: &str, ctx: &mut Ctx| agent_picker(agent, model, false).id(id).mount(ctx);
    Column::new()
      .spacing(Space::Sm)
      .child(picker("whole", "Codex", "GPT-6.3-Astra Medium", ctx))
      .child(picker("alone", "DeepSeek", "", ctx))
      .child(picker("hidden", "Codex", "gpt\u{202e}5", ctx))
      .into()
  });
  assert_eq!(screen.bounds("whole").height, 28.0);
  assert!(says(&screen, "whole").starts_with("Codex"));
  assert!(says(&screen, "whole").contains("GPT-6.3-Astra Medium"));
  assert_eq!(says(&screen, "alone").matches("DeepSeek").count(), 1);
  assert!(!screen.text("hidden").contains('\u{202e}'));
}

#[test]
fn message_box_follows_the_theme() {
  for (text, state) in [
    ("", State::Ready),
    ("Run the tests.", State::Ready),
    ("Run the tests.", State::OnItsWay),
  ] {
    let draft = Draft::new(text, 0);
    draft.state.set(state);
    Paper(draft.screen()).follows_the_theme();
  }
}

#[test]
fn message_box_ctrl_enter_steers_only_when_available_and_the_hint_needs_room() {
  let mut draft = Draft::new("Look here.", 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.key("Ctrl+Enter");
  assert_eq!(draft.taken(), [Press::Send]);
  assert!(!screen.is_there("message-steer"));
  drop(screen);
  draft.works.set(true);
  draft.delivery.can_steer = true;
  draft.delivery.queue_after = Some("Codex".into());
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.hold("Ctrl+Enter", 3);
  assert_eq!(draft.taken(), [Press::Steer]);
  assert_eq!(screen.text("message-steer"), STEERS);
  screen.resize(320, 700);
  screen.settle();
  assert!(!screen.is_there("message-steer"));
  screen.key("Enter");
  assert_eq!(draft.taken(), [Press::Send]);
}

#[test]
fn message_box_leaves_ctrl_enter_to_the_messages_that_wait_while_nothing_is_in_it() {
  for blank in ["", " \n  "] {
    for (can_steer, state) in [(true, State::Ready), (false, State::Ready), (false, State::CannotSend)] {
      let mut draft = Draft::new(blank, 0);
      draft.delivery.can_steer = can_steer;
      draft.state.set(state);
      let mut screen = draft.screen();
      screen.click("message-text");
      screen.hold("Ctrl+Enter", 3);
      assert_eq!(draft.taken(), [Press::SendWaiting]);
      screen.key("Ctrl+Enter");
      assert_eq!(draft.taken(), [Press::SendWaiting]);
      screen.key("Enter");
      assert_eq!(draft.taken(), []);
      assert_eq!(draft.written(), blank);
      assert_eq!(screen.focus().as_deref(), Some("message-text"));
    }
  }
}

#[test]
fn message_box_keeps_ctrl_enter_from_the_messages_that_wait_while_it_belongs_elsewhere() {
  let with_a_picture = Draft::new("", 1);
  let mut with_a_card = Draft::new("", 0);
  with_a_card.delivery.card_has_enter = true;
  let edited = [Edits::Earlier, Edits::Waiting].map(|edits| {
    let draft = Draft::new("", 0);
    draft.edits.set(Some(edits));
    draft
  });
  for draft in [with_a_picture, with_a_card].into_iter().chain(edited) {
    let mut screen = draft.screen();
    screen.click("message-text");
    screen.key("Ctrl+Enter");
    assert!(!draft.taken().contains(&Press::SendWaiting));
  }
}

const SUGGESTED: &str = "Commit this and push";
const TAKES: &str = "message-takes-suggestion";
const LEFT: &str = "message-suggestion";

fn suggesting(pictures: usize) -> Draft {
  let draft = Draft::new("", pictures);
  draft.suggestion.set(Some(SUGGESTED.into()));
  draft
}

#[test]
fn message_box_suggests_in_grey_and_tab_takes_it() {
  let draft = suggesting(0);
  let mut screen = draft.screen();
  assert!(screen.shows(SUGGESTED) && !screen.shows("Ask for a follow-up"));
  assert_eq!(screen.text(TAKES), "Tab to take it");
  screen.picture("message-suggested");
  screen.click("message-text");
  screen.key("Enter");
  assert_eq!((draft.taken(), draft.written()), (Vec::new(), String::new()));
  screen.key("Ctrl+Enter");
  assert_eq!(
    (draft.taken(), draft.written()),
    (vec![Press::SendWaiting], String::new())
  );
  screen.key("Tab");
  screen.settle();
  assert_eq!(draft.written(), SUGGESTED);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert!(!screen.is_there(TAKES));
  screen.write(".");
  screen.settle();
  assert_eq!(draft.written(), format!("{SUGGESTED}."), "the caret is at the end");
  screen.key("Backspace");
  screen.key("Enter");
  assert_eq!(draft.taken(), [Press::Send]);
}

#[test]
fn message_box_takes_a_suggestion_with_the_right_arrow_only_from_the_end_of_the_text() {
  for written in ["", "Commit"] {
    let draft = suggesting(0);
    let mut screen = draft.screen();
    screen.click("message-text");
    screen.write(written);
    screen.settle();
    for key in ["Shift+ArrowRight", "Ctrl+ArrowRight"] {
      screen.key(key);
      screen.settle();
      assert_eq!(draft.written(), written, "{key}");
    }
    if !written.is_empty() {
      screen.key("ArrowLeft");
      screen.key("ArrowRight");
      screen.settle();
      assert_eq!(draft.written(), written, "it only leads to the end");
      screen.key("Ctrl+A");
      screen.key("ArrowRight");
      screen.settle();
      assert_eq!(draft.written(), written, "it only lets go of what is selected");
    }
    screen.key("ArrowRight");
    screen.settle();
    assert_eq!(draft.written(), SUGGESTED);
    assert_eq!(screen.focus().as_deref(), Some("message-text"));
  }
}

#[test]
fn message_box_gives_a_suggestion_back_with_ctrl_z() {
  let draft = suggesting(0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.key("Tab");
  screen.settle();
  assert_eq!(draft.written(), SUGGESTED);
  screen.key("Ctrl+Z");
  screen.settle();
  assert_eq!(draft.written(), "");
  assert!(screen.shows(SUGGESTED) && screen.is_there(TAKES));
}

#[test]
fn message_box_deletes_words_and_gives_each_back() {
  let draft = suggesting(0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.write("Skip blank lines");
  for (key, written) in [
    (DELETES_WORD_BEFORE, "Skip blank "),
    (DELETES_WORD_BEFORE, "Skip "),
    ("Ctrl+Z", "Skip blank "),
    ("Ctrl+Home", "Skip blank "),
    (DELETES_WORD_AFTER, "blank "),
    (DELETES_WORD_AFTER, ""),
  ] {
    screen.key(key);
    screen.settle();
    assert_eq!(draft.written(), written, "{key}");
  }
}

#[test]
fn message_box_lets_a_suggestion_go_with_another_letter_and_a_picture() {
  let draft = suggesting(0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.write("N");
  screen.settle();
  assert!(!screen.shows(SUGGESTED) && !screen.is_there(TAKES));
  screen.key("Tab");
  screen.settle();
  assert_eq!(draft.written(), "N");
  assert_ne!(screen.focus().as_deref(), Some("message-text"), "Tab leads on");
  screen.click("message-text");
  screen.key("Backspace");
  screen.settle();
  assert!(screen.shows(SUGGESTED) && screen.is_there(TAKES));
  draft.attach(1);
  screen.settle();
  assert!(!screen.shows(SUGGESTED) && screen.shows("Ask for a follow-up"));
  assert!(!screen.is_there(TAKES));
}

#[test]
fn message_box_keeps_what_is_left_of_a_suggestion_while_one_writes_it() {
  let draft = suggesting(0);
  let mut screen = draft.screen();
  screen.click("message-text");
  for letter in ["C", "o", "m", "m", "i", "t", " ", "t"] {
    screen.write(letter);
    screen.settle();
    assert!(screen.is_there(LEFT) && screen.is_there(TAKES), "{}", draft.written());
  }
  assert_eq!(screen.text(LEFT).replace('\u{200b}', ""), SUGGESTED);
  screen.picture("message-suggested-half-written");
  screen.write("o");
  screen.settle();
  assert!(
    !screen.is_there(LEFT) && !screen.is_there(TAKES),
    "it goes on otherwise"
  );
  screen.key("Backspace");
  screen.settle();
  assert!(screen.is_there(LEFT) && screen.is_there(TAKES));
  screen.key("Home");
  screen.key("Tab");
  screen.settle();
  assert_eq!(draft.written(), SUGGESTED);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert!(
    !screen.is_there(LEFT) && !screen.is_there(TAKES),
    "nothing of it is left"
  );
  screen.key("Ctrl+Z");
  screen.settle();
  assert_eq!(draft.written(), "Commit t");
  assert!(screen.is_there(LEFT) && screen.is_there(TAKES));
}

#[test]
fn message_box_breaks_the_lines_of_a_half_written_suggestion_as_those_of_the_text() {
  let draft = Draft::new("", 0);
  let long = "Skip blank lines in the nightly import as well, and add a test for it. ".repeat(2);
  let long = long.trim_end();
  draft.suggestion.set(Some(long.into()));
  let mut screen = draft.shown((320, 700));
  let high = screen.bounds("message").height;
  screen.click("message-text");
  for letter in long[..long.len() - 1].chars() {
    screen.write(&letter.to_string());
    screen.settle();
    let (text, rest) = (screen.bounds("message-text"), screen.bounds(LEFT));
    assert_eq!((text.x, text.y), (rest.x, rest.y), "{}", draft.written());
    assert!(
      (screen.bounds("message").height - high).abs() <= LINE,
      "{}",
      draft.written()
    );
    if draft.written().ends_with("import as w") {
      screen.picture("message-suggested-half-written-narrow");
    }
  }
}

#[test]
fn message_box_tab_leads_on_without_a_suggestion_and_shift_tab_always() {
  for (draft, key) in [(Draft::new("", 0), "Tab"), (suggesting(0), "Shift+Tab")] {
    let mut screen = draft.screen();
    screen.click("message-text");
    screen.key(key);
    screen.settle();
    assert_eq!(draft.written(), "", "{key}");
    assert_ne!(screen.focus().as_deref(), Some("message-text"), "{key}");
  }
  for (works, edits) in [(true, None), (false, Some(Edits::Earlier))] {
    let draft = suggesting(0);
    draft.works.set(works);
    draft.edits.set(edits);
    let mut screen = draft.screen();
    assert!(!screen.shows(SUGGESTED) && !screen.is_there(TAKES));
  }
}

#[test]
fn message_box_shows_all_of_a_long_suggestion_in_a_narrow_window() {
  let draft = Draft::new("", 0);
  let long = "Skip blank lines in the nightly import as well, and add a test for it. ".repeat(3);
  let long: Arc<str> = long.chars().take(200).collect::<String>().into();
  draft.suggestion.set(Some(long));
  let mut screen = draft.shown((320, 700));
  assert!(screen.sticks_out_of("message").is_empty());
  screen.picture("message-suggested-narrow");
  assert!(screen.bounds("message-text").height >= 4.0 * LINE);
}

const SIX_LINES: &str = "one\ntwo\nthree\nfour\nfive\nsix";

fn held_still(text: &str) -> (Draft, Screen) {
  let draft = Draft::new(text, 0);
  let mut screen = draft.screen();
  screen.click("message-text");
  screen.settle();
  screen.hold_still();
  (draft, screen)
}

fn high(screen: &mut Screen) -> f32 {
  screen.bounds("message").height
}

fn is_taken(draft: &Draft, screen: &mut Screen) {
  draft.taken.update(|taken| *taken += 1);
  draft.text.set(String::new());
  screen.turn();
  screen.after(Duration::ZERO);
}

#[test]
fn message_box_gets_lower_by_and_by_once_a_message_is_sent() {
  let _alone = alone();
  let low = high(&mut Draft::new("", 0).screen());
  let (draft, mut screen) = held_still(SIX_LINES);
  let from = high(&mut screen);
  screen.key("Enter");
  assert_eq!(high(&mut screen), from, "until it is taken it stays");
  is_taken(&draft, &mut screen);
  assert_eq!(high(&mut screen), from);
  screen.after(OPENS / 2);
  let half = high(&mut screen);
  assert!(half > low + 1.0 && half < from - 1.0, "{half}");
  screen.after(OPENS / 4);
  assert!(high(&mut screen) > low);
  screen.after(OPENS / 4);
  assert_eq!(high(&mut screen), low);

  let (draft, mut screen) = held_still(SIX_LINES);
  screen.key("Enter");
  is_taken(&draft, &mut screen);
  screen.after(OPENS / 8);
  let part = high(&mut screen);
  assert!(part > low + 30.0 && part < from - 1.0, "{part}");

  // It is the box that grows while one types, and it does not go up before it has to.
  screen.write("a");
  screen.key("Shift+Enter");
  screen.write("b");
  let grown = high(&mut screen);
  assert!((grown - part).abs() < 1.0, "{grown} and not {part}");
  screen.after(OPENS);
  let two = high(&mut screen);
  assert!(two > low + 1.0 && two < part, "{low}, {part}, {two}");
  screen.draws_in(Duration::from_secs(1));
  assert_eq!(screen.draws_in(Duration::from_secs(1)), 0);
}

#[test]
fn message_box_gets_lower_at_once_while_one_types_and_with_less_motion() {
  let _alone = alone();
  let low = high(&mut Draft::new("", 0).screen());
  let (draft, mut screen) = held_still(SIX_LINES);
  screen.key("Enter");
  screen.write("!");
  screen.key("Ctrl+A");
  screen.key("Backspace");
  assert_eq!(high(&mut screen), low, "what is typed is at once");
  draft.text.set(SIX_LINES.to_owned());
  screen.turn();
  screen.key("Enter");
  draft.text.set(String::new());
  screen.turn();
  screen.after(Duration::ZERO);
  assert_eq!(high(&mut screen), low, "nobody has said that it was taken");

  let (draft, mut screen) = held_still("one\ntwo");
  screen.key("Enter");
  is_taken(&draft, &mut screen);
  assert_eq!(high(&mut screen), low, "it is only a line");

  draft.attach(1);
  screen.turn();
  screen.after(Duration::from_secs(1));
  assert!(high(&mut screen) > low + LINE);
  draft.pictures.set(Vec::new());
  screen.turn();
  screen.after(Duration::ZERO);
  assert_eq!(high(&mut screen), low, "it was not sent with that message");

  let (draft, mut screen) = held_still(SIX_LINES);
  screen.reduce_motion();
  screen.key("Enter");
  is_taken(&draft, &mut screen);
  assert_eq!(high(&mut screen), low);
}
