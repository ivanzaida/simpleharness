use std::collections::HashSet;
use std::future::pending;

use simpleharness_link::chat::{Goes, Picture, Suggestion, Waiting};
use simpleharness_link::goal::Goal;
use simpleharness_link::later::Planned;
use simpleharness_link::messages::{Refusal, Until};
use simpleharness_link::woken::Untold;
use tokio_util::sync::CancellationToken;

use super::back::{all, answers, go_back, pictures, said};
use super::meanwhile::steers;
use super::*;

pub(super) fn begun_by(agent: &str) -> Begun {
  match begun(agent) {
    What::Begun(by) => by,
    what => panic!("{what:?}"),
  }
}

pub(super) fn until(go: &CancellationToken, all: Vec<Step>) -> Part {
  let go = go.clone();
  part(async move |steps: Steps| {
    for step in all {
      steps.send(step).await;
    }
    go.cancelled().await;
    Ok(())
  })
}

pub(super) struct Shown {
  pub watch: Watch,
  pub entries: Vec<Entry>,
  /// `None` until it was told of it.
  takes_messages: bool,
  pub waiting: Option<Vec<Waiting>>,
  pub entered: Vec<(u64, u64)>,
  pub untold: Vec<Untold>,
  pub planned: Vec<Planned>,
  suggestion: Option<Suggestion>,
  goal: Option<Box<Goal>>,
  series: HashSet<String>,
}

impl Shown {
  pub fn of(chat: &Chat) -> Self {
    Self {
      watch: chat.watch(0),
      entries: Vec::new(),
      takes_messages: false,
      waiting: None,
      entered: Vec::new(),
      untold: Vec::new(),
      planned: Vec::new(),
      suggestion: None,
      goal: None,
      series: HashSet::new(),
    }
  }

  pub async fn until(&mut self, is_so: impl Fn(&Self) -> bool) {
    while !is_so(self) {
      match timeout(Duration::from_secs(30), self.watch.next()).await {
        Ok(next) => match next.unwrap() {
          Next::Entries(entries) => self.entries.extend(entries),
          Next::Waiting {
            entries,
            waiting,
            untold,
            planned,
            takes_messages,
            suggestion,
            goal,
            entered,
            ..
          } => {
            self.entries.extend(entries);
            let is_same = entered.is_empty()
              && self.takes_messages == takes_messages
              && self.waiting.as_ref() == Some(&waiting)
              && self.untold == untold
              && self.planned == planned
              && self.suggestion == suggestion
              && self.goal == goal;
            self.takes_messages = takes_messages;
            assert!(!is_same, "it is no news");
            let of_an_agent = planned.iter().filter(|plan| plan.planned_by.is_some());
            let series = of_an_agent.filter(|plan| plan.times.every.is_some());
            self.series.extend(series.map(|plan| plan.words.clone()));
            (self.waiting, self.untold, self.planned) = (Some(waiting), untold, planned);
            (self.suggestion, self.goal) = (suggestion, goal);
            self.entered.extend(entered);
          }
          Next::Back(to) => self.entries.retain(|entry| entry.number <= to),
        },
        Err(_) => panic!("{:#?}\n{:#?}", self.entries, self.waiting),
      }
      self.has_each_message_once();
    }
  }

  /// Each message of these tests has words of its own, but for a series of an agent: of that an earlier one can be in the chat.
  fn has_each_message_once(&self) {
    for row in self.waiting.iter().flatten() {
      let has_entered = self.entered.iter().any(|(waited_as, _)| *waited_as == row.number);
      assert!(!has_entered, "it is in the chat and waits: {row:#?}");
      let words = &row.words;
      let is_it = |entry: &&Entry| matches!(&entry.what, What::Said(text) | What::SaidMeanwhile(text) if text == words);
      let is_in_series = |entry: &&Entry| entry.planned_by.is_some() && self.series.contains(words);
      let mut said = self.entries.iter().filter(|entry| !is_in_series(entry));
      assert_eq!(said.find(is_it), None, "it is in the chat and waits");
    }
  }

  pub async fn until_waiting(&mut self, all: &[(&str, Goes)]) {
    let all: Vec<_> = all
      .iter()
      .map(|(words, goes)| ((*words).to_owned(), goes.clone()))
      .collect();
    let told = |shown: &Self| {
      let rows = shown.waiting.iter().flatten();
      rows
        .map(|row| (row.words.clone(), row.goes.clone()))
        .collect::<Vec<_>>()
    };
    let is_so = |shown: &Self| shown.waiting.is_some() && told(shown) == all;
    self.until(is_so).await;
  }

