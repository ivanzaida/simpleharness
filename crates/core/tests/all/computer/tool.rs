use std::env;
use std::fs::OpenOptions;
use std::io;
use std::path::Path;
use std::process;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use futures_util::future::BoxFuture;
use simpleharness_core::hands::{COMPUTER, Did, Done, News, Order, Program, Way, Wish, serve_with};
use simpleharness_core::tools::computer::{Allow, Form, Named, Proof, Start};
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::{ToolAnswer, Toolbox};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
  OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

use super::*;
use crate::door::wait_for_records;
use crate::support::computer::{Bench, inside, this_test};
use crate::support::project::{self, Project, call, refused};
use crate::support::windows::{EXPLORER, TERMINAL};

#[cfg(windows)]
const EDITOR: &str = r"C:\Windows\System32\notepad.exe";
#[cfg(windows)]
const EDITOR_IN_OTHER_WORDS: &str = r"c:\windows\system32\..\System32\NOTEPAD.EXE";
#[cfg(windows)]
const NOT_THE_EDITOR: &str = r"D:\notepad.exe";
#[cfg(not(windows))]
const EDITOR: &str = "/System/Applications/TextEdit.app";
#[cfg(not(windows))]
const EDITOR_IN_OTHER_WORDS: &str = "/system/Applications/../Applications/TEXTEDIT.app";
#[cfg(not(windows))]
const NOT_THE_EDITOR: &str = "/other/TextEdit.app";
const PROGRAM: &str = env!("CARGO_BIN_EXE_simpleharness-hands");
const HELPER: &str = "computer::tool::computer_helper_that_serves";
pub const SCRIPTS: &str = "scene:scripts";
pub const SLOW_HANDS: &str = "scene:slow-hands";
const SCRIPTS_THAT_NAME_THEIR_PROCESS: &str = "scene:scripts-that-name-their-process";
const NAMES_ITS_PROCESS: &str = "scene:names-its-process";
const ACTS_AFTER_A_STOP: &str = "scene:acts-after-a-stop";
pub const ENDS_BY_ESC: &str = "scene:ends-by-esc";
pub const HOLDS_THE_MOUSE: &str = "scene:holds-the-mouse";
/// It hears nothing, not even that its input is closed.
const DEAF: &str = "scene:deaf";
const SLOW_TO_LET_GO: Duration = Duration::from_millis(500);

