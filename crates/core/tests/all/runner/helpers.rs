use crate::support::program::SLEEPS;
use std::collections::BTreeMap;
use std::fs;
use std::future::pending;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
#[cfg(windows)]
use simpleharness_core::tools::computer;
#[cfg(windows)]
use simpleharness_core::tools::log::Record;
use simpleharness_core::work::{Means, Work};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Entry, Now, What};
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Ask, Refusal, Reply, Until};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{Change, Theme};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Step};
use simpleharness_link::worktree::{Busy, Contents, Stage as Stands, Stand, WorktreeId};
use tokio::runtime::Runtime;
use tokio_util::sync::CancellationToken;

use super::back::{is_quiet, late, said};
use super::ends::{begun as asks_and_waits, ends_of_helpers};
#[cfg(windows)]
use super::hands::log;
use super::near::{Near, asks, near, near_in, until};
use super::screen::{Screen, is_a_sentence, say, soon};
use super::{means, project};
#[cfg(windows)]
use crate::computer::tool::{did, that_acts_after_a_stop};
use crate::room::office::{CLAUDE, CODEX, Cast, Scene, Stage, says, scene};
#[cfg(windows)]
use crate::support::computer::Drawn;
use crate::support::project::succeeds;
use crate::support::repository::{commit, commits, git, is_there, stand_in, waits_for_ever, waits_for_go};

pub(super) struct Set {
  pub(super) one: Screen,
  pub(super) project: String,
  pub(super) folder: PathBuf,
}

pub(super) async fn set(near: &Near) -> Set {
  let folder = project(&near.folder);
  git(&folder, &["init", "--quiet", "--initial-branch=main"]);
  commit(&folder, &[("a.txt", "one\n")]);
  let one = Screen::following(near).await;
  let project = one.add_project(&folder).await;
  // The real path, as agents are told it: on a Mac the folder for what is temporary leads through a link.
  let folder = project.clone().into();
  Set { one, project, folder }
}

impl Set {
  pub(super) async fn begin(&mut self) -> ChatId {
    let chat = self.one.begin(&self.project, Some(Mode::Autopilot)).await;
    self.one.open(chat).await;
    chat
  }

  pub(super) async fn says(&mut self, chat: ChatId, text: &str) {
    let ended = self.one.open[&chat].ends().len();
    self.one.say(chat, CLAUDE, text).await;
    self.one.until_ended(chat, ended + 1).await;
  }

  pub(super) async fn worktrees(&self, chat: ChatId) -> Vec<WorktreeOfChat> {
    match self.one.ask(Ask::WorktreesOfChat(chat)).await {
      Ok(Reply::WorktreesOfChat(all)) => all,
      other => panic!("{other:?}"),
    }
  }

  pub(super) async fn delete(&self, chat: ChatId, all: &[WorktreeOfChat]) -> Result<Reply, Refusal> {
    let seen = all.iter().map(|of| (of.look.worktree.id, contents(of).seen.clone()));
    let seen: BTreeMap<WorktreeId, String> = seen.collect();
    self.one.ask(Ask::DeleteWithWorktrees { chat, seen }).await
  }

  pub(super) async fn gone(&mut self, chat: ChatId) {
    let is_gone = |one: &Screen| !one.chats.as_ref().unwrap().contains_key(&chat);
    self.one.until(is_gone).await;
  }
}

#[track_caller]
pub(super) fn contents(of: &WorktreeOfChat) -> &Contents {
  match &of.look.stand {
    Stand::There(contents) => contents,
    other => panic!("{other:?}"),
  }
}

pub(super) fn order(name: &str, worktree: bool) -> Value {
  json!({"agent": "Codex", "name": name, "task": "Do it.", "background": true, "worktree": worktree})
}

fn hands_out(orders: Vec<Value>) -> Scene {
  scene(async move |stage: Stage| {
    for order in orders {
      succeeds(stage.uses("delegate", order).await);
    }
  })
}

fn runs_for_ever() -> Scene {
  scene(async move |stage: Stage| {
    stage.step(Step::Session("h1".into())).await;
    let server = json!({"command": SLEEPS, "run_in_background": true});
    succeeds(stage.uses("run_command", server).await);
    pending::<()>().await;
  })
}

