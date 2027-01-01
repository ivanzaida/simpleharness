use simpleharness_core::agent::ChatApi;
use simpleharness_core::conversation::Reason;
use simpleharness_core::secret::Secret;
use simpleharness_link::chat::Goes;
use simpleharness_link::messages::{Refusal, Until};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::woken::{Became, Held, OfTask, TaskEnd};
use tokio_util::sync::CancellationToken;

use super::back::{all, answers, go_back, number, said};
use super::meanwhile::{Played, read};
use super::waiting::{Shown, begins_next, begun_by, until, waits};
use super::*;
use crate::support::model::{Model, Say};

const FROM_APP: &str = "[This comes from the app that you are in, and not from the user.]";
const NEW_MESSAGE: &str = "This is the user's new message to you:";
pub(super) const STOPPED: Option<Held> = Some(Held::UntilAWord);

fn now() -> u64 {
  let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
  now.unwrap().as_millis() as u64
}

fn who(agent: &str) -> Who {
  Who {
    agent: agent.into(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

pub(super) fn of_task(task: u32) -> OfTask {
  let begun = now();
  OfTask {
    task,
    who: who("Codex"),
    call: format!("call-{task}"),
    command: format!("cargo test {task}"),
    description: None,
    begun,
    ended: Some(TaskEnd {
      code: 1,
      at: begun + 252_000,
      left_running: false,
    }),
    lines: Vec::new(),
    more_lines: 0,
    printed: format!("printed by {task}"),
  }
}

pub(super) fn tells(chat: &Chat, agent: &str, of: &OfTask) {
  chat.bell().tell(&begun_by(agent), of.clone());
}

fn tasks(what: &What) -> Option<(&'static str, Vec<u32>)> {
  let (name, all) = match what {
    What::Woken(all) => ("woken", all),
    What::WokenMeanwhile(all) => ("woken meanwhile", all),
    _ => return None,
  };
  Some((name, all.iter().filter_map(Became::task).map(|of| of.task).collect()))
}

pub(super) fn kinds(entries: &[Entry]) -> Vec<String> {
  let kind = |entry: &Entry| match &entry.what {
    What::Said(text) => Some(format!("says {text}")),
    What::SaidMeanwhile(text) => Some(format!("says meanwhile {text}")),
    What::Begun(by) => Some(format!("begins {}", by.agent)),
    What::Ended(ended) => Some(format!("ends {ended:?}").to_lowercase()),
    what => tasks(what).map(|(name, tasks)| format!("{name} {tasks:?}")),
  };
  entries.iter().filter_map(kind).collect()
}

pub(super) async fn until_untold(shown: &mut Shown, all: &[(u32, Option<Held>)]) {
  let is_so = |shown: &Shown| {
    let untold = shown.untold.iter();
    let untold = untold.map(|untold| (untold.of.task().unwrap().task, untold.held.clone()));
    shown.waiting.is_some() && untold.eq(all.iter().cloned())
  };
  shown.until(is_so).await;
}

pub(super) async fn wakes(chat: &Chat, by: Answerer) -> bool {
  assert!(in_time(chat.follows()).await);
  let to = chat.next_to_wake().unwrap();
  in_time(chat.wake(&to, by, Reason::Task)).await.unwrap()
}

fn is_over(of: &OfTask) -> Task {
  Task {
    id: of.task,
    who: of.who.clone(),
    call: of.call.clone(),
    command: of.command.clone(),
    shell: "PowerShell".into(),
    folder: PROJECT.into(),
    description: None,
    background: true,
    begun: of.begun,
    state: TaskState::Ended { code: 1, at: of.begun },
    from_terminal: false,
  }
}

#[tokio::test]
async fn woken_agent_reads_of_all_that_has_ended_in_one_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([
    does(vec![session("a"), text("It takes a while.")]),
    answers("One fails."),
  ]);
  chat.say(message("Test it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  assert!(chat.next_to_wake().is_none());
  let all = [1, 2, 3].map(of_task);
  all.iter().for_each(|of| tells(&chat, "Codex", of));
  assert!(chat.is_answering() && chat.works());
  until_untold(&mut shown, &[(1, None), (2, None), (3, None)]).await;
  assert_eq!(chat.next_to_wake(), Some(begun_by("Codex")));
  assert!(chat.next_to_send().is_none());

  assert!(wakes(&chat, by("Codex", &agent)).await);
  shown.until_ended(2).await;
  until_untold(&mut shown, &[]).await;
  let expected = [
    "says Test it.",
    "begins Codex",
    "ends done",
    "woken [1, 2, 3]",
    "begins Codex",
    "ends done",
  ];
  assert_eq!(kinds(&shown.entries), expected);
  let Some(What::Woken(told)) = shown
    .entries
    .iter()
    .map(|entry| &entry.what)
    .find(|what| tasks(what).is_some())
  else {
    panic!("{:?}", shown.entries)
  };
  assert_eq!(told[..], all.map(Became::from));
  assert_eq!(agent.sessions(), [None, Some("a".into())]);
  let turn = agent.turns().pop().unwrap();
  assert!(turn.prompt.starts_with(FROM_APP), "{}", turn.prompt);
  for number in 1..=3 {
    let ended =
      format!("Background task {number}, `cargo test {number}`, has ended with exit code 1 after 4 min 12 s.");
    let printed = format!("begins -----\nprinted by {number}\n-----");
    assert!(
      turn.prompt.contains(&ended) && turn.prompt.contains(&printed),
      "{}",
      turn.prompt
    );
  }
  assert!(turn.parts.iter().all(|part| part.is_from_app && !part.is_earlier));
  runner.is_quiet().await;
  let left: i64 = runner
    .look()
    .query_row("SELECT count(*) FROM chat_untold", [], |row| row.get(0))
    .unwrap();
  assert_eq!(left, 0);
}

#[tokio::test]
async fn woken_agent_that_works_is_told_after_its_step() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (over, mut played) = Played::new();
  let agent = Script::taking([over, answers("The third as well.")]);
  chat.say(message("Test it."), by("Codex", &agent)).await.unwrap();
  tells(&chat, "Codex", &of_task(1));
  super::meanwhile::steers(&chat, "And b.", "Codex").await;
  tells(&chat, "Claude Code", &of_task(2));
  until_untold(&mut shown, &[(1, None), (2, None)]).await;
  played.sends(read("1")).await;
  let all = played.looks().await;
  let [from_app, from_person] = &all[..] else {
    panic!("{all:?}")
  };
  assert!(from_app.is_from_app && !from_person.is_from_app);
  assert!(from_app.text.starts_with(FROM_APP) && from_app.text.contains("printed by 1"));
  assert!(
    from_app
      .text
      .ends_with("What the user has written to you meanwhile comes now."),
    "{}",
    from_app.text
  );
  assert_eq!(from_person.text, "And b.");
  // Until it has surely arrived nobody else gets it, and what ends now is told with the next step.
  tells(&chat, "Codex", &of_task(3));
  played.has(from_app).await;
  played.has(from_person).await;
  until_untold(&mut shown, &[(2, None), (3, None)]).await;
  drop(played);
  shown.until_ended(1).await;
  let expected = [
    "says Test it.",
    "begins Codex",
    "woken meanwhile [1]",
    "says meanwhile And b.",
    "ends done",
  ];
  assert_eq!(kinds(&shown.entries), expected);

  assert_eq!(chat.next_to_wake(), Some(begun_by("Claude Code")));
  let claude = Script::new([answers("Mine is done.")]);
  assert!(wakes(&chat, by("Claude Code", &claude)).await);
  shown.until_ended(2).await;
  assert_eq!(chat.next_to_wake(), Some(begun_by("Codex")));
  assert!(wakes(&chat, by("Codex", &agent)).await);
  shown.until_ended(3).await;
  assert!(!chat.is_answering());
  let rest = [
    "woken [2]",
    "begins Claude Code",
    "ends done",
    "woken [3]",
    "begins Codex",
    "ends done",
  ];
  assert_eq!(kinds(&shown.entries)[5..], rest);
}

#[tokio::test]
async fn woken_once_by_a_task_that_ends_with_the_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let rounds = 30;
  let looks_and_ends = |number: u32| {
    part(async move |steps: Steps| {
      for _ in 0..number {
        tokio::task::yield_now().await;
      }
      for message in steps.mail().waiting().await {
        steps.took(message.number).await;
      }
      Ok(())
    })
  };
  let parts = (0..rounds).flat_map(|number| [looks_and_ends(number), answers("I know."), answers("I know.")]);
  let agent = Script::taking(parts);
  for number in 0..rounds {
    chat.say(message("Test it."), by("Codex", &agent)).await.unwrap();
    for _ in 0..number % 7 {
      tokio::task::yield_now().await;
    }
    tells(&chat, "Codex", &of_task(number));
    let quiet = async {
      while chat.is_answering() {
        if chat.next_to_wake().is_some() {
          assert!(wakes(&chat, by("Codex", &agent)).await);
        }
        tokio::task::yield_now().await;
      }
    };
    in_time(quiet).await;
  }
  let entries = all(&chat).await;
  let told = entries.iter().filter_map(|entry| tasks(&entry.what));
  let told: Vec<_> = told.flat_map(|(_, tasks)| tasks).collect();
  assert_eq!(told, (0..rounds).collect::<Vec<_>>());
}

#[tokio::test]
async fn woken_is_nobody_after_a_stop_until_the_person_says_something() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let stopped = || hangs(vec![session("a"), text("I look.")]);
  let agent = Script::new([
    stopped(),
    answers("Yes."),
    stopped(),
    answers("I go on."),
    answers("Sad."),
  ]);
  let begins_and_stops = async |shown: &mut Shown, words: &str, turns: usize| {
    chat.say(message(words), by("Codex", &agent)).await.unwrap();
    shown
      .until(|shown| {
        let texts = shown
          .entries
          .iter()
          .filter(|entry| entry.what == What::Step(text("I look.")));
        texts.count() == turns.div_ceil(2)
      })
      .await;
    in_time(chat.stop()).await;
    shown.until_ended(turns).await;
  };
  begins_and_stops(&mut shown, "Test it.", 1).await;
  tells(&chat, "Codex", &of_task(1));
  tells(&chat, "Claude Code", &of_task(2));
  until_untold(&mut shown, &[(1, STOPPED), (2, STOPPED)]).await;
  assert!(!chat.is_answering() && chat.next_to_wake().is_none());

  chat.say(message("And?"), by("Codex", &agent)).await.unwrap();
  shown.until_ended(2).await;
  let prompt = agent.prompts().pop().unwrap();
  assert!(
    prompt.starts_with(FROM_APP) && prompt.contains("printed by 1"),
    "{prompt}"
  );
  assert!(prompt.ends_with(&format!("\n\n{NEW_MESSAGE}\n\nAnd?")), "{prompt}");
  // The other agent is told now by itself, for the person is there again.
  assert_eq!(chat.next_to_wake(), Some(begun_by("Claude Code")));
  assert!(wakes(&chat, by("Claude Code", &Script::new([answers("Fine.")]))).await);
  shown.until_ended(3).await;

  chat.say(message("Test it again."), by("Codex", &agent)).await.unwrap();
  shown
    .until(|shown| {
      shown
        .entries
        .last()
        .is_some_and(|last| last.what == What::Step(text("I look.")))
    })
    .await;
  in_time(chat.stop()).await;
  tells(&chat, "Codex", &of_task(3));
  until_untold(&mut shown, &[(3, STOPPED)]).await;
  chat.try_again(by("Codex", &agent)).await.unwrap();
  shown.until_ended(5).await;
  let prompt = agent.prompts().pop().unwrap();
  let again = "Your last answer was cut off before it was finished. Go on where you stopped.";
  assert!(prompt.starts_with(&format!("{again}\n\n{FROM_APP}")), "{prompt}");
  let last = [
    "says Test it again.",
    "begins Codex",
    "ends stopped",
    "woken [3]",
    "begins Codex",
    "ends done",
  ];
  let kinds = kinds(&shown.entries);
  assert_eq!(kinds[kinds.len() - last.len()..], last);
  assert!(kinds.contains(&"woken [1]".into()));
}

#[tokio::test]
async fn woken_agent_is_told_when_the_person_wants_it_also_with_another_account() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([does(vec![]), answers("Told."), answers("Told as well.")]);
  chat.say(message("Test it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  tells(&chat, "Codex", &of_task(1));
  tells(&chat, "Claude Code", &of_task(2));
  let why = Refusal {
    kind: FailureKind::AtLimit { until: Some(7) },
    told: Told::said("Codex is at its limit."),
  };
  chat.cannot_wake(&begun_by("Codex"), &why);
  until_untold(&mut shown, &[(1, Some(Held::Refused(why.clone()))), (2, None)]).await;
  assert_eq!(chat.next_to_wake(), Some(begun_by("Claude Code")));
  chat.cannot_wake(&begun_by("Claude Code"), &why);
  assert!(!chat.is_answering());

  let personal = Begun {
    account: "personal".into(),
    ..begun_by("Codex")
  };
  let first = shown.untold[0].number;
  let to = chat.wants_told(first, Some(personal.clone())).unwrap();
  assert_eq!(to.as_ref(), Some(&personal));
  let with_other = Answerer {
    account: "personal".into(),
    ..by("Codex", &agent)
  };
  let told = chat.wake(&to.unwrap(), with_other, Reason::Person).await;
  assert!(told.unwrap());
  shown.until_ended(2).await;
  assert_eq!(chat.wants_told(first, None).unwrap(), None, "it knows it");
  // The person was there, so the other one is tried again as well.
  assert_eq!(chat.next_to_wake(), Some(begun_by("Claude Code")));
  let begun = shown.entries.iter().rev().find_map(|entry| match &entry.what {
    What::Begun(begun) => Some(begun.clone()),
    _ => None,
  });
  assert_eq!(begun, Some(personal));
}

#[tokio::test]
async fn woken_twenty_times_the_chat_waits_for_the_person() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new((0..50).map(|_| answers("And the next one.")));
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  let mut turns = 1;
  for _ in 0..2 {
    for _ in 0..20 {
      tells(&chat, "Codex", &of_task(turns));
      assert!(wakes(&chat, by("Codex", &agent)).await);
      turns += 1;
      shown.until_ended(turns as usize).await;
    }
    tells(&chat, "Codex", &of_task(99));
    until_untold(&mut shown, &[(99, Some(Held::Enough(20)))]).await;
    assert!(!chat.is_answering() && chat.next_to_wake().is_none());
    let to = chat.wants_told(shown.untold[0].number, None).unwrap().unwrap();
    let told = chat.wake(&to, by("Codex", &agent), Reason::Person).await;
    assert!(told.unwrap());
    turns += 1;
    shown.until_ended(turns as usize).await;
  }
}

#[tokio::test]
async fn woken_is_nobody_who_has_read_it_or_whose_task_was_stopped() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("Test it."), by("Codex", &agent)).await.unwrap();
  let [first, second, third] = [1, 2, 3].map(of_task);
  for of in [&first, &second, &third] {
    tells(&chat, "Codex", of);
  }
  let bell = chat.bell();
  bell.needs_no_word(&is_over(&first), Some(&who("Codex")));
  bell.needs_no_word(&is_over(&second), Some(&who("Claude Code")));
  let still_runs = Task {
    state: TaskState::Running,
    ..is_over(&second)
  };
  bell.needs_no_word(&still_runs, Some(&who("Codex")));
  bell.needs_no_word(&is_over(&third), None);
  // One of an earlier runner had the same number.
  let other = Task {
    begun: 1,
    ..is_over(&second)
  };
  bell.needs_no_word(&other, None);
  until_untold(&mut shown, &[(2, None)]).await;

  let more = |lines: usize| OfTask {
    ended: None,
    printed: String::new(),
    lines: (0..lines).map(|line| format!("line {line}")).collect(),
    ..of_task(4)
  };
  let first = more(15);
  tells(&chat, "Codex", &first);
  let both = OfTask {
    begun: first.begun,
    ended: second.ended,
    printed: "all".into(),
    ..more(15)
  };
  tells(&chat, "Codex", &both);
  until_untold(&mut shown, &[(2, None), (4, None)]).await;
  let of = shown.untold[1].of.task().unwrap();
  assert_eq!((of.lines.len(), of.more_lines, &*of.printed), (20, 10, "all"));
  assert!(of.ended.is_some());
  in_time(chat.stop()).await;
}

