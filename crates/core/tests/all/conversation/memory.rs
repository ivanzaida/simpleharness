use std::iter;

use simpleharness_core::agent::Fullness;
use simpleharness_core::commands::{Commands, SoFar};
use simpleharness_core::conversation::{Around, Cover, ToPlan};
use simpleharness_core::event::{SumsUp, Usage};
use simpleharness_core::times::Rule;
use simpleharness_link::chat::{Compacted, Goes};
use simpleharness_link::commands::Command;
use simpleharness_link::mail::{FileNow, OfFile};
use simpleharness_link::memory::{Background, Memory};
use simpleharness_link::messages::Until;
use simpleharness_link::question::{PlanReply, ProposedPlan};
use simpleharness_link::woken::OfTask;
use tokio_util::sync::CancellationToken;

use super::back::{all, answers, go_back, number, said};
use super::later::{looks, morning, now, when};
use super::meanwhile::{read, steers};
use super::picked::codex;
use super::suggesting::Covers;
use super::waiting::{Shown, begins_next, begun_by, until, waits};
use super::woken::{of_task, tells, wakes};
use super::*;

pub const WINDOW: u64 = 1_000;
pub const WRITTEN: &str = "## Decided\nBlocks, not lines.\n\n## Did not work\nLines.\n\n## Found out\nPort 7.\n\n## Where the \
                       work stands\nThe reader is done.";

fn fills(name: &str, holds: u64, behind: Vec<Step>) -> Part {
  let before = [
    vec![session(name), text("I read.")],
    read("c1"),
    vec![Step::Context(holds)],
  ]
  .concat();
  part(async move |steps: Steps| {
    for step in before {
      steps.send(step).await;
    }
    makes_room(&steps).await;
    for step in behind {
      steps.send(step).await;
    }
    Ok(())
  })
}

fn fills_from_memory(name: &str) -> Part {
  let steps_before = [session(name), Step::Context(110), text("On."), Step::Context(900)];
  part(async move |steps: Steps| {
    for step in steps_before {
      steps.send(step).await;
    }
    makes_room(&steps).await;
    Ok(())
  })
}

pub async fn makes_room(steps: &Steps) {
  let full = Fullness {
    holds: None,
    fits: Some(WINDOW),
  };
  if steps.mail().wants_room(full).await {
    steps.mail().make_room().await;
  }
}

fn ends_with(name: &str, words: &str, holds: u64) -> Part {
  let used = Usage {
    context_window: Some(WINDOW),
    ..Usage::default()
  };
  does(vec![
    session(name),
    text(words),
    Step::Context(holds),
    Step::Usage(used),
  ])
}

pub fn writes(words: &str) -> Part {
  does(vec![session("aside"), text(words)])
}

pub fn is_over(what: &What) -> bool {
  matches!(what, What::Compacted(_))
}

fn memories(entries: &[Entry]) -> Vec<Memory> {
  let memories = entries.iter().filter_map(|entry| match &entry.what {
    What::Compacted(Compacted::Memory(memory)) => Some((**memory).clone()),
    _ => None,
  });
  memories.collect()
}

fn count(entries: &[Entry], wanted: impl Fn(&What) -> bool) -> usize {
  entries.iter().filter(|entry| wanted(&entry.what)).count()
}

fn words_of(memory: &Memory) -> Vec<&str> {
  memory.said.iter().map(|said| &*said.text).collect()
}

/// The memory comes together with the end of the turn, which is not the last entry then.
async fn asks_until_memory(window: &mut Window, words: &str, by: Answerer) -> Vec<Entry> {
  window.chat.say(message(words), by).await.unwrap();
  up_to(&mut window.watch, is_over).await
}

fn begins_with_memory(told: &str) -> bool {
  told.starts_with("This chat has gone on for so long that its memory")
    && told.contains("\nThe reader is done.\n</memory>")
}

#[tokio::test]
async fn memory_is_made_in_the_middle_of_a_turn_which_goes_on_by_itself() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    fills("s1", 900, vec![text("It must not come to this.")]),
    writes(WRITTEN),
    does(vec![session("s2"), Step::Context(110), text("Now the rest.")]),
    answers("Yes."),
  ]);
  let entries = window.ask("Fix the login.", by("Codex", &agent)).await;
  let kinds: Vec<_> = story(&entries)
    .into_iter()
    .filter(|what| !matches!(what, What::Step(Step::Session(_) | Step::Context(_))))
    .collect();
  let [
    What::Said(_),
    What::Begun(_),
    What::Step(Step::Text(_)),
    What::Step(Step::ToolCall(_)),
    What::Step(Step::ToolResult { .. }),
    What::Compacts { alone: true, .. },
    What::Compacted(Compacted::Memory(memory)),
    What::Step(Step::Text(rest)),
    What::Ended(Ended::Done),
  ] = &kinds[..]
  else {
    panic!("{kinds:#?}")
  };
  assert_eq!(rest, "Now the rest.");
  assert_eq!(words_of(memory), ["Fix the login."]);
  assert_eq!(memory.written.decided, "Blocks, not lines.");

  window.ask("Sure?", by("Codex", &agent)).await;
  assert_eq!(agent.sessions(), [None, Some("s1".into()), None, Some("s2".into())]);
  let aside: Vec<_> = agent.turns().iter().map(|turn| turn.leaves_no_trace).collect();
  assert_eq!(aside, [false, true, false, false]);
  let prompts = agent.prompts();
  assert!(prompts[1].contains("## Where the work stands"), "{}", prompts[1]);
  assert!(
    begins_with_memory(&prompts[2]) && prompts[2].contains("do none of it a second time"),
    "{}",
    prompts[2]
  );
  assert_eq!(prompts[3], "Sure?");
}