pub(super) fn writes_down(file: &'static str) -> Scene {
  scene(async move |stage: Stage| {
    stage.step(Step::Session("h1".into())).await;
    succeeds(stage.uses("write_file", json!({"path": file, "content": "x"})).await);
    stage.step(Step::Text("It is there.".into())).await;
  })
}

pub(super) fn with_cast(test: impl AsyncFnOnce(&Near, &Cast)) {
  let cast = Cast::default();
  near(Arc::new(cast.clone()), async |near| test(near, &cast).await);
}

fn running(one: &Screen, chat: ChatId) -> usize {
  let tasks = one.open[&chat].tasks.iter().flatten();
  tasks.filter(|task| !task.state.is_over()).count()
}

fn given_to(cast: &Cast, account: &str) -> Vec<String> {
  let given = cast.given().into_iter().filter(|given| given.account == account);
  given.map(|given| given.prompt).collect()
}

fn turns_of(cast: &Cast, account: &str) -> usize {
  cast.given().iter().filter(|given| given.account == account).count()
}

#[cfg(windows)]
#[test]
fn runner_waits_for_the_hands_of_a_helper_with_a_worktree_of_its_own() {
  let (folder, cast) = (tempfile::tempdir().unwrap(), Cast::default());
  let (hands, proof, mut asked) = that_acts_after_a_stop();
  let means = Means {
    computer: computer::Means {
      simulated_apps: true,
      hands,
      screen: Drawn::in_folder(folder.path()).start(),
      proof: Some(proof),
      ..computer::Means::default()
    },
    ..means(Arc::new(cast.clone()))
  };
  near_in(folder.path(), means, async |near| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    let acts = async move |stage: Stage| {
      stage
        .uses("computer", json!({"code": "1", "description": "a test"}))
        .await;
    };
    cast.plays(CODEX, scene(acts));
    cast.plays(CLAUDE, hands_out(vec![order("winter", true)]));
    set.one.say(chat, CLAUDE, "go").await;
    soon(asked.recv()).await.unwrap();
    set.one.done(Ask::StopAll).await;
    let calls = fs::read_to_string(log(near, chat)).unwrap();
    let calls = calls.lines().map(|line| serde_json::from_str::<Record>(line).unwrap());
    let is_over = |call: Record| call.tool == "computer" && call.actions == [did("press 2"), did("press 3")];
    assert_eq!(calls.map(is_over).filter(|is_over| *is_over).count(), 1);
  });
}

async fn stopped_api_helper(set: &mut Set, cast: &Cast) -> (ChatId, String, Ask) {
  let account = set.one.add_account("Local", "http://127.0.0.1/v1").await;
  let chat = set.begin().await;
  cast.plays(&account, scene(async |_: Stage| pending::<()>().await));
  let order = json!({"agent":"Scripted", "task":"Review.", "background":true});
  cast.plays(CLAUDE, hands_out(vec![order]));
  set.says(chat, "Review.").await;
  until(|| turns_of(cast, &account) == 1).await;
  set.one.done(Ask::Stop(chat)).await;
  set.one.until(|one| !ends_of_helpers(&one.open[&chat]).is_empty()).await;
  assert_eq!(ends_of_helpers(&set.one.open[&chat]), [Ended::Stopped]);
  (
    chat,
    account,
    Ask::GoOnHelper {
      chat,
      helper: 1,
      with: None,
    },
  )
}

async fn helper_beginnings(near: &Near, chat: ChatId) -> usize {
  let screen = late(near, chat).await;
  screen.open[&chat]
    .entries
    .iter()
    .filter(|entry| {
      matches!(
        entry.what,
        What::Helped(Helped {
          what: HelperNews::Begun { .. },
          ..
        })
      )
    })
    .count()
}

#[test]
fn runner_stops_a_helper_resume_while_the_model_list_is_pending() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let (chat, account, go_on) = stopped_api_helper(&mut set, cast).await;
    for stop in [Ask::Stop(chat), Ask::StopAll] {
      let (asked, release) = cast.hold_next_list(&account);
      let resume = asks(&set.one, go_on.clone());
      soon(asked).await.unwrap();
      set.one.done(stop).await;
      assert_eq!(resume.reply().await.unwrap_err().told.key, "helper.cancelled");
      assert!(release.is_closed());
      assert_eq!(turns_of(cast, &account), 1);
      assert_eq!(helper_beginnings(near, chat).await, 1);
    }
  });
}