fn has_left_something_running(task: u32) -> OfTask {
  let of = of_task(task);
  let ended = of.ended.map(|end| TaskEnd {
    left_running: true,
    ..end
  });
  OfTask { ended, ..of }
}

fn prints(of: &OfTask, line: &str) -> OfTask {
  OfTask {
    ended: None,
    printed: String::new(),
    lines: vec![line.into()],
    ..of.clone()
  }
}

#[tokio::test]
async fn woken_agent_reads_of_an_end_and_of_a_line_that_came_after_it() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (over, mut played) = Played::new();
  let agent = Script::taking([over]);
  chat.say(message("Serve it."), by("Codex", &agent)).await.unwrap();
  let ended = has_left_something_running(1);
  tells(&chat, "Codex", &ended);
  tells(&chat, "Codex", &prints(&ended, "Listening on 8080"));
  until_untold(&mut shown, &[(1, None)]).await;
  let both = OfTask {
    lines: vec!["Listening on 8080".into()],
    ..ended
  };
  assert_eq!(shown.untold[0].of, Became::from(both.clone()));
  played.sends(read("1")).await;
  let all = played.takes().await;
  assert_eq!(all.len(), 1, "{all:?}");
  let told = &all[0].text;
  assert!(
    told.contains("has ended with exit code 1 after 4 min 12 s, and something that it started is still running."),
    "{told}"
  );
  assert!(
    told.contains("begins -----\nprinted by 1\n\nListening on 8080\n-----"),
    "{told}"
  );
  drop(played);
  shown.until_ended(1).await;
  let entered = shown.entries.iter().find_map(|entry| match &entry.what {
    What::WokenMeanwhile(all) => Some(all.clone()),
    _ => None,
  });
  assert_eq!(entered, Some(vec![both.into()]));
}

