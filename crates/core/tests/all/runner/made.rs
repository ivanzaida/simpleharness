use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use simpleharness_core::work::Means;
use simpleharness_link::approval::{Decision, Mode, Need, Offer};
use simpleharness_link::chat::{ChatId, Message, Question, Reply as Answer, What};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::{Ask, Reply, Until};
use simpleharness_link::settings::{Change, NewSecret, Typed};
use simpleharness_link::turn::{Ended, Step};
use simpleharness_link::worktree::{Busy, Contents, Look, Stand};

use super::back::{is_quiet, said};
use super::helpers::{Set, contents, order, set, with_cast, writes_down};
use super::means;
use super::near::near_in;
use super::screen::{Screen, with};
#[cfg(windows)]
use crate::paths::raw_junction;
use crate::room::office::{CLAUDE, CODEX, Cast, Scene, Stage, scene};
#[cfg(windows)]
use crate::support::files::link_to_folder;
use crate::support::files::{junction, native};
use crate::support::program::SLEEPS;
use crate::support::project::{refused, succeeds};
use crate::support::repository::{commit, git, git_says, is_there, stand_in, waits_for_go};
#[cfg(windows)]
use crate::support::share::Share;

fn branch(name: &str) -> Value {
  json!({"branch_name": name})
}

fn makes(name: &'static str) -> Scene {
  scene(async move |stage: Stage| _ = succeeds(stage.uses("worktree_add", branch(name)).await))
}

fn deletes(name: &'static str) -> Scene {
  scene(async move |stage: Stage| _ = succeeds(stage.uses("worktree_delete", branch(name)).await))
}

fn made_in(project: &Path, name: &str) -> PathBuf {
  project.join(native(&format!(".simpleharness/worktrees/{name}")))
}

fn has_branch(project: &Path, name: &str) -> bool {
  git_says(project, &["rev-parse", "--verify", &format!("refs/heads/{name}")]).is_ok()
}

async fn begins(set: &mut Set, mode: Mode, in_worktree: bool) -> ChatId {
  let chat = match in_worktree {
    false => set.one.begin(&set.project, Some(mode)).await,
    true => {
      let ask = Ask::BeginInWorktree {
        project: set.project.clone(),
        mode: Some(mode),
        from: None,
        servers: Default::default(),
      };
      match set.one.ask(ask).await {
        Ok(Reply::Begun(chat)) => chat,
        other => panic!("{other:?}"),
      }
    }
  };
  set.one.open(chat).await;
  chat
}

/// A test within a scene fails only the turn.
fn all_went_well(set: &Set, chat: ChatId) {
  let ends = set.one.open[&chat].ends();
  assert!(ends.iter().all(|ended| *ended == Ended::Done), "{ends:?}");
}

async fn goes_well(set: &mut Set, chat: ChatId) {
  set.says(chat, "Go.").await;
  is_quiet(&mut set.one, chat).await;
  all_went_well(set, chat);
}

fn asked(one: &Screen, chat: ChatId, question: u64) -> (Vec<Need>, Vec<Offer>) {
  let entries = &one.open[&chat].entries;
  let asked = entries.iter().find(|entry| entry.number == question).unwrap();
  match &asked.what {
    What::Asked {
      question: Question::Approval(approval),
      ..
    } => (approval.needs.clone(), approval.offers.clone()),
    other => panic!("{other:?}"),
  }
}

fn to_be_deleted(one: &Screen, chat: ChatId, question: u64) -> Look {
  match asked(one, chat, question) {
    (needs, offers) if offers.is_empty() => match &needs[..] {
      [Need::DeleteWorktree(look)] => Look::clone(look),
      other => panic!("{other:?}"),
    },
    other => panic!("{other:?}"),
  }
}

fn there(look: &Look) -> &Contents {
  match &look.stand {
    Stand::There(contents) => contents,
    other => panic!("{other:?}"),
  }
}

async fn is_answered(set: &mut Set, chat: ChatId, question: u64) {
  set.one.until(|one| !one.open[&chat].asked().contains(&question)).await;
}

