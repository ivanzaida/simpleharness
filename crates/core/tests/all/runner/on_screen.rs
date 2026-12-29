use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::conversation::MOST_WITHOUT_A_WORD;
use simpleharness_core::tools::computer::{self, Start};
use simpleharness_core::tools::log::Record;
use simpleharness_core::update::Updates;
use simpleharness_core::work::Means;
use simpleharness_link::approval::{Mode, Need};
use simpleharness_link::chat::{ChatId, Question, Reply, What};
use simpleharness_link::messages::Ask;
use simpleharness_link::on_screen::{Act, Asks, Order, Who};
use simpleharness_link::scripts::Allows;
use simpleharness_link::serve::Service;
use simpleharness_link::settings::Change;
use simpleharness_link::turn::Ended;
use simpleharness_link::update::Stands;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::between::open_question;
use super::ends::ends_of_helpers;
use super::hands::log;
use super::near::{Near, near_in, until};
use super::screen::{Screen, say, soon};
use super::updates::{World, install, nothing_comes, offered, until_stands};
use super::{means, project};
use crate::computer::tool::{ENDS_BY_ESC, HOLDS_THE_MOUSE, SCRIPTS, made_up};
use crate::room::office::{CLAUDE, CODEX, Cast, Scene, Stage, says, scene};
use crate::support::computer::Drawn;
use crate::support::project::{refused, succeeds};

const NOTES: &str = "const win = computer.open('Notes').window(); const name = win.waitFor({ control: 'Name' }, 5);";
const WAITS: &str = "win.waitFor({ text: 'never' }, 50);";

struct Set {
  one: Screen,
  project: String,
  cast: Cast,
  drawn: Drawn,
}

impl Set {
  async fn begin(&mut self, mode: Mode) -> ChatId {
    let chat = self.one.begin(&self.project, Some(mode)).await;
    self.one.open(chat).await;
    chat
  }

  async fn runs(&self, chat: ChatId, code: &str) {
    self.cast.plays(CLAUDE, runs(code));
    self.one.say(chat, CLAUDE, "Go.").await;
  }

  async fn hands_out(&self, chat: ChatId, code: &str) {
    self.cast.plays(CODEX, runs(code));
    let hands_out = async |stage: Stage| {
      let order = json!({"agent": "Codex", "name": "notes", "task": "Do it.", "background": true});
      succeeds(stage.uses("delegate", order).await);
      pending::<()>().await;
    };
    self.cast.plays(CLAUDE, scene(hands_out));
    self.one.say(chat, CLAUDE, "Go.").await;
  }

  /// Of the agent of this chat, once it uses a program.
  async fn at_work(&self, chat: ChatId) -> Who {
    let find = |drawn: &Drawn| {
      let orders = drawn.all_orders();
      let begun = orders.iter().rev().find_map(|order| match order {
        Order::Begins(at_work) if at_work.chat == chat => Some(at_work.who),
        _ => None,
      })?;
      let uses = |order: &Order| matches!(order, Order::Does { who, act: Act::Uses { .. } } if *who == begun);
      orders.iter().any(uses).then_some(begun)
    };
    self
      .drawn
      .until("somebody is at work", |drawn| find(drawn).is_some())
      .await;
    find(&self.drawn).unwrap()
  }

  async fn asked(&mut self, chat: ChatId) -> (u64, Question) {
    self.one.until(|one| open_question(one, chat).is_some()).await;
    open_question(&self.one, chat).unwrap()
  }

  async fn answer(&mut self, chat: ChatId, question: u64, reply: Reply) {
    self.one.done(Ask::Answer { chat, question, reply }).await;
    let is_other = |(number, _)| number != question;
    self
      .one
      .until(|one| open_question(one, chat).is_none_or(is_other))
      .await;
  }

