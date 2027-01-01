use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use simpleharness_core::work::notices::{Notice, Notifier};
use simpleharness_core::work::room::OfSettings;
use simpleharness_core::work::{Means, Work};
use simpleharness_link::address::Address;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Compacted, Message, Now, Outcome, What};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::notice::{Notice as Told, ShownNotice};
use simpleharness_link::settings::{Change, Notify};
use simpleharness_link::turn::Ended;
use tokio::runtime::Runtime;

use super::goal::{judged, sets_goal};
use super::means;
use super::near::{Near, near_in, until};
use super::screen::{Screen, say, soon, with as by};
use crate::support::model::Say;

#[derive(Default)]
struct Played {
  now: Mutex<BTreeMap<Address, Notice>>,
  shown: Mutex<Vec<Notice>>,
  refuses: AtomicBool,
}

impl Notifier for Played {
  fn show(&self, notice: &Notice) -> Result<(), String> {
    self.shown.lock().unwrap().push(notice.clone());
    if self.refuses.load(Ordering::Relaxed) {
      return Err("its notices are switched off".into());
    }
    self.now.lock().unwrap().insert(notice.at.clone(), notice.clone());
    Ok(())
  }

  fn take_away(&self, at: &Address) -> Result<(), String> {
    self.now.lock().unwrap().remove(at);
    Ok(())
  }
}

impl Played {
  fn of(&self, at: impl Into<Address>) -> Option<[String; 3]> {
    let now = self.now.lock().unwrap();
    let Notice { what, of, words, .. } = now.get(&at.into())?.clone();
    Some([what, of, words.unwrap_or_default()])
  }

  fn count(&self) -> usize {
    self.shown.lock().unwrap().len()
  }

  async fn shows(&self, chat: ChatId, what: &str) -> [String; 3] {
    until(|| self.of(chat).is_some_and(|[now, ..]| now == what)).await;
    self.of(chat).unwrap()
  }

  async fn shows_nothing(&self, chat: ChatId) {
    until(|| self.of(chat).is_none()).await;
  }
}

fn with(windows: &Arc<Played>) -> Means {
  Means {
    notifier: windows.clone(),
    ..means(Arc::new(OfSettings))
  }
}

fn near(test: impl AsyncFnOnce(&Near, &Played)) -> Arc<Played> {
  let folder = tempfile::tempdir().unwrap();
  let windows = Arc::new(Played::default());
  near_in(folder.path(), with(&windows), async |near| test(near, &windows).await);
  windows
}

fn writes(file: &str) -> Say {
  Say::call("write_file", json!({"path": file, "content": "a"}))
}

const DONE: &str = "Scripted is done";
const NEEDS_YES: &str = "Scripted needs your yes";
const STOPPED: &str = "Scripted stopped";
const NOT_SUMMED_UP: &str = "Scripted could not compact the chat";

#[test]
fn notice_comes_when_an_agent_is_done_or_needs_the_person_and_goes_once_it_is_seen() {
  near(async |near, windows| {
    let script = [
      writes("a.txt"),
      Say::text("**Written.** It has one letter."),
      Say::text("Yes."),
    ];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, Some(Mode::Read)).await;
    one.open(chat).await;
    one.say(chat, &account, "Write \"a\" & <b>").await;
    let of = "Write \"a\" & <b> \u{b7} ferry-times";
    assert_eq!(
      windows.shows(chat, NEEDS_YES).await,
      [NEEDS_YES, of, "Wants to change a.txt"]
    );

    other.open(chat).await;
    let question = other.until_asked(chat).await;
    other.allow(chat, question).await;
    assert_eq!(
      windows.shows(chat, DONE).await,
      [DONE, of, "Written. It has one letter."]
    );
    let stays: Vec<_> = windows
      .shown
      .lock()
      .unwrap()
      .iter()
      .map(|notice| notice.stays)
      .collect();
    assert_eq!(stays, [true, false]);
    one.done(Ask::LooksAt(Some(chat))).await;
    windows.shows_nothing(chat).await;

    other.done(Ask::LooksAt(None)).await;
    one.say(chat, &account, "Again?").await;
    one.until_ended(chat, 2).await;
    one
      .done(Ask::Rename {
        chat,
        title: "A letter".into(),
      })
      .await;
    one.done(Ask::LooksAt(None)).await;
    one.say(chat, &account, "And now?").await;
    let [_, of, _] = windows.shows(chat, STOPPED).await;
    assert_eq!(of, "A letter \u{b7} ferry-times");
    assert_eq!(windows.count(), 3, "none came while they looked at it");
  });
}