#[test]
fn runner_makes_a_worktree_for_an_agent_and_says_what_is_not_in_it() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    commit(
      &set.folder,
      &[(".gitattributes", "*.bin filter=lfs\n"), ("a.bin", "1"), ("b.bin", "2")],
    );
    git(&set.folder, &["config", "filter.lfs.smudge", "nobody runs it"]);
    let head = git(&set.folder, &["rev-parse", "HEAD"]);
    fs::write(set.folder.join("loose.txt"), "1").unwrap();
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let (project, top) = (set.folder.clone(), made_in(&set.folder, "winter-feed"));
    let shown = top.clone();
    let play = async move |stage: Stage| {
      let told = succeeds(stage.uses("worktree_add", branch("winter-feed")).await);
      assert!(told.contains(&format!("`{}`", shown.display())), "{told}");
      assert!(told.contains("on the new branch `winter-feed`"), "{told}");
      assert!(told.contains(&head), "{told}");
      assert!(
        told.contains("1 file of your folder that is not committed: `loose.txt`"),
        "{told}"
      );
      assert!(
        told.contains("2 files in it, which the filter `lfs` has to make"),
        "{told}"
      );
      assert!(told.contains("git lfs pull"), "{told}");
      assert_eq!(git(&shown, &["rev-parse", "HEAD"]), head);

      succeeds(
        stage
          .uses("write_file", json!({"path": "stays.txt", "content": "1"}))
          .await,
      );
      assert!(project.join("stays.txt").exists() && !shown.join("stays.txt").exists());
    };
    cast.plays(CLAUDE, scene(play));
    goes_well(&mut set, chat).await;
    let [of] = &set.worktrees(chat).await[..] else {
      panic!("one")
    };
    assert!(of.made_by_chat && of.helper.is_none());
    assert_eq!(Path::new(&of.look.worktree.folder), top);
    assert_eq!(set.one.shown(chat).chat.worktree, None);
  });
}

#[test]
fn runner_makes_no_worktree_under_a_name_that_is_taken_or_not_allowed() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    git(&set.folder, &["branch", "Summer"]);
    git(&set.folder, &["tag", "v1"]);
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let project = set.folder.clone();
    let play = async move |stage: Stage| {
      succeeds(stage.uses("worktree_add", branch("winter")).await);
      let again = stage.uses("worktree_add", branch("winter")).await;
      refused(again, "has made the worktree `winter` already");
      for taken in ["main", "summer", "v1"] {
        refused(
          stage.uses("worktree_add", branch(taken)).await,
          &format!("The name `{taken}` is taken"),
        );
      }
      for (name, instead) in [("Fix the CSV", "`fix-the-csv`"), ("feature/csv", "`feature-csv`")] {
        refused(stage.uses("worktree_add", branch(name)).await, instead);
      }
      refused(stage.uses("worktree_add", branch(" ")).await, "`branch_name` is empty");
      let there = fs::read_dir(made_in(&project, "")).unwrap();
      assert_eq!(there.count(), 1);
    };
    cast.plays(CLAUDE, scene(play));
    goes_well(&mut set, chat).await;
    assert_eq!(set.worktrees(chat).await.len(), 1);
    assert_eq!(near.count("worktrees"), 1);
  });
}