#[test]
fn runner_refuses_a_delayed_helper_resume_after_another_finishes() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let (chat, account, go_on) = stopped_api_helper(&mut set, cast).await;
    let (asked, release) = cast.hold_next_list(&account);
    let first = asks(&set.one, go_on.clone());
    soon(asked).await.unwrap();
    cast.plays(&account, says("h", "Done."));
    cast.plays(CLAUDE, says("c", "Good."));
    set.one.done(go_on).await;
    set.one.until_ended(chat, 2).await;
    assert_eq!(ends_of_helpers(&set.one.open[&chat]), [Ended::Stopped, Ended::Done]);
    release.send(()).unwrap();
    assert_eq!(first.reply().await.unwrap_err().told.key, "helper.already_resumed");
    assert_eq!(turns_of(cast, &account), 2);
    assert_eq!(helper_beginnings(near, chat).await, 2);
  });
}

#[test]
fn runner_ends_helpers_in_the_background_with_everything() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    for ask in [Ask::Stop as fn(ChatId) -> Ask, |_| Ask::StopAll] {
      let chat = set.begin().await;
      for _ in 0..2 {
        cast.plays(CODEX, runs_for_ever());
      }
      cast.plays(CLAUDE, hands_out(vec![order("one", false), order("two", false)]));
      set.says(chat, "Go.").await;
      set.one.until(|one| running(one, chat) == 2).await;
      assert!(near.work.works());
      assert_eq!(set.one.now(chat), Some(Now::Working));
      let turns = turns_of(cast, CLAUDE);
      set.one.done(ask(chat)).await;
      set.one.until(|one| ends_of_helpers(&one.open[&chat]).len() == 2).await;
      assert_eq!(ends_of_helpers(&set.one.open[&chat]), [Ended::Stopped, Ended::Stopped]);
      set.one.until(|one| running(one, chat) == 0).await;
      set.one.until(|one| one.now(chat) == Some(Now::Idle)).await;
      until(|| !near.work.works()).await;
      assert_eq!(set.one.open[&chat].ends(), [Ended::Done]);
      assert_eq!(turns_of(cast, CLAUDE), turns);
    }
  });
}

#[test]
fn runner_tells_an_agent_of_its_helper_though_no_window_is_there() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    let go = CancellationToken::new();
    let helper_waits = go.clone();
    let waits = async move |stage: Stage| {
      helper_waits.cancelled().await;
      stage.step(Step::Text("It is a list.".into())).await;
    };
    cast.plays(CODEX, scene(waits));
    cast.plays(CLAUDE, hands_out(vec![order("look", false)]));
    cast.plays(CLAUDE, says("c", "Good."));
    set.says(chat, "Go.").await;
    drop(set.one);
    go.cancel();
    until(|| !near.work.works()).await;
    let mut one = Screen::following(near).await;
    one.open(chat).await;
    one.until_ended(chat, 2).await;
    let told = one.open[&chat]
      .entries
      .iter()
      .filter(|entry| matches!(entry.what, What::Woken(_)));
    assert_eq!(told.count(), 1);
    // It comes behind all that was to be saved before it.
    one.change(Change::Theme(Theme::Light)).await;
    let fresh = Screen::following(near).await;
    assert_eq!(fresh.settings.unwrap().general.last.unwrap().account, CLAUDE);
    let given = cast.last();
    assert!(
      given.prompt.contains("It is a list.") && given.account == CLAUDE,
      "{given:?}"
    );
  });
}