#[tokio::test]
async fn memory_is_made_at_ninety_percent_also_in_the_turn_after_one_that_had_one() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let goes_on = vec![session("s2"), Step::Context(110), text("The rest."), Step::Context(850)];
  let agent = Script::new([
    fills("s1", 900, vec![]),
    writes(WRITTEN),
    does(goes_on),
    ends_with("s2", "Full again.", 900),
    writes(WRITTEN),
  ]);
  window.ask("One.", by("Codex", &agent)).await;
  let entries = asks_until_memory(&mut window, "Two.", by("Codex", &agent)).await;
  assert_eq!(memories(&entries).len(), 1);
}

fn release() -> Message {
  Message {
    images: vec![image(b"red")],
    command: Some(Command::Skill {
      name: "release".into(),
      file: "C:/skills/release/SKILL.md".into(),
    }),
    ..message("/release v2")
  }
}

const NAMED: &str = "<said>\n/release v2\n(with the skill `release`, which is in `C:/skills/release/SKILL.md`)\n(with a picture)\n</said>";
const TOLD_AGAIN: &str = "still counts:\n\n<message>\n/release v2 <release>\n</message>";

#[tokio::test]
async fn memory_leaves_a_turn_what_its_command_has_told_it() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    fills("s1", 900, vec![]),
    writes(WRITTEN),
    fills_from_memory("s2"),
    writes(WRITTEN),
    answers("Done."),
    answers("Hello."),
  ]);
  window.chat.say(release(), codex(&agent)).await.unwrap();
  let entries = window.see().await;
  assert_eq!(memories(&entries).len(), 2);
  let turns = agent.turns();
  assert_eq!(turns[0].prompt, "/release v2 <release>");
  for turn in [&turns[2], &turns[4]] {
    let told = &turn.prompt;
    assert!(told.contains(NAMED) && told.contains(TOLD_AGAIN), "{told}");
    assert_eq!(
      (turn.images.len(), told.matches("/release v2").count()),
      (1, 2),
      "{told}"
    );
  }

  window.ask("Hello?", by("DeepSeek", &agent)).await;
  let told = agent.prompts().pop().unwrap();
  assert!(told.contains(NAMED) && !told.contains("<release>"), "{told}");
}

#[tokio::test]
async fn memory_leaves_a_turn_its_picture_also_after_a_second_one() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::taking([
    fills("s1", 900, vec![]),
    until(&go, vec![text(WRITTEN)]),
    fills_from_memory("s2"),
    writes(WRITTEN),
    answers("Done."),
  ]);
  let first = Message {
    images: vec![image(b"red")],
    ..message("Look at it.")
  };
  chat.say(first, by("Codex", &agent)).await.unwrap();
  let is_writing = |entry: &Entry| matches!(entry.what, What::Compacts { .. });
  shown.until(|shown| shown.entries.iter().any(is_writing)).await;
  steers(&chat, "Also the tests.", "Codex").await;
  shown.until_waiting(&[("Also the tests.", Goes::Unread)]).await;
  go.cancel();
  shown.until_ended(1).await;
  let turns = agent.turns();
  let pictures = |turn: usize| (turns[turn].images.len(), turns[turn].prompt.contains("turn is about"));
  assert_eq!(
    (pictures(2), pictures(4)),
    ((1, false), (1, true)),
    "{}",
    turns[4].prompt
  );
}

#[tokio::test]
async fn memory_leaves_a_turn_that_is_tried_again_what_its_command_has_told_it() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let failed = AgentError::Failed(Told::said("no"));
  let agent = Script::new([
    fails(vec![session("s1"), text("I begin.")], failed),
    writes(WRITTEN),
    answers("Done."),
  ]);
  let chat = window.chat.clone();
  chat.say(release(), codex(&agent)).await.unwrap();
  window.see().await;
  chat.compact(String::new(), codex(&agent)).await.unwrap();
  up_to(&mut window.watch, is_over).await;
  chat.try_again(codex(&agent)).await.unwrap();
  window.see().await;
  let told = agent.prompts().pop().unwrap();
  assert!(
    told.contains(TOLD_AGAIN) && told.ends_with("</message>\n\nGo on where you stopped."),
    "{told}"
  );
}