#[test]
fn notice_comes_at_the_computer_that_was_used_last() {
  near(async |near, windows| {
    let script = [writes("a.txt"), Say::text("Written."), Say::text("Yes.")];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut elsewhere = Screen::following(near).await;
    let chat = one.begin(&project, Some(Mode::Read)).await;
    one.open(chat).await;
    one.done(Ask::IsUsed { is_elsewhere: false }).await;
    elsewhere.done(Ask::IsUsed { is_elsewhere: true }).await;
    one.say(chat, &account, "Write a").await;
    elsewhere.until(|screen| screen.notices.contains_key(&chat)).await;
    let heard = elsewhere.notices[&chat].clone().expect("it is shown there");
    assert_eq!((&*heard.what, heard.needs_person), (NEEDS_YES, true));
    assert_eq!(windows.count(), 0);

    // The one there goes as soon as it is at the other one.
    one.done(Ask::IsUsed { is_elsewhere: false }).await;
    let question = one.until_asked(chat).await;
    one.allow(chat, question).await;
    windows.shows(chat, DONE).await;
    elsewhere.until(|screen| screen.notices[&chat].is_none()).await;

    // One that is not there any more hears nothing.
    elsewhere.done(Ask::IsUsed { is_elsewhere: true }).await;
    drop(elsewhere);
    one.say(chat, &account, "Again?").await;
    until(|| windows.count() == 2).await;
  });
}

async fn over(screen: &Screen, chat: ChatId, mark: u64) -> bool {
  let shown = ShownNotice { chat, mark };
  match screen.ask(Ask::NoticesOver(vec![shown])).await {
    Ok(Reply::Notices(over)) => over == [shown],
    other => panic!("{other:?}"),
  }
}

#[test]
fn notice_at_another_computer_is_over_there_as_well_after_the_connection_was_broken() {
  near(async |near, windows| {
    let script = [writes("a.txt"), writes("b.txt"), writes("c.txt"), Say::text("Done.")];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, Some(Mode::Read)).await;
    one.open(chat).await;
    let comes_to = async |screen: &mut Screen, file: &str| {
      let words = Some(format!("Wants to change {file}"));
      let is_it = |screen: &Screen| matches!(screen.notices.get(&chat), Some(Some(notice)) if notice.words == words);
      screen.until(is_it).await;
      screen.marks[&chat]
    };
    let mut mini = Screen::following(near).await;
    mini.done(Ask::IsUsed { is_elsewhere: true }).await;
    one.say(chat, &account, "go").await;
    let first = comes_to(&mut mini, "a.txt").await;

    // Answered after the break.
    let mut mini = mini.back(near).await;
    assert!(!over(&mini, chat, first).await, "it still waits for an answer");
    let mut second_window = Screen::following(near).await;
    assert!(!over(&second_window, chat, first).await);
    mini.done(Ask::IsUsed { is_elsewhere: true }).await;
    let question = one.until_asked(chat).await;
    one.allow(chat, question).await;
    second_window
      .until(|screen| screen.notices.get(&chat) == Some(&None))
      .await;
    let second = comes_to(&mut mini, "b.txt").await;
    assert!(over(&second_window, chat, first).await);
    assert!(!over(&second_window, chat, second).await);

    // Answered during the break, and the next one comes to another computer.
    drop((mini, second_window));
    let mut laptop = Screen::following(near).await;
    laptop.done(Ask::IsUsed { is_elsewhere: true }).await;
    one
      .until(|one| one.open[&chat].asked().iter().any(|asked| *asked != question))
      .await;
    let question = one.until_asked(chat).await;
    one.allow(chat, question).await;
    let third = comes_to(&mut laptop, "c.txt").await;
    let mini = Screen::following(near).await;
    assert!(over(&mini, chat, second).await);
    assert!(!over(&laptop, chat, third).await, "that of the laptop stays");
    assert_eq!(windows.count(), 0);
  });
}

