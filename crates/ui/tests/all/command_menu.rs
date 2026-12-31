use std::ops::{Deref, DerefMut, Range};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{ClipboardContent, ImeEvent, MouseButton};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::project::Named;
use simpleharness_ui::command_menu::{Command, Ends, Group, Heading, Offers, Takes};
use simpleharness_ui::file_menu::Names;
use simpleharness_ui::message_box::{Commands, Counts, Edit, Edits, How, MessageBox, Press, Slash, State};
use simpleharness_ui::screen::{DELETES_WORD_AFTER, DELETES_WORD_BEFORE, REDO};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::words::slash;

use crate::coloured::painted_in;
use crate::parts::alone;
use crate::support::Screen;

const BESIDE: f32 = 40.0;
const REST: Duration = Duration::from_secs(1);
const FIRST: &str = "message-commands-0";
const REQUEST: &str = "Write an AGENTS.md for this project.";

#[derive(Clone)]
struct Writes {
  text: Signal<String>,
  room_below: f32,
  lies_over: Signal<Option<Signal<String>>>,
  with_message: Signal<Vec<Command>>,
  right_away: Signal<Vec<Command>>,
  is_reading: Signal<bool>,
  picked: Signal<Option<Arc<str>>>,
  names: Signal<Option<Names>>,
  state: Signal<State>,
  edits: Signal<Option<Edits>>,
  works: Signal<bool>,
  looked: Arc<Mutex<usize>>,
  taken: Arc<Mutex<Vec<String>>>,
  pressed: Arc<Mutex<Vec<Press>>>,
  edited: Arc<Mutex<Vec<(String, How)>>>,
}

fn command(name: &str, says: &str, ends: Ends, takes: Takes) -> Command {
  Command {
    id: name.into(),
    symbol: match takes {
      Takes::Stands => "sparkles",
      Takes::Acts | Takes::Becomes => "square-pen",
    },
    name: name.into(),
    says: says.into(),
    ends,
    takes,
  }
}

fn skill(name: &str, says: &str) -> Command {
  command(name, says, Ends::Says("project".into()), Takes::Stands)
}

fn acts(name: &str, says: &str) -> Command {
  command(name, says, Ends::Nothing, Takes::Acts)
}

fn drawn() -> (Vec<Command>, Vec<Command>) {
  let mut with_message = vec![
    command(
      "plan",
      "Shows a plan and changes nothing until you say yes",
      Ends::Nothing,
      Takes::Stands,
    ),
    command(
      "review",
      "Reviews what this chat has changed",
      Ends::Nothing,
      Takes::Stands,
    ),
    skill("release", "Publishes a new version with its notes"),
    skill(
      "harbour-times",
      "Compares our timetable with the pages of the harbour office, line by line, for each day of the week",
    ),
    command(
      "commit",
      "Writes a message for the change",
      Ends::Says("yours".into()),
      Takes::Stands,
    ),
  ];
  with_message.extend((1..=10).map(|number| skill(&format!("skill-{number}"), "Does something else")));
  let there = Ends::WhyNot("AGENTS.md is there".into());
  with_message.push(command("init", "Asks for an AGENTS.md", there, Takes::Becomes));
  let right_away = vec![
    command("new", "Start a new chat", Ends::Keys("Ctrl N".into()), Takes::Acts),
    acts("compact", "Compact for all agents. You keep the whole chat"),
    acts("model", "Choose agent, model and effort"),
    acts("mode", "Choose what agents may do"),
    acts("usage", "Show what is used and left"),
    acts("changes", "Show what was changed"),
    acts("browser", "Open the browser beside the chat"),
    acts("search", "Find a chat"),
    acts("servers", "Open the settings of MCP servers"),
  ];
  (with_message, right_away)
}

struct Settled(Screen);

impl Settled {
  fn write(&mut self, text: &str) {
    self.0.write(text);
    self.0.settle();
  }

  fn key(&mut self, key: &str) {
    self.0.key(key);
    self.0.settle();
  }

  fn click(&mut self, id: &str) {
    self.0.click(id);
    self.0.settle();
  }
}

impl Deref for Settled {
  type Target = Screen;

  fn deref(&self) -> &Screen {
    &self.0
  }
}

impl DerefMut for Settled {
  fn deref_mut(&mut self) -> &mut Screen {
    &mut self.0
  }
}

impl Commands for Writes {
  fn looks_again(&self) {
    *self.looked.lock().unwrap() += 1;
  }

  fn offers(&self, _: &mut Ctx, letters: &str) -> Offers {
    let (with_message, right_away) = (self.with_message.get(), self.right_away.get());
    let groups = match letters {
      "" => vec![
        Group {
          heading: Some(Heading::WithMessage),
          commands: with_message,
          shown_at_first: 5,
        },
        Group {
          heading: Some(Heading::RightAway),
          commands: right_away,
          shown_at_first: 7,
        },
      ],
      letters => {
        let all = with_message.into_iter().chain(right_away);
        vec![Group {
          heading: None,
          commands: all.filter(|command| command.name.starts_with(letters)).collect(),
          shown_at_first: 5,
        }]
      }
    };
    Offers {
      groups,
      is_reading: self.is_reading.get(),
      is_only_elsewhere: letters == "vim",
    }
  }

  fn counts(&self, text: &str) -> Option<Counts> {
    let (with_message, right_away, picked) = (self.with_message.get(), self.right_away.get(), self.picked.get());
    let is_picked = |command: &&Command| Some(&command.id) == picked.as_ref();
    let all: Vec<&Command> = with_message.iter().chain(&right_away).collect();
    let picked = all.iter().copied().filter(is_picked);
    picked.chain(all.iter().copied()).find_map(|command| {
      Some(Counts {
        hint: None,
        note: None,
        until_byte: slash::written(text, &command.name)?.end,
        id: command.id.clone(),
        takes: command.takes,
        needs_words: *command.name == *"plan",
        is_possible: command.can_be_taken(),
      })
    })
  }