#[test]
fn runner_asks_in_a_made_worktree_no_more_than_in_the_project() {
  for in_worktree in [false, true] {
    with_cast(async |near, cast| {
      let mut set = set(near).await;
      let chat = begins(&mut set, Mode::Write, in_worktree).await;
      let (project, top) = (set.folder.clone(), made_in(&set.folder, "winter"));
      let play = async move |stage: Stage| {
        if in_worktree {
          let own = stage.turn.workspace.clone();
          commit(&own, &[("own.txt", "1")]);
          fs::write(own.join("loose.txt"), "1").unwrap();
        }
        let told = succeeds(stage.uses("worktree_add", branch("winter")).await);
        assert_eq!(top.join("own.txt").exists(), in_worktree, "it begins where the chat is");
        assert_eq!(told.contains("loose.txt"), in_worktree, "{told}");
        let file = |name: &str| top.join(name).display().to_string();
        let new = json!({"path": file("new.txt"), "content": "lighthouse"});
        succeeds(stage.uses("write_file", new).await);
        succeeds(stage.uses("read_file", json!({"path": file("a.txt")})).await);
        let edit = json!({"path": file("a.txt"), "old_string": "one", "new_string": "two"});
        succeeds(stage.uses("edit_file", edit).await);
        let listed = succeeds(stage.uses("list_files", json!({"path": top})).await);
        assert!(listed.contains("new.txt"), "{listed}");
        let search = json!({"pattern": "lighthouse", "path": top});
        assert!(succeeds(stage.uses("search", search).await).contains("new.txt"));
        assert!(!project.join("new.txt").exists());

        for workdir in [None, Some(&top)] {
          let mut run = json!({"command": "echo ready"});
          if let Some(folder) = workdir {
            run["workdir"] = json!(folder);
          }
          succeeds(stage.uses("run_command", run).await);
        }
        let config = json!({"path": file("package.json"), "content": "{}"});
        succeeds(stage.uses("write_file", config).await);
      };
      cast.plays(CLAUDE, scene(play));
      set.one.say(chat, CLAUDE, "Go.").await;

      let question = set.one.until_asked(chat).await;
      let (needs, offers) = asked(&set.one, chat, question);
      assert!(
        matches!(
          &needs[..],
          [Need::Command {
            is_own_folder: true,
            ..
          }]
        ),
        "{needs:?}"
      );
      let offer = offers.iter().position(|offer| matches!(offer, Offer::Command(_)));
      assert!(offer.is_some());
      let reply = Answer::Decision(Decision::Allow { offer });
      set.one.done(Ask::Answer { chat, question, reply }).await;
      is_answered(&mut set, chat, question).await;
      set.one.until_ended(chat, 1).await;
      all_went_well(&set, chat);
    });
  }
}

#[test]
fn runner_asks_before_an_agent_writes_into_the_git_folder_of_a_made_worktree() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Write, false).await;
    let top = made_in(&set.folder, "winter");
    let play = async move |stage: Stage| {
      succeeds(stage.uses("worktree_add", branch("winter")).await);
      let file = top.join(".git");
      succeeds(stage.uses("read_file", json!({"path": file})).await);
      let elsewhere = json!({"path": file, "content": "gitdir: elsewhere"});
      assert!(stage.uses("write_file", elsewhere).await.failed);
    };
    cast.plays(CLAUDE, scene(play));
    set.one.say(chat, CLAUDE, "Go.").await;
    let question = set.one.until_asked(chat).await;
    let (needs, _) = asked(&set.one, chat, question);
    assert!(
      matches!(&needs[..], [Need::Change { special: Some(_), .. }]),
      "{needs:?}"
    );
    let reply = Answer::Decision(Decision::Deny { why: None });
    set.one.done(Ask::Answer { chat, question, reply }).await;
    set.one.until_ended(chat, 1).await;
    all_went_well(&set, chat);
  });
}

#[test]
fn runner_deletes_for_an_agent_only_what_its_chat_has_made() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    git(&set.folder, &["branch", "loose"]);
    let by_hand = near.folder.join("by-hand");
    git(
      &set.folder,
      &["worktree", "add", "--quiet", "-b", "by-hand", by_hand.to_str().unwrap()],
    );
    let other = begins(&mut set, Mode::Autopilot, false).await;
    cast.plays(CLAUDE, makes("of-another"));
    goes_well(&mut set, other).await;
    let title = "Use made-up/Value.4711".into();
    set.one.done(Ask::Rename { chat: other, title }).await;
    let secret = NewSecret {
      name: "ALL".into(),
      value: Typed::new("made-up/Value.4711"),
      purpose: String::new(),
      project: None,
    };
    set.one.change(Change::AddSecret(secret)).await;

    let chat = begins(&mut set, Mode::Autopilot, true).await;
    cast.plays(CODEX, writes_down("b.txt"));
    let mut waits = order("of-helper", true);
    waits["background"] = json!(false);
    let play = async move |stage: Stage| {
      let own = git(&stage.turn.workspace, &["branch", "--show-current"]);
      succeeds(stage.uses("delegate", waits).await);
      succeeds(stage.uses("worktree_add", branch("mine")).await);
      let of_another = format!("belongs to chat {other}, \"Use [hidden]\"");
      for (name, whose) in [
        (&*own, "is the worktree that this chat itself works in"),
        ("of-helper", "belongs to helper 1 of this chat"),
        ("of-another", &*of_another),
        ("by-hand", "was made with git"),
        ("main", "the branch of the repository's own folder"),
        ("loose", "There is no worktree with the branch `loose`"),
        ("nowhere", "This chat has made `mine`"),
      ] {
        refused(stage.uses("worktree_delete", branch(name)).await, whose);
      }
    };
    cast.plays(CLAUDE, scene(play));
    goes_well(&mut set, chat).await;
    assert!(by_hand.join("a.txt").exists());
    for name in ["of-another", "of-helper", "mine"] {
      assert!(made_in(&set.folder, name).join("a.txt").exists(), "{name}");
    }

    cast.plays(CODEX, deletes("mine"));
    set.one.say(chat, CODEX, "Delete it.").await;
    set.one.until_ended(chat, 2).await;
    all_went_well(&set, chat);
    assert!(!made_in(&set.folder, "mine").exists());
  });
}