#[test]
fn runner_deletes_a_chat_with_the_worktrees_of_its_helpers_only_as_the_person_was_told() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    for file in ["b.txt", "c.txt"] {
      cast.plays(CODEX, writes_down(file));
    }
    cast.plays(CODEX, runs_for_ever());
    let first = order("one", true);
    let waits = json!({"agent": "Codex", "name": "one", "task": "Do it.", "worktree": true});
    let both = scene(async move |stage: Stage| {
      succeeds(stage.uses("delegate", waits.clone()).await);
      succeeds(stage.uses("delegate", waits).await);
      succeeds(stage.uses("delegate", first).await);
    });
    cast.plays(CLAUDE, both);
    set.says(chat, "Go.").await;
    set.one.until(|one| running(one, chat) == 1).await;

    let all = set.worktrees(chat).await;
    let named: Vec<_> = all.iter().map(|of| (of.helper, &*of.look.worktree.branch)).collect();
    assert_eq!(named, [(Some(1), "one"), (Some(2), "one-2"), (Some(3), "one-3")]);
    assert_eq!(contents(&all[0]).uncommitted.first, ["b.txt"]);
    assert_eq!(
      all.iter().map(|of| of.look.busy).collect::<Vec<_>>(),
      [None, None, Some(Busy::Working)]
    );
    assert!(all.iter().all(|of| of.look.chats == [chat]));

    let refused = set.one.refused(Ask::Delete(chat)).await;
    assert_eq!(refused.told.key, "worktree.goes_with_chat");
    assert_eq!(
      set.delete(chat, &all[..2]).await.unwrap_err().told.key,
      "worktree.goes_with_chat"
    );
    assert_eq!(set.one.now(chat), Some(Now::Working), "it was stopped for nothing");
    let folders: Vec<_> = all.iter().map(|of| PathBuf::from(&of.look.worktree.folder)).collect();
    fs::write(folders[1].join("more.txt"), "x").unwrap();
    let refused = set.delete(chat, &all).await.unwrap_err();
    assert_eq!(refused.told.key, "worktree.changed_since");
    assert!(
      folders.iter().all(|folder| folder.join("a.txt").exists()),
      "none goes if one cannot"
    );

    let all = set.worktrees(chat).await;
    assert_eq!(set.delete(chat, &all).await, Ok(Reply::Done));
    set.gone(chat).await;
    assert!(folders.iter().all(|folder| !folder.exists()));
    until(|| !near.work.works()).await;
  });
}

#[test]
fn runner_keeps_the_worktrees_of_helpers_for_the_copy_of_a_chat() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    cast.plays(CODEX, writes_down("b.txt"));
    let waits = json!({"agent": "Codex", "name": "one", "task": "Do it.", "worktree": true});
    let once = scene(async move |stage: Stage| {
      succeeds(stage.uses("delegate", waits).await);
      stage.step(Step::Text("It is done.".into())).await;
    });
    cast.plays(CLAUDE, once);
    set.says(chat, "Go.").await;
    is_quiet(&mut set.one, chat).await;
    let until = Until::ThroughReply(set.one.open[&chat].last());
    let Ok(Reply::BegunFrom { chat: copy, .. }) = set.one.ask(Ask::BeginFrom { chat, until }).await else {
      panic!("it is a reply")
    };
    let own = set.worktrees(chat).await;
    assert_eq!(set.worktrees(copy.id).await, own);
    assert_eq!(own[0].look.chats, [chat, copy.id]);

    // Its helper goes on in the copy, in the same worktree.
    set.one.open(copy.id).await;
    set.one.until_ended(copy.id, 1).await;
    cast.plays(CODEX, writes_down("c.txt"));
    let on = json!({"agent": "Codex", "helper": 1, "task": "Go on."});
    cast.plays(
      CLAUDE,
      scene(async move |stage: Stage| _ = succeeds(stage.uses("delegate", on).await)),
    );
    set.says(copy.id, "Go on.").await;
    is_quiet(&mut set.one, copy.id).await;
    let folder = PathBuf::from(&own[0].look.worktree.folder);
    assert!(folder.join("b.txt").exists() && folder.join("c.txt").exists());

    set.one.done(Ask::Delete(chat)).await;
    set.gone(chat).await;
    assert!(folder.join("c.txt").exists());
    let all = set.worktrees(copy.id).await;
    assert_eq!(all[0].look.chats, [copy.id]);
    assert_eq!(set.delete(copy.id, &all).await, Ok(Reply::Done));
    assert!(!folder.exists());
  });
}