  fn why_not(&self, _: &mut Ctx, id: &str) -> Option<Arc<str>> {
    let (with_message, right_away) = (self.with_message.get(), self.right_away.get());
    let own = with_message
      .iter()
      .chain(&right_away)
      .find(|command| *command.id == *id)?;
    match &own.ends {
      Ends::WhyNot(why) => Some(why.clone()),
      _ => None,
    }
  }

  fn becomes(&self, _: &str) -> Arc<str> {
    REQUEST.into()
  }

  fn is_taken(&self, id: &str) {
    self
      .taken
      .lock()
      .unwrap()
      .push(format!("{id}: {}", self.text.get_untracked()));
    set(&self.picked, Some(id.into()));
  }

  fn hears_edit(&self, edit: &Edit<'_>) {
    assert_eq!(
      edit.before,
      self
        .lies_over
        .get_untracked()
        .unwrap_or_else(|| self.text.clone())
        .get_untracked()
    );
    self
      .edited
      .lock()
      .unwrap()
      .push((edit.after.to_owned(), edit.how.clone()));
  }
}

struct Around;

#[derive(Clone)]
struct Draws(Writes, Arc<dyn Fn(Press) + Send + Sync>);

impl PartialEq for Draws {
  fn eq(&self, other: &Self) -> bool {
    self.0.text.id() == other.0.text.id()
  }
}

impl Component for Around {
  type Props = Draws;

  fn create(ctx: &mut Ctx) -> Self {
    let Draws(own, _) = ctx.props::<Draws>().clone();
    ctx.provide(Slash(Arc::new(own)));
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Draws(own, on_press) = ctx.props::<Draws>().clone();
    let agent = Arc::new(|_: &mut Ctx| Column::new().into());
    let message = MessageBox {
      id: "message".into(),
      text: own.lies_over.get().unwrap_or_else(|| own.text.clone()),
      hint: "Describe a task, / for commands, @ for files".to_owned(),
      suggestion: None,
      edits: own.edits.get(),
      pictures: Arc::default(),
      sees_no_pictures: false,
      state: own.state.get(),
      delivery: Default::default(),
      agent_works: own.works.get(),
      focus: Signal::new(0),
      caret: Signal::new(None),
      names_files: true,
      names: own.names.clone(),
      agent,
      on_press,
    };
    let below = Column::new()
      .width(Dimension::Pct(100.0))
      .padding_horizontal(BESIDE)
      .child(Element::from(message));
    Column::new()
      .size(Dimension::Pct(100.0), Dimension::Pct(100.0))
      .child(Column::new().flex(1.0))
      .child(below)
      .child(Column::new().height(own.room_below))
  }
}

impl Writes {
  fn new(text: &str) -> Self {
    let (with_message, right_away) = drawn();
    Self {
      text: Signal::new(text.to_owned()),
      room_below: 0.0,
      lies_over: Signal::new(None),
      with_message: Signal::new(with_message),
      right_away: Signal::new(right_away),
      is_reading: Signal::new(false),
      picked: Signal::new(None),
      names: Signal::new(None),
      state: Signal::new(State::Ready),
      edits: Signal::new(None),
      works: Signal::new(false),
      looked: Arc::default(),
      taken: Arc::default(),
      pressed: Arc::default(),
      edited: Arc::default(),
    }
  }

  fn only(self, commands: Vec<Command>) -> Self {
    self.with_message.set(commands);
    self.right_away.set(Vec::new());
    self
  }

  fn shown(&self, size: (u32, u32)) -> Settled {
    let on_press = {
      let own = self.clone();
      Arc::new(move |press: Press| own.hears(press))
    };
    let draws = Draws(self.clone(), on_press);
    let mut screen = Screen::of(size, move |_| {
      Element::component_keyed::<Around>("around", draws.clone())
    });
    screen.settle();
    screen.click("message-text");
    screen.key("Ctrl+End");
    Settled(screen)
  }

  fn screen(&self) -> Settled {
    self.shown((840, 700))
  }

  fn hears(&self, press: Press) {
    if let Press::LooksFor(letters) = &press {
      let named = |letters: &Arc<str>| Names {
        letters: letters.clone(),
        files: Arc::new([Named {
          path: "src/import/csv.rs".to_owned(),
          is_folder: false,
        }]),
        is_reading: false,
      };
      set(&self.names, letters.as_ref().map(named));
    }
    self.pressed.lock().unwrap().push(press);
  }

  fn pressed(&self) -> Vec<Press> {
    std::mem::take(&mut *self.pressed.lock().unwrap())
  }

  fn has_sent(&self) -> bool {
    self.pressed().contains(&Press::Send)
  }

  fn taken(&self) -> Vec<String> {
    std::mem::take(&mut *self.taken.lock().unwrap())
  }

  fn edited(&self) -> (String, How) {
    let mut edited = std::mem::take(&mut *self.edited.lock().unwrap());
    assert_eq!(edited.len(), 1, "{edited:?}");
    edited.remove(0)
  }

  fn looked(&self) -> usize {
    std::mem::take(&mut *self.looked.lock().unwrap())
  }

  fn written(&self) -> String {
    self.text.get_untracked()
  }
}

fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |sign| ('\u{e000}'..='\u{f8ff}').contains(&sign);
  let says = screen.text(id).replace(is_symbol, "");
  says.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rows(screen: &Screen) -> Vec<String> {
  let ids = (0..).map(|at| format!("message-commands-{at}"));
  ids
    .take_while(|id| screen.is_there(id))
    .map(|id| says(screen, &id))
    .collect()
}

fn marked(screen: &mut Screen) -> Vec<String> {
  let ids = screen.ids("message-commands-").into_iter();
  let is_marked = |id: &String| screen.said(id, "a11y_selected").as_deref() == Some("true");
  let marked: Vec<String> = ids.filter(is_marked).collect();
  marked.iter().map(|id| says(screen, id)).collect()
}

fn is_open(screen: &Screen) -> bool {
  screen.is_there("message-commands")
}