  pub async fn until_ended(&mut self, turns: usize) {
    let ends = |shown: &Self| {
      let ends = shown
        .entries
        .iter()
        .filter(|entry| matches!(entry.what, What::Ended(_)));
      ends.count()
    };
    self.until(|shown| ends(shown) >= turns).await;
  }

  pub fn words(&self) -> Vec<String> {
    let rows = self.waiting.iter().flatten();
    rows.map(|row| row.words.clone()).collect()
  }

  pub fn number(&self, words: &str) -> u64 {
    let mut rows = self.waiting.iter().flatten();
    let row = rows.find(|row| row.words == words);
    row.unwrap_or_else(|| panic!("{words:?} does not wait")).number
  }
}

pub(super) async fn waits(chat: &Chat, words: &str, agent: &str) {
  assert!(in_time(chat.wait(message(words), begun_by(agent), None)).await.unwrap());
}

pub(super) fn after(agent: &str) -> Goes {
  Goes::AfterTurn(agent.into())
}

const NOT_SENT: Goes = Goes::NotSent(None);

pub(super) async fn begins_next(chat: &Chat, by: Answerer) -> u64 {
  assert!(in_time(chat.follows()).await);
  let (next, ..) = chat.next_to_send().unwrap();
  assert!(in_time(chat.send(next, by)).await.unwrap());
  next
}

#[tokio::test]
async fn conversation_message_waits_until_the_turn_is_done() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut early = Shown::of(&chat);
  early.until_waiting(&[]).await;
  let refused = in_time(chat.wait(message("For whom?"), begun_by("Codex"), None)).await;
  assert!(!refused.unwrap(), "nobody works");

  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![session("a"), text("I work.")]), answers("It is red.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let shows = Message {
    text: "What is this?".into(),
    images: vec![image(b"red")],
    command: None,
    device: None,
  };
  assert!(
    in_time(chat.wait_for_turn(shows, begun_by("Codex"), None, true))
      .await
      .unwrap()
  );
  let long = "ü".repeat(5000);
  waits(&chat, &long, "Codex").await;

  let beginning = "ü".repeat(1000);
  let both = [("What is this?", after("Codex")), (&*beginning, after("Codex"))];
  let mut late = Shown::of(&chat);
  for shown in [&mut early, &mut late] {
    shown.until_waiting(&both).await;
    shown.until(|shown| shown.entries.len() == 4).await;
  }
  assert_eq!(early.waiting, late.waiting);
  let waiting = early.waiting.clone().unwrap();
  assert!(waiting[0].number < waiting[1].number);
  assert_eq!(waiting[0].by, begun_by("Codex"));
  let [Picture { name, media_type }] = &waiting[0].pictures[..] else {
    panic!("{waiting:?}")
  };
  assert_eq!(media_type, "image/png");
  assert_eq!(chat.picture(name).await.unwrap(), Some(image(b"red")));
  assert_eq!(pictures(&runner), [b"red"]);

  assert!(chat.next_to_send().is_none());
  go.cancel();
  let first = begins_next(&chat, by("Codex", &agent)).await;
  assert_eq!(first, waiting[0].number);
  let again = in_time(chat.send(first, by("Codex", &agent))).await;
  assert!(matches!(again, Ok(false) | Err(ChatError::Working)), "{again:?}");
  for shown in [&mut early, &mut late] {
    shown.until_ended(2).await;
    shown.until_waiting(&[]).await;
    let expected = [
      What::Said("Go.".into()),
      begun("Codex"),
      What::Step(session("a")),
      What::Step(text("I work.")),
      What::Ended(Ended::Done),
      What::Said("What is this?".into()),
      What::Said(long.clone()),
      begun("Codex"),
      What::Step(text("It is red.")),
      What::Ended(Ended::Done),
    ];
    assert_eq!(story(&shown.entries), expected);
    assert_eq!(shown.entries[5].pictures, waiting[0].pictures);
    assert_numbers_grow(&shown.entries);
  }
  let turns = agent.turns();
  assert_eq!(turns[1].images, [image(b"red")]);
  assert!(turns[1].prompt.contains("What is this?") && turns[1].prompt.contains(&long));
  assert!(!chat.is_answering());
}

