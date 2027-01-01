use std::env;
use std::io::Read;
#[cfg(windows)]
use std::io::{BufRead, BufReader};
#[cfg(windows)]
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::hands::look::text::changes;
use simpleharness_core::hands::{
  Action, App, Button, Call, Did, Done, End, Largest, Mark, News, Order, Point, Run, Target, Trouble, Wanted, Way, Why,
  Wish, Work, World, serve_with,
};
use simpleharness_core::process::{Exit, Launch, Running};
use simpleharness_core::question::Who;
use simpleharness_link::on_screen::Act;
use tokio::sync::oneshot;
use tokio::time::timeout;
#[cfg(windows)]
use windows::Win32::Foundation::HANDLE;
#[cfg(windows)]
use windows::Win32::UI::HiDpi::{
  AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiAwarenessContextForProcess,
};

use crate::support::windows::{Listening, MadeUp, button, field, password};

pub mod engine;

const PROGRAM: &str = env!("CARGO_BIN_EXE_simpleharness-hands");
const HELPER: &str = "hands::hands_helper_that_serves";
const SERVES: &str = "SIMPLEHARNESS_TEST_SERVES_HANDS";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MINUTE: Duration = Duration::from_secs(60);
const LARGEST: Largest = Largest {
  side: 1300,
  pixels: 1300 * 1300,
};

#[test]
#[ignore = "started by other tests"]
fn hands_helper_that_serves() {
  if env::var_os(SERVES).is_none() {
    return;
  }
  // What the test program itself has printed by now is on a line without an end.
  println!();
  serve_with(|| {
    let world = MadeUp::new();
    let app = world.app("Notes");
    world.window(&app, "a.txt", [field("Name", "old"), button("Save")]);
    world.needs_input(&app);
    Box::new(move |run, call| play(&world, &run, call).unwrap_or_else(End::failed))
  })
}

fn play(world: &MadeUp, run: &Run, call: &Call) -> Result<End, Trouble> {
  let Work::Script(script) = &run.work else {
    return Err(Trouble::Refused(format!("a list: {:?}", run.work)));
  };
  match &**script {
    "waits" => call.stop.wait(60 * MINUTE)?,
    "hangs" => thread::sleep(60 * MINUTE),
    "breaks" => panic!("this stands in a window"),
    "acts and waits" => {
      call.did(&did("press 2"));
      let stopped = call.stop.wait(60 * MINUTE);
      call.did(&did("press 3"));
      stopped?;
    }
    "tells" => {
      call.does(&Act::WaitsForThePerson(call.is_watched()));
      return Ok(End {
        failed: false,
        ..End::failed("")
      });
    }
    _ => {}
  }
  let mut look = world.look()?;
  let mut act = world.act(call)?;
  let app = look.app(script)?;
  let app = call.app(app)?;
  let window = look.windows(&app)?.remove(0);
  let wanted = Wanted {
    picture: run.sees,
    ..Wanted::default()
  };
  let seen = look.look(&window, &wanted)?;
  let action = Action::Press(Target::Control(world.number("Save")));
  act.act(&mut *look, &window, &action)?;
  Ok(End {
    text: seen.text,
    pictures: seen.picture.into_iter().map(|picture| picture.image).collect(),
    failed: false,
    by_esc: false,
    refusal: None,
    memory: Some(json!({"before": run.memory})),
  })
}

fn did(what: &str) -> Did {
  Did {
    app: "Notes".into(),
    what: what.into(),
    done: Some(Done {
      way: Way::Real,
      arrived: true,
    }),
  }
}

struct Hands(Running);

impl Hands {
  fn start(launch: Launch) -> Self {
    Self(launch.linger(MINUTE).keep_input_open().start().unwrap())
  }

  async fn real() -> Self {
    Self::start(Launch::new(PROGRAM.into(), &env::temp_dir())).ready().await
  }

  async fn made_up() -> Self {
    let program = Launch::new(env::current_exe().unwrap(), &env::temp_dir());
    let program = program.args(["--exact", HELPER, "--ignored", "--nocapture"]);
    Self::start(program.env(SERVES, "1")).ready().await
  }

  async fn ready(mut self) -> Self {
    assert_eq!(self.next().await, Some(News::Ready));
    self
  }

  async fn tell(&self, order: &Order) {
    let line = serde_json::to_string(order).unwrap() + "\n";
    let (written, is_written) = oneshot::channel();
    self.0.write(line, written);
    is_written.await.unwrap();
  }

  async fn run(&mut self, script: &str) {
    self.tell(&Order::Run(Box::new(run(script)))).await;
  }

