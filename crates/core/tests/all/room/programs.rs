use std::sync::Mutex;

use simpleharness_core::tools::ToolAnswer;
use simpleharness_core::tools::log::Decided;
use simpleharness_link::approval::{FarReaching, Part};
use simpleharness_link::chat::{Compacted, Message, SuggestionStage};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::Until;
use simpleharness_link::on_screen::{Asks, Order};
use simpleharness_link::question::ProposedPlan;
use simpleharness_link::settings::{NewAccount, deepseek};
use simpleharness_link::tools::{Became, OfProgram, Refusal};

use super::office::BLIND;
use super::*;
use crate::support::computer::{Drawn, inside};

const A_SHELL: &str = if cfg!(windows) {
  r"C:\Windows\System32\cmd.exe"
} else {
  "/bin/zsh"
};
const LOOKS: &str = "show(computer.open('Notes').window().look());";
const SETS: &str =
  "const win = computer.open('Notes').window(); win.set(win.waitFor({ control: 'Name' }, 5), 'typed');";
const PAINTS: &str = "show(computer.open('Paint').window().look());";
const TERMINAL: &str = "computer.open('My  Terminal')";

type Heard = Arc<Mutex<Vec<ToolAnswer>>>;

fn script(code: &str) -> Value {
  json!({"code": code, "description": "a test"})
}