#[tokio::test]
async fn conversation_list_hears_at_once_of_a_message_that_has_to_wait() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let chat = runner.chat().await;
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![text("One.")]), answers("Two.")]);
  chat.say(message("One?"), by("Codex", &agent)).await.unwrap();
  let id = chat.id();
  sidebar
    .see(id, |chat| chat.now == Now::Working && chat.title == "One?")
    .await;
  let first = sidebar.chats[&id].written;
  clock_moves_on();
  waits(&chat, "Two?", "Codex").await;
  sidebar.see(id, |chat| chat.written > first).await;
  let second = sidebar.chats[&id].written;
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  sidebar.see(id, |chat| chat.now == Now::Idle).await;
  assert_eq!(sidebar.chats[&id].written, second);
}

#[tokio::test]
async fn conversation_list_says_that_a_turn_is_over_also_if_the_next_one_follows_at_once() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let chat = runner.chat().await;
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![text("One.")]), answers("Two.")]);
  chat.say(message("One?"), by("Codex", &agent)).await.unwrap();
  let first = chat.turn_of(&who()).unwrap();
  waits(&chat, "Two?", "Codex").await;
  sidebar.see(chat.id(), |chat| chat.now == Now::Working).await;
  assert!(sidebar.chats[&chat.id()].over_before < first);

  go.cancel();
  sidebar.see(chat.id(), |chat| chat.over_before > first).await;
  let (over_before, now) = {
    let listed = &sidebar.chats[&chat.id()];
    (listed.over_before, listed.now)
  };
  assert_eq!(
    (now, chat.turn_of(&who())),
    (Now::Working, None),
    "the next one follows"
  );
  begins_next(&chat, by("Codex", &agent)).await;
  sidebar.see(chat.id(), |chat| chat.now == Now::Idle).await;
  assert!(sidebar.chats[&chat.id()].over_before > over_before);

  let said = |what: &What| *what == What::Said("Two?".into());
  let whole = all(&chat).await;
  let two = whole.iter().find(|entry| said(&entry.what)).unwrap().number;
  go_back(&chat, two).await.unwrap();
  sidebar.see_all(&runner).await;
  let listed = &sidebar.chats[&chat.id()];
  assert!(listed.over_before > two, "a turn that was taken away is over as well");
}

#[tokio::test]
async fn conversation_list_names_a_helper_that_goes_on_after_its_turn() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let chat = runner.chat().await;
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![text("One.")])]);
  chat.say(message("One?"), by("Codex", &agent)).await.unwrap();
  let helper = Who {
    helper: Some(1),
    ..who()
  };
  assert_eq!(chat.turn_of(&helper), None);
  let [begins, _, ends] = helps(1, "1");
  chat.helped().send(begins).await.unwrap();
  let (chat, helper) = (&chat, &helper);
  in_time(async {
    while chat.turn_of(helper).is_none() {
      tokio::task::yield_now().await;
    }
  })
  .await;
  let (turn, begun) = (chat.turn_of(&who()).unwrap(), chat.turn_of(helper).unwrap());
  assert!(begun > turn);
  assert!(sidebar.chats.values().all(|chat| chat.still_open.is_empty()));

  go.cancel();
  sidebar.see(chat.id(), |chat| chat.over_before > begun).await;
  let listed = &sidebar.chats[&chat.id()];
  assert_eq!(listed.still_open, [begun]);
  assert_eq!((chat.turn_of(&who()), chat.turn_of(helper)), (None, Some(begun)));
  chat.helped().send(ends).await.unwrap();
  sidebar.see(chat.id(), |chat| chat.still_open.is_empty()).await;
  assert_eq!(chat.turn_of(helper), None);
}

#[tokio::test]
async fn conversation_tells_after_whose_turn_a_message_goes() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for (words, agent) in [
    ("1", "Codex"),
    ("2", "Claude Code"),
    ("3", "Claude Code"),
    ("4", "Codex"),
  ] {
    waits(&chat, words, agent).await;
  }
  let other_model = Begun {
    model: Some("large".into()),
    ..begun_by("Codex")
  };
  assert!(chat.wait(message("5"), other_model, None).await.unwrap());
  let all = [
    ("1", after("Codex")),
    ("2", after("Codex")),
    ("3", after("Codex")),
    ("4", after("Claude Code")),
    ("5", after("Codex")),
  ];
  shown.until_waiting(&all).await;
  in_time(chat.stop()).await;
  shown.until_waiting(&all.map(|(words, _)| (words, NOT_SENT))).await;
}