#[test]
fn runner_removes_the_worktree_of_a_helper_that_does_not_work() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    cast.plays(CODEX, runs_for_ever());
    cast.plays(CLAUDE, hands_out(vec![order("one", true)]));
    set.says(chat, "Go.").await;
    set.one.until(|one| running(one, chat) == 1).await;
    let [of] = &set.worktrees(chat).await[..] else {
      panic!("one")
    };
    let worktree = of.look.worktree.clone();
    let remove = || Ask::RemoveWorktree {
      worktree: worktree.id,
      seen: contents(of).seen.clone(),
    };
    assert_eq!(set.one.refused(remove()).await.told.key, "worktree.busy");
    set.one.done(Ask::StopHelper { chat, helper: 1 }).await;
    set.one.until(|one| running(one, chat) == 0).await;

    // Another helper of the same chat may work meanwhile.
    let go = CancellationToken::new();
    let other = go.clone();
    cast.plays(CODEX, scene(async move |_: Stage| other.cancelled().await));
    cast.plays(CLAUDE, hands_out(vec![order("two", false)]));
    set.says(chat, "And another.").await;
    assert_eq!(set.one.ask(remove()).await, Ok(Reply::WorktreeRemoved(Vec::new())));
    assert!(!Path::new(&worktree.folder).exists());
    assert!(set.worktrees(chat).await.is_empty());

    let go_on = || Ask::GoOnHelper {
      chat,
      helper: 1,
      with: None,
    };
    let refused = set.one.refused(go_on()).await;
    is_a_sentence(&refused);
    let gone = "The worktree of this helper is no longer there: `";
    assert!(refused.told.sentence.starts_with(gone), "{refused:?}");
    set.one.done(Ask::RestoreWorktree(worktree.id)).await;
    cast.plays(CODEX, writes_down("b.txt"));
    set.one.done(go_on()).await;
    set.one.until(|one| ends_of_helpers(&one.open[&chat]).len() == 2).await;
    let [of] = &set.worktrees(chat).await[..] else {
      panic!("one")
    };
    assert_eq!(of.look.worktree.stage, Stands::Made);
    assert!(Path::new(&of.look.worktree.folder).join("b.txt").exists());
    set.one.done(Ask::Stop(chat)).await;
    go.cancel();
    until(|| !near.work.works()).await;
  });
}

#[test]
fn runner_goes_back_behind_helpers_only_once_none_works() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    cast.plays(CODEX, runs_for_ever());
    cast.plays(CLAUDE, hands_out(vec![order("one", true)]));
    set.says(chat, "Go.").await;
    set.one.until(|one| running(one, chat) == 1).await;
    let before = said(&set.one.open[&chat])[0];
    let back = Ask::GoBack { chat, before };
    is_a_sentence(&set.one.refused(back.clone()).await);
    assert_eq!(running(&set.one, chat), 1);
    set.one.done(Ask::Stop(chat)).await;
    let went_back = set.one.ask(back).await;
    assert!(
      matches!(&went_back, Ok(Reply::WentBack(message)) if message.text == "Go."),
      "{went_back:?}"
    );
    let [of] = &set.worktrees(chat).await[..] else {
      panic!("it stays with the chat")
    };
    assert_eq!(of.helper, None);
    assert!(Path::new(&of.look.worktree.folder).join("a.txt").exists());

    // The next one is the first again, and has a worktree of its own.
    cast.plays(CODEX, writes_down("b.txt"));
    cast.plays(CLAUDE, hands_out(vec![order("one", true)]));
    cast.plays(CLAUDE, says("c", "Good."));
    set.says(chat, "Go.").await;
    set.one.until(|one| one.open[&chat].ends().len() == 2).await;
    let all = set.worktrees(chat).await;
    let named: Vec<_> = all.iter().map(|of| (of.helper, &*of.look.worktree.branch)).collect();
    assert_eq!(named, [(None, "one"), (Some(1), "one-2")]);
    is_quiet(&mut set.one, chat).await;
    let given = cast.given();
    let mut own = given.iter().filter(|given| given.account == CLAUDE);
    assert!(!own.next_back().unwrap().prompt.contains("stopped by the user"));
  });
}

#[test]
fn runner_puts_a_chat_away_and_its_helpers_go_on() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    let go = CancellationToken::new();
    let other = go.clone();
    cast.plays(CODEX, scene(async move |_: Stage| other.cancelled().await));
    cast.plays(CLAUDE, hands_out(vec![order("one", false)]));
    cast.plays(CLAUDE, says("c", "Good."));
    set.says(chat, "Go.").await;
    let away = Ask::PutAway { chat, away: true };
    set.one.done(away).await;
    go.cancel();
    set.one.until_ended(chat, 2).await;
    assert_eq!(ends_of_helpers(&set.one.open[&chat]), [Ended::Done]);
  });
}