#[test]
fn notice_of_another_computer_goes_only_by_its_own_mark_and_is_known_after_a_crash() {
  const MINI: &str = "0123abcd";
  const LAPTOP: &str = "4567abcd";
  let folder = tempfile::tempdir().unwrap();
  let windows = Arc::new(Played::default());
  let shows = async |screen: &Screen, computer: &str, chat, mark, needs_person: Option<bool>| {
    let notice = needs_person.map(|needs_person| Told {
      what: NEEDS_YES.into(),
      of: "A letter".into(),
      words: None,
      needs_person,
    });
    let (computer, name) = (computer.into(), "Another".into());
    screen
      .done(Ask::ShowNotice {
        computer,
        name,
        chat,
        notice,
        mark,
      })
      .await;
  };
  let shown_of = async |screen: &Screen, computer: &str| match screen.ask(Ask::NoticesOf(computer.into())).await {
    Ok(Reply::Notices(shown)) => shown.iter().map(|shown| (shown.chat, shown.mark)).collect::<Vec<_>>(),
    other => panic!("{other:?}"),
  };
  let at = |computer, chat| Address::on(computer, chat).unwrap();
  let crashes = Runtime::new().unwrap();
  crashes.block_on(async {
    let near = opened(folder.path(), &windows).await;
    let one = Screen::following(&near).await;
    shows(&one, MINI, 7, 1, Some(true)).await;
    shows(&one, MINI, 7, 2, Some(true)).await;
    shows(&one, MINI, 7, 1, Some(true)).await;
    shows(&one, MINI, 7, 1, None).await;
    shows(&one, MINI, 8, 3, Some(false)).await;
    shows(&one, MINI, 10, 6, Some(false)).await;
    shows(&one, MINI, 9, 4, Some(true)).await;
    shows(&one, MINI, 9, 4, None).await;
    shows(&one, MINI, 9, 3, Some(true)).await;
    shows(&one, LAPTOP, 7, 5, Some(true)).await;
    assert_eq!(shown_of(&one, MINI).await, [(7, 2)]);
    assert_eq!(shown_of(&one, LAPTOP).await, [(7, 5)]);
    assert!(windows.of(at(MINI, 7)).is_some() && windows.of(at(MINI, 9)).is_none());
  });
  crashes.shutdown_timeout(Duration::from_secs(10));

  near_in(folder.path(), with(&windows), async |near| {
    let one = Screen::following(near).await;
    assert_eq!(shown_of(&one, MINI).await, [(7, 2)]);
    shows(&one, MINI, 7, 2, None).await;
    // Said to all computers, of one that the laptop shows.
    shows(&one, MINI, 8, 9, None).await;
    shows(&one, MINI, 11, 9, None).await;
    shows(&one, MINI, 10, 6, None).await;
    assert_eq!(shown_of(&one, MINI).await, []);
    assert_eq!(windows.of(at(MINI, 10)), None, "it was seen there");
    assert_eq!(windows.of(at(MINI, 7)), None);
    assert!(windows.of(at(LAPTOP, 7)).is_some(), "nobody knows better");
  });
  assert_eq!(windows.of(at(LAPTOP, 7)), None);
  assert!(windows.of(at(MINI, 8)).is_some(), "what is only done stays");
}