#[tokio::test]
async fn conversation_message_is_taken_out_once_and_comes_back_to_its_place() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let shows = Message {
    text: "2".into(),
    images: vec![image(b"red"), image(b"blue")],
    command: None,
    device: None,
  };
  waits(&chat, "1", "Codex").await;
  assert!(chat.wait(shows.clone(), begun_by("Codex"), None).await.unwrap());
  waits(&chat, "3", "Codex").await;
  let rows = |words: &[&'static str]| -> Vec<_> { words.iter().map(|words| (*words, after("Codex"))).collect() };
  shown.until_waiting(&rows(&["1", "2", "3"])).await;
  let second = shown.number("2");

  let (one, other) = tokio::join!(chat.take_out(second, pending()), chat.take_out(second, pending()));
  let taken: Vec<_> = [one, other].into_iter().filter_map(|taken| taken.unwrap()).collect();
  assert_eq!(taken, [(shows.clone(), begun_by("Codex"))]);
  shown.until_waiting(&rows(&["1", "3"])).await;
  assert_eq!(pictures(&runner), Vec::<Vec<u8>>::new());
  assert_eq!(chat.take_out(4711, pending()).await.unwrap(), None);

  assert_eq!(chat.taken_out(second), Some(begun_by("Codex")));
  for _ in 0..2 {
    chat.put_back(second, shows.clone(), begun_by("Codex")).await.unwrap();
  }
  shown.until_waiting(&rows(&["1", "2", "3"])).await;
  assert_eq!((shown.number("2"), pictures(&runner).len()), (second, 2));

  chat.take_out(second, pending()).await.unwrap().unwrap();
  let changed = chat.wait(message("2, but"), begun_by("Codex"), Some(second)).await;
  assert!(changed.unwrap());
  shown.until_waiting(&rows(&["1", "2, but", "3"])).await;
  assert!(shown.number("2, but") > shown.number("3"));
  assert_eq!(chat.taken_out(second), None);
  assert_eq!(pictures(&runner), Vec::<Vec<u8>>::new());
}

#[tokio::test]
async fn conversation_message_that_is_given_back_after_the_turn_goes_as_it_would_have() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![]), answers("Two."), hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["1", "2"] {
    waits(&chat, words, "Codex").await;
  }
  shown
    .until_waiting(&[("1", after("Codex")), ("2", after("Codex"))])
    .await;
  let numbers = ["1", "2"].map(|words| shown.number(words));
  for number in numbers {
    chat.take_out(number, pending()).await.unwrap().unwrap();
  }
  go.cancel();
  shown.until_ended(1).await;
  assert!(!chat.is_answering());

  chat
    .put_back(numbers[1], message("2"), begun_by("Codex"))
    .await
    .unwrap();
  shown.until_waiting(&[("2", Goes::Now)]).await;
  assert!(chat.is_answering() && chat.works());
  assert!(matches!(go_back(&chat, 1).await, Err(ChatError::Working)));
  let refused = chat.say(message("Quick."), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::Working)));
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;

  chat.say(message("Go on."), by("Codex", &agent)).await.unwrap();
  in_time(chat.stop()).await;
  chat
    .put_back(numbers[0], message("1"), begun_by("Codex"))
    .await
    .unwrap();
  shown.until_waiting(&[("1", NOT_SENT)]).await;
  assert!(!chat.is_answering());
}