#[test]
fn runner_stops_at_once_while_git_looks_at_what_a_helper_has_left() {
  for is_whole_chat in [true, false] {
    let folder = tempfile::tempdir().unwrap();
    let (reached, then) = waits_for_ever(folder.path());
    let cast = Cast::default();
    let means = Means {
      git: Some(stand_in(folder.path(), "status", &then, false)),
      ..means(Arc::new(cast.clone()))
    };
    near_in(folder.path(), means, async |near| {
      let mut set = set(near).await;
      let chat = set.begin().await;
      cast.plays(CODEX, writes_down("b.txt"));
      cast.plays(CLAUDE, hands_out(vec![order("one", true)]));
      cast.plays(CLAUDE, says("c", "Good."));
      set.says(chat, "Go.").await;
      is_there(&reached).await;
      let begun = Instant::now();
      set
        .one
        .done(match is_whole_chat {
          true => Ask::Stop(chat),
          false => Ask::StopHelper { chat, helper: 1 },
        })
        .await;
      assert!(begun.elapsed() < Duration::from_secs(30), "{:?}", begun.elapsed());
      set.one.until(|one| !ends_of_helpers(&one.open[&chat]).is_empty()).await;
      assert_eq!(ends_of_helpers(&set.one.open[&chat]), [Ended::Done]);
      if is_whole_chat {
        until(|| !near.work.works()).await;
        assert_eq!(turns_of(&cast, CLAUDE), 1, "nothing begins by itself after that");
        set.says(chat, "And?").await;
      }
      is_quiet(&mut set.one, chat).await;
      let given = cast.last();
      assert!(
        given.prompt.contains("Git did not say what is in it"),
        "{}",
        given.prompt
      );
      assert!(given.prompt.contains("on the branch `one`"), "{}", given.prompt);
    });
  }
}

async fn leaves_a_helper_at_work(folder: &Path, cast: &Cast) -> ChatId {
  let means = means(Arc::new(cast.clone()));
  let near = Near {
    work: Arc::new(Work::open(&folder.join("data"), means).await.unwrap()),
    folder: folder.into(),
  };
  let mut set = set(&near).await;
  let chat = set.begin().await;
  let has_committed = CancellationToken::new();
  let committed = has_committed.clone();
  let commits = async move |stage: Stage| {
    succeeds(stage.uses("write_file", json!({"path": "b.txt", "content": "x"})).await);
    succeeds(stage.uses("run_command", commits("Skip the second line")).await);
    committed.cancel();
    pending::<()>().await;
  };
  cast.plays(CODEX, scene(commits));
  cast.plays(CLAUDE, hands_out(vec![order("one", true)]));
  set.says(chat, "Go.").await;
  soon(has_committed.cancelled()).await;
  // A crash loses what was not yet written down; the helper's command is done only with its result saved.
  let db = near.data().join("simpleharness.db");
  let saved = async {
    loop {
      let db = db.clone();
      let written = tokio::task::spawn_blocking(move || {
        let Ok(look) = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else {
          return false;
        };
        let Ok(mut find) = look.prepare("SELECT entry FROM chat_entries WHERE chat = ?") else {
          return false;
        };
        let Ok(rows) = find.query_map([chat as i64], |row| row.get::<_, String>(0)) else {
          return false;
        };
        for entry in rows.flatten() {
          let Ok(entry) = serde_json::from_str::<Entry>(&entry) else {
            continue;
          };
          if let What::Helped(Helped {
            helper: 1,
            what: HelperNews::Step(Step::ToolResult { id, .. }),
          }) = entry.what
            && id == "call_2"
          {
            return true;
          }
        }
        false
      });
      if written.await.unwrap_or(false) {
        return;
      }
      tokio::time::sleep(Duration::from_millis(20)).await;
    }
  };
  soon(saved).await;
  chat
}