#[test]
fn notice_of_another_computer_names_it_and_goes_by_what_is_wanted_here() {
  const MINI: &str = "0123abcd";
  let windows = near(async |near, windows| {
    let one = Screen::following(near).await;
    let shows = async |needs_person, notice: Option<&str>| {
      let notice = notice.map(|what| Told {
        what: what.into(),
        of: "A letter \u{b7} ferry-times".into(),
        words: None,
        needs_person,
      });
      let (computer, name) = (MINI.into(), "Mini PC".into());
      one
        .done(Ask::ShowNotice {
          computer,
          name,
          chat: 7,
          notice,
          mark: 0,
        })
        .await;
    };
    let there = || windows.of(Address::on(MINI, 7).unwrap());
    shows(false, Some(DONE)).await;
    until(|| there().is_some()).await;
    assert_eq!(there().unwrap()[1], "A letter \u{b7} ferry-times \u{b7} Mini PC");
    assert_eq!(windows.of(7), None, "it is no chat of this computer");
    shows(false, None).await;
    until(|| there().is_none()).await;

    let other = Screen::following(near).await;
    other.change(Change::Notify(Notify::OnlyNeeds)).await;
    shows(false, Some(DONE)).await;
    shows(true, Some(NEEDS_YES)).await;
    until(|| there().is_some_and(|[what, ..]| what == NEEDS_YES)).await;
    assert_eq!(windows.count(), 2);
    let stays: Vec<_> = windows
      .shown
      .lock()
      .unwrap()
      .iter()
      .map(|notice| notice.stays)
      .collect();
    assert_eq!(stays, [false, true]);
  });
  let there = windows.of(Address::on(MINI, 7).unwrap());
  assert_eq!(there, None, "with no runner here nobody would take it away");
}

#[test]
fn notice_of_a_question_goes_with_its_answer_a_stop_and_the_chat() {
  near(async |near, windows| {
    let script = [writes("a.txt"), writes("b.txt"), writes("c.txt"), Say::text("Done.")];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, Some(Mode::Read)).await;
    one.open(chat).await;
    one.say(chat, &account, "go").await;
    for file in ["a.txt", "b.txt"] {
      let question = one.until_asked(chat).await;
      until(|| {
        windows
          .of(chat)
          .is_some_and(|[.., words]| words == format!("Wants to change {file}"))
      })
      .await;
      one.allow(chat, question).await;
      one.until(|one| !one.open[&chat].asked().contains(&question)).await;
    }
    one.until_asked(chat).await;
    windows.shows(chat, NEEDS_YES).await;
    one.done(Ask::Stop(chat)).await;
    windows.shows_nothing(chat).await;
    assert_eq!(windows.count(), 3, "nobody is told of what they stopped themselves");

    one.say(chat, &account, "go on").await;
    windows.shows(chat, DONE).await;
    one.done(Ask::Delete(chat)).await;
    windows.shows_nothing(chat).await;
  });
}

#[test]
fn notice_of_a_question_that_was_seen_comes_once_the_window_is_gone() {
  near(async |near, windows| {
    let (mut one, _model, account, project) = near.set_up([writes("a.txt"), Say::text("Done.")]).await;
    let chat = one.begin(&project, Some(Mode::Read)).await;
    one.open(chat).await;
    let shows_it = Screen::following(near).await;
    shows_it.done(Ask::LooksAt(Some(chat))).await;
    one.say(chat, &account, "go").await;
    one.until_asked(chat).await;
    assert_eq!(windows.count(), 0);
    drop(shows_it);
    windows.shows(chat, NEEDS_YES).await;
    one.done(Ask::Stop(chat)).await;
    windows.shows_nothing(chat).await;
  });
}

#[test]
fn notice_of_a_turn_comes_once_the_chat_is_summed_up() {
  near(async |near, windows| {
    let script = [
      writes("a.txt"),
      Say::text("Written."),
      Say::text("1. All is well."),
      writes("b.txt"),
      Say::text("Again."),
    ];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, Some(Mode::Read)).await;
    one.open(chat).await;
    for (turn, shown) in [(1, [DONE, "Written."]), (2, [NOT_SUMMED_UP, ""])] {
      one.say(chat, &account, "go").await;
      let question = one.until_asked(chat).await;
      let compact = Message {
        text: "/compact".into(),
        images: Vec::new(),
        command: Some(Command::Compact),
        device: None,
      };
      one
        .done(Ask::Say {
          thinking_since: None,
          chat,
          message: compact,
          with: by(&account),
          place: None,
        })
        .await;
      one.allow(chat, question).await;
      let [_, _, words] = windows.shows(chat, shown[0]).await;
      assert!(words.contains(shown[1]), "{words}");
      one
        .until(|one| {
          let entries = one.open[&chat].entries.iter();
          entries.filter(|entry| matches!(entry.what, What::Compacted(_))).count() == turn
        })
        .await;
      assert_eq!(windows.count(), 2 * turn, "one for the question and one for the end");
    }
    let last = one.open[&chat].entries.last().map(|entry| &entry.what);
    assert!(matches!(last, Some(What::Compacted(Compacted::Failed(_)))), "{last:?}");
  });
}