#[test]
#[ignore = "started by other tests"]
fn computer_helper_that_serves() {
  let scene = env::args().find(|argument| argument.starts_with("scene:"));
  // What the test program itself has printed by now is on a line without an end.
  println!();
  match scene.as_deref() {
    Some(SCRIPTS | SLOW_HANDS) => serve_with(move || {
      if scene.as_deref() == Some(SLOW_HANDS) {
        thread::sleep(Duration::from_millis(800));
      }
      let (world, app) = notes();
      for name in ["Notes too", "My  Terminal"] {
        world.has_app(App {
          name: name.into(),
          program: Program::File(TERMINAL.into()),
          signer: None,
        });
      }
      world.has_app(App {
        name: "Mail".into(),
        program: Program::File(r"C:\Tools\Mail.exe".into()),
        signer: None,
      });
      world.has_app(App {
        name: "Explorer".into(),
        program: Program::File(EXPLORER.into()),
        signer: None,
      });
      if let Some(path) = env::args().find_map(|arg| arg.strip_prefix("unsigned:").map(String::from)) {
        let unsigned = App {
          name: "Unsigned".into(),
          program: Program::File(path),
          signer: None,
        };
        world.has_app(unsigned.clone());
        world.when_started(&unsigned.clone(), move |world| {
          world.window(&unsigned, "draft", [button("Send")]);
        });
      }
      world.window(&world.app("Paint"), "drawing", [button("Break")]);
      world.needs_input(&app);
      if let Some(folder) = env::args().find_map(|arg| arg.strip_prefix("handoff:").map(std::path::PathBuf::from)) {
        let marker = folder.join(process::id().to_string());
        world.when_given_back(move |_| std::fs::write(&marker, "restored").unwrap());
        world.when_typed(move |_| std::fs::write(folder.join("typing"), "").unwrap());
      }
      world.when_pressed("Break", |_| panic!("this stands in a window"));
      let mut scripts = Scripts::new(Box::new(world));
      Box::new(move |run, call| scripts.run(run, call))
    }),
    Some(SCRIPTS_THAT_NAME_THEIR_PROCESS) => serve_with(|| {
      let mut scripts = Scripts::new(Box::new(notes().0));
      Box::new(move |run, call| {
        let end = scripts.run(run, call);
        End {
          text: format!("{}\n{}", process::id(), end.text),
          ..end
        }
      })
    }),
    Some(NAMES_ITS_PROCESS) => serve_with(|| {
      Box::new(|_, _| End {
        failed: false,
        ..End::failed(process::id())
      })
    }),
    Some(ACTS_AFTER_A_STOP) => serve_with(|| {
      Box::new(|_, call| {
        call.did(&did("press 2"));
        let stopped = call.app(MadeUp::new().app("Notes"));
        thread::sleep(SLOW_TO_LET_GO);
        call.did(&did("press 3"));
        End::failed(stopped.unwrap_err())
      })
    }),
    Some(ENDS_BY_ESC) => serve_with(|| {
      Box::new(|_, call| {
        let went = call
          .app(MadeUp::new().app("Notes"))
          .and_then(|_| call.stop.wait(MINUTE / 60));
        went.unwrap();
        End {
          by_esc: true,
          ..End::failed(Why::Esc)
        }
      })
    }),
    Some(HOLDS_THE_MOUSE) => {
      let code = script_once_it_has_the_mouse();
      let (does, file) = code.split_once(' ').unwrap();
      let alone = || {
        let mut options = OpenOptions::new();
        let file = options.write(true).create(true).truncate(true).open(file)?;
        file.try_lock()?;
        io::Result::Ok(file)
      };
      if does == "holds" {
        let _held = alone().unwrap();
        thread::sleep(60 * MINUTE);
      }
      // Windows can take a moment to clear up after a program that was ended.
      let began = Instant::now();
      while alone().is_err() {
        assert!(began.elapsed() < MINUTE / 60, "another one still has the mouse");
        thread::yield_now();
      }
      let end = End {
        failed: false,
        ..End::failed("")
      };
      says(&News::End(end));
      thread::sleep(MINUTE);
    }
    Some(DEAF) => {
      says(&News::Ready);
      io::stdin().read_line(&mut String::new()).unwrap();
      says(&News::Did(did("press 2")));
      says(&News::Asks(Wish::App(MadeUp::new().app("Notes"))));
      thread::sleep(60 * MINUTE);
    }
    _ => {}
  }
}

fn says(news: &News) {
  println!("{}", serde_json::to_string(news).unwrap());
}

fn script_once_it_has_the_mouse() -> String {
  let app = MadeUp::new().app("Notes");
  let mut code = String::new();
  let mut wishes = vec![Wish::MouseAndKeyboard(app.clone()), Wish::App(app)];
  says(&News::Ready);
  for line in io::stdin().lines() {
    match serde_json::from_str(&line.unwrap()).unwrap() {
      Order::Watched(_) => continue,
      Order::Run(run) => match run.work {
        Work::Script(script) => code = script,
        Work::List(_) => panic!("it is a script"),
      },
      Order::Answer(answer) => answer.unwrap(),
    }
    match wishes.pop() {
      Some(wish) => says(&News::Asks(wish)),
      None => return code,
    }
  }
  panic!("nobody has given it the mouse")
}

pub fn did(what: &str) -> Did {
  let real = Done {
    way: Way::Real,
    arrived: true,
  };
  Did {
    app: "Notes".into(),
    what: what.into(),
    done: Some(real),
  }
}

struct Asked {
  asked: UnboundedSender<Wish>,
  refuses: Vec<Wish>,
  answers: bool,
}

impl Allow for Asked {
  fn may<'a>(&'a self, _who: &'a Who, wish: &'a Wish) -> BoxFuture<'a, Result<(), String>> {
    let _ = self.asked.send(wish.clone());
    let is_refused = self.refuses.contains(wish);
    let answers = self.answers;
    Box::pin(async move {
      if !answers {
        std::future::pending::<()>().await;
      }
      if is_refused {
        return Err("The user has said no.".into());
      }
      Ok(())
    })
  }
}