struct LongSkill;

impl Commands for LongSkill {
  fn told(&self, _: &Command, message: &str, _: &SoFar) -> Result<String, Told> {
    let filled = "Read all of it.\n".repeat(3_000);
    Ok(format!("{message}\n\n{filled}Never on a Friday.\n{filled}"))
  }
}

#[tokio::test]
async fn memory_leaves_a_turn_all_of_a_long_skill_after_two_refusals() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let refuses = || fails(vec![], AgentError::Failed(Told::said("no")));
  let agent = Script::new([refuses(), writes(WRITTEN), refuses(), refuses(), answers("Done.")]);
  let answerer = || Answerer {
    commands: Arc::new(LongSkill),
    ..by("Codex", &agent)
  };
  let chat = window.chat.clone();
  chat.say(release(), answerer()).await.unwrap();
  window.see().await;
  chat.compact(String::new(), answerer()).await.unwrap();
  up_to(&mut window.watch, is_over).await;
  for _ in 0..3 {
    chat.try_again(answerer()).await.unwrap();
    window.see().await;
  }
  let turns = agent.turns();
  let pictures: Vec<_> = turns[2..].iter().map(|turn| turn.images.len()).collect();
  assert_eq!(pictures, [1, 1, 0], "the last one is told what was refused twice");
  let told = &turns[4].prompt;
  assert!(
    told.contains("Never on a Friday.") && !told.contains("characters are left out"),
    "{told}"
  );
}

#[tokio::test]
async fn memory_leaves_a_turn_what_the_person_has_not_written() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([fills("s1", 900, vec![]), writes(WRITTEN), answers("Done.")]);
  let to_plan = ToPlan {
    message: message("Look at the server."),
    by: begun_by("Codex"),
    rule: Rule::of(&when("2026-12-10T09:00", None), &now()).unwrap(),
    agent: Some("Codex".into()),
  };
  in_time(chat.plan(to_plan, &now())).await.unwrap();
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, codex(&agent)).await;
  shown.until_ended(1).await;
  let told = agent.prompts().pop().unwrap();
  let (_, about) = told.split_once("still counts:\n\n<message>\n").expect(&told);
  assert!(about.contains("Look at the server.\n</message>"), "{told}");
  assert!(!told.contains("<said>"), "{told}");
}

#[tokio::test]
async fn memory_is_made_at_ninety_percent_and_not_before() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    fills("s1", 899, vec![text("There was room.")]),
    ends_with("s1", "It is full.", 900),
    writes(WRITTEN),
    answers("Yes."),
  ]);
  let entries = window.ask("One.", by("Codex", &agent)).await;
  assert_eq!(count(&entries, is_over), 0);
  let entries = asks_until_memory(&mut window, "Two.", by("Codex", &agent)).await;
  let ended = number(&entries, |what| *what == What::Ended(Ended::Done));
  assert!(ended < number(&entries, |what| matches!(what, What::Compacts { alone: true, .. })));
  assert_eq!(words_of(&memories(&entries)[0]), ["One.", "Two."]);
  window.ask("Three.", by("Codex", &agent)).await;
  assert_eq!(agent.sessions()[3], None);
  assert!(begins_with_memory(&agent.prompts()[3]));
}

#[tokio::test]
async fn memory_is_made_after_the_turn_if_the_agent_was_quicker() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let shortens = does(vec![
    session("s1"),
    Step::Context(700),
    Step::SumsUp(SumsUp::Begun),
    Step::SumsUp(SumsUp::Done),
    text("Done."),
    Step::Context(100),
  ]);
  let agent = Script::new([shortens, writes(WRITTEN)]);
  let entries = asks_until_memory(&mut window, "Go.", by("Codex", &agent)).await;
  assert_eq!(memories(&entries).len(), 1);
}

fn plan() -> ProposedPlan {
  ProposedPlan {
    title: "One reader".into(),
    plan: "1. Write it.\n2. Use it.".into(),
  }
}

struct Works;

impl Around for Works {
  fn tasks(&self) -> Vec<(u32, String)> {
    vec![(1, "cargo watch".into())]
  }
}