#[tokio::test]
async fn conversation_message_that_is_sent_now_is_the_next_one() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (go, codex) = (CancellationToken::new(), || after("Codex"));
  let agent = Script::new([until(&go, vec![]), fails(vec![], at_limit()), answers("Three.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for (words, agent) in [("1", "Codex"), ("2", "Claude Code"), ("3", "Codex"), ("4", "DeepSeek")] {
    waits(&chat, words, agent).await;
  }
  let first = [
    ("1", codex()),
    ("2", codex()),
    ("3", after("Claude Code")),
    ("4", codex()),
  ];
  shown.until_waiting(&first).await;
  assert!(!chat.send_now(shown.number("3")).unwrap());
  shown
    .until_waiting(&[
      ("3", codex()),
      ("1", codex()),
      ("2", codex()),
      ("4", after("Claude Code")),
    ])
    .await;
  assert!(!chat.send_now(shown.number("4")).unwrap());
  let four = [("3", codex()), ("4", codex()), ("1", after("DeepSeek")), ("2", codex())];
  shown.until_waiting(&four).await;

  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  shown
    .until_waiting(&[("4", NOT_SENT), ("1", NOT_SENT), ("2", NOT_SENT)])
    .await;
  assert!(!chat.is_answering());
  assert!(chat.send_now(shown.number("4")).unwrap());
  shown
    .until_waiting(&[("4", Goes::Now), ("1", NOT_SENT), ("2", NOT_SENT)])
    .await;
  begins_next(&chat, by("DeepSeek", &agent)).await;
  shown.until_ended(3).await;
  assert!(!chat.is_answering(), "the others wait for the person");
  assert!(!chat.send_now(4711).unwrap());
}

#[tokio::test]
async fn conversation_messages_sent_now_while_an_agent_works_go_in_the_order_of_the_presses() {
  let cases = [
    (false, "Codex", ["A", "B", "C"]),
    (false, "Codex", ["C", "B", "A"]),
    (false, "Claude Code", ["B", "A", "C"]),
    (true, "Claude Code", ["A", "B", "C"]),
    (true, "Claude Code", ["C", "B", "A"]),
  ];
  for (takes, agent, pressed) in cases {
    let case = format!("takes: {takes}, for {agent}, {pressed:?}");
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let mut shown = Shown::of(&chat);
    let script = Script::with([hangs(vec![])], false, takes);
    chat.say(message("Go."), by("Codex", &script)).await.unwrap();
    waits(&chat, "Waits", "Codex").await;
    for words in ["A", "B", "C"] {
      waits(&chat, words, agent).await;
    }
    let mut order = vec!["Waits", "A", "B", "C"];
    shown.until(|shown| shown.words() == order).await;
    if takes {
      steers(&chat, "Steers", "Codex").await;
      order.insert(0, "Steers");
      shown.until(|shown| shown.words() == order).await;
    }
    let numbers = pressed.map(|words| shown.number(words));
    for number in numbers.into_iter().chain([numbers[0]]) {
      assert!(!chat.send_now(number).unwrap(), "{case}");
    }
    let steering: &[&str] = if takes { &["Steers"] } else { &[] };
    let order = [steering, &pressed, &["Waits"]].concat();
    in_time(chat.all_saved()).await;
    let id = chat.id();
    drop((chat, shown));
    let runner = runner.crash().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    shown.until(|shown| !shown.words().is_empty()).await;
    assert_eq!(shown.words(), order, "{case}");
  }
}

#[tokio::test]
async fn conversation_message_sent_now_stays_before_later_presses_while_it_is_changed() {
  for is_changed in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let mut shown = Shown::of(&chat);
    let agent = Script::new([hangs(vec![])]);
    chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
    for words in ["Waits", "A", "B", "C"] {
      waits(&chat, words, "Claude Code").await;
    }
    shown.until(|shown| shown.words().len() == 4).await;
    let [a, b, c] = ["A", "B", "C"].map(|words| shown.number(words));
    chat.send_now(a).unwrap();
    let (taken, who) = chat.take_into_box(a, 1, pending()).await.unwrap().unwrap();
    let first = if is_changed {
      let changed = chat.wait(message("A, but"), who, Some(a));
      assert!(in_time(changed).await.unwrap());
      chat.send_now(b).unwrap();
      chat.send_now(c).unwrap();
      "A, but"
    } else {
      chat.send_now(b).unwrap();
      chat.send_now(c).unwrap();
      chat.put_back(a, taken, who).await.unwrap();
      "A"
    };
    shown
      .until_waiting(&[
        (first, after("Codex")),
        ("B", after("Codex")),
        ("C", after("Codex")),
        ("Waits", after("Codex")),
      ])
      .await;
    in_time(chat.stop()).await;
  }
}