#[test]
fn command_menu_stands_above_the_box_as_drawn() {
  let _alone = alone();
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/");
  let (whole, menu) = (screen.bounds("message"), screen.bounds("message-commands"));
  assert_eq!((menu.x, menu.width), (whole.x, 560.0));
  assert_eq!(menu.y + menu.height, whole.y - 8.0);
  assert!((menu.height - 479.0).abs() <= 2.0, "{} high and drawn 479", menu.height);
  let (first, second) = (screen.bounds("message-commands-0"), screen.bounds("message-commands-1"));
  assert_eq!((first.height, second.y - first.y), (28.0, 30.0));
  assert!((first.y - menu.y - 31.0).abs() <= 1.0, "{}", first.y - menu.y);
  let rows = rows(&screen);
  assert_eq!(rows.len(), 5 + 7);
  assert_eq!(rows[0], "/plan Shows a plan and changes nothing until you say yes");
  assert_eq!(rows[2], "/release Publishes a new version with its notes project");
  assert_eq!(rows[5], "/new Start a new chat Ctrl N");
  assert_eq!(says(&screen, "message-commands-more-0"), "Show more · 11");
  assert_eq!(says(&screen, "message-commands-more-1"), "Show more · 2");
  assert!(screen.shows("With your message") && screen.shows("Right away"));
  assert_eq!(screen.sticks_out_of("message-commands"), [""; 0]);
  assert_eq!(marked(&mut screen), [&*rows[0]]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert_eq!(writes.looked(), 1);
  screen.picture("command-menu-first");
  screen.write("re");
  assert!(!screen.shows("With your message"), "one list");
  screen.picture("command-menu-found");
}

#[test]
fn command_menu_opens_only_for_the_first_sign_of_a_message() {
  for (before, sign, opens) in [
    ("", "/", true),
    ("  \n ", "/", true),
    ("and", "/", false),
    ("a ", "/", false),
    ("First line\n", "/", false),
    ("/", "/", false),
    ("", "\u{ff0f}", false),
  ] {
    let mut screen = Writes::new(before).screen();
    screen.write(sign);
    assert_eq!(is_open(&screen), opens, "{before:?}");
    screen.write("re");
    assert_eq!(is_open(&screen), opens, "{before:?}");
  }
}

#[test]
fn command_menu_goes_for_a_path_which_is_sent_as_it_stands() {
  for path in ["/usr/bin is missing", "/api/v1", "// a comment", "/etc"] {
    let writes = Writes::new("");
    let mut screen = writes.screen();
    screen.write("/");
    assert!(is_open(&screen));
    for letter in path.chars().skip(1) {
      screen.write(&letter.to_string());
    }
    assert!(!is_open(&screen), "{path}");
    screen.hold_still();
    assert_eq!(painted_in(&screen, Shade::Link), 0);
    screen.key("Enter");
    assert!(writes.has_sent(), "{path}");
    assert_eq!((writes.written(), writes.taken()), (path.to_owned(), vec![]));
  }
}

#[test]
fn command_menu_gives_the_marked_one_to_enter_tab_and_a_press() {
  for (keys, name) in [
    (&["Enter"][..], "review"),
    (&["Tab"], "review"),
    (&["Down", "Enter"], "release"),
    (&["Up", "Enter"], "release"),
    (&["click"], "release"),
  ] {
    let writes = Writes::new("");
    let mut screen = writes.screen();
    screen.write("/re");
    for key in keys {
      match *key {
        "click" => screen.click("message-commands-1"),
        key => screen.key(key),
      }
    }
    assert_eq!(writes.written(), format!("/{name} "), "{keys:?}");
    assert!(!is_open(&screen) && !writes.has_sent(), "{keys:?}");
    assert_eq!(
      writes.taken(),
      [format!("{name}: /{name} ")],
      "it counts once it stands there"
    );
    assert_eq!(screen.focus().as_deref(), Some("message-text"));
    screen.write("only a patch");
    assert!(!is_open(&screen));
    screen.hold_still();
    assert_eq!(painted_in(&screen, Shade::Link), name.len() + 1);
    screen.key("Enter");
    assert!(writes.has_sent(), "{keys:?}");
    assert_eq!(writes.written(), format!("/{name} only a patch"));
  }
}

#[test]
fn command_menu_takes_back_a_choice_at_once() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/rel");
  screen.key("Enter");
  assert_eq!(writes.written(), "/release ");
  screen.key("Ctrl+Z");
  assert_eq!(writes.written(), "/rel");
  assert!(!is_open(&screen));
  screen.hold_still();
  assert_eq!(painted_in(&screen, Shade::Link), 0, "half a name is none");
  screen.key(REDO);
  assert_eq!(writes.written(), "/release ");
  screen.hold_still();
  assert_eq!(painted_in(&screen, Shade::Link), 8);
}

#[test]
fn command_menu_tells_what_each_edit_has_touched() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  // lurq ends a step of undo after a pause of real time, which a busy computer can make long enough on its own.
  screen.app().set_typing_undo_pause(None);
  let edits = |does: &mut dyn FnMut(&mut Settled), screen: &mut Settled| {
    does(screen);
    writes.edited()
  };
  let mut is = |does: &mut dyn FnMut(&mut Settled), after: &str, in_place_of: Range<usize>, goes_on_typing: bool| {
    let how = How::Writes {
      in_place_of,
      goes_on_typing,
    };
    assert_eq!(edits(does, &mut screen), (after.to_owned(), how));
  };
  is(&mut |own| own.write("/r"), "/r", 0..0, false);
  is(&mut |own| own.write("el"), "/rel", 2..2, true);
  is(&mut |own| own.key("Enter"), "/release ", 0..4, false);
  is(&mut |own| own.write("it"), "/release it", 9..9, false);
  is(&mut |own| own.key("Shift+Enter"), "/release it\n", 11..11, true);
  is(&mut |own| own.key("Backspace"), "/release it", 11..12, false);
  is(&mut |own| own.write("s"), "/release its", 11..11, false);
  let mut goes_away = |own: &mut Settled| {
    own.key("Left");
    own.key("Right");
    own.write("!");
  };
  is(&mut goes_away, "/release its!", 12..12, false);
  let mut waits = |own: &mut Settled| {
    std::thread::sleep(Duration::from_millis(1100));
    own.write("!");
  };
  is(&mut waits, "/release its!!", 13..13, false);
  let mut deletes = |own: &mut Settled| {
    own.key("Ctrl+Home");
    own.key("Delete");
  };
  is(&mut deletes, "release its!!", 0..1, false);
  let mut pastes = |own: &mut Settled| {
    own.paste(ClipboardContent::text("/"));
    own.settle();
  };
  is(&mut pastes, "/release its!!", 0..0, false);
  let mut writes_over = |own: &mut Settled| {
    own.key("Ctrl+A");
    own.write("/release");
  };
  is(&mut writes_over, "/release", 0..14, false);
  is(&mut |own| own.write(" x"), "/release x", 8..8, true);
  for (key, after) in [("Ctrl+Z", "/release its!!"), (REDO, "/release x")] {
    let edit = edits(&mut |own| own.key(key), &mut screen);
    assert_eq!(
      edit,
      (after.to_owned(), How::BringsBack),
      "all that was typed at once is one step"
    );
  }
}