#[tokio::test]
async fn memory_still_has_word_for_word_what_the_app_writes_after_ten_times() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (chat, questions, news) = (window.chat.clone(), window.chat.questions(), window.chat.helped());
  let first = "  Fix the login:\n\n- `a.rs`, \"b.rs\"\n- <not> c.rs…  ";
  let shows = part(async move |steps: Steps| {
    steps.send(session("s0")).await;
    questions.present(&who(), plan()).await;
    Ok(())
  });
  let rounds = (1..=10).flat_map(|round| {
    let name = format!("s{round}");
    [
      writes(&format!("## Decided\nRound {round}.")),
      does(vec![session(&name), text("On.")]),
    ]
  });
  let agent = Script::new(iter::once(shows).chain(rounds));
  let answerer = || Answerer {
    around: Arc::new(Works),
    ..by("Codex", &agent)
  };
  chat.say(message(first), answerer()).await.unwrap();
  let asked_for = up_to(&mut window.watch, |what| matches!(what, What::Asked { .. })).await;
  let yes = Reply::Plan(PlanReply::Start { allow_edits: false });
  chat.answer(asked(&asked_for).number, yes).unwrap();
  window.see().await;
  let helper = Helped {
    helper: 1,
    what: begins("DeepSeek", "Test it."),
  };
  news.send(helper).await.unwrap();
  up_to(&mut window.watch, |what| matches!(what, What::Helped(_))).await;

  let mut expected = vec![first.to_owned()];
  for round in 1..=10 {
    chat.compact(String::new(), answerer()).await.unwrap();
    let entries = up_to(&mut window.watch, is_over).await;
    let memory = memories(&entries).remove(0);
    assert_eq!(words_of(&memory), expected);
    assert_eq!(memory.plan, Some(plan()));
    let background = [
      Background::Task {
        id: 1,
        command: "cargo watch".into(),
      },
      Background::Helper {
        id: 1,
        name: "tests".into(),
        agent: "DeepSeek".into(),
      },
    ];
    assert_eq!(memory.background, background);
    assert_eq!(memory.written.decided, format!("Round {round}."));
    let words = format!("Word {round}, \"as it is\".");
    window.ask(&words, answerer()).await;
    let told = agent.prompts().pop().unwrap();
    assert!(told.contains(&format!("<said>\n{first}\n</said>")), "{told}");
    assert!(
      told.contains("1. Write it.\n2. Use it.") && told.contains("Task 1: `cargo watch`"),
      "{told}"
    );
    expected.push(words);
  }
}

#[tokio::test]
async fn memory_goes_to_every_agent_and_none_has_to_sum_up_again() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let codex = Script::new([ends_with("x1", "Codex was here.", 200), ends_with("x2", "Again.", 200)]);
  let claude = Script::new([
    ends_with("c1", "Claude was here.", 900),
    writes(WRITTEN),
    ends_with("c2", "Still.", 120),
  ]);
  let deep_seek = Script::new([ends_with("d1", "I am new.", 200)]);
  window.ask("One.", by("Codex", &codex)).await;
  asks_until_memory(&mut window, "Two.", by("Claude Code", &claude)).await;
  window.ask("Three.", by("DeepSeek", &deep_seek)).await;
  window.ask("Four.", by("Codex", &codex)).await;
  window.ask("Five.", by("Claude Code", &claude)).await;
  let memory = |told: String| {
    let (_, memory) = told.split_once("<memory>\n").unwrap();
    memory.split_once("\n</memory>").unwrap().0.to_owned()
  };
  let told = [
    deep_seek.prompts().remove(0),
    codex.prompts().remove(1),
    claude.prompts().remove(2),
  ];
  assert!(
    told[1].contains("I am new.") && !told[1].contains("Codex was here."),
    "{}",
    told[1]
  );
  let [one, two, three] = told.map(memory);
  assert!(one == two && two == three, "{one}\n{two}\n{three}");
  assert_eq!(codex.sessions(), [None, None]);
  let entries = all(&window.chat).await;
  assert_eq!(count(&entries, |what| matches!(what, What::Compacts { .. })), 1);
}

#[tokio::test]
async fn memory_waits_while_something_waits_for_the_person() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (chat, news) = (window.chat.clone(), window.chat.helped());
  let helper = Helped {
    helper: 1,
    what: begins("DeepSeek", "Test it."),
  };
  let (asks, asked_for) = (CancellationToken::new(), asks_as_helper(&chat));
  let is_asked = asks.clone();
  let full = part(async move |steps: Steps| {
    for step in [session("s1"), call("1", "delegate", "a"), Step::Context(900)] {
      steps.send(step).await;
    }
    news.send(helper).await.unwrap();
    tokio::spawn(asked_for);
    is_asked.cancelled().await;
    makes_room(&steps).await;
    steps.send(text("Nobody was held up.")).await;
    Ok(())
  });
  let agent = Script::new([full, writes(WRITTEN)]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let entries = up_to(&mut window.watch, |what| matches!(what, What::Asked { .. })).await;
  let question = asked(&entries).number;
  asks.cancel();
  let entries = window.see().await;
  assert_eq!(count(&entries, |what| matches!(what, What::Compacts { .. })), 0);
  assert_eq!(agent.turns().len(), 1, "it waits after the turn as well");
  chat.answer(question, Reply::Dropped).unwrap();
  let entries = up_to(&mut window.watch, is_over).await;
  assert_eq!(memories(&entries).len(), 1);
}

fn asks_as_helper(chat: &Chat) -> BoxFuture<'static, ()> {
  let questions = chat.questions();
  let helper = Who {
    agent: "DeepSeek".into(),
    helper_of: Some("Codex".into()),
    helper: Some(1),
    script: None,
  };
  Box::pin(async move { drop(questions.approve(&helper, request()).await) })
}