struct Chat {
  project: Project,
  asked: UnboundedReceiver<Wish>,
  _bench: Bench,
}

impl Chat {
  async fn with(hands: Start, proof: Proof, asked: UnboundedReceiver<Wish>) -> Self {
    let bench = Bench::new(hands, proof).await;
    Self {
      project: Project::with_tools(vec![bench.tool(None)]),
      asked,
      _bench: bench,
    }
  }

  async fn new(scene: &str) -> Self {
    let answers = [SCRIPTS, SCRIPTS_THAT_NAME_THEIR_PROCESS].contains(&scene);
    Self::allowing(scene, Vec::new(), answers).await
  }

  async fn allowing(scene: &str, refuses: Vec<Wish>, answers: bool) -> Self {
    let (tell, asked) = unbounded_channel();
    let allow = Asked {
      asked: tell,
      refuses,
      answers,
    };
    Self::with(made_up(scene), proof(Arc::new(allow), Form::Script), asked).await
  }

  async fn real(form: Form) -> Self {
    let (_, asked) = unbounded_channel();
    Self::with(real(), names_nothing(form), asked).await
  }

  async fn runs(&self, code: &str) -> ToolAnswer {
    let given = json!({"code": code, "description": "a test", "timeout": 60});
    self.project.call("computer", given).await
  }

  fn asked(&mut self) -> Vec<Wish> {
    let mut all = Vec::new();
    while let Ok(wish) = self.asked.try_recv() {
      all.push(wish);
    }
    all
  }
}

pub fn made_up(scene: &str) -> Start {
  this_test(HELPER, scene)
}

fn proof(allow: Arc<dyn Allow>, form: Form) -> Proof {
  let sees = Some(LARGEST);
  Proof { allow, form, sees }
}

/// Of a call that was stopped `press 3` is done only after [`SLOW_TO_LET_GO`].
pub fn that_acts_after_a_stop() -> (Start, Proof, UnboundedReceiver<Wish>) {
  let (tell, asked) = unbounded_channel();
  let allow = Asked {
    asked: tell,
    refuses: Vec::new(),
    answers: false,
  };
  let proof = proof(Arc::new(allow), Form::Script);
  (made_up(ACTS_AFTER_A_STOP), proof, asked)
}

fn real() -> Start {
  Start {
    program: PROGRAM.into(),
    arguments: Vec::new(),
  }
}

fn names_nothing(form: Form) -> Proof {
  proof(Arc::new(Named(Vec::new())), form)
}

#[track_caller]
fn succeeds(answer: ToolAnswer) -> String {
  inside(&project::succeeds(answer)).into()
}

#[tokio::test]
async fn computer_goes_from_a_call_to_the_window_and_back() {
  let mut chat = Chat::new(SCRIPTS).await;
  let answer = chat
    .runs(&format!(
      "{WINDOW}\nshow(win.look({{ picture: true }}));\nwin.set(2, 'typed'); memory.name = 'kept'"
    ))
    .await;
  assert_eq!(
    inside(&answer.text),
    format!(
      "{NOTES}\n[Picture 1: \"a.txt\" of Notes, 400 x 300]\n\n\
       Changed in \"a.txt\" of Notes:\nWith the same number as before: field \"Name\" = \"typed\"\n\n\
       With the mouse and keyboard of the user: line 3 set 2.\n\n[Picture 2: \"a.txt\" of Notes, 400 x 300]"
    )
  );
  assert!(!answer.failed);
  let pictures: Vec<_> = answer.images.iter().map(|picture| &*picture.bytes).collect();
  assert_eq!(pictures, [b"a.txt", b"a.txt"]);
  let app = MadeUp::new().app("Notes");
  assert_eq!(chat.asked(), [Wish::App(app.clone()), Wish::MouseAndKeyboard(app)]);

  let log = chat.project.log();
  assert_eq!(log[1].actions, [did("set 2")]);
  assert!(log.iter().all(|record| record.answer.is_empty()));
  let logged = serde_json::to_string(&log).unwrap();
  for private in ["a.txt", "Name", "old", "Save", "Word"] {
    assert!(!logged.contains(private), "{logged}");
  }
  assert_eq!(log[1].arguments["description"], "a test");

  // The program is the same one, for it knows the numbers.
  succeeds(chat.runs(&format!("{WINDOW} win.press(3); show(memory.name)")).await);
  let given = json!({"code": "return memory", "description": "a test"});
  let another = chat.project.tools.call("another", call("computer", given)).await;
  assert_eq!(succeeds(another), "{}");
  assert_eq!(succeeds(chat.runs("return memory").await), "{\"name\":\"kept\"}");
}