#[test]
fn runner_tells_an_agent_nothing_of_a_chat_of_another_project_in_the_repository() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let inner = set.folder.join("inner");
    commit(&set.folder, &[("inner/b.txt", "one\n")]);
    let inner = set.one.add_project(&inner).await;
    let other = set.one.begin(&inner, Some(Mode::Autopilot)).await;
    set.one.open(other).await;
    cast.plays(CLAUDE, makes("of-another"));
    goes_well(&mut set, other).await;
    let title = "Only for the other project".into();
    set.one.done(Ask::Rename { chat: other, title }).await;

    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let play = async move |stage: Stage| {
      let deleted = stage.uses("worktree_delete", branch("of-another")).await;
      let said = format!("{deleted:?}");
      refused(deleted, "belongs to another project");
      assert!(!said.contains("Only for") && !said.contains("chat 1"), "{said}");
    };
    cast.plays(CLAUDE, scene(play));
    goes_well(&mut set, chat).await;
    assert!(has_branch(&set.folder, "of-another"));
  });
}

#[test]
fn runner_deletes_no_chat_while_a_helper_of_another_one_works_in_its_worktree() {
  for in_worktree in [false, true] {
    with_cast(async |near, cast| {
      let mut set = set(near).await;
      let chat = begins(&mut set, Mode::Autopilot, in_worktree).await;
      cast.plays(
        CLAUDE,
        if in_worktree {
          writes_down("b.txt")
        } else {
          makes("winter")
        },
      );
      goes_well(&mut set, chat).await;
      let all = set.worktrees(chat).await;
      let top = PathBuf::from(&all[0].look.worktree.folder);

      let other = begins(&mut set, Mode::Autopilot, false).await;
      cast.plays(CODEX, scene(async move |_: Stage| std::future::pending::<()>().await));
      let mut helper = order("in-it", false);
      helper["task"] = json!(format!("Work in {}.", top.display()));
      let gives = async move |stage: Stage| _ = succeeds(stage.uses("delegate", helper).await);
      cast.plays(CLAUDE, scene(gives));
      set.says(other, "Go.").await;

      assert_eq!(set.worktrees(chat).await[0].look.busy, Some(Busy::Working));
      let refused = set.delete(chat, &all).await.unwrap_err();
      assert_eq!(refused.told.key, "worktree.busy");
      let remove = Ask::RemoveWorktree {
        worktree: all[0].look.worktree.id,
        seen: contents(&all[0]).seen.clone(),
      };
      assert_eq!(set.one.refused(remove).await.told.key, "worktree.busy");
      assert!(top.join("a.txt").exists());

      set.one.done(Ask::StopHelper { chat: other, helper: 1 }).await;
      is_quiet(&mut set.one, other).await;
      assert_eq!(set.delete(chat, &all).await, Ok(Reply::Done));
      set.gone(chat).await;
      assert!(!top.exists());
    });
  }
}