#[tokio::test]
async fn woken_agent_is_untold_again_of_an_end_and_of_lines_in_their_order() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new((0..3).map(|_| answers("Yes.")));
  chat.say(message("Serve it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  let ended = has_left_something_running(1);
  clock_moves_on();
  for (of, turns) in [(ended.clone(), 2), (prints(&ended, "error 1"), 3)] {
    tells(&chat, "Codex", &of);
    assert!(wakes(&chat, by("Codex", &agent)).await);
    shown.until_ended(turns).await;
  }
  tells(&chat, "Codex", &prints(&ended, "error 2"));
  tells(&chat, "Codex", &of_task(2));
  in_time(chat.stop()).await;
  until_untold(&mut shown, &[(1, STOPPED), (2, STOPPED)]).await;
  let woken = number(&shown.entries, |what| matches!(what, What::Woken(_)));
  go_back(&chat, woken).await.unwrap();
  until_untold(&mut shown, &[(1, STOPPED)]).await;
  let all = OfTask {
    lines: vec!["error 1".into(), "error 2".into()],
    ..ended
  };
  assert_eq!(shown.untold[0].of, all.into());
}

#[tokio::test]
async fn woken_turn_that_was_stopped_is_told_to_a_new_agent_with_the_pictures_of_the_person() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (over, mut played) = Played::new();
  let agent = Script::taking([answers("It takes a while."), over]);
  chat.say(message("Test it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  tells(&chat, "Codex", &of_task(1));
  assert!(wakes(&chat, by("Codex", &agent)).await);
  let with_picture = Message {
    images: vec![image(b"red")],
    ..message("Should it look like this?")
  };
  assert!(
    in_time(chat.wait_for_turn(with_picture, begun_by("Codex"), None, true))
      .await
      .unwrap()
  );
  played.sends(read("1")).await;
  played.takes().await;
  let is_said = |entry: &Entry| matches!(entry.what, What::SaidMeanwhile(_));
  shown.until(|shown| shown.entries.iter().any(is_said)).await;
  in_time(chat.stop()).await;
  shown.until_ended(2).await;

  let model = Model::start([Say::text("It should.")]).await;
  let api = ChatApi::new("DeepSeek", &model.url, Secret::new("a-key"));
  let deep_seek = Answerer {
    agent: Arc::new(api.with_sessions(runner.store.clone()).with_sight(true)),
    model: Some("a-model".into()),
    ..by("DeepSeek", &Script::new([]))
  };
  chat.try_again(deep_seek).await.unwrap();
  shown.until_ended(3).await;
  let asked = model.asked().pop().unwrap().body;
  let parts = asked["messages"][0]["content"].as_array().unwrap();
  let [.., from_app, begun, picture] = &parts[..] else {
    panic!("{parts:?}")
  };
  let [from_app, begun] = [from_app, begun].map(|part| part["text"].as_str().unwrap());
  assert!(
    from_app.starts_with(FROM_APP) && from_app.contains("printed by 1"),
    "{from_app}"
  );
  assert!(
    begun.starts_with("<begun>\n") && begun.contains("[User]\nShould it look like this?\n(with picture 1)"),
    "{begun}"
  );
  assert_eq!(picture["image_url"]["url"], "data:image/png;base64,cmVk");
}

#[tokio::test]
async fn woken_is_nobody_by_a_runner_that_comes_after_a_crash() {
  for is_given in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let id = chat.id();
    let (over, mut played) = Played::new();
    let agent = Script::taking([over]);
    chat.say(message("Test it."), by("Codex", &agent)).await.unwrap();
    played.sends(vec![session("a")]).await;
    tells(&chat, "Codex", &of_task(1));
    let mut shown = Shown::of(&chat);
    until_untold(&mut shown, &[(1, None)]).await;
    let before = shown.untold[0].number;
    runner.has_saved("session").await;
    if is_given {
      assert_eq!(played.looks().await.len(), 1);
    } else {
      in_time(chat.all_saved()).await;
    }
    drop((chat, shown));
    let runner = runner.crash().await;
    drop(played);

    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    let agent = Script::new([answers("I know.")]);
    match is_given {
      // Nobody knows whether it has arrived.
      true => {
        until_untold(&mut shown, &[]).await;
        let expected = [
          "says Test it.",
          "begins Codex",
          "woken meanwhile [1]",
          "ends interrupted",
        ];
        shown.until_ended(1).await;
        assert_eq!(kinds(&shown.entries), expected);
      }
      false => {
        until_untold(&mut shown, &[(1, STOPPED)]).await;
        assert_eq!(shown.untold[0].number, before);
        assert!(!chat.is_answering());
        tells(&chat, "Codex", &of_task(1));
        until_untold(&mut shown, &[(1, STOPPED), (1, STOPPED)]).await;
        assert!(shown.untold[1].number > before);
        let to = chat.wants_told(before, None).unwrap().unwrap();
        let told = chat.wake(&to, by("Codex", &agent), Reason::Person).await;
        assert!(told.unwrap());
        shown.until_ended(2).await;
        until_untold(&mut shown, &[]).await;
      }
    }
  }
}

#[tokio::test]
async fn woken_is_nobody_while_somebody_goes_back_and_it_is_untold_again() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new((0..9).map(|_| answers("Yes.")));
  let turn = async |shown: &mut Shown, words: &str, turns: usize| {
    chat.say(message(words), by("Codex", &agent)).await.unwrap();
    shown.until_ended(turns).await;
  };
  turn(&mut shown, "One.", 1).await;
  let early = of_task(1);
  clock_moves_on();
  turn(&mut shown, "Two.", 2).await;
  let late = of_task(2);
  clock_moves_on();
  tells(&chat, "Codex", &early);
  tells(&chat, "Codex", &late);
  assert!(wakes(&chat, by("Codex", &agent)).await);
  shown.until_ended(3).await;

  let entries = all(&chat).await;
  let woken = number(&entries, |what| matches!(what, What::Woken(_)));
  let copy = runner.chats.begin_from(chat.id(), Until::ThroughReply(woken - 1)).await;
  let copy = runner.chats.chat(copy.unwrap().chat.id).await.unwrap();
  assert_eq!(kinds(&all(&copy).await).last().unwrap(), "ends done");
  assert!(!kinds(&all(&copy).await).iter().any(|kind| kind.starts_with("woken")));
  let copy = runner.chats.begin_from(chat.id(), Until::ThroughReply(woken + 1)).await;
  let copy = runner.chats.chat(copy.unwrap().chat.id).await.unwrap();
  assert_eq!(
    kinds(&all(&copy).await)[6..],
    ["woken [1, 2]", "begins Codex", "ends done"]
  );
  Shown::of(&copy).until_waiting(&[]).await;

  // Before the app has said it: then it has not.
  assert_eq!(go_back(&chat, woken).await.unwrap(), message(""));
  until_untold(&mut shown, &[(1, STOPPED), (2, STOPPED)]).await;
  assert!(!chat.is_answering());
  assert_eq!(kinds(&shown.entries).last().unwrap(), "ends done");
  turn(&mut shown, "Three.", 3).await;
  let kinds_now = kinds(&shown.entries);
  assert_eq!(
    kinds_now[6..],
    ["woken [1, 2]", "says Three.", "begins Codex", "ends done"]
  );

  // Together with the message, for its turn is gone as well.
  let third = number(&shown.entries, |what| *what == What::Said("Three.".into()));
  assert_eq!(go_back(&chat, third).await.unwrap(), message("Three."));
  until_untold(&mut shown, &[(1, STOPPED), (2, STOPPED)]).await;
  assert_eq!(kinds(&shown.entries).len(), 6);

  // The call that has started the second one is gone now.
  let second = number(&shown.entries, |what| *what == What::Said("Two.".into()));
  go_back(&chat, second).await.unwrap();
  until_untold(&mut shown, &[(1, STOPPED)]).await;
  tells(&chat, "Codex", &late);
  until_untold(&mut shown, &[(1, STOPPED)]).await;
  let first = said(&shown.entries);
  chat
    .say_instead(first, message("Anew."), by("Codex", &agent), None, |_| ())
    .await
    .unwrap();
  shown
    .until(|shown| kinds(&shown.entries) == ["says Anew.", "begins Codex", "ends done"])
    .await;
  assert!(shown.untold.is_empty() && !chat.is_answering());
}