  async fn says_that_it_asks(&self, who: Who, times: usize) {
    let says = |drawn: &Drawn| drawn.asks_of(who).len() == times;
    self.drawn.until("the sign says what is asked", says).await;
    let expected = [Some(Asks::Question), None].into_iter().cycle().take(times);
    assert_eq!(self.drawn.asks_of(who), expected.collect::<Vec<_>>());
  }

  async fn is_asked_by_the_command(&mut self, chat: ChatId) {
    let who = self.at_work(chat).await;
    let (number, question) = self.asked(chat).await;
    assert!(matches!(question, Question::ToRun(_)), "{question:?}");
    self.says_that_it_asks(who, 1).await;
    self.answer(chat, number, Reply::ToRun(Allows::Once)).await;
    let (number, question) = self.asked(chat).await;
    assert!(matches!(question, Question::OfScript(_)), "{question:?}");
    self.says_that_it_asks(who, 3).await;
    self.answer(chat, number, Reply::Dropped).await;
    self.says_that_it_asks(who, 4).await;
  }
}

fn has_a_command_that_asks(near: &Near) {
  let folder = project(&near.folder).join(".simpleharness/commands");
  std::fs::create_dir_all(&folder).unwrap();
  let code = "import { you } from 'app';
export const manifest = { api: 1, when: { agents: true }, description: 'Asks', input: 'nothing', uses: {} };
export default async () => { await you.ask('Which harbour?'); };";
  std::fs::write(folder.join("harbour.js"), code).unwrap();
}

/// It stays at work after that, for with its end nothing is on the sign any more.
fn looks_and_calls_the_command() -> Scene {
  scene(async |stage: Stage| {
    succeeds(stage.uses("computer", script(NOTES)).await);
    let command = json!({"name": "use_command", "arguments": {"name": "harbour", "text": ""}});
    stage.uses("call_tool", command).await;
    pending::<()>().await;
  })
}

fn script(code: &str) -> Value {
  json!({"code": code, "description": "a test"})
}

/// It must not hear of any answer if it is stopped meanwhile.
fn runs(code: &str) -> Scene {
  let code = code.to_owned();
  scene(async move |stage: Stage| {
    succeeds(stage.uses("computer", script(&code)).await);
  })
}

fn with_programs(hands: Start, test: impl AsyncFnOnce(&Near, Set)) {
  with_patience(computer::Means::default().patience, hands, test);
}

fn with_patience(patience: Duration, hands: Start, test: impl AsyncFnOnce(&Near, Set)) {
  with_updates(None, patience, hands, test);
}

fn with_updates(updates: Option<Updates>, patience: Duration, hands: Start, test: impl AsyncFnOnce(&Near, Set)) {
  let (folder, cast) = (tempfile::tempdir().unwrap(), Cast::default());
  let beside = tempfile::tempdir().unwrap();
  let drawn = Drawn::in_folder(beside.path());
  let means = Means {
    computer: computer::Means {
      simulated_apps: true,
      hands,
      screen: drawn.start(),
      patience,
      ..computer::Means::default()
    },
    updates,
    ..means(Arc::new(cast.clone()))
  };
  near_in(folder.path(), means, async |near| {
    let one = Screen::following(near).await;
    one.change(Change::Programs(true)).await;
    let project = one.add_project(&project(&near.folder)).await;
    let drawn = drawn.clone();
    let set = Set {
      one,
      project,
      cast,
      drawn,
    };
    test(near, set).await;
  });
  assert_eq!(
    drawn.ends(),
    drawn.starts(),
    "the runner has left something on the screen"
  );
}

fn used(one: &Screen, chat: ChatId) -> bool {
  let entries = &one.open[&chat].entries;
  entries.iter().any(|entry| matches!(entry.what, What::Program(_)))
}

fn is_about(one: &Screen, chat: ChatId, question: u64) -> String {
  let entries = &one.open[&chat].entries;
  let asked = entries.iter().find(|entry| entry.number == question).unwrap();
  let What::Asked {
    question: Question::Approval(approval),
    ..
  } = &asked.what
  else {
    panic!("{asked:?}")
  };
  match &approval.needs[..] {
    [Need::App { name, .. }] => name.clone(),
    [Need::MouseAndKeyboard { .. }] => "the mouse".into(),
    needs => panic!("{needs:?}"),
  }
}