#[test]
fn notice_comes_only_as_it_is_set() {
  near(async |near, windows| {
    let script = [Say::text("One."), Say::text("Two.")];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chats = [one.begin(&project, None).await, one.begin(&project, None).await];
    one.change(Change::Notify(Notify::OnlyNeeds)).await;
    one.open(chats[0]).await;
    one.say(chats[0], &account, "one").await;
    one
      .until(|one| one.now(chats[0]) == Some(Now::Idle) && one.open[&chats[0]].ends().len() == 1)
      .await;
    one.change(Change::Notify(Notify::DoneOrNeeds)).await;
    one.say(chats[1], &account, "two").await;
    windows.shows(chats[1], DONE).await;
    assert_eq!((windows.count(), windows.of(chats[0])), (1, None));
  });
}

#[test]
fn notice_that_windows_refuses_changes_nothing_else() {
  near(async |near, windows| {
    let script = [Say::text("One."), Say::text("Two.")];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    windows.refuses.store(true, Ordering::Relaxed);
    one.say(chat, &account, "one").await;
    until(|| windows.count() == 1).await;
    windows.refuses.store(false, Ordering::Relaxed);
    one.say(chat, &account, "two").await;
    assert_eq!(windows.shows(chat, DONE).await[2], "Two.");
    one.until_ended(chat, 2).await;
    assert_eq!(one.open[&chat].ends(), [Ended::Done, Ended::Done]);
  });
}

#[test]
fn notice_comes_again_once_the_window_with_the_chat_is_gone() {
  const MOST: usize = 500;
  near(async |near, windows| {
    let script = (0..MOST).map(|_| Say::text("Done."));
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    let shows_it = Screen::following(near).await;
    shows_it.done(Ask::LooksAt(Some(chat))).await;
    one.say(chat, &account, "one").await;
    one.until_ended(chat, 1).await;
    assert_eq!(windows.count(), 0);
    drop(shows_it);
    // Nobody says when the runner has noticed that a window is gone.
    for turn in 2..=MOST {
      one.say(chat, &account, "go").await;
      one.until_ended(chat, turn).await;
      // The next turn takes it away again, and that can be before anybody looks here.
      if windows.count() > 0 {
        return;
      }
    }
    panic!("no notice in {MOST} turns");
  });
}

#[test]
fn notice_of_what_is_done_outlives_the_runner_and_one_that_needs_the_person_does_not() {
  let folder = tempfile::tempdir().unwrap();
  let windows = Arc::new(Played::default());
  let mut chats = [0; 3];
  near_in(folder.path(), with(&windows), async |near| {
    let script = [Say::text("Done."), writes("a.txt")];
    let (one, _model, account, project) = near.set_up(script).await;
    for (chat, what) in chats.iter_mut().zip([DONE, NEEDS_YES, STOPPED]) {
      *chat = one.begin(&project, Some(Mode::Read)).await;
      one.say(*chat, &account, "go").await;
      windows.shows(*chat, what).await;
    }
  });
  let [done, asked, stopped] = chats;
  assert!(windows.of(done).is_some());
  assert_eq!([windows.of(asked), windows.of(stopped)], [None, None]);

  near_in(folder.path(), with(&windows), async |near| {
    let one = Screen::following(near).await;
    assert!(windows.of(done).is_some());
    one.done(Ask::LooksAt(Some(done))).await;
    windows.shows_nothing(done).await;
  });
}

async fn opened(folder: &Path, windows: &Arc<Played>) -> Near {
  Near {
    work: Arc::new(Work::open(&folder.join("data"), with(windows)).await.unwrap()),
    folder: folder.into(),
  }
}