#[tokio::test]
async fn computer_takes_no_for_an_answer() {
  let app = MadeUp::new().app("Notes");
  let mut chat = Chat::allowing(SCRIPTS, vec![Wish::MouseAndKeyboard(app.clone())], true).await;
  let answer = chat.runs(&format!("{WINDOW} show(win.look()); win.press(3)")).await;
  assert!(answer.failed && answer.text.contains(NOTES), "{}", answer.text);
  assert!(inside(&answer.text).starts_with("Failed in line 1: The user has said no. Nothing was done before that."));
  assert_eq!(chat.asked().len(), 2);
  assert!(chat.project.log()[1].actions.is_empty());

  // Nobody is asked for a terminal, whatever it calls itself.
  let answer = chat.runs("computer.open('Notes too')").await;
  refused(answer, "Notes too is a terminal");
  assert!(chat.asked().is_empty());
}

#[tokio::test]
async fn computer_runs_scripts_in_its_real_program() {
  let chat = Chat::real(Form::Script).await;
  assert_eq!(succeeds(chat.runs("show('one'); return await 2").await), "one\n2");
  let runs = |code: &str, seconds: u32| {
    let given = json!({"code": code, "description": "a test", "timeout": seconds});
    chat.project.call("computer", given)
  };
  refused(runs("while (true) {}", 1).await, "The time for this call was over");
  refused(chat.runs("null.a").await, "Failed in line 1: TypeError");
  succeeds(chat.runs("memory.a = 1").await);
  assert_eq!(succeeds(chat.runs("return memory").await), "{\"a\":1}");

  // The engine cannot stop this one.
  let began = Instant::now();
  let answer = runs("memory.a = 2; new Array(4294967295).sort()", 1).await;
  refused(answer, "This was not over 10 seconds after its time of 1 seconds");
  assert!(began.elapsed() < MINUTE / 2);
  assert_eq!(succeeds(chat.runs("return memory").await), "{\"a\":1}");
}

#[tokio::test]
async fn computer_says_when_its_program_breaks_and_starts_another() {
  let chat = Chat::new(SCRIPTS).await;
  let paint = "const win = computer.open('Paint').window(); show(win.look()); win.press(";
  let looked = chat.runs(&format!("memory.a = 1; {paint}99)")).await;
  let number = last_number(&looked.text, "Break");
  let answer = chat.runs(&format!("{paint}{number})")).await;
  assert!(!answer.text.contains("this stands in a window"), "{}", answer.text);
  refused(
    answer,
    &format!(
      "The program that works in the apps broke off in the middle of this. What it had shown is lost. Done before that: \
       press {number} (Paint)."
    ),
  );
  assert_eq!(chat.project.log()[3].actions.len(), 1);
  assert_eq!(succeeds(chat.runs("return memory").await), "{\"a\":1}");
  refused(
    chat.runs(&format!("{WINDOW} win.press(3)")).await,
    "There is no control 3 in what you have seen of this window. Look at all of it.",
  );
}

#[tokio::test]
async fn computer_notices_that_its_program_has_ended_between_two_calls() {
  let chat = Chat::new(NAMES_ITS_PROCESS).await;
  let first: u32 = succeeds(chat.runs("1").await).parse().unwrap();
  end_the_process(first);
  let second = succeeds(chat.runs("1").await);
  assert_ne!(second.parse(), Ok(first));
  assert_eq!(succeeds(chat.runs("1").await), second);
}

#[cfg(windows)]
fn end_the_process(id: u32) {
  // SAFETY: the handle is closed once, after its last use.
  unsafe {
    let process = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, id);
    assert!(TerminateProcess(process, 1) != 0);
    assert_eq!(WaitForSingleObject(process, 10_000), WAIT_OBJECT_0);
    CloseHandle(process);
  }
}