#[test]
fn runner_asks_before_it_reads_through_a_link_in_place_of_a_made_worktree() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let outside = near.folder.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("private.txt"), "lighthouse").unwrap();
    let chat = begins(&mut set, Mode::Write, false).await;
    let (project, top) = (set.folder.clone(), made_in(&set.folder, "winter"));
    for turn in 1..=2 {
      let (project, outside, top) = (project.clone(), outside.clone(), top.clone());
      let play = async move |stage: Stage| {
        if turn == 1 {
          succeeds(stage.uses("worktree_add", branch("winter")).await);
          git(&project, &["worktree", "remove", top.to_str().unwrap()]);
          junction(&top, &outside);
        }
        for folder in [&outside, &top] {
          let read = stage
            .uses("read_file", json!({"path": folder.join("private.txt")}))
            .await;
          assert!(read.failed, "{read:?}");
        }
      };
      cast.plays(CLAUDE, scene(play));
      set.one.say(chat, CLAUDE, "Go.").await;
      for _ in 0..2 {
        let question = set.one.until_asked(chat).await;
        let (needs, _) = asked(&set.one, chat, question);
        assert!(matches!(&needs[..], [Need::Read { outside: true, .. }]), "{needs:?}");
        let reply = Answer::Decision(Decision::Deny { why: None });
        set.one.done(Ask::Answer { chat, question, reply }).await;
        is_answered(&mut set, chat, question).await;
      }
      set.one.until_ended(chat, turn).await;
      all_went_well(&set, chat);
    }
  });
}

#[cfg(windows)]
#[test]
fn runner_asks_no_server_that_a_link_in_place_of_a_made_worktree_leads_to() {
  // Windows 11 follows no junction to a share, so only a symbolic link shows that somebody goes there.
  for is_junction in [true, false] {
    with_cast(async |near, cast| {
      let mut share = Share::open().await;
      let leads = move |link: &Path, share: &str| match is_junction {
        true => {
          let target = format!(r"\??\UNC\{}\git", share.trim_start_matches('\\'));
          raw_junction(link.to_str().unwrap(), &target);
          Ok(())
        }
        false => link_to_folder(link, format!(r"{share}\git").as_ref()),
      };
      match leads(&near.folder.join("a-link"), &share.path) {
        // ERROR_PRIVILEGE_NOT_HELD
        Err(error) if error.raw_os_error() == Some(1314) => {
          eprintln!("skipped: Windows does not let this account make symbolic links");
          return;
        }
        made => made.unwrap(),
      }
      let mut set = set(near).await;
      let chat = begins(&mut set, Mode::Autopilot, true).await;
      for turn in 1..=2 {
        let (project, there, top) = (set.folder.clone(), share.path.clone(), made_in(&set.folder, "winter"));
        let play = async move |stage: Stage| {
          if turn == 1 {
            succeeds(stage.uses("worktree_add", branch("winter")).await);
            git(&project, &["worktree", "remove", top.to_str().unwrap()]);
            leads(&top, &there).unwrap();
          }
          let file = top.join("HEAD");
          let read = stage.uses("read_file", json!({"path": file})).await;
          refused(read, "network share");
          for (tool, arguments) in [
            ("write_file", json!({"path": file, "content": "x"})),
            ("list_files", json!({"path": top})),
            ("run_command", json!({"command": "echo x", "workdir": top})),
          ] {
            assert!(stage.uses(tool, arguments).await.failed, "{tool}");
          }
          if turn == 2 {
            let told = succeeds(stage.uses("worktree_delete", branch("winter")).await);
            assert!(told.contains("Something else lies in the folder"), "{told}");
            assert!(top.is_symlink());
          }
        };
        cast.plays(CLAUDE, scene(play));
        goes_well(&mut set, chat).await;
        assert_eq!(share.came(), [""; 0], "in turn {turn}");
      }
    });
  }
}

#[test]
fn runner_deletes_no_worktree_that_git_has_put_in_place_of_a_made_one() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let (project, top) = (set.folder.clone(), made_in(&set.folder, "winter"));
    let play = async move |stage: Stage| {
      succeeds(stage.uses("worktree_add", branch("winter")).await);
      let there = top.to_str().unwrap();
      git(&project, &["worktree", "remove", there]);
      git(&project, &["worktree", "add", "--quiet", "-b", "summer", there]);
      let deleted = stage.uses("worktree_delete", branch("summer")).await;
      refused(deleted, "was made with git");
      assert!(top.join("a.txt").exists());
      assert!(has_branch(&project, "winter") && has_branch(&project, "summer"));
    };
    cast.plays(CLAUDE, scene(play));
    goes_well(&mut set, chat).await;
  });
}