#[test]
fn command_menu_tells_what_was_deleted_as_a_word() {
  let writes = Writes::new("/release it now");
  let mut screen = writes.screen();
  let how = |in_place_of| How::Writes {
    in_place_of,
    goes_on_typing: false,
  };
  for (key, after, in_place_of) in [
    (DELETES_WORD_BEFORE, "/release it ", 12..15),
    (DELETES_WORD_BEFORE, "/release ", 9..12),
    (DELETES_WORD_BEFORE, "", 0..9),
  ] {
    screen.key(key);
    assert_eq!(writes.edited(), (after.to_owned(), how(in_place_of)));
    assert_eq!(writes.written(), after);
  }
  screen.key("Ctrl+Z");
  assert_eq!(writes.edited(), ("/release ".to_owned(), How::BringsBack));
  screen.key("Ctrl+Home");
  screen.key(DELETES_WORD_AFTER);
  assert_eq!(writes.edited(), (String::new(), how(0..9)));
  assert!(!is_open(&screen));
}

#[test]
fn command_menu_goes_with_a_name_that_is_deleted_as_a_word() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/rel");
  assert!(is_open(&screen));
  screen.key("Left");
  screen.key(DELETES_WORD_AFTER);
  assert_eq!(writes.written(), "/re");
  assert!(is_open(&screen), "a part of the name is still there");
  screen.key(DELETES_WORD_BEFORE);
  assert_eq!(writes.written(), "");
  assert!(!is_open(&screen));
  screen.write("/rel");
  assert!(is_open(&screen));
}

#[test]
fn command_that_acts_takes_only_itself_out_of_the_box() {
  let texts = ["", "Skip blank lines\nin @src/import/csv.rs", " two spaces"];
  for (before, by_click) in texts.into_iter().flat_map(|text| [(text, false), (text, true)]) {
    let writes = Writes::new(before);
    let mut screen = writes.screen();
    screen.key("Ctrl+Home");
    screen.write("/");
    assert!(
      is_open(&screen),
      "{before:?}: what was there before is no part of the name"
    );
    screen.write("mod");
    assert_eq!(rows(&screen).len(), 2);
    match by_click {
      true => screen.click(FIRST),
      false => screen.key("Enter"),
    }
    assert_eq!(writes.written(), before);
    assert_eq!(writes.taken(), [format!("model: {before}")], "it acts once it is gone");
    assert!(!is_open(&screen) && !writes.has_sent());
    screen.key("Ctrl+Z");
    assert_eq!(writes.written(), format!("/mod{before}"));
    assert_eq!(writes.taken(), [""; 0]);
  }
}

#[test]
fn command_typed_by_hand_counts_when_it_is_sent() {
  for by_click in [false, true] {
    let writes = Writes::new("");
    let mut screen = writes.screen();
    screen.write("/new fix the import");
    assert!(!is_open(&screen));
    screen.hold_still();
    assert_eq!(painted_in(&screen, Shade::Link), 4);
    match by_click {
      true => screen.click("message-send"),
      false => screen.key("Enter"),
    }
    assert_eq!(writes.taken(), ["new: fix the import"]);
    assert!(!writes.has_sent());
    screen.key("Ctrl+Z");
    assert_eq!(writes.written(), "/new fix the import");

    let writes = Writes::new("/RELEASE a patch");
    let mut screen = writes.screen();
    match by_click {
      true => screen.click("message-send"),
      false => screen.key("Enter"),
    }
    assert!(writes.has_sent(), "whatever its capitals");
  }
}

#[test]
fn command_that_acts_does_so_where_nothing_can_be_sent() {
  for state in [State::CannotSend, State::NoAccount, State::NotYet, State::OnItsWay] {
    let writes = Writes::new("/new fix it");
    writes.state.set(state);
    let mut screen = writes.screen();
    screen.key("Enter");
    let acts = state != State::OnItsWay;
    assert_eq!(writes.taken().len(), usize::from(acts), "{state:?}");
    assert_eq!(writes.pressed(), [], "{state:?}");
  }
}

#[test]
fn command_that_needs_words_is_not_sent_without_them() {
  let writes = Writes::new("");
  writes.works.set(true);
  let mut screen = writes.screen();
  screen.write("/plan");
  screen.key("Escape");
  let opens_the_times = |screen: &mut Settled| {
    screen.click("message-later");
    let is_open = screen.is_there("message-later-menu");
    screen.key("Escape");
    screen.click("message-text");
    screen.key("Ctrl+End");
    is_open
  };
  for more in ["", " ", "\u{200b}"] {
    screen.write(more);
    screen.click("message-send");
    assert!(!opens_the_times(&mut screen), "{more:?}");
    assert!(screen.is_there("message-stop"));
    screen.key("Enter");
    assert!(!writes.has_sent(), "{more:?}");
  }
  screen.write("Skip blank lines");
  assert!(opens_the_times(&mut screen));
  screen.key("Enter");
  assert!(writes.has_sent());

  let writes = Writes::new("/new fix it");
  let mut screen = writes.screen();
  assert!(!opens_the_times(&mut screen), "nothing of it could wait");
}