fn records(near: &Near, chat: ChatId) -> Vec<Record> {
  let text = std::fs::read_to_string(log(near, chat)).unwrap();
  let all = text.lines().map(|line| serde_json::from_str::<Record>(line).unwrap());
  all.filter(|record| record.needed.is_none() && !record.begun).collect()
}

#[test]
fn runner_stops_the_turn_of_whoever_is_stopped_on_the_screen() {
  with_programs(made_up(SCRIPTS), async |near, mut set| {
    let chat = set.begin(Mode::Autopilot).await;
    set
      .runs(chat, &format!("{NOTES} win.set(name, 'typed'); {WAITS}"))
      .await;
    let who = set.at_work(chat).await;
    set.drawn.is_pressed(who);
    set.one.until_ended(chat, 1).await;
    assert_eq!(set.one.open[&chat].ends(), [Ended::Stopped]);
    set.drawn.hears(&Order::Stopped { who }).await;
    until(|| records(near, chat).len() == 1).await;
    assert!(records(near, chat)[0].failed);

    // It is no longer stopped with the next message.
    set.runs(chat, NOTES).await;
    set.one.until_ended(chat, 2).await;
    assert_eq!(set.one.open[&chat].ends(), [Ended::Stopped, Ended::Done]);
    let ends = |order: &Order| *order == Order::Ends { who };
    assert!(!set.drawn.all_orders().iter().any(ends));
  });
}