#[test]
fn runner_lets_nobody_begin_in_a_made_worktree_that_is_being_deleted() {
  let folder = tempfile::tempdir().unwrap();
  let (reached, go) = (folder.path().join("reached"), folder.path().join("go"));
  let program = stand_in(folder.path(), "rev-list", &waits_for_go(&reached, &go), false);
  let once = folder.path().join("git-rev-list-false.once");
  fs::write(&go, "").unwrap();
  let cast = Cast::default();
  let means = Means {
    git: Some(program),
    ..means(Arc::new(cast.clone()))
  };
  near_in(folder.path(), means, async |near| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let top = made_in(&set.folder, "winter");
    let (file, is_reached, goes_on) = (top.join("a.txt"), reached.clone(), go.clone());
    let was_refused = near.folder.join("was-refused");
    let is_refused = was_refused.clone();
    let reads = async move |stage: Stage| {
      is_there(&is_reached).await;
      let read = stage.uses("read_file", json!({"path": file})).await;
      fs::write(&goes_on, "").unwrap();
      refused(read, "is just deleting the worktree");
      fs::write(&is_refused, "").unwrap();
      std::future::pending::<()>().await;
    };
    cast.plays(CODEX, scene(reads));
    let play = async move |stage: Stage| {
      succeeds(stage.uses("worktree_add", branch("winter")).await);
      for file in [&go, &reached, &once] {
        fs::remove_file(file).unwrap();
      }
      succeeds(stage.uses("delegate", order("reader", false)).await);
      succeeds(stage.uses("worktree_delete", branch("winter")).await);
      assert!(!top.exists());
      is_there(&was_refused).await;
      succeeds(stage.uses("helpers", json!({"stop": 1})).await);
    };
    cast.plays(CLAUDE, scene(play));
    set.one.say(chat, CLAUDE, "Go.").await;
    set.one.until_ended(chat, 1).await;
    all_went_well(&set, chat);
  });
}

#[test]
fn runner_deletes_without_a_question_if_nothing_is_lost() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Read, false).await;
    let (project, top) = (set.folder.clone(), made_in(&set.folder, "winter"));
    let play = async move |stage: Stage| {
      for is_merged in [false, true] {
        succeeds(stage.uses("worktree_add", branch("winter")).await);
        if is_merged {
          commit(&top, &[("new.txt", "1")]);
          git(&project, &["merge", "--quiet", "winter"]);
        }
        let told = succeeds(stage.uses("worktree_delete", branch("winter")).await);
        assert!(told.contains("No commit is lost with it"), "{told}");
        assert!(!top.exists() && !has_branch(&project, "winter"));
      }
      let gone = json!({"path": top.join("late.txt"), "content": "1"});
      refused(stage.uses("write_file", gone).await, "is no longer there");
      assert!(!top.exists());
    };
    cast.plays(CLAUDE, scene(play));
    goes_well(&mut set, chat).await;
    assert!(set.worktrees(chat).await.is_empty());
  });
}

#[test]
fn runner_asks_also_in_autopilot_before_something_is_lost_and_again_if_more_would_be() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    commit(&set.folder, &[(".gitignore", "*.ignored\n")]);
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let top = made_in(&set.folder, "winter");
    cast.plays(CLAUDE, makes("winter"));
    goes_well(&mut set, chat).await;
    commit(&top, &[("new.txt", "1")]);
    fs::write(top.join("loose.txt"), "1").unwrap();
    fs::write(top.join("own.ignored"), "1").unwrap();

    let says_no = async move |stage: Stage| {
      assert!(stage.uses("worktree_delete", branch("winter")).await.failed);
    };
    cast.plays(CLAUDE, scene(says_no));
    set.one.say(chat, CLAUDE, "Delete it.").await;
    let question = set.one.until_asked(chat).await;
    let look = to_be_deleted(&set.one, chat, question);
    let lost = there(&look);
    assert_eq!(look.worktree.branch, "winter");
    assert_eq!(lost.uncommitted.first, ["loose.txt"]);
    assert_eq!(lost.ignored.first, ["own.ignored"]);
    assert_eq!((lost.commits, lost.unmerged), (1, 1));
    let reply = Answer::Decision(Decision::Deny { why: None });
    set.one.done(Ask::Answer { chat, question, reply }).await;
    set.one.until_ended(chat, 2).await;
    assert!(top.join("loose.txt").exists());

    let says_yes = async move |stage: Stage| {
      let told = succeeds(stage.uses("worktree_delete", branch("winter")).await);
      assert!(told.contains("The branch `winter` stays"), "{told}");
    };
    cast.plays(CLAUDE, scene(says_yes));
    set.one.say(chat, CLAUDE, "Delete it.").await;
    let mut last = 0;
    for (file, count) in [(Some("more.txt"), 1), (None, 2)] {
      set
        .one
        .until(|one| one.open[&chat].asked().iter().any(|question| *question > last))
        .await;
      let question = set.one.until_asked(chat).await;
      let look = to_be_deleted(&set.one, chat, question);
      assert_eq!(there(&look).uncommitted.count, count);
      if let Some(file) = file {
        fs::write(top.join(file), "1").unwrap();
      }
      set.one.allow(chat, question).await;
      is_answered(&mut set, chat, question).await;
      last = question;
    }
    set.one.until_ended(chat, 3).await;
    all_went_well(&set, chat);
    assert!(!top.exists() && has_branch(&set.folder, "winter"));
  });
}