#[tokio::test]
async fn woken_agent_goes_before_nobody_and_letters_first() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let held = go.clone();
  let agent = Script::new([
    part(async move |_| {
      held.cancelled().await;
      Ok(())
    }),
    answers("Both."),
  ]);
  let claude = Script::new([answers("Mine.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  tells(&chat, "Claude Code", &of_task(1));
  tells(&chat, "Codex", &of_task(2));
  waits(&chat, "And b.", "Codex").await;
  go.cancel();
  shown.until_ended(1).await;
  shown.until_waiting(&[("And b.", Goes::Now)]).await;
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  assert!(wakes(&chat, by("Claude Code", &claude)).await);
  shown.until_ended(3).await;
  let expected = [
    "woken [2]",
    "says And b.",
    "begins Codex",
    "ends done",
    "woken [1]",
    "begins Claude Code",
    "ends done",
  ];
  assert_eq!(kinds(&shown.entries)[3..], expected);
  // Whoever comes later reads what was said, and no more of what was printed.
  let prompt = claude.prompts().pop().unwrap();
  let (before, now) = prompt.split_once("</chat>").unwrap();
  assert!(
    before.contains(
      "[App]\n(the app said: background task 2, `cargo test 2`, has ended with exit code 1 after 4 min 12 s)"
    ),
    "{prompt}"
  );
  assert!(!before.contains("printed by"), "{prompt}");
  assert!(
    now.starts_with(&format!("\n\n{FROM_APP}")) && now.contains("printed by 1"),
    "{prompt}"
  );
}

#[tokio::test]
async fn woken_is_nobody_in_a_chat_that_is_deleted() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([answers("Yes.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  runner.is_quiet().await;
  let bell = chat.bell();
  tells(&chat, "Codex", &of_task(1));
  runner.chats.delete(chat.id()).await.unwrap();
  bell.tell(&begun_by("Codex"), of_task(2));
  assert!(!in_time(chat.follows()).await);
  assert!(chat.next_to_wake().is_none() && !chat.works());
  let left: i64 = runner
    .look()
    .query_row("SELECT count(*) FROM chat_untold", [], |row| row.get(0))
    .unwrap();
  assert_eq!(left, 0);
}

#[tokio::test]
async fn woken_still_hears_of_what_had_begun_while_the_message_that_is_gone_waited() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![]), answers("Yes.")]);
  chat.say(message("One."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "Two.", "Codex").await;
  clock_moves_on();
  let before = of_task(1);
  clock_moves_on();
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  let after = of_task(2);
  clock_moves_on();
  let two = number(&shown.entries, |what| *what == What::Said("Two.".into()));
  go_back(&chat, two).await.unwrap();
  tells(&chat, "Codex", &after);
  tells(&chat, "Codex", &before);
  shown.until(|shown| !shown.untold.is_empty()).await;
  let told: Vec<_> = shown.untold.iter().filter_map(|untold| untold.of.task()).collect();
  assert_eq!(told.iter().map(|of| of.task).collect::<Vec<_>>(), [1]);
}