#[cfg(not(windows))]
fn end_the_process(id: u32) {
  // It is a child of ours, and whoever has started it clears it away later.
  // SAFETY: the calls take numbers, and `about` outlives them.
  unsafe {
    assert_eq!(libc::kill(id.cast_signed(), libc::SIGKILL), 0);
    let mut about = std::mem::zeroed();
    assert_eq!(
      libc::waitid(libc::P_PID, id, &mut about, libc::WEXITED | libc::WNOWAIT),
      0
    );
  }
}

#[tokio::test]
async fn computer_gives_no_number_again_that_a_program_before_has_given() {
  let chat = Chat::new(SCRIPTS_THAT_NAME_THEIR_PROCESS).await;
  let look = format!("{WINDOW} show(win.look()); memory.save = 3");
  let looked = succeeds(chat.runs(&look).await);
  assert_eq!(last_number(&looked, "Save"), 3);
  end_the_process(looked.lines().next().unwrap().parse().unwrap());
  for number in ["3", "memory.save"] {
    let pressed = chat.runs(&format!("{WINDOW} win.look(); win.press({number})")).await;
    refused(pressed, "There is no control 3 in what you have seen of this window");
  }
  let now = last_number(&succeeds(chat.runs(&look).await), "Save");
  assert!(now > 3, "{now}");
  succeeds(chat.runs(&format!("{WINDOW} win.press({now})")).await);
}

#[tokio::test]
async fn computer_notes_what_is_still_done_after_a_stop() {
  let mut chat = Chat::new(ACTS_AFTER_A_STOP).await;
  stop_at_the_question(&mut chat).await;
  wait_for_records(&chat.project, 2).await;
  let log = chat.project.log();
  assert_eq!(log[1].actions, [did("press 2"), did("press 3")]);
}

#[tokio::test]
async fn computer_does_not_hold_the_log_for_a_program_that_does_not_end() {
  let mut chat = Chat::new(DEAF).await;
  stop_at_the_question(&mut chat).await;
  let began = Instant::now();
  wait_for_records(&chat.project, 2).await;
  assert!(began.elapsed() < Duration::from_secs(6), "{:?}", began.elapsed());
  assert_eq!(chat.project.log()[1].actions, [did("press 2")]);
  // Another room can have it as soon as this one is gone.
  let Project { tools, folder } = chat.project;
  drop(tools);
  while ToolLog::open(&folder.path().join("log.jsonl")).is_err() {
    assert!(began.elapsed() < Duration::from_secs(6), "{:?}", began.elapsed());
    tokio::task::yield_now().await;
  }
}

async fn stop_at_the_question(chat: &mut Chat) {
  let given = json!({"code": "1", "description": "a test"});
  let work = chat.project.call("computer", given);
  tokio::select! {
    answer = work => panic!("{answer:?}"),
    wish = timeout(MINUTE, chat.asked.recv()) => assert!(wish.unwrap().is_some()),
  }
}

#[tokio::test]
async fn computer_says_when_its_program_cannot_be_started() {
  let (_, asked) = unbounded_channel();
  let none = Start {
    program: env::temp_dir().join("simpleharness-none.exe"),
    arguments: Vec::new(),
  };
  let chat = Chat::with(none, names_nothing(Form::Script), asked).await;
  refused(
    chat.runs("1").await,
    &format!("The apps on this {COMPUTER} cannot be used: "),
  );

  // It ends at once, for no test has this name.
  let (_, asked) = unbounded_channel();
  let ends = Start {
    program: env::current_exe().unwrap(),
    arguments: vec!["--exact".into(), "none".into()],
  };
  let chat = Chat::with(ends, names_nothing(Form::Script), asked).await;
  refused(chat.runs("1").await, "simpleharness-hands ended before it had started");
}