#[test]
fn command_that_is_not_possible_is_grey_and_never_taken() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/in");
  assert_eq!(rows(&screen), ["/init Asks for an AGENTS.md AGENTS.md is there"]);
  assert_eq!(marked(&mut screen), [""; 0]);
  assert_eq!(
    screen.said("message-commands-0", "a11y_description").as_deref(),
    Some("AGENTS.md is there")
  );
  screen.click("message-commands-0");
  assert!(is_open(&screen));
  assert_eq!((writes.written(), writes.taken()), ("/in".to_owned(), vec![]));
  screen.write("it");
  screen.key("Enter");
  assert!(is_open(&screen), "its line says why");
  screen.key("Tab");
  assert!(!is_open(&screen) && !writes.has_sent());

  let writes = Writes::new("").only(vec![
    command("a-grey", "", Ends::WhyNot("not now".into()), Takes::Stands),
    skill("a-first", ""),
    command("a-second-grey", "", Ends::WhyNot("not now".into()), Takes::Stands),
    skill("a-third", ""),
  ]);
  let mut screen = writes.screen();
  screen.write("/a");
  assert_eq!(marked(&mut screen), ["/a-first project"]);
  screen.key("Down");
  assert_eq!(marked(&mut screen), ["/a-third project"], "the keys pass it by");
}

#[test]
fn command_that_is_not_possible_says_why_once_its_menu_is_closed() {
  let words = "/init and name the ports";
  let writes = Writes::new("");
  let mut screen = writes.screen();
  let grey = ["/init Asks for an AGENTS.md AGENTS.md is there"];
  let says_why = |screen: &mut Settled| {
    screen.leave();
    screen.hover("message-send");
    screen.wait(REST);
    let says_why = screen.shows("AGENTS.md is there");
    assert_ne!(screen.shows("Send"), says_why);
    assert_eq!(screen.label("message-send"), "Send");
    screen.leave();
    says_why
  };
  screen.write(words);
  assert!(!is_open(&screen));
  assert!(says_why(&mut screen));
  for how in ["it opens", "the second press of a double one leaves it open"] {
    screen.key("Enter");
    assert_eq!(rows(&screen), grey, "{how}");
  }
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.write("!");
  assert!(!is_open(&screen), "one goes on writing");
  for _ in 0..2 {
    screen.key("Enter");
    assert_eq!(rows(&screen), grey);
    screen.key("Escape");
    assert!(!is_open(&screen));
  }
  assert_eq!(writes.written(), format!("{words}!"));
  assert!(!writes.has_sent() && writes.taken().is_empty());

  screen.key("Enter");
  assert!(is_open(&screen));
  let possible = command("init", "Asks for an AGENTS.md", Ends::Nothing, Takes::Becomes);
  writes.with_message.set(vec![possible]);
  screen.settle();
  assert!(!is_open(&screen), "there is no reason any more");
  assert!(!says_why(&mut screen));
  screen.key("Enter");
  assert_eq!(writes.written(), format!("{REQUEST}\n\nand name the ports!"));

  let writes = Writes::new("/init");
  writes.state.set(State::NoAccount);
  let mut screen = writes.screen();
  assert!(says_why(&mut screen), "it is what is written that cannot go");
  screen.key("Ctrl+A");
  screen.write("/release");
  screen.key("Escape");
  screen.hover("message-send");
  screen.wait(REST);
  assert!(screen.shows("Add an account first"));
}

#[test]
fn command_becomes_the_words_that_it_stands_for() {
  for (behind, written) in [
    ("", REQUEST.to_owned()),
    ("Name the ports.", format!("{REQUEST}\n\nName the ports.")),
  ] {
    let writes = Writes::new(behind).only(vec![command(
      "init",
      "Asks for an AGENTS.md",
      Ends::Nothing,
      Takes::Becomes,
    )]);
    let mut screen = writes.screen();
    screen.key("Ctrl+Home");
    screen.write("/init");
    screen.key("Enter");
    assert_eq!(writes.written(), written);
    assert!(!writes.has_sent(), "one reads it first");
    assert_eq!(writes.taken(), [""; 0]);
    screen.key("Ctrl+Z");
    assert_eq!(writes.written(), format!("/init{behind}"));
  }
}

#[test]
fn command_menu_says_that_a_known_name_is_not_here() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/vim");
  assert!(screen.shows("/vim is not here"));
  screen.picture("command-menu-not-here");
  screen.key("Enter");
  assert!(!is_open(&screen) && !writes.has_sent());
  screen.key("Enter");
  assert!(writes.has_sent(), "whoever wants it so");
}

#[test]
fn command_menu_waits_with_enter_for_a_list_that_comes_late() {
  let writes = Writes::new("").only(vec![skill("plan", "")]);
  writes.is_reading.set(true);
  let mut screen = writes.screen();
  screen.write("/p");
  assert_eq!(rows(&screen).len(), 1, "what is known already is there at once");
  screen.write("ub");
  assert!(!is_open(&screen), "more can come");
  screen.key("Enter");
  assert!(!writes.has_sent());
  writes.with_message.set(vec![skill("plan", ""), skill("publish", "")]);
  screen.settle();
  assert_eq!(writes.written(), "/pub", "it is not told yet that this is all");
  writes.is_reading.set(false);
  screen.settle();
  assert_eq!(writes.written(), "/publish ");
  assert!(!writes.has_sent() && !is_open(&screen));

  // It was a path after all.
  let writes = Writes::new("").only(Vec::new());
  writes.is_reading.set(true);
  let mut screen = writes.screen();
  screen.write("/etc");
  screen.key("Enter");
  assert!(!writes.has_sent());
  writes.is_reading.set(false);
  screen.settle();
  assert!(writes.has_sent());

  // With another letter the Enter was not meant for what comes now.
  let writes = Writes::new("").only(Vec::new());
  writes.is_reading.set(true);
  let mut screen = writes.screen();
  screen.write("/pu");
  screen.key("Enter");
  screen.write("b");
  writes.with_message.set(vec![skill("publish", "")]);
  writes.is_reading.set(false);
  screen.settle();
  assert_eq!((writes.written(), rows(&screen).len()), ("/pub".to_owned(), 1));
}