#[tokio::test]
async fn memory_goes_with_what_was_said_meanwhile() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::taking([
    fills("s1", 900, vec![]),
    until(&go, vec![text(WRITTEN)]),
    answers("Both."),
  ]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  shown
    .until(|shown| {
      shown
        .entries
        .iter()
        .any(|entry| matches!(entry.what, What::Compacts { .. }))
    })
    .await;
  steers(&chat, "Also the tests.", "Codex").await;
  shown.until_waiting(&[("Also the tests.", Goes::Unread)]).await;
  go.cancel();
  shown.until_ended(1).await;
  shown.until_waiting(&[]).await;
  let told = agent.prompts().pop().unwrap();
  assert!(
    begins_with_memory(&told) && told.ends_with("new message to you:\n\nAlso the tests."),
    "{told}"
  );
  let at = |wanted: fn(&What) -> bool| number(&shown.entries, wanted);
  assert!(at(is_over) < at(|what| matches!(what, What::SaidMeanwhile(_))));
  assert_eq!(count(&shown.entries, |what| matches!(what, What::Begun(_))), 1);
}

#[tokio::test]
async fn memory_that_is_stopped_ends_the_turn_and_leaves_all_as_it_was() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    fills("s1", 900, vec![]),
    hangs(vec![text("## Decided")]),
    answers("Yes."),
  ]);
  window.chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let entries = up_to(&mut window.watch, |what| matches!(what, What::Compacts { .. })).await;
  assert_eq!(memories(&entries), []);
  in_time(window.chat.stop()).await;
  let entries = window.see().await;
  let [.., Entry { what: compacted, .. }, Entry { what: ended, .. }] = &entries[..] else {
    panic!("{entries:?}")
  };
  assert_eq!(*compacted, What::Compacted(Compacted::Stopped));
  assert_eq!(*ended, What::Ended(Ended::Stopped));
  window.ask("Go on.", by("Codex", &agent)).await;
  assert_eq!(agent.sessions()[2], Some("s1".into()));
}

#[tokio::test]
async fn memory_that_fails_says_why_and_the_turn_goes_on_with_what_it_has() {
  let limit = AgentError::AtLimit {
    agent: "Codex".into(),
    model: None,
    until: None,
  };
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let tries_again = part(async |steps: Steps| {
    steps.send(session("s1")).await;
    // Only at the last of them a tenth of the context is new.
    for holds in [900, 950, 999, 1_000] {
      steps.send(Step::Context(holds)).await;
      makes_room(&steps).await;
      steps.send(text(&format!("{holds}. "))).await;
    }
    Ok(())
  });
  let agent = Script::new([
    tries_again,
    fails(vec![], limit),
    writes(WRITTEN),
    answers("From the memory."),
  ]);
  let entries = window.ask("Go.", by("Codex", &agent)).await;
  let compacted = entries.iter().filter_map(|entry| match &entry.what {
    What::Compacted(compacted) => Some(compacted),
    _ => None,
  });
  let compacted: Vec<_> = compacted.collect();
  let [Compacted::Failed(why), Compacted::Memory(_)] = &compacted[..] else {
    panic!("{compacted:?}")
  };
  assert!(matches!(why.kind, FailureKind::AtLimit { .. }), "{why:?}");
  let texts = story(&entries).into_iter().filter_map(|what| match what {
    What::Step(Step::Text(text)) => Some(text),
    _ => None,
  });
  assert_eq!(texts.collect::<String>(), "900. 950. 999. From the memory.");
  assert_eq!(count(&entries, |what| matches!(what, What::Ended(_))), 1);
}

#[tokio::test]
async fn memory_is_the_old_one_or_the_new_one_after_a_crash() {
  for is_done in [false, true] {
    let runner = Runner::new().await;
    let window = Window::new(runner.chat().await, 0);
    let last = match is_done {
      true => vec![writes(WRITTEN), hangs(vec![session("s2")])],
      false => vec![hangs(vec![text(WRITTEN)])],
    };
    let agent = Script::new(iter::once(fills("s1", 900, vec![])).chain(last));
    window.chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
    let runs = if is_done { 3 } else { 2 };
    let has_begun = async {
      while agent.turns().len() < runs {
        tokio::task::yield_now().await;
      }
    };
    in_time(has_begun).await;
    let id = window.chat.id();
    drop(window);
    let runner = runner.crash().await;
    let mut window = Window::new(runner.chats.chat(id).await.unwrap(), 0);
    let entries = window.see().await;
    assert_eq!(memories(&entries).len(), usize::from(is_done));
    let interrupted = |what: &What| *what == What::Compacted(Compacted::Interrupted);
    assert_eq!(count(&entries, interrupted), usize::from(!is_done), "{entries:?}");
    assert_eq!(entries.last().unwrap().what, What::Ended(Ended::Interrupted));

    let agent = Script::new([answers("On.")]);
    window.ask("Go on.", by("Codex", &agent)).await;
    let expected = (!is_done).then(|| "s1".to_owned());
    assert_eq!(agent.sessions(), [expected]);
    assert_eq!(begins_with_memory(&agent.prompts()[0]), is_done);
  }
}