#[tokio::test]
async fn computer_takes_a_script_or_a_list_as_it_was_set_up() {
  let chat = Chat::real(Form::Script).await;
  for (given, wrong) in [
    (json!({"description": "a test"}), "code"),
    (json!({"code": " ", "description": "a test"}), "`code` is empty."),
    (json!({"code": "1", "description": "a test", "timeout": 0}), "timeout"),
    (json!({"code": "1", "description": "a test", "actions": []}), "actions"),
  ] {
    refused(chat.project.call("computer", given).await, wrong);
  }
  let definition = chat.project.tools.definitions();
  let computer = definition.iter().find(|tool| tool.name == "computer").unwrap();
  assert_eq!(computer.parameters["required"], json!(["code"]));
  for given in [
    json!({"code": "return 1"}),
    json!({"code": "return 1", "description": null}),
    json!({"code": "return 1", "description": " \n"}),
  ] {
    assert_eq!(succeeds(chat.project.call("computer", given).await), "1");
  }
  let chat = Chat::real(Form::List).await;
  for given in [
    json!({"actions": [{"do": "walk"}]}),
    json!({"actions": [{"do": "walk"}], "description": " "}),
  ] {
    let answer = chat.project.call("computer", given).await;
    refused(answer, "Failed in action 1: There is no `walk`.");
  }
  let list = |actions: Value| json!({"actions": actions, "description": "a test"});
  refused(
    chat.project.call("computer", list(json!([]))).await,
    "`actions` is empty.",
  );
  let answer = chat.project.call("computer", list(json!([{"do": "walk"}]))).await;
  refused(answer, "Failed in action 1: There is no `walk`.");
}