#[test]
fn command_menu_keeps_its_mark_while_the_list_changes() {
  let writes = Writes::new("").only(vec![skill("a", ""), skill("b", "")]);
  let mut screen = writes.screen();
  screen.write("/");
  screen.key("Down");
  assert_eq!(marked(&mut screen), ["/b project"]);
  writes
    .with_message
    .set(vec![skill("0", ""), skill("a", ""), skill("a2", ""), skill("b", "")]);
  screen.settle();
  assert_eq!(marked(&mut screen), ["/b project"]);
  screen.key("Enter");
  assert_eq!(writes.written(), "/b ");
  screen.key("Ctrl+Z");
  screen.key("Backspace");
  screen.write("/");
  writes.with_message.set(vec![skill("0", "")]);
  screen.settle();
  assert_eq!(marked(&mut screen), ["/0 project"]);
  writes.with_message.set(Vec::new());
  screen.settle();
  assert!(!is_open(&screen), "an empty list is no menu");
  writes.with_message.set(vec![skill("0", "")]);
  screen.settle();
  assert!(is_open(&screen));
}

#[test]
fn command_menu_begins_with_the_best_match_each_time() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  for _ in 0..2 {
    screen.key("Ctrl+A");
    screen.write("/re");
    assert_eq!(marked(&mut screen), ["/review Reviews what this chat has changed"]);
    screen.key("Down");
    screen.key("Enter");
    assert_eq!(writes.written(), "/release ");
  }
}

#[test]
fn command_menu_goes_on_where_more_was_shown() {
  let many = |count: usize| -> Vec<Command> {
    let name = |at| format!("s{at:03}-{}", "long-name-".repeat(5));
    (0..count).map(|at| skill(&name(at), "Does it")).collect()
  };
  let writes = Writes::new("").only(many(500));
  let mut screen = writes.screen();
  screen.write("/");
  assert_eq!(says(&screen, "message-commands-more-0"), "Show more · 495");
  screen.key("Up");
  assert_eq!(marked(&mut screen), ["Show more · 495"]);
  screen.key("Enter");
  assert!(is_open(&screen));
  assert_eq!(rows(&screen).len(), 45);
  assert!(
    marked(&mut screen)[0].starts_with("/s005-"),
    "{:?}",
    marked(&mut screen)
  );
  for _ in 0..6 {
    screen.key("Up");
  }
  screen.key("Enter");
  assert_eq!(rows(&screen).len(), 85);
  let mut with_a_new_one = many(500);
  with_a_new_one.insert(0, skill("0-new", ""));
  writes.with_message.set(with_a_new_one);
  screen.settle();
  assert!(
    marked(&mut screen)[0].starts_with("/s045-"),
    "{:?}",
    marked(&mut screen)
  );
  screen.write("s49");
  assert_eq!(says(&screen, "message-commands-more-0"), "Show more · 5");
  screen.key("Escape");
  screen.key("Backspace");
  screen.key("Backspace");
  screen.key("Backspace");
  screen.key("Backspace");
  screen.write("/");
  assert_eq!(rows(&screen).len(), 5, "it begins anew");

  let writes = Writes::new("").only(many(6));
  let mut screen = writes.screen();
  screen.write("/");
  assert_eq!(rows(&screen).len(), 6);
  assert!(!screen.is_there("message-commands-more-0"), "a line for a single one");
}

#[test]
fn command_menu_closes_with_esc_until_the_next_sign() {
  let writes = Writes::new("");
  writes.edits.set(Some(Edits::Earlier));
  let mut screen = writes.screen();
  screen.write("/re");
  screen.key("Escape");
  assert!(!is_open(&screen));
  assert_eq!(writes.pressed(), [], "nor does it end the editing");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.write("l");
  assert!(!is_open(&screen));
  screen.write(" @csv");
  assert!(
    screen.is_there("message-files") && !is_open(&screen),
    "the other one opens all the same"
  );
  screen.key("Enter");
  assert_eq!(writes.written(), "/rel @src/import/csv.rs ");
  screen.key("Ctrl+A");
  screen.write("/");
  assert!(is_open(&screen));
  assert_eq!(writes.looked(), 2);
  screen.click_at(20.0, 20.0, MouseButton::Left, 1);
  screen.settle();
  assert!(!is_open(&screen), "a press beside it");
}

#[test]
fn command_menu_ends_where_the_caret_leaves_the_name() {
  let writes = Writes::new("/release a patch");
  let mut screen = writes.screen();
  screen.key("Ctrl+Home");
  assert!(!is_open(&screen), "nothing was typed");
  for _ in 0.."/rel".len() {
    screen.key("Right");
  }
  screen.key("Backspace");
  assert!(!is_open(&screen));
  screen.write("l");
  assert_eq!(
    rows(&screen),
    ["/release Publishes a new version with its notes project"]
  );
  screen.key("Enter");
  assert_eq!(
    writes.written(),
    "/release a patch",
    "it takes the place of the whole name"
  );
  screen.key("Ctrl+Home");
  screen.key("Right");
  screen.key("Right");
  screen.write("x");
  assert!(!is_open(&screen));
  screen.key("Backspace");
  assert!(is_open(&screen), "it is still written");
  screen.key("Ctrl+End");
  assert!(!is_open(&screen));
  screen.key("Ctrl+Home");
  screen.key("Right");
  screen.key("Right");
  screen.write(" ");
  assert!(!is_open(&screen));
  assert_eq!(writes.written(), "/r elease a patch");
  screen.hold_still();
  assert_eq!(
    painted_in(&screen, Shade::Link),
    0,
    "a space in it makes it another one"
  );
  screen.key("Ctrl+Z");
  screen.hold_still();
  assert_eq!(painted_in(&screen, Shade::Link), 8);
}