#[tokio::test]
async fn memory_that_is_too_long_for_a_model_is_not_made_again_and_again() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    ends_with("s1", "Full.", 950),
    writes(WRITTEN),
    fills("s2", 940, vec![text("No room, but on.")]),
    ends_with("s2", "On.", 1_000),
  ]);
  asks_until_memory(&mut window, "One.", by("Codex", &agent)).await;
  window.ask("Two.", by("Codex", &agent)).await;
  window.ask("Three.", by("Codex", &agent)).await;
  runner.is_quiet().await;
  assert_eq!(
    count(&all(&window.chat).await, |what| matches!(what, What::Compacts { .. })),
    1
  );
}

#[tokio::test]
async fn memory_is_undone_for_all_by_going_back_and_goes_along_into_another_chat() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let codex = Script::new([ends_with("x1", "One.", 900), writes(WRITTEN), answers("Anew.")]);
  let deep_seek = Script::new([
    ends_with("d1", "Zero.", 100),
    ends_with("d2", "Two.", 100),
    answers("In the other chat."),
    answers("As before."),
  ]);
  window.ask("Zero?", by("DeepSeek", &deep_seek)).await;
  let first = asks_until_memory(&mut window, "One?", by("Codex", &codex)).await;
  let second = window.ask("Two?", by("DeepSeek", &deep_seek)).await;
  runner.is_quiet().await;

  let id = window.chat.id();
  let through = Until::ThroughReply(second.last().unwrap().number);
  let other = runner.chats.begin_from(id, through).await.unwrap().chat.id;
  let mut other = Window::new(runner.chats.chat(other).await.unwrap(), 0);
  assert_eq!(memories(&all(&other.chat).await).len(), 1);
  other.ask("There?", by("DeepSeek", &deep_seek)).await;
  assert!(
    begins_with_memory(&deep_seek.prompts()[2]),
    "{}",
    deep_seek.prompts()[2]
  );

  go_back(&window.chat, said(&first)).await.unwrap();
  window.watch = window.chat.watch(0);
  assert_eq!(memories(&all(&window.chat).await), []);
  window.ask("One, but shorter?", by("DeepSeek", &deep_seek)).await;
  let told = &deep_seek.prompts()[3];
  assert!(!told.contains("<memory>"), "{told}");
}

#[tokio::test]
async fn memory_takes_the_place_of_what_an_agent_of_an_older_chat_has_summed_up_for_itself() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let codex = Script::new([ends_with("x1", "One.", 100)]);
  window.ask("One?", by("Codex", &codex)).await;
  runner.is_quiet().await;
  let id = window.chat.id();
  let last = runner.last_saved(&window.chat).number;
  drop(window);
  let (compacts, done) = (last + 1, last + 2);
  let by_codex = r#"{"agent":"Codex","account":"main","model":null,"effort":null}"#;
  for (number, what) in [
    (compacts, format!(r#"{{"compacts":{{"by":{by_codex},"keep":""}}}}"#)),
    (done, r#"{"compacted":{"done":{"summary":"All is well."}}}"#.into()),
  ] {
    let entry = format!(r#"{{"number":{number},"at":1,"what":{what}}}"#);
    let put = "INSERT INTO chat_entries (chat, number, entry) VALUES (?, ?, ?)";
    let look = runner.look();
    look
      .execute(put, rusqlite::params![id as i64, number as i64, entry])
      .unwrap();
  }
  let forget = "DELETE FROM chat_sessions";
  runner.look().execute_batch(forget).unwrap();
  let runner = runner.crash().await;

  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), done);
  let deep_seek = Script::new([answers("I see all."), ends_with("d", "Full.", 900), writes(WRITTEN)]);
  let codex = Script::new([ends_with("x2", "From my own.", 100), answers("From that of all.")]);
  window.ask("Codex?", by("Codex", &codex)).await;
  assert!(
    codex.prompts()[0].contains("<summary>\nAll is well.\n</summary>"),
    "{}",
    codex.prompts()[0]
  );
  window.ask("DeepSeek?", by("DeepSeek", &deep_seek)).await;
  let told = &deep_seek.prompts()[0];
  assert!(told.contains("One?") && !told.contains("All is well."), "{told}");
  asks_until_memory(&mut window, "More?", by("DeepSeek", &deep_seek)).await;
  window.ask("And now?", by("Codex", &codex)).await;
  assert!(begins_with_memory(&codex.prompts()[1]), "{}", codex.prompts()[1]);
}

#[tokio::test]
async fn memory_leaves_no_secret_in_what_a_turn_is_told_again() {
  let command = |name: &str| Message {
    text: format!("/{name} hunter2"),
    command: Some(Command::Skill {
      name: name.into(),
      file: "C:/hunter2/SKILL.md".into(),
    }),
    images: Vec::new(),
    device: None,
  };
  let answerer = |agent: &Arc<Script>| Answerer {
    around: Arc::new(Secrets(Ok(()))),
    ..codex(agent)
  };
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([fills("s1", 900, vec![]), writes(WRITTEN), answers("Done.")]);
  window.chat.say(command("release"), answerer(&agent)).await.unwrap();
  window.see().await;
  let goes_on = agent.prompts().pop().unwrap();
  assert!(
    goes_on.contains("<message>\n/release ●●● <release>\n</message>"),
    "{goes_on}"
  );

  // `Spelled` cannot tell the second one, which is then only named.
  for (name, told) in [
    ("release", "/release ●●● <release>"),
    (
      "gone",
      "/gone ●●●\n(with the skill `gone`, which is in `C:/●●●/SKILL.md`)",
    ),
  ] {
    let mut window = Window::new(runner.chat().await, 0);
    let fails = fails(vec![session("s1")], AgentError::Failed(Told::said("no")));
    let mut parts = vec![writes(WRITTEN)];
    if name != "gone" {
      parts.insert(0, fails);
    }
    let first = Script::new(parts);
    window.chat.say(command(name), answerer(&first)).await.unwrap();
    window.see().await;
    window.chat.compact(String::new(), answerer(&first)).await.unwrap();
    up_to(&mut window.watch, is_over).await;
    let other = Script::new([answers("Done.")]);
    let again = Answerer {
      name: "DeepSeek".into(),
      ..answerer(&other)
    };
    window.chat.try_again(again).await.unwrap();
    window.see().await;
    let prompt = other.prompts().pop().unwrap();
    assert!(prompt.contains(&format!("<message>\n{told}\n</message>")), "{prompt}");
    assert!(!prompt.contains("hunter2"), "{prompt}");
  }
  assert!(!goes_on.contains("hunter2"), "{goes_on}");
}

pub struct Secrets(pub Result<(), String>);

impl Around for Secrets {
  fn cover(&self) -> BoxFuture<'_, Result<Cover, String>> {
    let known = self.0.clone();
    Box::pin(async { known.map(|()| Arc::new(|text: String| text.replace("hunter2", "●●●")) as Cover) })
  }

  fn count_of_hidden(&self) -> Option<u64> {
    Some(0)
  }
}