#[tokio::test]
async fn computer_allows_the_programs_that_are_named_and_not_their_names() {
  let named = Named(vec![
    Program::File(EDITOR.into()),
    Program::AppId("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into()),
  ]);
  let app = |name: &str, program: Program| App {
    name: name.into(),
    program,
    signer: None,
  };
  let same = app("Anything", Program::File(EDITOR_IN_OTHER_WORDS.into()));
  let other = app("Notepad", Program::File(NOT_THE_EDITOR.into()));
  for wish in [Wish::App, Wish::MouseAndKeyboard] {
    assert_eq!(named.may(&who("tester"), &wish(same.clone())).await, Ok(()));
    assert_eq!(
      named.may(&who("tester"), &wish(other.clone())).await,
      Err(format!(
        "Notepad is not one of the apps that may be used here. These are: {}, \
           Microsoft.WindowsCalculator_8wekyb3d8bbwe!App.",
        Path::new(EDITOR).file_name().unwrap().display()
      ))
    );
  }
}

#[tokio::test]
async fn computer_is_described_in_as_much_as_a_model_gets() {
  /// Claude Code cuts what is longer.
  const LONGEST: usize = 4096;
  for form in [Form::Script, Form::List] {
    for sees in [Some(LARGEST), None] {
      let proof = Proof {
        sees,
        ..names_nothing(form)
      };
      let definition = Bench::new(real(), proof).await.tool(None).definition();
      let described = &definition.description;
      let length = described.chars().count();
      assert!(length <= LONGEST, "{length}");
      for word in ["picture", "point"] {
        assert_eq!(described.contains(word), sees.is_some(), "{word}: {described}");
      }
      let words = [
        "open", "apps", "window", "windows", "look", "press", "set", "click", "type", "key", "scroll", "drag",
      ];
      assert!(words.iter().all(|word| described.contains(word)), "{described}");
    }
  }
}

/// It opens a window on the screen. Of all apps this one can do no harm: it only counts.
#[tokio::test]
#[cfg(target_os = "macos")]
#[ignore = "opens the calculator on the screen and uses it, and needs the permissions of macOS"]
async fn live_computer_counts_with_the_calculator() {
  let (_, asked) = unbounded_channel();
  let named = Named(vec![Program::File("/System/Applications/Calculator.app".into())]);
  let chat = Chat::with(real(), proof(Arc::new(named), Form::Script), asked).await;
  let looked = chat
    .runs("show(computer.open('Calculator').window().look({ picture: true }))")
    .await;
  println!("{}", looked.text);
  assert!(!looked.failed, "{}", looked.text);
  assert_eq!(looked.images.len(), 1, "{}", looked.text);
  let code = "
    const win = computer.open('Calculator').window();
    for (const sign of '12*12=') win.key(sign);
    win.waitFor({ text: '144' }, 5);
    show(win.look());";
  let counted = chat.runs(code).await;
  println!("{}", counted.text);
  assert!(!counted.failed, "{}", counted.text);
  let closed = chat.runs("computer.open('Calculator').window().key('cmd+w')").await;
  assert!(!closed.failed, "{}", closed.text);
}

/// It opens a file of its own on the screen, and writes only into that.
#[tokio::test]
#[cfg(target_os = "macos")]
#[ignore = "opens TextEdit on the screen and writes into it, and needs the permissions of macOS"]
async fn live_computer_writes_and_saves_in_text_edit() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("simpleharness-live.txt");
  let lines: String = (1..=80).map(|line| format!("line {line}\n")).collect();
  std::fs::write(&file, lines).unwrap();
  let opened = std::process::Command::new("/usr/bin/open")
    .args(["-a", "TextEdit"])
    .arg(&file)
    .status();
  assert!(opened.unwrap().success());

  let (_, asked) = unbounded_channel();
  let named = Named(vec![Program::File("/System/Applications/TextEdit.app".into())]);
  let chat = Chat::with(real(), proof(Arc::new(named), Form::Script), asked).await;
  let ours = |code: &str| {
    format!(
      "const app = computer.open('TextEdit');
      const win = app.windows().find(win => win.title.includes('simpleharness-live'));
      const number = (look, name) => look.split('\\n').find(line => name.test(line)).match(/\\d+/)[0];
      {code}"
    )
  };
  let steps = [
    "show(win.look({ picture: true }));",
    "const pane = () => number(win.look(), /\\d+ pane /); win.scroll(pane(), { down: 10 }); win.waitFor({ gone: 'at 0 %' }, 5);
     win.scroll(pane(), { up: 30 }); show(win.look({ picture: true }));",
    "win.drag([20, 60], [300, 200]); show(win.look({ picture: true }));",
    "win.click([200, 120]); win.key('cmd+a'); win.type('Привіт, Mac! 12×12 = \"144\" 🙂\\nSecond line');
     win.waitFor({ text: 'Second line' }, 5); show(win.look({ picture: true }));",
    "const menu = number(win.look(), /menu item \"File\"/); const save = number(win.look({ inside: menu }), /\\d+ menu item \"Save/);
     win.press(save);",
    "win.key('alt+shift+cmd+s'); win.waitFor({ control: 'Cancel' }, 5); show(win.look());",
    "win.press(number(win.look(), /button \"Cancel\"/)); win.waitFor({ gone: 'Cancel' }, 5);",
  ];
  for step in steps {
    let done = chat.runs(&ours(step)).await;
    println!("{}", done.text);
    assert!(!done.failed, "{}", done.text);
  }
  let closed = chat.runs(&ours("win.key('cmd+w');")).await;
  assert!(!closed.failed, "{}", closed.text);
  let saved = std::fs::read_to_string(&file).unwrap();
  assert_eq!(saved, "Привіт, Mac! 12×12 = \"144\" 🙂\nSecond line");
}

/// It opens a window on the screen. Of all apps this one can do no harm: it only collects characters.
#[tokio::test]
#[cfg(windows)]
#[ignore = "opens the character map on the screen and writes into it"]
async fn live_computer_writes_into_the_character_map() {
  let (_, asked) = unbounded_channel();
  let named = Named(vec![Program::File(r"C:\Windows\System32\charmap.exe".into())]);
  let chat = Chat::with(real(), proof(Arc::new(named), Form::Script), asked).await;
  let looked = chat
    .runs("show(computer.open('charmap').window().look({ picture: true }))")
    .await;
  assert_eq!(looked.images.len(), 1, "{}", looked.text);
  let code = "
    const win = computer.open('charmap').window();
    const field = win.look().split('\\n').find(line => /^\\s*\\d+ (field|document) /.test(line));
    win.set(field.match(/\\d+/)[0], 'simpleharness');
    win.waitFor({ text: 'simpleharness' }, 5);
    win.key('alt+f4');";
  let wrote = chat.runs(code).await;
  assert!(!wrote.failed, "{}", wrote.text);
  assert!(!chat.project.log()[3].actions.is_empty());
}