#[test]
fn command_menu_is_not_opened_by_what_is_pasted() {
  let _alone = alone();
  let writes = Writes::new("");
  let mut screen = writes.screen();
  let long = format!("/release {}", "ferry ".repeat(2 * 1024 * 1024 / 6));
  screen.paste(ClipboardContent::text(&*long));
  screen.settle();
  assert!(!is_open(&screen));
  assert_eq!(writes.written().len(), long.len());
  let counted = Instant::now();
  let counts = (0..1000).filter_map(|_| writes.counts(&long)).count();
  assert_eq!(counts, 1000);
  assert!(counted.elapsed().as_millis() < 1000, "{:?}", counted.elapsed());
  screen.key("Enter");
  assert!(writes.has_sent());

  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/");
  screen.paste(ClipboardContent::text("usr/bin and more"));
  screen.settle();
  assert!(!is_open(&screen));
}

#[test]
fn command_menu_opens_for_what_an_input_method_writes() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.compose(ImeEvent::Preedit {
    text: "/".to_owned(),
    cursor: Some((1, 1)),
  });
  screen.settle();
  assert!(!is_open(&screen), "nothing is written yet");
  screen.compose(ImeEvent::Commit("/".to_owned()));
  screen.settle();
  assert!(is_open(&screen));
  screen.compose(ImeEvent::Preedit {
    text: "に".to_owned(),
    cursor: Some((3, 3)),
  });
  screen.settle();
  screen.key("Enter");
  assert_eq!(writes.taken(), [""; 0], "the Enter belongs to the input method");
  assert!(!writes.has_sent());
  screen.compose(ImeEvent::Commit("re".to_owned()));
  screen.settle();
  screen.key("Enter");
  assert_eq!(writes.written(), "/review ");
}

#[test]
fn command_menu_goes_with_its_draft() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/re");
  writes.text.set(String::new());
  screen.settle();
  assert!(!is_open(&screen), "the box was emptied");
  screen.write("/re");
  assert!(is_open(&screen));
  writes.state.set(State::OnItsWay);
  screen.settle();
  assert!(!is_open(&screen), "the message is on its way");
  writes.state.set(State::Ready);
  screen.settle();
  assert!(!is_open(&screen));
}

#[test]
fn command_menu_is_as_wide_over_another_draft() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/re");
  let other = Signal::new(String::new());
  writes.lies_over.set(Some(other.clone()));
  screen.settle();
  assert!(!is_open(&screen), "that was looked for in the one before");
  screen.click("message-text");
  screen.write("/re");
  assert_eq!(screen.bounds("message-commands").width, 560.0);
  screen.key("Enter");
  assert_eq!(
    (writes.written(), other.get_untracked()),
    ("/re".to_owned(), "/review ".to_owned())
  );
  screen.hold_still();
  assert_eq!(painted_in(&screen, Shade::Link), 7);
}

#[test]
fn command_menu_fits_into_a_narrow_window_and_scrolls() {
  let writes = Writes::new("");
  let mut screen = writes.shown((400, 360));
  screen.write("/");
  let (menu, whole) = (screen.bounds("message-commands"), screen.bounds("message"));
  assert_eq!((menu.x, menu.width), (whole.x, whole.width));
  assert!(menu.y >= 0.0 && menu.y + menu.height <= whole.y);
  assert_eq!(screen.sticks_out_of("message-commands"), [""; 0]);
  assert!(screen.in_view("message-commands-0") && !screen.in_view("message-commands-11"));
  for _ in 0..13 {
    screen.key("Down");
  }
  assert_eq!(marked(&mut screen), ["Show more · 2"]);
  assert!(screen.in_view("message-commands-more-1"));
  screen.picture("command-menu-narrow");
}

#[derive(Debug, PartialEq)]
enum Side {
  Above,
  Below,
}

fn side(screen: &mut Screen) -> Side {
  let (menu, whole) = (screen.bounds("message-commands"), screen.bounds("message"));
  let height = screen.window().info().logical_height();
  assert!(menu.y >= 0.0 && menu.y + menu.height <= height, "{menu:?}");
  match menu.y < whole.y {
    true => {
      assert_eq!(menu.y + menu.height, whole.y - 8.0);
      Side::Above
    }
    false => {
      assert_eq!(menu.y, whole.y + whole.height + 8.0);
      Side::Below
    }
  }
}

#[test]
fn command_menu_stays_on_the_side_on_which_it_opened() {
  let mut writes = Writes::new("");
  writes.room_below = 420.0;
  let mut screen = writes.shown((840, 800));
  screen.write("/");
  assert_eq!(side(&mut screen), Side::Below, "there is no room for all of it above");
  for letter in ["r", "e", "l"] {
    screen.write(letter);
    assert_eq!(side(&mut screen), Side::Below, "{letter}");
  }
  assert_eq!(rows(&screen).len(), 1);
  for _ in 0..3 {
    screen.key("Backspace");
    assert_eq!(side(&mut screen), Side::Below);
  }
  screen.write("vim");
  assert_eq!(side(&mut screen), Side::Below, "it is not here");
  screen.key("Escape");

  let (all, _) = drawn();
  let mut few = Writes::new("").only(all[..2].to_vec());
  few.room_below = 420.0;
  let mut screen = few.shown((840, 800));
  screen.write("/");
  assert_eq!(side(&mut screen), Side::Above);
  few.right_away.set(drawn().1);
  few.with_message.set(all);
  screen.settle();
  assert_eq!(rows(&screen).len(), 12);
  assert_eq!(side(&mut screen), Side::Above, "it scrolls there");
  assert_eq!(screen.sticks_out_of("message-commands"), [""; 0]);
  screen.key("Backspace");
  assert!(!is_open(&screen));
  screen.write("/");
  assert_eq!(side(&mut screen), Side::Below, "it opens anew");
}