struct Released;

impl Around for Released {
  fn cover(&self) -> BoxFuture<'_, Result<Cover, String>> {
    let cover: Cover = Arc::new(|text| text.replace("hunter2", "●●●").replace("released", "●●●"));
    Box::pin(async { Ok(cover) })
  }
}

#[tokio::test]
async fn memory_has_no_half_of_a_secret_in_what_the_app_has_shortened() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("I wait."),
    fails(vec![session("s1")], AgentError::Failed(Told::said("no"))),
    writes(WRITTEN),
  ]);
  let answerer = || Answerer {
    around: Arc::new(Released),
    ..by("Codex", &agent)
  };
  window.ask("Test it.", answerer()).await;
  let chat = window.chat.clone();
  // Of the 64 KB that are told of all three each has a third, and of that the two halves.
  let printed = format!("{}hunter2{}", "a".repeat(10_922 - 3), "b".repeat(20_000));
  let of = OfTask { printed, ..of_task(1) };
  tells(&chat, "Codex", &of);
  assert!(wakes(&chat, answerer()).await);
  let entries = window.see().await;
  chat.all_saved().await;
  let mut woken = entries
    .into_iter()
    .find(|entry| matches!(entry.what, What::Woken(_)))
    .unwrap();
  if let What::Woken(all) = &mut woken.what {
    all.extend(["a.rs", "b.rs"].map(|file| {
      let file = file.into();
      let now = FileNow::Released;
      OfFile { file, at: 1, now }.into()
    }));
  }
  let entry = serde_json::to_string(&woken).unwrap();
  let update = "UPDATE chat_entries SET entry = ? WHERE chat = ? AND number = ?";
  let of = (entry, chat.id() as i64, woken.number as i64);
  assert_eq!(runner.look().execute(update, of).unwrap(), 1);
  chat.compact(String::new(), answerer()).await.unwrap();
  let memory = memories(&up_to(&mut window.watch, is_over).await).remove(0);
  let said = memory.about.unwrap().app_said;
  assert!(
    said.contains("left out here") && said.contains("`b.rs`, which this chat has held"),
    "{said}"
  );
  let ends = [said.contains("a●\n"), said.contains("ahun"), said.contains("er2b")];
  assert_eq!(ends, [true, false, false]);
}