  async fn next(&mut self) -> Option<News> {
    loop {
      let line = timeout(MINUTE, self.0.next_line()).await.expect("in time");
      match line.unwrap() {
        None => return None,
        Some(line) => match News::read(&line) {
          None => continue,
          news => return news,
        },
      }
    }
  }

  async fn finish(mut self) -> Exit {
    self.0.close_input();
    timeout(MINUTE / 2, self.0.finish()).await.expect("in time")
  }
}

fn run(script: &str) -> Run {
  Run {
    who: tester(),
    view_context: 0,
    work: Work::Script(script.into()),
    limit: MINUTE,
    sees: Some(LARGEST),
    memory: json!({"name": "kept"}),
    last_number: 0,
  }
}

fn tester() -> Who {
  Who {
    agent: "tester".into(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

fn notes() -> App {
  MadeUp::new().app("Notes")
}

#[cfg(windows)]
#[test]
fn hands_see_each_monitor_in_its_own_scale() {
  let mut hands = Command::new(PROGRAM)
    .creation_flags(CREATE_NO_WINDOW)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let mut said = BufReader::new(hands.stdout.take().unwrap()).lines();
  assert_eq!(News::read(&said.next().unwrap().unwrap()), Some(News::Ready));
  // SAFETY: `hands` lives until the calls are over.
  let is_so = unsafe {
    let scale = GetDpiAwarenessContextForProcess(HANDLE(hands.as_raw_handle()));
    AreDpiAwarenessContextsEqual(scale, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
  };
  drop(hands.stdin.take());
  assert!(is_so.as_bool());
  assert_eq!(hands.wait().unwrap().code(), Some(0));
}

#[tokio::test]
async fn hands_answer_a_script_and_go_on() {
  let mut hands = Hands::real().await;
  for (work, failed, says) in [
    (Work::Script("return 1 + 1".into()), false, "2"),
    (Work::List(vec![json!({"do": "walk"})]), true, "There is no `walk`."),
  ] {
    let order = Order::Run(Box::new(Run { work, ..run("") }));
    hands.tell(&order).await;
    let Some(News::End(end)) = hands.next().await else {
      panic!("it did not end");
    };
    assert!(end.failed == failed && end.text.contains(says), "{end:?}");
  }
  let exit = hands.finish().await;
  assert_eq!((exit.code, &*exit.errors), (Some(0), ""));
}

#[tokio::test]
async fn hands_ask_in_the_middle_of_a_script_and_say_what_they_do() {
  let mut hands = Hands::made_up().await;
  // Nobody has asked yet, so this is no answer to the question that comes.
  hands.tell(&Order::Answer(Err("Not that one.".to_owned().into()))).await;
  hands.run("notes").await;
  assert_eq!(hands.next().await, Some(News::Asks(Wish::App(notes()))));
  hands.tell(&Order::Answer(Ok(()))).await;
  assert_eq!(hands.next().await, Some(News::Asks(Wish::MouseAndKeyboard(notes()))));
  hands.tell(&Order::Answer(Ok(()))).await;
  assert_eq!(hands.next().await, Some(News::Did(did("press 3"))));
  let Some(News::End(end)) = hands.next().await else {
    panic!("it did not end");
  };
  assert_eq!(
    end.text,
    "1 window \"a.txt\"\n  2 field \"Name\" = \"old\" [set]\n  3 button \"Save\" [press]\n"
  );
  assert_eq!(&*end.pictures[0].bytes, b"a.txt");
  assert_eq!(
    (end.failed, end.memory),
    (false, Some(json!({"before": {"name": "kept"}})))
  );

  hands.run("notes").await;
  assert_eq!(hands.next().await, Some(News::Asks(Wish::App(notes()))));
  hands
    .tell(&Order::Answer(Err("The user has said no.".to_owned().into())))
    .await;
  let refused = End::failed("The user has said no.");
  assert_eq!(hands.next().await, Some(News::End(refused)));
  assert_eq!(hands.finish().await.code, Some(0));
}

#[tokio::test]
async fn hands_hear_at_any_time_whether_somebody_shows_what_they_tell() {
  let mut hands = Hands::made_up().await;
  for (says, is_watched) in [
    (None, false),
    (Some(true), true),
    (None, true),
    (Some(false), false),
    (Some(true), true),
  ] {
    if let Some(says) = says {
      hands.tell(&Order::Watched(says)).await;
    }
    hands.run("tells").await;
    let told = News::Does(Act::WaitsForThePerson(is_watched));
    assert_eq!(hands.next().await, Some(told));
    assert!(matches!(hands.next().await, Some(News::End(_))));
  }
}

#[tokio::test]
async fn hands_end_with_the_one_who_talks_to_them() {
  for (script, asks) in [("", false), ("waits", false), ("hangs", false), ("notes", true)] {
    let mut hands = Hands::made_up().await;
    if !script.is_empty() {
      hands.run(script).await;
    }
    if asks {
      assert!(matches!(hands.next().await, Some(News::Asks(_))));
    }
    assert_eq!(hands.finish().await.code, Some(0), "{script}");
  }
}

#[tokio::test]
async fn hands_say_what_they_have_done_also_after_they_are_stopped() {
  let mut hands = Hands::made_up().await;
  hands.run("acts and waits").await;
  assert_eq!(hands.next().await, Some(News::Did(did("press 2"))));
  hands.0.close_input();
  assert_eq!(hands.next().await, Some(News::Did(did("press 3"))));
  assert_eq!(hands.next().await, Some(News::End(End::failed(Why::Gone))));
  assert_eq!(hands.next().await, None);
  assert_eq!(hands.finish().await.code, Some(0));
}

#[tokio::test]
async fn hands_that_break_say_where_but_not_what() {
  let mut hands = Hands::made_up().await;
  hands.run("breaks").await;
  assert_eq!(hands.next().await, None);
  let exit = hands.finish().await;
  assert_eq!(exit.code, Some(1));
  assert!(
    exit.errors.contains("hands.rs") && !exit.errors.contains("window"),
    "{}",
    exit.errors
  );
}

#[test]
fn hands_take_no_order_that_they_do_not_know() {
  let mut hands = Command::new(PROGRAM);
  #[cfg(windows)]
  hands.creation_flags(CREATE_NO_WINDOW);
  let mut hands = hands
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
  std::io::Write::write_all(&mut hands.stdin.as_mut().unwrap(), b"{\"walk\":1}\n").unwrap();
  let mut errors = String::new();
  hands.stderr.take().unwrap().read_to_string(&mut errors).unwrap();
  assert!(errors.starts_with("It got an order that it does not know"), "{errors}");
  assert_eq!(hands.wait().unwrap().code(), Some(1));
}

#[test]
fn hands_made_up_are_refused_like_real_ones() {
  let world = MadeUp::new();
  let app = world.app("Notes");
  let window = world.window(&app, "a.txt", [field("Name", ""), button("Save"), password("Word")]);
  world.when_pressed("Save", {
    let window = window.clone();
    move |world| world.removes(&window, "Name")
  });
  let listening = Rc::new(Listening::default());
  let call = listening.call(MINUTE);
  let (mut look, mut act) = (world.look().unwrap(), world.act(&call).unwrap());
  let seen = look.look(&window, &Wanted::default()).unwrap();
  assert_eq!(
    seen.text,
    "1 window \"a.txt\"\n  2 field \"Name\" = \"\" [set]\n  3 button \"Save\" [press]\n  4 field \"Word\" [set]\n"
  );
  let at = Target::Control;
  let mut does = |action: Action| act.act(&mut *look, &window, &action);

  let word = does(Action::Set {
    target: at(4),
    value: "secret".into(),
  });
  assert!(matches!(word, Err(Trouble::Refused(why)) if why.contains("password")));
  let nobody = does(Action::Press(at(9)));
  assert!(matches!(nobody, Err(Trouble::Refused(why)) if why.starts_with("There is no control 9")));
  let typed = does(Action::Type("new".into())).unwrap();
  assert_eq!((typed.way, world.value("Name").as_deref()), (Way::Message, Some("new")));
  let other = does(Action::Press(at(2)));
  assert!(matches!(other, Err(Trouble::Renumbered(why)) if why.contains("So 2 is 6 now")));
  assert_eq!(does(Action::Press(at(6))).unwrap().way, Way::Control);

  does(Action::Press(at(7))).unwrap();
  let gone = does(Action::Press(at(6)));
  assert!(matches!(gone, Err(Trouble::Renumbered(why)) if why.contains("it is gone")));
  let point = Target::Point {
    at: Point { x: 10, y: 10 },
    seen: seen.mark,
  };
  let click = Action::Click {
    target: point,
    button: Button::Left,
    times: 1,
    keys: String::new(),
  };
  assert_eq!(does(click), Err(Trouble::Changed));
  let since = look.since(&window, Some(seen.mark)).unwrap();
  assert_eq!(
    changes(&seen.tree, &since.tree, &[].into(), 1000),
    "9 window \"a.txt\"\n  10 button \"Save\" [press]\n  11 field \"Word\" [set]\nGone: field \"Name\".\n"
  );
  assert_eq!(look.has_changed(&window, since.mark), Ok(false));

  assert_eq!(world.hands_given_back(), 0);
  drop(act);
  assert_eq!((world.hands_given_back(), world.done().len()), (1, 3));
  assert!(listening.asked.borrow().is_empty());
  let did = listening.did.borrow();
  let did: Vec<_> = did.iter().map(|did| (&*did.app, &*did.what, did.done)).collect();
  let done = |way| Some(Done { way, arrived: true });
  let all = [
    ("Notes", "type", done(Way::Message)),
    ("Notes", "press 6", done(Way::Control)),
    ("Notes", "press 7", done(Way::Control)),
  ];
  assert_eq!(did, all);
  world.hangs(&app);
  assert!(matches!(look.mark(&window), Err(Trouble::Hangs { app }) if app == "Notes"));
  call.stop.now(Why::Esc);
  assert!(matches!(call.app(app), Err(Trouble::Stopped(Why::Esc))));
}

#[test]
fn hands_made_up_close_a_window_and_know_whose_it_is() {
  let world = MadeUp::new();
  let (app, other) = (world.app("Notes"), world.app("Mail"));
  let above = world.window(&other, "Inbox", []);
  let window = world.window(&app, "a.txt", [button("Close"), button("Save")]);
  world.when_pressed("Close", {
    let window = window.clone();
    move |world| world.closes(&window)
  });
  let call = Rc::new(Listening::default()).call(MINUTE);
  let (mut look, mut act) = (world.look().unwrap(), world.act(&call).unwrap());
  assert_eq!(look.is_of(&app, window.handle), Ok(true));
  assert_eq!(look.is_of(&app, above.handle), Ok(false));

  look.look(&window, &Wanted::default()).unwrap();
  let inside = |inside| Wanted {
    inside: Some(inside),
    ..Wanted::default()
  };
  assert!(matches!(look.look(&window, &inside(9)), Err(Trouble::Refused(_))));
  let seen = look.look(&window, &inside(3)).unwrap();
  assert_eq!(
    seen.text,
    "1 window \"a.txt\"\n  2 button \"Close\" [press]\n  3 button \"Save\" [press]\n"
  );
  let close = Action::Press(Target::Control(2));
  let done = act.act(&mut *look, &window, &close);
  assert!(matches!(done, Ok(Done { arrived: true, .. })), "{done:?}");
  assert_eq!(act.act(&mut *look, &window, &close), Err(Trouble::Closed));
}

#[test]
fn hands_put_nothing_into_the_log_that_was_typed_or_set() {
  let secret = || "secret".to_owned();
  let control = Target::Control(12);
  let point = |x| Target::Point {
    at: Point { x, y: 360 },
    seen: Mark(1),
  };
  let click = Action::Click {
    target: point(640),
    button: Button::Right,
    times: 2,
    keys: secret(),
  };
  let set = Action::Set {
    target: control,
    value: secret(),
  };
  let scroll = Action::Scroll {
    target: Target::Focus,
    down: 5,
    right: 0,
  };
  let drag = Action::Drag {
    from: point(1),
    to: point(2),
  };
  for (action, told) in [
    (Action::Press(control), "press 12"),
    (set, "set 12"),
    (click, "click [640, 360]"),
    (Action::Type(secret()), "type"),
    (Action::Key(secret()), "key"),
    (scroll, "scroll what has the focus"),
    (drag, "drag [1, 360] to [2, 360]"),
  ] {
    assert_eq!(action.to_string(), told);
  }
}

#[test]
fn hands_say_the_same_after_a_way_through_json() {
  let app = App {
    signer: None,
    ..notes()
  };
  for order in [
    Order::Run(Box::new(Run {
      who: Who {
        helper_of: Some("tester".into()),
        helper: Some(1),
        ..tester()
      },
      work: Work::List(vec![json!({"do": "press", "control": 12})]),
      view_context: 42,
      limit: Duration::from_millis(1500),
      sees: None,
      memory: Value::Null,
      last_number: 1_000_000,
    })),
    Order::Answer(Ok(())),
    Order::Answer(Err("two\nlines".to_owned().into())),
    Order::Watched(true),
  ] {
    let line = serde_json::to_string(&order).unwrap();
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(serde_json::from_str::<Order>(&line).unwrap(), order);
  }
  for news in [
    News::Ready,
    News::Asks(Wish::MouseAndKeyboard(app)),
    News::Did(Did {
      app: "Notes".into(),
      what: "start".into(),
      done: None,
    }),
    News::Does(Act::HasTheMouse(true)),
    News::End(End::failed("two\nlines")),
  ] {
    let line = serde_json::to_string(&news).unwrap();
    assert!(!line.contains('\n'), "{line}");
    assert_eq!(News::read(&line), Some(news));
  }
  assert_eq!(News::read("running 1 test"), None);
}