async fn waits_for_a_yes(folder: &Path, windows: &Arc<Played>) -> ChatId {
  let near = opened(folder, windows).await;
  let (one, _model, account, project) = near.set_up([writes("a.txt")]).await;
  let chat = one.begin(&project, Some(Mode::Read)).await;
  one.done(say(chat, &account, "go")).await;
  windows.shows(chat, NEEDS_YES).await;
  chat
}

#[test]
fn notice_of_a_question_goes_when_the_next_runner_finds_its_turn_broken_off() {
  let folder = tempfile::tempdir().unwrap();
  let windows = Arc::new(Played::default());
  let crashes = Runtime::new().unwrap();
  let chat = crashes.block_on(waits_for_a_yes(folder.path(), &windows));
  crashes.shutdown_timeout(Duration::from_secs(10));
  assert!(windows.of(chat).is_some());

  near_in(folder.path(), with(&windows), async |near| {
    let one = Screen::following(near).await;
    assert_eq!(one.shown(chat).chat.ended, Some(Outcome::Interrupted));
    soon(windows.shows_nothing(chat)).await;
    assert_eq!(windows.count(), 1);
  });
}

#[test]
fn notice_that_an_agent_has_stopped_is_still_known_after_a_crash() {
  let folder = tempfile::tempdir().unwrap();
  let windows = Arc::new(Played::default());
  let crashes = Runtime::new().unwrap();
  let (here, there, marked) = crashes.block_on(async {
    let near = opened(folder.path(), &windows).await;
    let (one, _model, account, project) = near.set_up([]).await;
    let here = one.begin(&project, None).await;
    one.say(here, &account, "go").await;
    windows.shows(here, STOPPED).await;
    let there = one.begin(&project, None).await;
    let mut elsewhere = Screen::following(&near).await;
    elsewhere.done(Ask::IsUsed { is_elsewhere: true }).await;
    one.say(there, &account, "go").await;
    elsewhere.until(|screen| screen.notices.contains_key(&there)).await;
    (here, there, elsewhere.marks[&there])
  });
  crashes.shutdown_timeout(Duration::from_secs(10));

  near_in(folder.path(), with(&windows), async |near| {
    let mut elsewhere = Screen::following(near).await;
    assert!(!over(&elsewhere, there, marked).await);
    assert!(windows.of(here).is_some(), "it still holds");
    assert_eq!(windows.count(), 1, "and does not come twice");
    elsewhere.done(Ask::LooksAt(Some(there))).await;
    elsewhere
      .until(|screen| screen.notices.get(&there) == Some(&None))
      .await;
    assert!(over(&elsewhere, there, marked).await);
  });
  assert_eq!(windows.of(here), None, "it ends with the runner, as any other");
}

#[test]
fn notice_of_a_goal_comes_when_it_is_reached_or_stands_still_and_not_after_each_turn() {
  near(async |near, windows| {
    let mut script = Vec::new();
    for _ in 0..4 {
      script.extend([Say::text("I try."), judged(false, "Two tests fail.")]);
    }
    script.extend([Say::text("Once more."), judged(true, "All pass.")]);
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    one.done(sets_goal(chat, &account, "/goal All tests pass")).await;
    let still = "Nobody works on the goal any more: All tests pass";
    let [_, _, why] = windows.shows(chat, still).await;
    assert_eq!(
      why,
      "For three turns neither the files nor the result of the check have changed."
    );
    assert_eq!(windows.count(), 1, "none came after a turn");
    one.done(Ask::LooksAt(Some(chat))).await;
    windows.shows_nothing(chat).await;
    one.done(Ask::LooksAt(None)).await;

    one.say(chat, &account, "Look again.").await;
    let is_reached = |[what, ..]: &[String; 3]| what.ends_with(" judges that the goal is reached");
    until(|| windows.of(chat).as_ref().is_some_and(is_reached)).await;
    assert_eq!(windows.of(chat).unwrap()[2], "All tests pass");
    assert_eq!(windows.count(), 2);
  });
}