fn runs(all: &[&'static str], heard: &Heard) -> Scene {
  let (all, heard) = (all.to_vec(), heard.clone());
  scene(async move |stage: Stage| {
    for code in all {
      let answer = stage.uses("computer", script(code)).await;
      heard.lock().unwrap().push(answer);
    }
  })
}

struct Using {
  office: Office,
  room: Arc<Room>,
  screen: Screen,
  heard: Heard,
}

impl Using {
  async fn new(mode: Mode) -> Self {
    Self::with_office(Office::new(&[]).await, mode).await
  }

  async fn with_office(office: Office, mode: Mode) -> Self {
    office.change(Change::Programs(true)).await;
    let room = office.room(mode).await;
    Self {
      screen: Screen::of(&room),
      heard: Heard::default(),
      office,
      room,
    }
  }

  async fn begins(&self, account: &str, text: &str, all: &[&'static str]) {
    self.office.cast.plays(account, runs(all, &self.heard));
    self
      .room
      .say(message(text), &with(account), None, &CancellationToken::new())
      .await
      .unwrap();
  }

  async fn answers(&mut self, decision: Decision) -> Need {
    let (number, approval) = self.screen.approval().await;
    assert!(approval.offers.is_empty(), "{:?}", approval.offers);
    assert_eq!(approval.call.tool, "computer");
    let [need] = <[Need; 1]>::try_from(approval.needs).unwrap();
    self.room.answer(number, Reply::Decision(decision)).await.unwrap();
    need
  }

  async fn allows(&mut self) -> Need {
    self.answers(Decision::Allow { offer: None }).await
  }

  /// Nobody may be asked on the way.
  async fn done(&mut self) -> Vec<What> {
    let seen = self.screen.done().await;
    let asked = seen.iter().any(|what| matches!(what, What::Asked { .. }));
    assert!(!asked, "{seen:#?}");
    seen
  }

  fn heard(&self) -> Vec<ToolAnswer> {
    std::mem::take(&mut *self.heard.lock().unwrap())
  }

  fn all_went_well(&self) {
    self.heard().into_iter().for_each(|answer| drop(succeeds(answer)));
  }
}

fn no() -> Decision {
  Decision::Deny {
    why: Some("Not in there.".into()),
  }
}

fn programs(seen: &[What]) -> Vec<(&str, &str, Option<u32>, Became)> {
  let programs = seen.iter().filter_map(|what| match what {
    What::Program(OfProgram {
      call,
      helper,
      name,
      became,
    }) => Some((&**call, &**name, *helper, *became)),
    _ => None,
  });
  programs.collect()
}

fn is_of_notes(need: &Need) -> bool {
  matches!(need, Need::App { name, .. } if name == "Notes")
}

#[tokio::test]
async fn room_asks_once_for_a_program_and_once_for_the_mouse() {
  for mode in [Mode::Read, Mode::Write] {
    let mut using = Using::new(mode).await;
    using.begins(CLAUDE, "Go.", &[LOOKS, SETS, SETS]).await;
    let expected = Need::App {
      name: "Notes".into(),
      maker: Some("Contoso".into()),
      file: r"C:\Program Files\Notes\Notes.exe".into(),
      far_reaching: None,
      script: Part::Whole(LOOKS.into()),
    };
    assert_eq!(using.allows().await, expected, "{mode:?}");
    let mouse = Need::MouseAndKeyboard {
      script: Part::Whole(SETS.into()),
    };
    assert_eq!(using.allows().await, mouse);
    let seen = using.done().await;
    assert_eq!(programs(&seen), [("call_3", "Notes", None, Became::Used)]);
    using.all_went_well();

    // The other agents of the chat, and a helper.
    let account = NewAccount {
      name: "Team".into(),
      agent: deepseek(),
      key: None,
      model: None,
      effort: None,
    };
    let settings = &using.office.parts.settings;
    let deepseek = settings.change(Change::AddAccount(account)).await.unwrap().unwrap();
    for account in [CODEX, &deepseek] {
      using.begins(account, "Go on.", &[SETS]).await;
      using.done().await;
      using.all_went_well();
    }
    using
      .office
      .cast
      .plays_for(CODEX, "Write.", runs(&[SETS], &using.heard));
    let delegates = async |stage: Stage| {
      succeeds(
        stage
          .uses("delegate", json!({"agent": "Codex", "task": "Write."}))
          .await,
      );
    };
    using.office.cast.plays(CLAUDE, scene(delegates));
    let room = using.room.clone();
    room
      .say(message("Hand it on."), &with(CLAUDE), None, &CancellationToken::new())
      .await
      .unwrap();
    let seen = using.done().await;
    assert_eq!(programs(&seen), [("call_1", "Notes", Some(1), Became::Used)]);
    using.all_went_well();

    let log = using.office.log(using.room.chat().id());
    let decided = log.iter().filter_map(|record| {
      let needed = record.needed.as_deref()?;
      Some((needed.rsplit('\\').next().unwrap(), record.decided?))
    });
    let expected = [
      ("Notes.exe", Decided::Person),
      ("Notes.exe", Decided::Earlier),
      ("mouse and keyboard", Decided::Person),
      ("Notes.exe", Decided::Earlier),
      ("mouse and keyboard", Decided::Earlier),
    ];
    assert_eq!(decided.take(5).collect::<Vec<_>>(), expected);
  }
}

#[tokio::test]
async fn room_checks_an_unsigned_program_after_approval_and_between_calls() {
  const OPEN: &str = "show(computer.open('Unsigned').window().title)";
  let mut using = Using::with_office(Office::with_unsigned_app().await, Mode::Write).await;
  let file = using.office.path("app/Unsigned.exe");
  using.begins(CLAUDE, "Open.", &[OPEN]).await;
  let (number, approval) = using.screen.approval().await;
  assert!(matches!(&approval.needs[..], [Need::App { maker: None, .. }]));
  fs::write(&file, "other").unwrap();
  using
    .room
    .answer(number, Reply::Decision(Decision::Allow { offer: None }))
    .await
    .unwrap();
  assert_eq!(programs(&using.done().await)[0].3, Became::NeverAllowed);
  refused(using.heard().remove(0), "program changed");
  assert!(
    using
      .office
      .log(using.room.chat().id())
      .iter()
      .all(|record| record.actions.is_empty())
  );

  using.begins(CLAUDE, "Again.", &[OPEN, OPEN]).await;
  using.allows().await;
  using.done().await;
  using.all_went_well();
  fs::write(&file, "third").unwrap();
  using.begins(CLAUDE, "Once more.", &[OPEN]).await;
  let (number, _) = using.screen.approval().await;
  fs::copy(A_SHELL, &file).unwrap();
  using
    .room
    .answer(number, Reply::Decision(Decision::Allow { offer: None }))
    .await
    .unwrap();
  let seen = using.done().await;
  assert_eq!(programs(&seen)[0].3, Became::NeverAllowed);
  assert!(using.heard()[0].failed);
}

#[tokio::test]
async fn room_never_lets_some_programs_be_used_in_any_mode() {
  for mode in [Mode::Read, Mode::Write, Mode::Autopilot] {
    let mut using = Using::new(mode).await;
    using.begins(CLAUDE, "Go.", &[TERMINAL]).await;
    let seen = using.done().await;
    assert_eq!(
      programs(&seen),
      [
        ("call_1", "My Terminal", None, Became::NeverAllowed),
        ("call_1", "My Terminal", None, Became::EndedBy(Refusal::Rule)),
      ]
    );
    refused(using.heard().remove(0), "My  Terminal is a terminal");
  }
}

#[tokio::test]
async fn room_only_reports_the_refusal_that_ended_the_script() {
  let mut using = Using::new(Mode::Write).await;
  let export = r#"try { computer.open("Mail") } catch {} throw new Error("Permission denied. Export failed.")"#;
  using.begins(CLAUDE, "Export.", &[export]).await;
  using.answers(no()).await;
  assert_eq!(
    programs(&using.done().await),
    [("call_1", "Mail", None, Became::Denied)]
  );
  refused(using.heard().remove(0), "Permission denied. Export failed.");

  let again = "try { computer.open('Mail') } catch (error) {
    try { computer.open('My  Terminal') } catch {}
    throw error;
  }";
  using.begins(CLAUDE, "Again.", &[again]).await;
  using.answers(no()).await;
  let seen = using.done().await;
  assert_eq!(
    programs(&seen),
    [
      ("call_1", "Mail", None, Became::Denied),
      ("call_1", "My Terminal", None, Became::NeverAllowed),
      ("call_1", "Mail", None, Became::EndedBy(Refusal::User)),
    ]
  );
  refused(using.heard().remove(0), "Not in there.");
}

#[tokio::test]
async fn room_reports_when_a_script_ends_for_lack_of_mouse_and_keyboard_access() {
  let mut using = Using::new(Mode::Write).await;
  using.begins(CLAUDE, "Write.", &[SETS]).await;
  assert!(is_of_notes(&using.allows().await));
  assert!(matches!(using.answers(no()).await, Need::MouseAndKeyboard { .. }));
  assert_eq!(
    programs(&using.done().await),
    [("call_1", "", None, Became::EndedBy(Refusal::MouseAndKeyboard)),]
  );
  refused(using.heard().remove(0), "Not in there.");
}

/// macOS lets nobody keep a file from whoever has it open.
#[cfg(windows)]
#[tokio::test]
async fn room_a_log_failure_after_allow_blocks_the_action_without_reporting_a_denial() {
  for code in ["computer.open('Mail')", SETS] {
    let mut using = Using::new(Mode::Write).await;
    using.begins(CLAUDE, "Go.", &[code]).await;
    if code == SETS {
      assert!(is_of_notes(&using.allows().await));
    }
    let (number, approval) = using.screen.approval().await;
    if code == SETS {
      assert!(matches!(&approval.needs[..], [Need::MouseAndKeyboard { .. }]));
    } else {
      assert!(matches!(&approval.needs[..], [Need::App { name, .. }] if name == "Mail"));
    }
    let chat = using.room.chat().id();
    let held = fs::File::open(using.office.path(&format!("logs/{chat}.jsonl"))).unwrap();
    held.lock().unwrap();
    using
      .room
      .answer(number, Reply::Decision(Decision::Allow { offer: None }))
      .await
      .unwrap();
    let seen = using.done().await;
    held.unlock().unwrap();

    assert!(programs(&seen).is_empty(), "{seen:#?}");
    let answer = using.heard().remove(0);
    assert!(answer.failed);
    assert!(
      inside(&answer.text).contains("The tool log cannot be written"),
      "{}",
      answer.text
    );
    assert!(answer.text.ends_with(" ends -----"), "{}", answer.text);
  }
}

#[tokio::test]
async fn room_asks_nothing_in_autopilot_and_asks_again_after_it() {
  let mut using = Using::new(Mode::Autopilot).await;
  using.begins(CLAUDE, "Go.", &[SETS]).await;
  let seen = using.done().await;
  assert_eq!(programs(&seen), [("call_1", "Notes", None, Became::Used)]);
  using.all_went_well();
  using.room.set_mode(Mode::Write).await.unwrap();
  using.begins(CLAUDE, "Go on.", &[SETS]).await;
  assert!(is_of_notes(&using.allows().await));
  assert!(matches!(using.allows().await, Need::MouseAndKeyboard { .. }));
  using.done().await;
}

#[tokio::test]
async fn room_takes_a_no_to_a_program_and_asks_not_twice_in_a_call() {
  let mut using = Using::new(Mode::Write).await;
  let again = "try { computer.open('Notes') } catch {} show(computer.apps()); computer.open('Notes')";
  using.begins(CLAUDE, "Go.", &[again, LOOKS]).await;
  assert!(is_of_notes(&using.answers(no()).await));
  let need = using.answers(no()).await;
  assert!(matches!(need, Need::App { script: Part::Whole(script), .. } if script == LOOKS));
  let seen = using.done().await;
  assert_eq!(
    programs(&seen),
    [
      ("call_2", "Notes", None, Became::Denied),
      ("call_2", "Notes", None, Became::EndedBy(Refusal::User)),
    ]
  );
  for answer in using.heard() {
    assert!(answer.failed);
    let (_, after) = answer.text.rsplit_once(" ends -----").unwrap();
    assert_eq!(after.trim(), "The user said no to this call: Not in there.");
    assert!(inside(&answer.text).contains("Not in there."), "{}", answer.text);
  }
}

/// A yes is a part of what was said in the chat: who goes back to before it takes it back, and one that begins from there has none.
#[tokio::test]
async fn room_forgets_a_yes_that_somebody_goes_back_behind() {
  let mut using = Using::new(Mode::Write).await;
  using.begins(CLAUDE, "First.", &[LOOKS]).await;
  using.allows().await;
  using.done().await;
  using.begins(CLAUDE, "Second.", &[PAINTS, "memory.a = 1"]).await;
  using.allows().await;
  let second = using.screen.done().await;
  assert_eq!(programs(&second).len(), 1);
  let number = async |using: &Using, text: &str| super::back::number(&using.room, text).await;

  let before = number(&using, "Second.").await;
  using.room.go_back(before, Default::default()).await.unwrap();
  using.screen = Screen::of(&using.room);
  using.screen.done().await;
  using.heard();
  using
    .begins(CLAUDE, "Instead.", &["return memory", LOOKS, PAINTS])
    .await;
  let need = using.allows().await;
  assert!(matches!(need, Need::App { name, .. } if name == "Paint"));
  using.done().await;
  assert_eq!(inside(&succeeds(using.heard().remove(0))), "{}");

  let chats = &using.office.parts.chats;
  let until = Until::ThroughReply(using.room.chat().newest());
  let fork = chats.begin_from(using.room.chat().id(), until).await.unwrap().chat;
  using.room = using.office.open(fork.id).await;
  using.screen = Screen::of(&using.room);
  using.begins(CLAUDE, "In another one.", &[LOOKS]).await;
  let asked = using.screen.until(|what| matches!(what, What::Asked { .. }));
  let is_copied = |what: &What| matches!(what, What::GoesOnFrom { .. });
  let asked = asked.await;
  assert!(!asked.is_empty());
  let after_the_copy = using
    .screen
    .until(|what| is_copied(what) || matches!(what, What::Said(text) if text == "In another one."));
  after_the_copy.await;
  assert!(is_of_notes(&using.allows().await));
  using.done().await;
}

#[tokio::test]
async fn room_offers_programs_from_the_next_message_on_and_ends_them_at_once() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let (tell, mut told) = mpsc::unbounded_channel();
  let offers = |stage: &Stage| stage.offered().contains(&"computer".to_owned());
  let (switched_on, waits) = gate();
  let first = {
    let tell = tell.clone();
    async move |stage: Stage| {
      tell.send(offers(&stage)).unwrap();
      waits.await;
      tell.send(offers(&stage)).unwrap();
      refused(stage.uses("computer", script(LOOKS)).await, "There is no tool");
      let through = json!({"name": "computer", "arguments": script(LOOKS)});
      refused(stage.uses("call_tool", through).await, "There is no tool");
    }
  };
  office.cast.plays(CLAUDE, scene(first));
  room
    .say(message("Go."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  assert_eq!(told.recv().await, Some(false));
  office.change(Change::Programs(true)).await;
  switched_on.send(()).unwrap();
  assert_eq!(told.recv().await, Some(false));
  screen.done().await;

  let (back_on, waits_for_on) = gate();
  let second = async move |stage: Stage| {
    tell.send(offers(&stage)).unwrap();
    let waits = format!("{LOOKS} computer.open('Notes').window().waitFor({{ text: 'never' }}, 50)");
    refused(stage.uses("computer", script(&waits)).await, "has switched off");
    waits_for_on.await;
    refused(stage.uses("computer", script(LOOKS)).await, "has switched off");
  };
  office.cast.plays(CLAUDE, scene(second));
  room
    .say(message("Go on."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  assert_eq!(told.recv().await, Some(true));
  screen.until(|what| matches!(what, What::Program(_))).await;
  office.change(Change::Programs(false)).await;
  office.change(Change::Programs(true)).await;
  back_on.send(()).unwrap();
  assert!(programs(&screen.done().await).is_empty());
}

#[tokio::test]
async fn room_switching_programs_back_on_does_not_revive_a_helpers_tool() {
  let mut using = Using::new(Mode::Autopilot).await;
  let settings = using.office.parts.settings.clone();
  let (tell, answer) = oneshot::channel();
  let helper = async move |stage: Stage| {
    assert!(stage.offered().contains(&"computer".to_owned()));
    settings.change(Change::Programs(false)).await.unwrap();
    settings.change(Change::Programs(true)).await.unwrap();
    tell.send(stage.uses("computer", script(LOOKS)).await).unwrap();
  };
  using.office.cast.plays_for(CODEX, "Look.", scene(helper));
  using.office.cast.plays(
    CLAUDE,
    scene(async |stage: Stage| {
      succeeds(stage.uses("delegate", json!({"agent": "Codex", "task": "Look."})).await);
    }),
  );
  using
    .room
    .say(message("Go."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  assert!(programs(&using.done().await).is_empty());
  refused(answer.await.unwrap(), "has switched off");
  using.begins(CLAUDE, "Again.", &[LOOKS]).await;
  using.done().await;
  using.all_went_well();
}

#[tokio::test]
async fn room_gives_a_new_helper_only_the_programs_of_the_turn_that_delegated() {
  let mut using = Using::new(Mode::Autopilot).await;
  let settings = using.office.parts.settings.clone();
  let (tell, answer) = oneshot::channel();
  using.office.cast.plays_for(
    CODEX,
    "Look.",
    scene(async move |stage: Stage| {
      let offered = stage.offered().contains(&"computer".to_owned());
      tell
        .send((offered, stage.uses("computer", script(LOOKS)).await))
        .unwrap();
    }),
  );
  using.office.cast.plays(
    CLAUDE,
    scene(async move |stage: Stage| {
      settings.change(Change::Programs(false)).await.unwrap();
      settings.change(Change::Programs(true)).await.unwrap();
      succeeds(stage.uses("delegate", json!({"agent": "Codex", "task": "Look."})).await);
    }),
  );
  using
    .room
    .say(message("Go."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  assert!(programs(&using.done().await).is_empty());
  let (offered, answer) = answer.await.unwrap();
  assert!(!offered);
  refused(answer, "There is no tool");
}

#[tokio::test]
async fn room_gives_a_helper_that_is_written_to_the_programs_of_that_turn() {
  let using = Using::new(Mode::Autopilot).await;
  using.office.cast.plays_for(CODEX, "Begin.", says("begun", "Begun."));
  let (tell, answer) = oneshot::channel();
  let looks = scene(async move |stage: Stage| {
    tell.send(stage.uses("computer", script(LOOKS)).await).unwrap();
  });
  using.office.cast.plays_for(CODEX, "Look.", looks);
  let writes = scene(async |stage: Stage| {
    succeeds(
      stage
        .uses("delegate", json!({"agent": "Codex", "task": "Begin."}))
        .await,
    );
    succeeds(
      stage
        .uses("send_message", json!({"helper": 1, "message": "Look."}))
        .await,
    );
  });
  using.office.cast.plays(CLAUDE, writes);
  using.office.cast.plays(CLAUDE, says("told", "Good."));
  using
    .room
    .say(message("Go."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let shows = succeeds(in_time(answer).await.unwrap());
  assert!(shows.contains("Name"), "{shows}");
}

#[tokio::test]
async fn room_blacks_a_secret_out_in_programs_as_well() {
  const VALUE: &str = "made-up/Value.4711-of-the-project";
  const TYPES: &str = "const win = computer.open('Notes').window(); \
    win.set(win.waitFor({ control: 'Name' }, 5), 'made-up/Value.4711-of-the-project'); show(win.look());";
  let mut using = Using::new(Mode::Write).await;
  using
    .office
    .change(Change::AddSecret(NewSecret {
      name: "TOKEN".into(),
      value: Typed::new(VALUE),
      purpose: String::new(),
      project: None,
    }))
    .await;
  let heard = using.heard.clone();
  let work = scene(async move |stage: Stage| {
    succeeds(
      stage
        .uses("run_command", json!({"command": "echo a", "secrets": ["TOKEN"]}))
        .await,
    );
    let answer = stage.uses("computer", script(TYPES)).await;
    heard.lock().unwrap().push(answer);
  });
  using.office.cast.plays(CLAUDE, work);
  using
    .room
    .say(message("Go."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let (number, _) = using.screen.approval().await;
  let yes = Reply::Decision(Decision::Allow { offer: None });
  using.room.answer(number, yes).await.unwrap();
  for need in [using.allows().await, using.allows().await] {
    let (Need::App { script, .. } | Need::MouseAndKeyboard { script }) = need else {
      panic!("{need:?}");
    };
    let Part::Whole(script) = script else {
      panic!("{script:?}")
    };
    assert!(script.contains("[hidden]") && !script.contains(VALUE), "{script}");
  }
  using.done().await;
  let answer = succeeds(using.heard().remove(0));
  assert!(answer.contains("[hidden]") && !answer.contains(VALUE), "{answer}");
  let log = format!("{:?}", using.office.log(using.room.chat().id()));
  assert!(log.contains("[hidden]") && !log.contains(VALUE), "{log}");
}

#[tokio::test]
async fn room_hides_a_secret_that_a_window_has_shown_from_the_memory_and_a_suggestion() {
  const VALUE: &str = "made-up/Value.4711-of-the-window";
  const TYPES: &str = "const win = computer.open('Notes').window(); \
    win.set(win.waitFor({ control: 'Name' }, 5), 'made-up/Value.4711-of-the-window'); show(win.look());";
  const WORDS: &str = "Save it";
  let mut using = Using::new(Mode::Autopilot).await;
  let heard = using.heard.clone();
  let work = scene(async move |stage: Stage| {
    let answer = stage.uses("computer", script(TYPES)).await;
    heard.lock().unwrap().push(answer);
    stage.step(Step::Text(format!("The window shows {VALUE}."))).await;
  });
  using.office.cast.plays(CLAUDE, work);
  using.screen.say(&using.room, "Go.", CLAUDE).await;
  let answer = succeeds(using.heard().remove(0));
  assert!(answer.contains(VALUE), "nobody knows yet that it is one: {answer}");

  let secret = Change::AddSecret(NewSecret {
    name: "TOKEN".into(),
    value: Typed::new(VALUE),
    purpose: String::new(),
    project: None,
  });
  using.office.change(secret).await;
  let does = |words: String| scene(async move |stage: Stage| stage.step(Step::Text(words)).await);
  using.office.cast.plays(CLAUDE, does("Done.".into()));
  using.screen.say(&using.room, "Go on.", CLAUDE).await;

  using.office.cast.plays(CLAUDE, does(WORDS.into()));
  let suggestion = || using.room.chat().suggestion();
  let reply = suggestion().unwrap().reply;
  in_time(using.room.suggests(reply, &CancellationToken::new()))
    .await
    .unwrap();
  until(|| suggestion().is_some_and(|it| it.stage == SuggestionStage::Words(WORDS.into()))).await;

  using
    .office
    .cast
    .plays(CLAUDE, does(format!("## Found out\nThe window shows {VALUE}.")));
  let compact = Message {
    command: Some(Command::Compact),
    ..message("/compact")
  };
  in_time(using.room.say(compact, &with(CLAUDE), None, &CancellationToken::new()))
    .await
    .unwrap();
  let is_memory = |what: &What| matches!(what, What::Compacted(Compacted::Memory(_)));
  let seen = using.screen.until(is_memory).await;
  let (_, memory) = seen.iter().find(|(_, what)| is_memory(what)).unwrap();
  let memory = format!("{memory:?}");
  assert!(
    memory.contains("The window shows [hidden].") && !memory.contains("4711"),
    "{memory}"
  );

  let given = using.office.cast.given();
  assert_eq!(given.len(), 4);
  for asked in &given[2..] {
    let prompt = &asked.prompt;
    assert!(
      prompt.contains("The window shows [hidden].") && !prompt.contains("4711"),
      "{prompt}"
    );
  }
}

#[tokio::test]
async fn room_tells_a_model_of_pictures_only_if_it_sees() {
  let using = Using::new(Mode::Autopilot).await;
  let mut screen = Screen::of(&using.room);
  for (model, sees) in [(None, true), (Some(BLIND), false), (None, true)] {
    let (tell, told) = oneshot::channel();
    let play = async move |stage: Stage| {
      let tools = stage.turn.tools.definitions();
      let computer = tools.into_iter().find(|tool| tool.name == "computer").unwrap();
      let answer = stage
        .uses(
          "computer",
          script("show(computer.open('Notes').window().look({ picture: true }))"),
        )
        .await;
      tell.send((computer.description, answer)).unwrap();
    };
    using.office.cast.plays(CLAUDE, scene(play));
    let by = With {
      model: model.map(Into::into),
      ..with(CLAUDE)
    };
    using
      .room
      .say(message("Look."), &by, None, &CancellationToken::new())
      .await
      .unwrap();
    screen.done().await;
    let (description, answer) = told.await.unwrap();
    for word in ["picture", "point"] {
      assert_eq!(description.contains(word), sees, "{word}: {description}");
    }
    assert_eq!(answer.images.len(), usize::from(sees), "{}", answer.text);
    // It is as large as the model takes it.
    assert_eq!(answer.text.contains("300 x 300"), sees, "{}", answer.text);
  }
}

#[tokio::test]
async fn room_uses_no_program_while_the_person_waits_for_a_plan() {
  let using = Using::new(Mode::Autopilot).await;
  let mut screen = Screen::of(&using.room);
  using.office.cast.plays(CLAUDE, runs(&[LOOKS], &using.heard));
  let plan = Message {
    command: Some(Command::Plan),
    ..message("/plan Look into the notes.")
  };
  using
    .room
    .say(plan, &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let seen = screen.done().await;
  assert!(programs(&seen).is_empty());
  refused(using.heard().remove(0), "wants to see a plan first");
  assert_eq!(using.office.drawn.starts(), 0);
}

#[tokio::test]
async fn room_tells_the_screen_what_the_person_is_asked() {
  let mut using = Using::new(Mode::Write).await;
  let drawn = using.office.drawn.clone();
  let asks = async |stage: Stage| {
    succeeds(stage.uses("computer", script(LOOKS)).await);
    let question = json!({"questions": [{"question": "Which one?"}]});
    succeeds(stage.uses("ask_user", question).await);
    stage
      .uses("present_plan", json!({"title": "Look", "plan": "At all."}))
      .await;
  };
  using.office.cast.plays(CLAUDE, scene(asks));
  using
    .room
    .say(message("Go."), &with(CLAUDE), None, &CancellationToken::new())
    .await
    .unwrap();
  let is_asked = |what| {
    let drawn = &drawn;
    async move {
      let who = drawn.who_begins().await;
      let last = |drawn: &Drawn| {
        let orders = drawn.orders().into_iter().rev();
        orders.into_iter().find(|order| matches!(order, Order::Asks { .. })) == Some(Order::Asks { who, what })
      };
      drawn.until(&format!("{what:?}"), last).await;
    }
  };
  let (number, _) = using.screen.approval().await;
  is_asked(Some(Asks::Yes)).await;
  let allow = Reply::Decision(Decision::Allow { offer: None });
  using.room.answer(number, allow).await.unwrap();
  let (number, _) = using.screen.asked().await;
  is_asked(Some(Asks::Question)).await;
  let picked = Picked {
    words: Some("This.".into()),
    ..Picked::default()
  };
  using.room.answer(number, Reply::Picked(vec![picked])).await.unwrap();
  let (number, question) = using.screen.asked().await;
  assert!(matches!(question, Question::Plan(ProposedPlan { title, .. }) if title == "Look"));
  is_asked(Some(Asks::Plan)).await;
  using.room.answer(number, Reply::Dropped).await.unwrap();
  is_asked(None).await;
  using.screen.done().await;
  // With the end of the turn it goes at once.
  drawn.hears(&Order::Ends { who: drawn.who() }).await;
}

#[tokio::test]
async fn room_tries_the_screen_again_with_the_next_message() {
  let mut using = Using::new(Mode::Autopilot).await;
  let drawn = using.office.drawn.clone();
  drawn.begins("broken");
  using.begins(CLAUDE, "Go.", &[LOOKS, LOOKS]).await;
  using.done().await;
  for answer in using.heard() {
    refused(answer, "until the next message of the user");
  }
  assert_eq!(drawn.starts(), 3);
  drawn.begins("ready");
  using.begins(CLAUDE, "Go on.", &[LOOKS]).await;
  using.done().await;
  using.all_went_well();
}

#[tokio::test]
async fn room_warns_of_programs_that_reach_far() {
  let mut using = Using::new(Mode::Write).await;
  using.begins(CLAUDE, "Go.", &["computer.open('Explorer')"]).await;
  let need = using.answers(no()).await;
  let Need::App {
    maker, far_reaching, ..
  } = need
  else {
    panic!("{need:?}")
  };
  assert_eq!((maker, far_reaching), (None, Some(FarReaching::Explorer)));
  using.done().await;
}