#[test]
fn runner_installs_no_update_until_the_hands_are_stopped_on_the_screen() {
  let world = World::with(Some("1.0.2"));
  let patience = computer::Means::default().patience;
  let updates = Some(world.updates("1.0.0"));
  with_updates(updates, patience, made_up(SCRIPTS), async |near, mut set| {
    let chat = set.begin(Mode::Autopilot).await;
    set.one.until(|one| offered(one).is_some()).await;
    set.runs(chat, &format!("{NOTES} {WAITS}")).await;
    let who = set.at_work(chat).await;
    set.one.done(install("1.0.2")).await;
    until_stands(&mut set.one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    nothing_comes().await;
    assert!(near.work.works() && set.one.open[&chat].ends().is_empty());

    set.drawn.is_pressed(who);
    until_stands(&mut set.one, |stands| matches!(stands, Stands::Installing { .. })).await;
    assert_eq!(set.one.open[&chat].ends(), [Ended::Stopped]);
    let refused = set.one.refused(say(chat, CLAUDE, "Go on.")).await;
    assert_eq!(refused.told.key, "update.installs");
    assert!(near.work.take_update().is_some());
  });
}

#[test]
fn runner_stops_the_turn_of_whoever_is_stopped_by_esc() {
  with_programs(made_up(ENDS_BY_ESC), async |_, mut set| {
    let chat = set.begin(Mode::Autopilot).await;
    set.runs(chat, "1").await;
    set.one.until_ended(chat, 1).await;
    assert_eq!(set.one.open[&chat].ends(), [Ended::Stopped]);
    let who = set.drawn.who_begins().await;
    set.drawn.hears(&Order::Stopped { who }).await;
  });
}

#[test]
fn runner_stops_only_the_helper_that_is_stopped_on_the_screen() {
  with_programs(made_up(SCRIPTS), async |_, mut set| {
    let chat = set.begin(Mode::Autopilot).await;
    set.hands_out(chat, &format!("{NOTES} {WAITS}")).await;
    let who = set.at_work(chat).await;
    let begun =
      |order: &Order| matches!(order, Order::Begins(at_work) if at_work.who == who && at_work.agent == "Codex");
    assert!(set.drawn.orders().iter().any(begun));
    set.drawn.is_pressed(who);
    set
      .one
      .until(|one| ends_of_helpers(&one.open[&chat]) == [Ended::Stopped])
      .await;
    assert!(set.one.open[&chat].ends().is_empty());
    set.one.done(Ask::Stop(chat)).await;
  });
}

#[test]
fn runner_stops_only_the_helper_that_is_stopped_by_esc() {
  with_programs(made_up(ENDS_BY_ESC), async |_, mut set| {
    let chat = set.begin(Mode::Autopilot).await;
    set.hands_out(chat, "1").await;
    set
      .one
      .until(|one| ends_of_helpers(&one.open[&chat]) == [Ended::Stopped])
      .await;
    assert!(set.one.open[&chat].ends().is_empty());
    let who = set.drawn.who_begins().await;
    set.drawn.hears(&Order::Stopped { who }).await;
    set.one.done(Ask::Stop(chat)).await;
  });
}

#[test]
fn runner_takes_the_sign_away_with_the_end_of_a_turn() {
  with_programs(made_up(SCRIPTS), async |_, mut set| {
    let chat = set.begin(Mode::Autopilot).await;
    set.runs(chat, NOTES).await;
    let first = set.at_work(chat).await;
    set.drawn.hears(&Order::Ends { who: first }).await;
    set.runs(chat, &format!("{NOTES} {WAITS}")).await;
    set.drawn.until("another one", |drawn| drawn.who() != first).await;
    let second = set.at_work(chat).await;
    // The one in the window does the same as the one on the screen.
    set.one.done(Ask::Stop(chat)).await;
    set.drawn.hears(&Order::Stopped { who: second }).await;
    assert_eq!(set.drawn.starts(), 1);
  });
}

const SETS: &str = "win.set(name, 'typed');";

#[test]
fn runner_gives_the_mouse_to_one_chat_after_the_other() {
  with_programs(made_up(SCRIPTS), async |_, mut set| {
    let first = set.begin(Mode::Autopilot).await;
    let second = set.begin(Mode::Autopilot).await;
    set.runs(first, &format!("{NOTES} {SETS} {WAITS}")).await;
    let who = set.at_work(first).await;
    set.one.until(|one| used(one, first)).await;
    set.runs(second, &format!("{NOTES} {SETS} {WAITS}")).await;
    let waits = |order: &Order| matches!(order, Order::WaitsForTheMouse { has, .. } if has == "Claude Code");
    set
      .drawn
      .until("one waits for the other", |drawn| drawn.orders().iter().any(waits))
      .await;
    // Whichever has it lets go of it, and the other one goes on.
    let waiting = set.drawn.orders().into_iter().find_map(|order| match order {
      Order::WaitsForTheMouse { who, .. } => Some(who),
      _ => None,
    });
    let waiting = waiting.unwrap();
    let other = set.at_work(second).await;
    set.drawn.is_pressed(if waiting == who { other } else { who });
    let goes_on = |drawn: &Drawn| {
      let orders = drawn.orders();
      let waited = orders.iter().rposition(waits).unwrap();
      let does = |order: &Order| matches!(order, Order::Does { who, act: Act::Uses { .. } } if *who == waiting);
      orders[waited..].iter().any(does)
    };
    set.drawn.until("the other one goes on", goes_on).await;
    set.one.done(Ask::StopAll).await;
    set.one.done(Ask::KeepWorking).await;
  });
}

#[test]
fn runner_gives_the_mouse_to_nobody_before_the_hands_that_had_it_have_ended() {
  with_programs(made_up(HOLDS_THE_MOUSE), async |near, mut set| {
    let first = set.begin(Mode::Autopilot).await;
    let second = set.begin(Mode::Autopilot).await;
    let held = near.folder.join("held");
    set.runs(first, &format!("holds {}", held.display())).await;
    until(|| held.exists()).await;
    set.runs(second, &format!("looks {}", held.display())).await;
    let waits = |order: &Order| matches!(order, Order::WaitsForTheMouse { .. });
    set
      .drawn
      .until("the second waits", |drawn| drawn.orders().iter().any(waits))
      .await;
    set.one.done(Ask::Stop(first)).await;
    set.one.until_ended(second, 1).await;
    assert_eq!(set.one.open[&second].ends(), [Ended::Done]);
  });
}

#[test]
fn runner_tells_an_agent_who_has_the_mouse_and_does_not_give_it_back() {
  with_patience(Duration::from_secs(1), made_up(SCRIPTS), async |_, mut set| {
    let first = set.begin(Mode::Autopilot).await;
    let second = set.begin(Mode::Autopilot).await;
    set.runs(first, &format!("{NOTES} {SETS} show(1); {WAITS}")).await;
    set.at_work(first).await;
    let (tell, mut told) = unbounded_channel();
    let tries = async move |stage: Stage| {
      // The other one can still be on its way to it.
      let answer = loop {
        let answer = stage.uses("computer", script(&format!("{NOTES} {SETS}"))).await;
        if answer.failed {
          break answer;
        }
      };
      tell.send(answer).unwrap();
    };
    set.cast.plays(CLAUDE, scene(tries));
    set.one.say(second, CLAUDE, "Go.").await;
    let answer = soon(told.recv()).await.unwrap();
    refused(
      answer,
      "Claude Code has the mouse and the keyboard, and has not given them back",
    );
    set.one.until_ended(second, 1).await;

    let beside = async |stage: Stage| {
      let both = [format!("{NOTES} {WAITS}"), format!("{NOTES} {WAITS}")];
      let [first, second] = both.map(|code| script(&code));
      let answer = tokio::select! {
        answer = stage.uses("computer", first) => answer,
        answer = stage.uses("computer", second) => answer,
      };
      refused(answer, "Another agent of this chat works in the programs");
    };
    set.cast.plays(CLAUDE, scene(beside));
    set.one.say(second, CLAUDE, "Go on.").await;
    set.one.until_ended(second, 2).await;
    set.one.done(Ask::Stop(first)).await;
  });
}

#[test]
fn runner_releases_the_mouse_on_opening_an_approved_program_without_a_question() {
  with_patience(Duration::from_secs(2), made_up(SCRIPTS), async |_, mut set| {
    let first = set.begin(Mode::Autopilot).await;
    let second = set.begin(Mode::Autopilot).await;
    set.runs(first, "computer.open('Paint');").await;
    set.one.until_ended(first, 1).await;
    set
      .runs(
        first,
        &format!("{NOTES} {SETS} computer.open('Paint').window(); {WAITS}"),
      )
      .await;
    set
      .drawn
      .until("the first chat has switched to Paint", |drawn| {
        drawn
          .all_orders()
          .iter()
          .any(|order| matches!(order, Order::Does { act: Act::Uses { app, .. }, .. } if app == "Paint"))
      })
      .await;
    set.runs(second, &format!("{NOTES} {SETS}")).await;
    set.one.until_ended(second, 1).await;
    assert_eq!(set.one.open[&second].ends(), [Ended::Done]);
    assert_eq!(set.one.open[&first].ends(), [Ended::Done]);
    set.one.done(Ask::Stop(first)).await;
    set.one.until_ended(first, 2).await;
  });
}

#[test]
fn runner_restores_the_first_hand_before_another_chat_can_take_the_mouse() {
  let folder = tempfile::tempdir().unwrap();
  let mut hands = made_up(SCRIPTS);
  hands
    .arguments
    .push(format!("handoff:{}", folder.path().display()).into());
  with_programs(hands, async |_, mut set| {
    let first = set.begin(Mode::Write).await;
    let second = set.begin(Mode::Autopilot).await;
    set
      .runs(first, &format!("{NOTES} {SETS} computer.open('Paint');"))
      .await;
    for about in ["Notes", "the mouse"] {
      let question = set.one.until_asked(first).await;
      assert_eq!(is_about(&set.one, first, question), about);
      set.one.allow(first, question).await;
      set.one.until(|one| one.open[&first].asked().is_empty()).await;
    }
    let question = set.one.until_asked(first).await;
    assert_eq!(is_about(&set.one, first, question), "Paint");
    let restored = || folder.path().read_dir().unwrap().count();
    assert_eq!(restored(), 1);
    set.runs(second, &format!("{NOTES} win.type('x'); {WAITS}")).await;
    until(|| folder.path().join("typing").exists()).await;
    set.one.done(Ask::Stop(first)).await;
    set.one.until_ended(first, 1).await;
    assert_eq!(restored(), 2);
    assert!(set.one.open[&second].ends().is_empty());
    set.one.done(Ask::Stop(second)).await;
    set.one.until_ended(second, 1).await;
  });
}

/// Nobody knows how long the person thinks.
#[test]
fn runner_gives_the_mouse_to_another_while_the_person_is_asked() {
  with_programs(made_up(SCRIPTS), async |_, mut set| {
    let asks = set.begin(Mode::Write).await;
    let other = set.begin(Mode::Autopilot).await;
    let code = format!("{NOTES} {SETS} computer.open('Paint'); win.set(name, 'again');");
    set.runs(asks, &code).await;
    for about in ["Notes", "the mouse"] {
      let question = set.one.until_asked(asks).await;
      assert_eq!(is_about(&set.one, asks, question), about);
      set.one.allow(asks, question).await;
      set.one.until(|one| one.open[&asks].asked().is_empty()).await;
    }
    let question = set.one.until_asked(asks).await;
    assert_eq!(is_about(&set.one, asks, question), "Paint");
    set.runs(other, &format!("{NOTES} {SETS}")).await;
    set.one.until_ended(other, 1).await;
    assert_eq!(set.one.open[&other].ends(), [Ended::Done]);
    set.one.allow(asks, question).await;
    set.one.until_ended(asks, 1).await;
    assert_eq!(set.one.open[&asks].ends(), [Ended::Done]);
  });
}

/// Nobody has opened a window by then, as when a message was planned.
#[test]
fn runner_asks_and_shows_also_without_a_window() {
  with_programs(made_up(SCRIPTS), async |near, mut set| {
    let chat = set.begin(Mode::Write).await;
    let (tell, mut told): (_, UnboundedReceiver<_>) = unbounded_channel();
    let play = async move |stage: Stage| {
      let answer = stage.uses("computer", script(NOTES)).await;
      tell.send(answer).unwrap();
    };
    set.cast.plays(CLAUDE, scene(play));
    set.cast.plays(CLAUDE, says("c", "Well."));
    set.one.say(chat, CLAUDE, "Go.").await;
    drop(set.one);
    set
      .drawn
      .until("it is asked", |drawn| {
        let asks = |order: &Order| matches!(order, Order::Asks { what: Some(_), .. });
        drawn.orders().iter().any(asks)
      })
      .await;
    assert!(told.try_recv().is_err());
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    let question = other.until_asked(chat).await;
    other.allow(chat, question).await;
    succeeds(soon(told.recv()).await.unwrap());
    other.until_ended(chat, 1).await;
  });
}

#[test]
fn runner_says_on_the_screen_what_was_asked_before_the_first_program() {
  with_programs(made_up(SCRIPTS), async |_, mut set| {
    let chat = set.begin(Mode::Autopilot).await;
    let (is_asked, asked) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let uses = is_asked.clone();
    let play = async move |stage: Stage| {
      let options = json!([{"label": "North"}, {"label": "South"}]);
      let question = json!({"questions": [{"question": "Which harbour?", "options": options}]});
      let asks = stage.uses("ask_user", question);
      let looks = async {
        uses.notified().await;
        succeeds(stage.uses("computer", script(NOTES)).await);
        asked.notified().await;
      };
      tokio::join!(asks, looks);
    };
    set.cast.plays(CLAUDE, scene(play));
    set.one.say(chat, CLAUDE, "Go.").await;
    set.asked(chat).await;
    is_asked.notify_one();
    let who = set.at_work(chat).await;
    set.says_that_it_asks(who, 1).await;
    set.one.done(Ask::StopAll).await;
  });
}

#[test]
fn runner_says_on_the_screen_what_a_command_of_an_agent_asks() {
  with_programs(made_up(SCRIPTS), async |near, mut set| {
    has_a_command_that_asks(near);
    let chat = set.begin(Mode::Autopilot).await;
    set.cast.plays(CLAUDE, looks_and_calls_the_command());
    set.one.say(chat, CLAUDE, "Go.").await;
    set.is_asked_by_the_command(chat).await;
    set.one.done(Ask::StopAll).await;
  });
}

#[test]
fn runner_says_on_the_screen_what_a_command_of_a_helper_asks() {
  with_programs(made_up(SCRIPTS), async |near, mut set| {
    has_a_command_that_asks(near);
    let chat = set.begin(Mode::Autopilot).await;
    set.cast.plays(CODEX, looks_and_calls_the_command());
    let hands_out = scene(async |stage: Stage| {
      let order = json!({"agent": "Codex", "name": "notes", "task": "Do it."});
      stage.uses("delegate", order).await;
    });
    set.cast.plays(CLAUDE, hands_out);
    set.one.say(chat, CLAUDE, "Go.").await;
    set.is_asked_by_the_command(chat).await;
    set.one.done(Ask::StopAll).await;
  });
}

#[test]
fn runner_says_on_the_screen_only_of_the_agent_that_wants_to_write_on_that_it_asks() {
  with_programs(made_up(SCRIPTS), async |_, mut set| {
    let (writes, is_written_to) = (set.begin(Mode::Autopilot).await, set.begin(Mode::Autopilot).await);
    let (listens, may_look) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (is_listening, looks) = (listens.clone(), may_look.clone());
    let there = async move |stage: Stage| {
      succeeds(stage.uses("computer", script(NOTES)).await);
      is_listening.notify_one();
      looks.notified().await;
      succeeds(stage.uses("computer", script(NOTES)).await);
    };
    let here = async move |stage: Stage| {
      succeeds(stage.uses("computer", script(NOTES)).await);
      let send = async |text: String| {
        let message = json!({"chat": is_written_to, "message": text});
        stage.uses("send_message", message).await
      };
      for number in 0..MOST_WITHOUT_A_WORD {
        succeeds(send(format!("Number {number}.")).await);
      }
      refused(send("One more.".into()).await, "who does not want that to go on now");
      pending::<()>().await;
    };
    set.cast.plays(CODEX, scene(there));
    set.one.say(is_written_to, CODEX, "Listen.").await;
    listens.notified().await;
    set.cast.plays(CLAUDE, scene(here));
    set.one.say(writes, CLAUDE, "Write.").await;

    let (_, question) = set.asked(is_written_to).await;
    assert!(matches!(question, Question::GoesOn(_)), "{question:?}");
    let (number, _) = set.asked(writes).await;
    let (asks, silent) = (set.at_work(writes).await, set.at_work(is_written_to).await);
    set.says_that_it_asks(asks, 1).await;
    // What it does next comes after all that the sign could have heard of the question.
    may_look.notify_one();
    let rests = |drawn: &Drawn| {
      let orders = drawn.orders().into_iter();
      let rests = orders.filter(|order| matches!(order, Order::Does { who, act: Act::Rests } if *who == silent));
      rests.count() == 2
    };
    set.drawn.until("it has looked once more", rests).await;
    set.says_that_it_asks(silent, 0).await;
    set.answer(writes, number, Reply::GoesOn(false)).await;
    set.says_that_it_asks(asks, 2).await;
    set.one.done(Ask::StopAll).await;
  });
}