#[tokio::test]
async fn conversation_messages_sent_before_a_turn_begins_go_in_that_order() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([hangs(vec![]), answers("A."), answers("B."), answers("C.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["X", "B", "A"] {
    waits(&chat, words, "Codex").await;
  }
  in_time(chat.stop()).await;
  shown
    .until_waiting(&[("X", NOT_SENT), ("B", NOT_SENT), ("A", NOT_SENT)])
    .await;
  let [a, b] = ["A", "B"].map(|words| shown.number(words));
  assert!(chat.send_now(a).unwrap());
  assert!(!chat.send_now(b).unwrap(), "the first of them begins the turn");
  assert!(!chat.send_now(b).unwrap(), "pressed twice, it stays behind");
  chat.wait_first(message("C"), begun_by("Codex"), None).await.unwrap();
  shown
    .until_waiting(&[
      ("A", Goes::Now),
      ("B", after("Codex")),
      ("X", NOT_SENT),
      ("C", after("Codex")),
    ])
    .await;
  assert!(!chat.send_now(shown.number("X")).unwrap());
  let line = [
    ("A", Goes::Now),
    ("B", after("Codex")),
    ("C", after("Codex")),
    ("X", after("Codex")),
  ];
  shown.until_waiting(&line).await;
  for (turn, number) in [(2, a), (3, b)] {
    assert_eq!(begins_next(&chat, by("Codex", &agent)).await, number);
    shown.until_ended(turn).await;
  }
}

#[tokio::test]
async fn conversation_first_that_was_not_sent_goes_and_one_in_the_box_does_not() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  assert!(!chat.has_first_to_send());
  assert_eq!(chat.send_first().unwrap(), None, "nothing waits");
  let agent = Script::new([hangs(vec![]), answers("Two."), answers("Three.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  assert_eq!(chat.send_first().unwrap(), None, "nothing waits");
  for (words, agent) in [("1", "Codex"), ("2", "Claude Code"), ("3", "DeepSeek"), ("4", "Codex")] {
    waits(&chat, words, agent).await;
  }
  assert!(!chat.has_first_to_send(), "the agent at work takes no messages");
  in_time(chat.stop()).await;
  let all = ["1", "2", "3", "4"].map(|words| (words, NOT_SENT));
  shown.until_waiting(&all).await;

  let first = shown.number("1");
  let (taken, who) = chat.take_out(first, pending()).await.unwrap().unwrap();
  assert_eq!(chat.send_first().unwrap(), Some(true), "a turn begins");
  shown
    .until_waiting(&[("2", Goes::Now), ("3", NOT_SENT), ("4", NOT_SENT)])
    .await;
  let two = shown.number("2");
  assert_eq!(begins_next(&chat, by("Claude Code", &agent)).await, two);
  shown.until_ended(2).await;
  chat.put_back(first, taken, who).await.unwrap();
  shown
    .until_waiting(&[("1", NOT_SENT), ("3", NOT_SENT), ("4", NOT_SENT)])
    .await;
  assert_eq!(chat.send_first().unwrap(), Some(true), "it is the first again");
  assert_eq!(begins_next(&chat, by("Codex", &agent)).await, first);
  shown.until_ended(3).await;
  shown.until_waiting(&[("3", NOT_SENT), ("4", NOT_SENT)]).await;
}

#[tokio::test]
async fn conversation_message_that_went_back_and_was_read_at_once_is_told_as_read() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([hangs(vec![]), answers("Two.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "1", "Codex").await;
  in_time(chat.stop()).await;
  shown.until_waiting(&[("1", NOT_SENT)]).await;
  let first = shown.number("1");
  let (taken, who) = chat.take_out(first, pending()).await.unwrap().unwrap();
  shown.until_waiting(&[]).await;

  chat.put_back(first, taken, who).await.unwrap();
  assert_eq!(chat.send_first().unwrap(), Some(true), "a turn begins");
  assert_eq!(begins_next(&chat, by("Codex", &agent)).await, first);
  shown.until_ended(2).await;
  let is_it = |entry: &&Entry| matches!(&entry.what, What::Said(text) if text == "1");
  let entry = shown.entries.iter().find(is_it).unwrap().number;
  assert_eq!(shown.entered, [(first, entry)]);
}

#[tokio::test]
async fn conversation_message_that_cannot_go_says_why_and_nothing_behind_it_goes() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  chat
    .say(message("Go."), by("Codex", &Script::new([until(&go, vec![])])))
    .await
    .unwrap();
  waits(&chat, "1", "Claude Code").await;
  waits(&chat, "2", "Codex").await;
  go.cancel();
  assert!(in_time(chat.follows()).await);
  let (next, ..) = chat.next_to_send().unwrap();
  let why = Refusal {
    kind: FailureKind::SignedOut,
    told: Told::said("Claude Code is signed out."),
  };
  assert!(!chat.cannot_go(4711, why.clone()));
  assert!(chat.cannot_go(next, why.clone()));
  let both = [("1", Goes::NotSent(Some(why))), ("2", NOT_SENT)];
  shown.until_waiting(&both).await;
  assert!(!chat.is_answering());

  let id = chat.id();
  drop((chat, shown));
  let runner = runner.restart().await;
  let mut shown = Shown::of(&runner.chats.chat(id).await.unwrap());
  shown.until_waiting(&both).await;
}

#[tokio::test]
async fn conversation_sends_nothing_by_itself_after_a_turn_that_did_not_end_well() {
  let ways: [(Part, bool); 3] = [
    (fails(vec![], at_limit()), false),
    (hangs(vec![]), true),
    (hangs(vec![]), false),
  ];
  for (work, stops) in ways {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let go = CancellationToken::new();
    let held = go.clone();
    let agent = Script::taking([
      part(async move |steps: Steps| {
        held.cancelled().await;
        work(steps).await
      }),
      answers("Yes."),
    ]);
    chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
    let mut shown = Shown::of(&chat);
    super::meanwhile::steers(&chat, "1", "Codex").await;
    waits(&chat, "2", "Claude Code").await;
    let numbers = async |shown: &mut Shown| {
      shown.until(|shown| shown.words() == ["1", "2"]).await;
      [shown.number("1"), shown.number("2")]
    };
    let before = numbers(&mut shown).await;
    shown.until_waiting(&[("1", Goes::Unread), ("2", after("Codex"))]).await;
    go.cancel();
    if stops {
      in_time(chat.stop()).await;
    }
    let both = [("1", NOT_SENT), ("2", NOT_SENT)];
    let id = chat.id();
    if stops {
      shown.until_waiting(&both).await;
    }
    drop((chat, shown));
    // The last way is that the runner ends while the agent works.
    let runner = runner.crash().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    shown.until_waiting(&both).await;
    assert_eq!(numbers(&mut shown).await, before);

    assert!(!chat.is_answering());
    chat.try_again(by("Codex", &agent)).await.unwrap();
    shown.until_ended(2).await;
    assert!(!chat.is_answering());
    shown.until_waiting(&both).await;
    runner.is_quiet().await;

    chat.take_out(before[0], pending()).await.unwrap().unwrap();
    chat.put_back(before[0], message("1"), begun_by("Codex")).await.unwrap();
    shown.until(|shown| shown.words() == ["1", "2"]).await;
  }
}

#[tokio::test]
async fn conversation_has_room_for_fifty_that_wait() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let numbered = |number: usize| message(&format!("message {number}"));
  for number in 1..=50 {
    assert!(chat.wait(numbered(number), begun_by("Codex"), None).await.unwrap());
  }
  let refused = chat.wait(numbered(51), begun_by("Codex"), None).await.unwrap_err();
  assert!(matches!(refused, ChatError::TooManyWait));
  assert_eq!(
    refused.told().whole().sentence,
    "50 messages wait in this chat already, and there is no room for another. Take one out, or wait until an agent has one."
  );
  let mut shown = Shown::of(&chat);
  shown.until(|shown| shown.words().len() == 50).await;
  let first = shown.number("message 1");
  chat.take_out(first, pending()).await.unwrap().unwrap();
  assert!(chat.wait(numbered(51), begun_by("Codex"), None).await.unwrap());
  // Whoever gives one back has nowhere else to go with it.
  chat.put_back(first, numbered(1), begun_by("Codex")).await.unwrap();
  shown
    .until(|shown| shown.words().first().is_some_and(|first| first == "message 1") && shown.words().len() == 51)
    .await;
}

#[tokio::test]
async fn conversation_goes_back_and_is_copied_beside_what_waits() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("One."), hangs(vec![]), answers("Anew.")]);
  let with = |words: &str, picture: &[u8]| Message {
    text: words.into(),
    images: vec![image(picture)],
    command: None,
    device: None,
  };
  chat.say(message("One?"), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  chat.say(with("Two?", b"red"), by("Codex", &agent)).await.unwrap();
  assert!(
    chat
      .wait(with("Three?", b"red"), begun_by("Codex"), None)
      .await
      .unwrap()
  );
  in_time(chat.stop()).await;
  shown.until_waiting(&[("Three?", NOT_SENT)]).await;

  let copy = runner
    .chats
    .begin_from(chat.id(), Until::ThroughReply(3))
    .await
    .unwrap();
  let copy = runner.chats.chat(copy.chat.id).await.unwrap();
  Shown::of(&copy).until_waiting(&[]).await;

  let second = shown.entries.iter().rfind(|entry| matches!(entry.what, What::Said(_)));
  let second = second.unwrap().number;
  assert_eq!(go_back(&chat, second).await.unwrap(), with("Two?", b"red"));
  assert_eq!(pictures(&runner), [b"red"]);
  assert_eq!(said(&all(&chat).await), 1);
  shown.until_waiting(&[("Three?", NOT_SENT)]).await;
  let taken = chat.take_out(shown.number("Three?"), pending()).await.unwrap().unwrap();
  assert_eq!(taken.0, with("Three?", b"red"));
  assert_eq!(pictures(&runner), Vec::<Vec<u8>>::new());
}

#[tokio::test]
async fn conversation_that_is_deleted_takes_with_it_what_waits() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "1", "Codex").await;
  let mut shown = Shown::of(&chat);
  shown.until(|shown| shown.words() == ["1"]).await;
  runner.chats.delete(chat.id()).await.unwrap();
  assert!(!in_time(chat.follows()).await);
  let first = shown.number("1");
  assert!(matches!(chat.take_out(first, pending()).await, Err(ChatError::Gone)));
  let refused = chat.put_back(first, message("1"), begun_by("Codex")).await;
  assert!(matches!(refused, Err(ChatError::Gone)));
  let left: i64 = runner
    .look()
    .query_row("SELECT count(*) FROM chat_waiting", [], |row| row.get(0))
    .unwrap();
  assert_eq!(left, 0);
}