#[test]
fn runner_deletes_no_made_worktree_in_which_somebody_works() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let top = made_in(&set.folder, "winter");
    let works = async move |stage: Stage| {
      let server = json!({"command": SLEEPS, "run_in_background": true});
      succeeds(stage.uses("run_command", server).await);
      std::future::pending::<()>().await;
    };
    cast.plays(CODEX, scene(works));
    let play = async move |stage: Stage| {
      succeeds(stage.uses("worktree_add", branch("winter")).await);
      let server = json!({"command": SLEEPS, "run_in_background": true, "workdir": top});
      let begun = succeeds(stage.uses("run_command", server).await);
      let still = stage.uses("worktree_delete", branch("winter")).await;
      refused(still, "a command still runs in it");
      let task = begun.split(|c: char| !c.is_ascii_digit()).find(|part| !part.is_empty());
      let task: u32 = task.unwrap().parse().unwrap();
      succeeds(stage.uses("stop_task", json!({"task": task})).await);

      let mut helper = order("in-it", false);
      helper["task"] = json!(format!("Work in {}.", top.display()));
      succeeds(stage.uses("delegate", helper).await);
      let still = stage.uses("worktree_delete", branch("winter")).await;
      refused(still, "helper 1 works in it");
      succeeds(stage.uses("helpers", json!({"stop": 1})).await);
      succeeds(stage.uses("worktree_delete", branch("winter")).await);
      assert!(!top.exists());
    };
    cast.plays(CLAUDE, scene(play));
    set.one.say(chat, CLAUDE, "Go.").await;
    set.one.until_ended(chat, 1).await;
    all_went_well(&set, chat);
  });
}

#[test]
fn runner_makes_and_deletes_no_worktree_after_plan_and_none_for_a_helper() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    cast.plays(CLAUDE, makes("winter"));
    goes_well(&mut set, chat).await;
    let neither = |why: &'static str| {
      scene(async move |stage: Stage| {
        for (tool, name) in [("worktree_add", "summer"), ("worktree_delete", "winter")] {
          refused(stage.uses(tool, branch(name)).await, why);
        }
      })
    };
    cast.plays(CLAUDE, neither("plan"));
    let message = Message {
      command: Some(Command::Plan),
      text: "/plan Make another one".into(),
      ..Message::default()
    };
    let ask = Ask::Say {
      thinking_since: None,
      chat,
      message,
      with: with(CLAUDE),
      place: None,
    };
    set.one.done(ask).await;
    set.one.until_ended(chat, 2).await;
    all_went_well(&set, chat);

    for read_only in [false, true] {
      cast.plays(CODEX, neither("only the agent that has given you the task"));
      let mut helper = order("one", false);
      helper["background"] = json!(false);
      helper["read_only"] = json!(read_only);
      let gives = async move |stage: Stage| _ = succeeds(stage.uses("delegate", helper).await);
      cast.plays(CLAUDE, scene(gives));
      goes_well(&mut set, chat).await;
    }
    assert!(made_in(&set.folder, "winter").exists() && !has_branch(&set.folder, "summer"));
  });
}