#[tokio::test]
async fn memory_is_asked_for_without_a_secret_of_what_an_agent_is_told_first() {
  // Of what a tool is used on 200 bytes are told, and here they end in the middle of the object.
  let arguments = json!({"a": "a".repeat(169), "b": {"token": "dummy4711"}, "z": "z".repeat(520)});
  let demo = Step::ToolCall(ToolCall {
    id: "1".into(),
    tool: "test__demo".into(),
    arguments,
  });
  let cover: Cover = Arc::new(|text| {
    text
      .replace(r#"{"token":"dummy4711"}"#, "●●●")
      .replace("hunter2", "●●●")
  });
  let runner = Runner::new().await;
  // Whoever adds an API gives it any name.
  for name in ["Codex", "App", "User"] {
    let mut window = Window::new(runner.chat().await, 0);
    let works = does(vec![
      session("s1"),
      Step::Text("I take hun".into()),
      demo.clone(),
      Step::Text("ter2.".into()),
    ]);
    let first = Script::new([works]);
    window.ask("Take hunter2.", by(name, &first)).await;
    let deep_seek = Script::new([writes(WRITTEN), answers("Done.")]);
    let other = || Answerer {
      around: Arc::new(Covers(cover.clone())),
      ..by("DeepSeek", &deep_seek)
    };
    window.chat.compact("Keep hunter2.".into(), other()).await.unwrap();
    memories(&up_to(&mut window.watch, is_over).await).remove(0);
    let prompt = &deep_seek.prompts()[0];
    for told in ["[User]\nTake ●●●.", "\"b\":●●●", "Keep ●●●."] {
      assert!(prompt.contains(told), "{name}: {told}\n\n{prompt}");
    }
    for secret in ["dummy", "hun", "ter2"] {
      assert!(!prompt.contains(secret), "{name}: {secret}\n\n{prompt}");
    }
  }
}

#[tokio::test]
async fn memory_has_no_secret_and_is_not_made_if_nobody_knows_them() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([answers("I use hunter2."), writes("## Found out\nThe word is hunter2.")]);
  window.ask("Take hunter2.", by("Codex", &agent)).await;
  let with = |known: Result<(), String>| Answerer {
    around: Arc::new(Secrets(known)),
    ..by("Codex", &agent)
  };
  let chat = window.chat.clone();
  chat
    .compact(String::new(), with(Err("The secrets cannot be read.".into())))
    .await
    .unwrap();
  let entries = up_to(&mut window.watch, is_over).await;
  let Some(What::Compacted(Compacted::Failed(why))) = entries.last().map(|entry| &entry.what) else {
    panic!("{entries:?}")
  };
  assert_eq!(why.told.sentence, "The secrets cannot be read.");
  assert_eq!(agent.prompts().len(), 1, "nothing went out");
  chat.compact(String::new(), with(Ok(()))).await.unwrap();
  let memory = memories(&up_to(&mut window.watch, is_over).await).remove(0);
  assert_eq!(words_of(&memory), ["Take ●●●."]);
  assert_eq!(memory.written.found_out, "The word is ●●●.");
}

#[tokio::test]
async fn memory_says_what_it_has_cost() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let usage = Usage {
    input: 700,
    output: 90,
    ..Usage::default()
  };
  let costs = does(vec![session("aside"), text(WRITTEN), Step::Usage(usage.clone())]);
  let agent = Script::new([ends_with("s1", "Full.", 950), costs]);
  let memory = memories(&asks_until_memory(&mut window, "Go.", by("Codex", &agent)).await).remove(0);
  assert_eq!(memory.usage, Some(usage));
}

#[tokio::test]
async fn memory_begins_before_what_waits_and_only_once() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (go, writes_on) = (CancellationToken::new(), CancellationToken::new());
  let used = Usage {
    context_window: Some(WINDOW),
    ..Usage::default()
  };
  let full = vec![session("s1"), Step::Context(950), Step::Usage(used)];
  let agent = Script::new([until(&go, full), until(&writes_on, vec![text(WRITTEN)])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "Then this.", "Codex").await;
  go.cancel();
  shown
    .until(|shown| {
      shown
        .entries
        .iter()
        .any(|entry| matches!(entry.what, What::Compacts { .. }))
    })
    .await;
  let refused = chat.compact(String::new(), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::Working)), "{refused:?}");
  assert_eq!(shown.words(), ["Then this."]);
  writes_on.cancel();
  shown
    .until(|shown| shown.entries.iter().any(|entry| is_over(&entry.what)))
    .await;
  assert!(in_time(chat.follows()).await, "it goes with the new memory");
}

#[tokio::test]
async fn memory_leaves_a_turn_all_the_messages_that_it_is_about() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::new([
    until(&go, vec![session("s0")]),
    fills("s1", 900, vec![]),
    writes(WRITTEN),
    fails(vec![session("s2")], AgentError::Failed(Told::said("no"))),
    answers("Blue."),
  ]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["Make it red.", "Make it blue."] {
    waits(&chat, words, "Codex").await;
  }
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  chat.try_again(by("Claude Code", &agent)).await.unwrap();
  shown.until_ended(3).await;
  let prompts = agent.prompts();
  for told in &prompts[3..] {
    let [red, blue] = ["Make it red.", "Make it blue."].map(|words| told.find(words).expect(words));
    assert!(red < blue, "{told}");
    assert!(told.contains("the later one counts"), "{told}");
  }
}