#[tokio::test]
async fn conversation_keeps_what_waits_when_it_cannot_be_saved() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([hangs(vec![]), answers("Yes.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let full = "CREATE TRIGGER full BEFORE INSERT ON chat_waiting BEGIN SELECT RAISE(ABORT, 'the disk is full'); END";
  runner.look().execute_batch(full).unwrap();
  waits(&chat, "1", "Codex").await;
  // Its turn ends, for nobody could find again what it does.
  shown.until_ended(1).await;
  shown.until_waiting(&[("1", NOT_SENT)]).await;
  let refused = chat.send_now(shown.number("1")).unwrap_err();
  assert!(matches!(refused, ChatError::NotSaved(_)));
  runner.take_all_again();
  runner.is_quiet().await;
  assert!(chat.send_now(shown.number("1")).unwrap());
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
}

/// Far behind, a window gets the entries in several pieces.
#[tokio::test]
async fn conversation_shows_a_slow_window_no_message_twice() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let go = CancellationToken::new();
  let much = || does((0..3).map(|_| text(&"a".repeat(600_000))).collect());
  let agent = Script::new([until(&go, vec![]), much(), much(), much()]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for (words, agent) in [("1", "Codex"), ("2", "DeepSeek"), ("3", "Codex")] {
    waits(&chat, words, agent).await;
  }
  let mut shown = Shown::of(&chat);
  shown.until(|shown| shown.words() == ["1", "2", "3"]).await;
  go.cancel();
  for _ in 0..3 {
    begins_next(&chat, by("Codex", &agent)).await;
  }
  let ended = async {
    while chat.is_answering() {
      tokio::task::yield_now().await;
    }
  };
  in_time(ended).await;
  runner.is_quiet().await;
  let mut left = Vec::new();
  while !shown.words().is_empty() {
    let before = shown.words();
    shown.until(|shown| shown.words() != before).await;
    left.push(shown.words().len());
  }
  assert_eq!(left, [2, 1, 0]);
  shown.until_ended(4).await;
}

#[tokio::test]
async fn conversation_list_names_the_agent_whose_turn_runs_and_then_the_next_one() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let chat = runner.chat().await;
  let go = [CancellationToken::new(), CancellationToken::new()];
  let codex = Script::new([until(&go[0], vec![text("One.")])]);
  let claude = Script::new([until(&go[1], vec![text("Two.")])]);
  let names = |chat: &Listed| chat.agent_at_work.clone();
  sidebar.see_all(&runner).await;
  assert_eq!(names(&sidebar.chats[&chat.id()]), None);

  chat.say(message("One?"), by("Codex", &codex)).await.unwrap();
  waits(&chat, "Two?", "Claude Code").await;
  sidebar.see(chat.id(), |chat| chat.now == Now::Working).await;
  assert_eq!(
    names(&sidebar.chats[&chat.id()]).as_deref(),
    Some("Codex"),
    "the other one only waits"
  );

  go[0].cancel();
  begins_next(&chat, by("Claude Code", &claude)).await;
  sidebar
    .see(chat.id(), |chat| chat.agent_at_work.as_deref() == Some("Claude Code"))
    .await;
  go[1].cancel();
  sidebar.see(chat.id(), |chat| chat.now == Now::Idle).await;
  assert_eq!(names(&sidebar.chats[&chat.id()]), None);
}

#[tokio::test]
async fn conversation_list_names_the_agent_that_compacts_a_chat_of_another_one() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let mut window = Window::new(runner.chat().await, 0);
  window.ask("One?", by("Codex", &Script::new([answers("One.")]))).await;
  let claude = Script::new([hangs(vec![text("1. The")])]);
  let chat = window.chat.clone();
  chat.compact(String::new(), by("Claude Code", &claude)).await.unwrap();
  sidebar
    .see(chat.id(), |chat| chat.agent_at_work.as_deref() == Some("Claude Code"))
    .await;
  in_time(chat.stop()).await;
  sidebar.see(chat.id(), |chat| chat.agent_at_work.is_none()).await;
}