#[test]
fn runner_deletes_a_chat_with_what_it_has_made_only_as_the_person_was_told() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    for name in ["one", "two"] {
      cast.plays(CLAUDE, makes(name));
      goes_well(&mut set, chat).await;
    }
    let tops = ["one", "two"].map(|name| made_in(&set.folder, name));
    fs::write(tops[0].join("loose.txt"), "1").unwrap();
    let all = set.worktrees(chat).await;
    let named: Vec<_> = all
      .iter()
      .map(|of| (of.made_by_chat, of.helper, of.look.busy, &*of.look.worktree.branch))
      .collect();
    assert_eq!(named, [(true, None, None, "one"), (true, None, None, "two")]);
    assert_eq!(contents(&all[0]).uncommitted.first, ["loose.txt"]);

    let refused = set.one.refused(Ask::Delete(chat)).await;
    assert_eq!(refused.told.key, "worktree.goes_with_chat");
    fs::write(tops[1].join("more.txt"), "1").unwrap();
    let refused = set.delete(chat, &all).await.unwrap_err();
    assert_eq!(refused.told.key, "worktree.changed_since");
    assert!(tops.iter().all(|top| top.join("a.txt").exists()));

    let all = set.worktrees(chat).await;
    assert_eq!(set.delete(chat, &all).await, Ok(Reply::Done));
    set.gone(chat).await;
    assert!(tops.iter().all(|top| !top.exists()));
  });
}

#[test]
fn runner_removes_no_made_worktree_while_its_chat_works() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    cast.plays(CLAUDE, makes("winter"));
    goes_well(&mut set, chat).await;
    let [of] = &set.worktrees(chat).await[..] else {
      panic!("one")
    };
    let remove = || Ask::RemoveWorktree {
      worktree: of.look.worktree.id,
      seen: contents(of).seen.clone(),
    };
    cast.plays(CLAUDE, scene(async move |_: Stage| std::future::pending::<()>().await));
    set.one.say(chat, CLAUDE, "Go on.").await;
    let works = |look: &Look| look.busy == Some(Busy::Working);
    while !works(&set.worktrees(chat).await[0].look) {
      tokio::task::yield_now().await;
    }
    assert_eq!(set.one.refused(remove()).await.told.key, "worktree.busy");
    set.one.done(Ask::Stop(chat)).await;
    is_quiet(&mut set.one, chat).await;
    assert_eq!(set.one.ask(remove()).await, Ok(Reply::WorktreeRemoved(Vec::new())));
    assert!(!made_in(&set.folder, "winter").exists());
  });
}

#[test]
fn runner_leaves_a_made_worktree_with_the_chat_and_its_copy() {
  with_cast(async |near, cast| {
    let mut set = set(near).await;
    let chat = begins(&mut set, Mode::Autopilot, false).await;
    let play = async move |stage: Stage| {
      succeeds(stage.uses("worktree_add", branch("winter")).await);
      stage.step(Step::Text("It is made.".into())).await;
    };
    cast.plays(CLAUDE, scene(play));
    goes_well(&mut set, chat).await;
    let until = Until::ThroughReply(set.one.open[&chat].last());
    let Ok(Reply::BegunFrom { chat: copy, .. }) = set.one.ask(Ask::BeginFrom { chat, until }).await else {
      panic!("it is a reply")
    };
    set.one.open(copy.id).await;
    let top = made_in(&set.folder, "winter");

    let before = said(&set.one.open[&chat])[0];
    let went_back = set.one.ask(Ask::GoBack { chat, before }).await;
    assert!(matches!(went_back, Ok(Reply::WentBack(_))), "{went_back:?}");
    for own in [chat, copy.id] {
      let [of] = &set.worktrees(own).await[..] else {
        panic!("it stays with {own}")
      };
      assert!(of.made_by_chat);
      assert_eq!(of.look.chats, [chat, copy.id]);
    }

    set.one.done(Ask::Delete(chat)).await;
    set.gone(chat).await;
    assert!(top.join("a.txt").exists());
    cast.plays(CLAUDE, deletes("winter"));
    let ended = set.one.open[&copy.id].ends().len();
    set.one.say(copy.id, CLAUDE, "Delete it.").await;
    set.one.until_ended(copy.id, ended + 1).await;
    all_went_well(&set, copy.id);
    assert!(!top.exists());
  });
}