#[test]
fn command_menu_stays_on_its_side_where_it_opens_again_in_the_same_place() {
  type Leaves = fn(&mut Settled);
  let ways: [(&str, Leaves); 3] = [
    ("Backspace", |screen| screen.key("Backspace")),
    ("Escape", |screen| {
      screen.key("Escape");
      assert_eq!(rows(screen), [""; 0]);
      screen.key("Backspace");
    }),
    ("a click", |screen| screen.click("message-commands-7")),
  ];
  for (how, leaves) in ways {
    let mut writes = Writes::new("");
    writes.room_below = 420.0;
    let mut screen = writes.shown((840, 800));
    for time in 1..=3 {
      screen.write("/");
      assert_eq!(side(&mut screen), Side::Below, "{how}, {time}");
      screen.write("r");
      assert_eq!(rows(&screen).len(), 2);
      assert_eq!(side(&mut screen), Side::Below, "{how}, {time}");
      screen.key("Backspace");
      assert_eq!(side(&mut screen), Side::Below, "{how}, {time}");
      leaves(&mut screen);
      assert!(!is_open(&screen), "{how}");
      assert_eq!(writes.written(), "", "{how}");
    }
  }
}

#[test]
fn command_menu_has_a_cut_description_whole_in_its_tip() {
  let _alone = alone();
  let long = |who: &str| {
    format!(
      "{who} {}and says so",
      "our timetable with that of the harbour ".repeat(25)
    )
  };
  let (compares, asks) = (long("Compares"), long("Asks for"));
  assert!(compares.chars().count() >= 990);
  let grey = |name: &str, says: &str| command(name, says, Ends::WhyNot("it is there".into()), Takes::Becomes);
  let long_name = "harbour-office-winter-timetable-import-with-all-that-belongs-to-it";
  for (size, name) in [
    ((1536, 900), "wide"),
    ((850, 640), "beside-little"),
    ((760, 500), "beside-least"),
    ((480, 480), "narrow"),
  ] {
    let writes = Writes::new("").only(vec![
      skill("compare", &compares),
      skill("say", "Says so"),
      grey("init", &asks),
      grey("rest", "Rests"),
      grey(long_name, "Is grey"),
    ]);
    let mut screen = writes.shown(size);
    screen.write("/");
    let mut rests = |at: usize, from_left: f32, says: &str| {
      screen.hover_at(1.0, 1.0);
      screen.wait(REST);
      assert_eq!(screen.texts().matches(says).count(), 1, "{name}: {at} has no tip yet");
      let line = screen.bounds(&format!("message-commands-{at}"));
      screen.hover_at(line.x + from_left, line.center().1);
      screen.wait(REST);
      let is_said = screen.texts().matches(says).count() == 2;
      if is_said {
        let painted = screen.painted();
        let tip = painted
          .last()
          .map(|tip| (tip.x, tip.y, tip.x + tip.width, tip.y + tip.height));
        let (left, top, right, bottom) = tip.unwrap();
        let is_whole = left >= 0.0 && top >= 0.0 && right <= size.0 as f32 && bottom <= size.1 as f32;
        assert!(is_whole, "{name}, {at}: {tip:?}");
        screen.picture(&format!("command-menu-tip-{name}-{at}"));
      }
      is_said
    };
    assert!(rests(0, 160.0, &compares), "{name}");
    assert!(!rests(1, 80.0, "Says so"), "{name}: it is not cut");
    for from_left in [20.0, 160.0, 380.0] {
      assert!(rests(2, from_left, &asks), "{name}: grey, {from_left}");
    }
    assert!(!rests(3, 60.0, "Rests"), "{name}: it is grey and not cut");
    let left_out = rests(4, 60.0, "Is grey") && rests(4, 60.0, &format!("/{long_name}"));
    assert!(left_out, "{name}: a long name leaves no room for what it does");
    screen.key("Escape");
    assert!(!is_open(&screen), "{name}: its tip does not keep the Esc to itself");
  }
}

#[test]
fn command_menu_looks_the_same_however_the_screen_is_scaled() {
  for factor in [1.0, 1.25, 1.5, 2.0] {
    let writes = Writes::new("");
    let mut screen = writes.screen();
    screen.scale(factor);
    screen.settle();
    screen.write("/");
    let (whole, menu) = (screen.bounds("message"), screen.bounds("message-commands"));
    let width = whole.width.min(560.0);
    assert!((menu.width - width).abs() < 1.0, "{factor}: {menu:?}");
    assert!(
      (menu.y + menu.height - (whole.y - 8.0)).abs() < 1.0,
      "{factor}: {menu:?}"
    );
    assert_eq!(screen.sticks_out_of("message-commands"), [""; 0], "{factor}");
    screen.key("Down");
    screen.key("Enter");
    assert_eq!(writes.written(), "/review ", "{factor}");
  }
}

#[test]
fn command_menu_shows_the_words_of_a_stranger_as_plain_text_on_one_line() {
  let _alone = alone();
  let long = "harbour-office-winter-timetable-import-with-all-that-belongs-to-it";
  let writes = Writes::new("").only(vec![
    skill("release", "Publishes a new version"),
    skill(long, &"ferries ".repeat(125)),
    skill("a\u{202e}b", "Reads \u{202e}this\u{2066} way\u{200b}\nand\tthat"),
    skill("other", "תוכנית לספינות של מחר /plan"),
    skill("stacked", &format!("a{}", "\u{0301}".repeat(200))),
    command("named", "", Ends::Named(long.into()), Takes::Stands),
  ]);
  let mut screen = writes.screen();
  screen.write("/");
  assert_eq!(screen.sticks_out_of("message-commands"), [""; 0]);
  let heights: Vec<f32> = (0..6)
    .map(|at| screen.bounds(&format!("message-commands-{at}")).height)
    .collect();
  assert_eq!(heights, [28.0; 6]);
  let rows = rows(&screen);
  assert!(rows[1].ends_with("project"), "{}", rows[1]);
  assert_eq!(
    rows[2],
    r"/a\u{202E}b Reads \u{202E}this\u{2066} way\u{200B} and that project"
  );
  screen.picture("command-menu-strange");
  screen.hold_still();
  assert_eq!(painted_in(&screen, Shade::Link), 0);
}

#[test]
fn command_menu_renders_nothing_of_the_box_for_a_letter() {
  let writes = Writes::new("");
  let mut screen = writes.screen();
  screen.write("/r");
  let renders = screen.renders(|screen| screen.write("e"));
  assert_eq!(renders.get("Whole"), None, "{renders:?}");
}