#[test]
fn runner_gives_git_a_moment_after_a_stop_to_say_what_a_cut_off_helper_has_left() {
  let mut answered_at_once = Duration::MAX;
  for answers in [true, false] {
    let folder = tempfile::tempdir().unwrap();
    let cast = Cast::default();
    let crashes = Runtime::new().unwrap();
    let chat = crashes.block_on(leaves_a_helper_at_work(folder.path(), &cast));
    crashes.shutdown_timeout(Duration::from_secs(10));

    let (reached, for_ever) = waits_for_ever(folder.path());
    let go = folder.path().join("go");
    let until_go = waits_for_go(&reached, &go);
    // It is the last thing that git is asked, so that nothing slow comes after the stop.
    let git = stand_in(folder.path(), "log", if answers { &until_go } else { &for_ever }, false);
    let means = Means {
      git: Some(git),
      ..means(Arc::new(cast.clone()))
    };
    near_in(folder.path(), means, async |near| {
      let mut one = Screen::following(near).await;
      one.open(chat).await;
      for _ in 0..2 {
        cast.plays(CLAUDE, says("c", "Good."));
      }
      let said = asks(&one, say(chat, CLAUDE, "And?"));
      is_there(&reached).await;
      let stopped = asks_and_waits(&one, Ask::Stop(chat)).await;
      if answers {
        fs::write(&go, "").unwrap();
      }
      let begun = Instant::now();
      assert_eq!(stopped.reply().await, Ok(Reply::Done));
      if answers {
        answered_at_once = begun.elapsed();
      } else {
        // The stop waits its three-second grace; a stop whose git answered is the same work under this load.
        let allowed = answered_at_once * 3 + Duration::from_secs(6);
        assert!(
          begun.elapsed() <= allowed,
          "{:?} against {:?} when git answered at once",
          begun.elapsed(),
          answered_at_once
        );
      }
      assert_eq!(said.reply().await, Ok(Reply::Done));
      one.until_ended(chat, 2).await;
      one.say(chat, CLAUDE, "And now?").await;
      one.until_ended(chat, 3).await;
      let told: Vec<_> = given_to(&cast, CLAUDE)
        .into_iter()
        .filter(|prompt| prompt.contains("Its worktree is"))
        .collect();
      let expected = match answers {
        true => "on the branch `one`, with 1 commit (",
        false => "on the branch `one`. Git did not say what is in it",
      };
      assert!(
        !told.is_empty() && told.iter().all(|prompt| prompt.contains(expected)),
        "{:?}",
        given_to(&cast, CLAUDE)
      );
      assert!(!answers || told[0].contains("Skip the second line"), "{told:?}");
    });
  }
}

#[test]
fn runner_stops_a_helper_whose_worktree_is_only_being_made() {
  let folder = tempfile::tempdir().unwrap();
  let (reached, then) = waits_for_ever(folder.path());
  let cast = Cast::default();
  let means = Means {
    git: Some(stand_in(folder.path(), "reset", &then, false)),
    ..means(Arc::new(cast.clone()))
  };
  near_in(folder.path(), means, async |near| {
    let mut set = set(near).await;
    let chat = set.begin().await;
    cast.plays(CLAUDE, hands_out(vec![order("one", true)]));
    set.says(chat, "Go.").await;
    is_there(&reached).await;
    let [of] = &set.worktrees(chat).await[..] else {
      panic!("one")
    };
    assert_eq!(of.look.busy, Some(Busy::Making));
    set.one.done(Ask::Stop(chat)).await;
    set.one.until(|one| !ends_of_helpers(&one.open[&chat]).is_empty()).await;
    assert_eq!(ends_of_helpers(&set.one.open[&chat]), [Ended::Stopped]);
    until(|| !near.work.works()).await;
    let left = fs::read_dir(set.folder.join(".simpleharness/worktrees")).unwrap();
    assert_eq!(left.count(), 0);
    assert_eq!(turns_of(&cast, CODEX), 0);

    // It gets one when it goes on.
    cast.plays(CODEX, writes_down("b.txt"));
    cast.plays(CLAUDE, says("c", "Good."));
    let go_on = Ask::GoOnHelper {
      chat,
      helper: 1,
      with: None,
    };
    set.one.done(go_on).await;
    set.one.until(|one| ends_of_helpers(&one.open[&chat]).len() == 2).await;
    let [of] = &set.worktrees(chat).await[..] else {
      panic!("one")
    };
    assert_eq!(contents(of).uncommitted.first, ["b.txt"]);
    let given = cast.given().into_iter().find(|given| given.account == CODEX).unwrap();
    assert!(given.prompt.contains("Do it."), "{}", given.prompt);
    is_quiet(&mut set.one, chat).await;
  });
}
