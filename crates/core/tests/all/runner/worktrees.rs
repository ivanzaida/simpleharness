use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::Connection;
use serde_json::json;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::{Decision, Mode, Need, Offer};
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::{ChatId, Goes, Message, Now, Question, Reply as Answer, What};
use simpleharness_link::commands::{Command, Offered};
use simpleharness_link::messages::{Ask, Refusal, Reply, Until};
use simpleharness_link::project::Contents as File;
use simpleharness_link::scripts::{Allows, ScriptEnded};
use simpleharness_link::settings::{AgentKind, Change, NewAccount, NewSecret, Typed};
use simpleharness_link::turn::{Ended, Step};
use simpleharness_link::worktree::{
  Busy, Contents, Found, InProject, Kept, Look, MadeWithGit, Stage, Stand, Worktree, WorktreeId, Worktrees,
};

use url::Url;

use super::back::{is_quiet, said};
use super::means;
use super::near::{Near, asks, near, near_in, until};
use super::screen::{Screen, is_a_sentence, soon, with};
use super::scripts::{answers, command, ends, shown, starts, until_ended};
use super::waiting::{NOT_SENT, number, until_rows};
use super::{waits_for, writes};
use crate::support::files::native;
use crate::support::model::{Model, Say};
use crate::support::repository::{commit, git, is_there, stand_in, waits_for_ever, waits_for_go};

mod scripts;

struct Set {
  one: Screen,
  _model: Model,
  account: String,
  project: String,
  folder: PathBuf,
}

async fn set(near: &Near, script: impl IntoIterator<Item = Say>) -> Set {
  let folder = super::project(&near.folder);
  git(&folder, &["init", "--quiet", "--initial-branch=main"]);
  commit(&folder, &[("a.txt", "one\n"), (".gitignore", "*.ignored\n")]);
  let (one, model, account, project) = near.set_up(script).await;
  Set {
    one,
    _model: model,
    account,
    folder: project.clone().into(),
    project,
  }
}

impl Set {
  async fn begin(&mut self, mode: Mode) -> ChatId {
    self.begin_from(mode, None).await
  }

  async fn begin_from(&mut self, mode: Mode, from: Option<&str>) -> ChatId {
    let ask = Ask::BeginInWorktree {
      project: self.project.clone(),
      mode: Some(mode),
      from: from.map(str::to_owned),
      servers: Default::default(),
    };
    let chat = match self.one.ask(ask).await {
      Ok(Reply::Begun(chat)) => chat,
      other => panic!("{other:?}"),
    };
    self.one.open(chat).await;
    self
      .one
      .until(|one| one.chats.as_ref().unwrap().contains_key(&chat))
      .await;
    chat
  }

  async fn says(&mut self, chat: ChatId, text: &str) {
    let ended = self.one.open[&chat].ends().len();
    self.one.say(chat, &self.account, text).await;
    self.one.until_ended(chat, ended + 1).await;
    is_quiet(&mut self.one, chat).await;
  }

  async fn worktree(&mut self, chat: ChatId, stage: Stage) -> Worktree {
    let is_so = |one: &Screen| {
      one
        .shown(chat)
        .chat
        .worktree
        .as_ref()
        .is_some_and(|its| its.stage == stage)
    };
    self.one.until(is_so).await;
    *self.one.shown(chat).chat.worktree.clone().unwrap()
  }

  async fn look(&self, id: WorktreeId) -> Look {
    match self.one.ask(Ask::LookAtWorktree(id)).await {
      Ok(Reply::Worktree(look)) => *look,
      other => panic!("{other:?}"),
    }
  }

  async fn contents(&self, id: WorktreeId) -> Contents {
    match self.look(id).await.stand {
      Stand::There(contents) => contents,
      other => panic!("{other:?}"),
    }
  }

  async fn remove(&self, id: WorktreeId) -> Result<Reply, Refusal> {
    let seen = self.contents(id).await.seen;
    self.one.ask(Ask::RemoveWorktree { worktree: id, seen }).await
  }

  async fn chosen_last(&mut self, in_worktree: bool) {
    let project = self.project.clone();
    let is_so = |one: &Screen| one.settings.as_ref().unwrap().project(&project).unwrap().in_worktree == in_worktree;
    self.one.until(is_so).await;
  }
}

/// All accounts of one name have the same address, and each of these models has a script of its own.
async fn another_account(screen: &Screen, name: &str, model: &Model) -> String {
  let account = NewAccount {
    name: name.into(),
    agent: AgentKind::Api {
      name: name.into(),
      address: Url::parse(&model.url).unwrap(),
      images: false,
    },
    key: None,
    model: Some("scripted".into()),
    effort: None,
  };
  screen.change(Change::AddAccount(account)).await.unwrap()
}

fn run(command: &str) -> Say {
  Say::call("run_command", json!({"command": command}))
}

#[test]
fn runner_a_draft_in_the_project_keeps_the_worktree_preference() {
  near(Arc::new(OfSettings), async |near| {
    let one = Screen::following(near).await;
    let project = one.add_project(&super::project(&near.folder)).await;
    one
      .change(Change::ProjectInWorktree {
        project: project.clone(),
        on: true,
      })
      .await;
    let ask = Ask::BeginDraft {
      project: project.clone(),
      in_worktree: false,
      servers: Default::default(),
    };
    let Ok(Reply::Begun(chat)) = one.ask(ask).await else {
      panic!("the draft could not be opened")
    };
    let other = Screen::following(near).await;
    assert!(other.shown(chat).chat.worktree.is_none());
    assert!(other.settings.unwrap().project(&project).unwrap().in_worktree);
  });
}

#[test]
fn runner_begins_a_chat_in_a_worktree_of_its_own() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      writes("new.txt", "New."),
      Say::text("Written."),
      run("git branch --show-current"),
      Say::text("Done."),
    ];
    let mut set = set(near, script).await;
    fs::write(set.folder.join("not-committed.txt"), "1").unwrap();
    let possible = set.one.ask(Ask::Worktrees(set.project.clone())).await;
    let Ok(Reply::Worktrees(Worktrees::Possible { from, uncommitted: 1 })) = possible else {
      panic!("{possible:?}")
    };
    assert_eq!(from.branch.as_deref(), Some("main"));

    let chat = set.begin(Mode::Autopilot).await;
    set.chosen_last(true).await;
    let wanted = set.worktree(chat, Stage::Wanted).await;
    assert_eq!(set.look(wanted.id).await.stand, Stand::NotMade);
    // Changing the mode makes nothing yet.
    set
      .one
      .done(Ask::Mode {
        chat,
        mode: Mode::Write,
      })
      .await;
    set
      .one
      .done(Ask::Mode {
        chat,
        mode: Mode::Autopilot,
      })
      .await;
    assert!(!set.folder.join(".simpleharness").exists());

    set.says(chat, "Last CSV row missing").await;
    let made = set.worktree(chat, Stage::Made).await;
    let folder = PathBuf::from(&made.folder);
    assert_eq!(
      folder,
      set.folder.join(native(".simpleharness/worktrees/last-csv-row-missing"))
    );
    assert_eq!((&*made.branch, &made.from), ("last-csv-row-missing", &from));
    assert_eq!(set.one.shown(chat).chat.project, set.project);
    assert!(folder.join("new.txt").exists() && !set.folder.join("new.txt").exists());
    assert!(!folder.join("not-committed.txt").exists());
    set
      .one
      .until(|one| one.open[&chat].files.as_ref().is_some_and(|files| files.len() == 1))
      .await;
    assert_eq!(set.one.open[&chat].files.as_ref().unwrap()[0].path, "new.txt");
    let told = serde_json::to_string(&set._model.asked()[0].body).unwrap();
    assert!(
      told.contains("a copy with the branch `last-csv-row-missing` of its own"),
      "{told}"
    );

    set.says(chat, "Which branch?").await;
    let answers = set.one.open[&chat]
      .entries
      .iter()
      .filter_map(|entry| match &entry.what {
        What::Step(Step::ToolResult { answer, .. }) => Some(&*answer.text),
        _ => None,
      });
    let last = answers.collect::<Vec<_>>().pop();
    assert!(last.unwrap().contains("last-csv-row-missing"));

    // What a window wants to know of the project it can ask of this folder.
    let project = made.folder.clone();
    let page = Ask::File {
      project: project.clone(),
      path: "new.txt".into(),
    };
    let Ok(Reply::File(page)) = set.one.ask(page).await else {
      panic!("it is there")
    };
    assert!(matches!(page.contents, File::Text { text, .. } if text == "New."));
    let Ok(Reply::Surroundings(around)) = set.one.ask(Ask::Surroundings(project.clone())).await else {
      panic!("it is there")
    };
    assert_eq!(around.branch.as_deref(), Some("last-csv-row-missing"));
    let find = Ask::Find {
      project,
      letters: "new".into(),
      changed: Vec::new(),
      reads_again: true,
    };
    let found = async {
      loop {
        if let Ok(Reply::Found(found)) = set.one.ask(find.clone()).await
          && found.files.iter().any(|file| file.path == "new.txt")
        {
          break;
        }
      }
    };
    soon(found).await;

    let other = set.one.begin(&set.project.clone(), None).await;
    set.chosen_last(false).await;
    assert_eq!(set.one.shown(chat).chat.worktree.as_deref(), Some(&made));
    set
      .one
      .until(|one| one.chats.as_ref().unwrap().contains_key(&other))
      .await;
    assert_eq!(set.one.shown(other).chat.worktree, None);
  });
}

fn needs(screen: &Screen, chat: ChatId, question: u64) -> (Vec<Need>, Vec<Offer>) {
  let entries = &screen.open[&chat].entries;
  let asked = entries.iter().find(|entry| entry.number == question).unwrap();
  match &asked.what {
    What::Asked {
      question: Question::Approval(approval),
      ..
    } => (approval.needs.clone(), approval.offers.clone()),
    other => panic!("{other:?}"),
  }
}

#[test]
fn runner_asks_before_a_chat_in_a_worktree_changes_the_project() {
  near(Arc::new(OfSettings), async |near| {
    let project = super::project(&near.folder).canonicalize().unwrap();
    let project = project.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
    let script = [
      writes("inside.txt", "1"),
      Say::text("That did not ask."),
      writes(&native(&format!("{project}/one.txt")), "1"),
      writes("../../../two.txt", "1"),
      writes("link/three.txt", "1"),
      Say::text("Done."),
      writes(&native(&format!("{project}/four.txt")), "1"),
      Say::text("Trusted."),
    ];
    let mut set = set(near, script).await;
    let chat = set.begin(Mode::Write).await;
    set.says(chat, "Inside").await;
    let made = set.worktree(chat, Stage::Made).await;
    crate::support::files::junction(&Path::new(&made.folder).join("link"), &set.folder);

    set.one.say(chat, &set.account, "Outside").await;
    for file in ["one.txt", "two.txt", "three.txt"] {
      let question = set.one.until_asked(chat).await;
      let (need, offers) = needs(&set.one, chat, question);
      let path = set.folder.join(file).to_str().unwrap().to_owned();
      assert_eq!(
        need,
        [Need::Change {
          path,
          outside: true,
          special: None
        }]
      );
      assert!(!set.folder.join(file).exists());
      let offer = offers.iter().position(|offer| matches!(offer, Offer::Folder(_)));
      let is_last = file == "three.txt";
      let reply = Answer::Decision(match is_last {
        true => Decision::Allow { offer },
        false => Decision::Deny { why: None },
      });
      set.one.done(Ask::Answer { chat, question, reply }).await;
      set.one.until(|one| !one.open[&chat].asked().contains(&question)).await;
    }
    set.one.until_ended(chat, 2).await;
    is_quiet(&mut set.one, chat).await;
    // For this chat, and not for all others in worktrees of the project.
    set.says(chat, "Once more").await;
    assert!(set.folder.join("four.txt").exists());
    let settings = set.one.settings.as_ref().unwrap();
    assert_eq!(settings.project(&set.project).unwrap().trusted, Vec::<String>::new());
  });
}

#[test]
fn runner_lets_changes_wait_by_folder_and_not_by_chat() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [waits_for("go", false), Say::text("Went.")]).await;
    let models = [
      Model::start([writes("beside.txt", "1"), run("'ran' > ran.txt"), Say::text("Beside.")]).await,
      Model::start([writes("behind.txt", "1"), Say::text("Behind.")]).await,
    ];
    let mut accounts = Vec::new();
    for (name, model) in ["Beside", "Behind"].into_iter().zip(&models) {
      accounts.push(another_account(&set.one, name, model).await);
    }
    let project = set.project.clone();
    let first = set.one.begin(&project, Some(Mode::Autopilot)).await;
    set.one.open(first).await;
    set.one.say(first, &set.account, "Wait for it").await;
    let runs = |one: &Screen| one.open[&first].tasks.as_ref().is_some_and(|tasks| !tasks.is_empty());
    set.one.until(runs).await;

    let second = set.one.begin(&project, Some(Mode::Autopilot)).await;
    set.one.open(second).await;
    set.one.say(second, &accounts[1], "Write behind it").await;
    let calls = |one: &Screen| {
      let mut entries = one.open[&second].entries.iter();
      entries.any(|entry| matches!(&entry.what, What::Step(Step::ToolCall(_))))
    };
    set.one.until(calls).await;

    // It begins last and is over first, in a folder within that of the others.
    let beside = set.begin(Mode::Autopilot).await;
    set.one.say(beside, &accounts[0], "Beside").await;
    set.one.until_ended(beside, 1).await;
    let made = set.worktree(beside, Stage::Made).await;
    assert!(Path::new(&made.folder).join("ran.txt").exists());
    assert!(set.one.open[&first].ends().is_empty() && set.one.open[&second].ends().is_empty());
    assert!(!set.folder.join("behind.txt").exists());

    fs::write(set.folder.join("go"), "").unwrap();
    set.one.until_ended(first, 1).await;
    set.one.until_ended(second, 1).await;
    assert!(set.folder.join("behind.txt").exists());
  });
}

#[test]
fn runner_asks_while_another_chat_has_the_folder_and_changes_it_after_that() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [waits_for("go", false), Say::text("Went.")]).await;
    let model = Model::start([writes("asked.txt", "1"), Say::text("Written.")]).await;
    let other_account = another_account(&set.one, "Other", &model).await;
    let project = set.project.clone();
    let runs = set.one.begin(&project, Some(Mode::Autopilot)).await;
    let asks = set.one.begin(&project, Some(Mode::Read)).await;
    for chat in [runs, asks] {
      set.one.open(chat).await;
    }
    set.one.say(runs, &set.account, "Run").await;
    let is_running = |one: &Screen| one.open[&runs].tasks.as_ref().is_some_and(|tasks| !tasks.is_empty());
    set.one.until(is_running).await;
    set.one.say(asks, &other_account, "Ask").await;
    let question = set.one.until_asked(asks).await;
    set.one.allow(asks, question).await;
    set.one.until(|one| one.open[&asks].asked().is_empty()).await;
    assert!(!set.folder.join("asked.txt").exists() && set.one.open[&runs].ends().is_empty());
    fs::write(set.folder.join("go"), "").unwrap();
    set.one.until_ended(asks, 1).await;
    set.one.until_ended(runs, 1).await;
    assert!(set.folder.join("asked.txt").exists());
  });
}

#[test]
fn runner_lets_nobody_wait_for_an_answer_in_another_chat() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [writes("asked.txt", "1"), Say::text("One.")]).await;
    let model = Model::start([writes("other.txt", "1"), Say::text("Two.")]).await;
    let other_account = another_account(&set.one, "Other", &model).await;
    let project = set.project.clone();
    let asks = set.one.begin(&project, Some(Mode::Read)).await;
    let writes = set.one.begin(&project, Some(Mode::Autopilot)).await;
    for chat in [asks, writes] {
      set.one.open(chat).await;
    }
    set.one.say(asks, &set.account, "Ask").await;
    let question = set.one.until_asked(asks).await;
    set.one.say(writes, &other_account, "Write").await;
    set.one.until_ended(writes, 1).await;
    set.one.allow(asks, question).await;
    set.one.until_ended(asks, 1).await;
    assert!(set.folder.join("asked.txt").exists() && set.folder.join("other.txt").exists());
  });
}

fn with_git(program: PathBuf) -> Means {
  Means {
    git: Some(program),
    ..means(Arc::new(OfSettings))
  }
}

#[test]
fn runner_stops_the_making_of_a_worktree_and_keeps_the_message() {
  let folder = tempfile::tempdir().unwrap();
  let (reached, then) = waits_for_ever(folder.path());
  let git = stand_in(folder.path(), "reset", &then, true);
  near_in(folder.path(), with_git(git), async |near| {
    let mut set = set(near, [Say::text("Here."), Say::text("There.")]).await;
    let chat = set.begin(Mode::Write).await;
    // Answered at once: nobody waits for a large repository.
    set.one.say(chat, &set.account, "One").await;
    set.one.say(chat, &set.account, "Two").await;
    is_there(&reached).await;
    let made = set.worktree(chat, Stage::Making).await;
    until_rows(&mut set.one, chat, &[("One", Goes::Now), ("Two", Goes::Now)]).await;
    set.one.until(|one| one.now(chat) == Some(Now::Working)).await;
    assert_eq!(set.look(made.id).await.busy, Some(Busy::Making));
    is_a_sentence(&set.one.refused(Ask::Delete(chat)).await);
    set.one.done(Ask::Stop(chat)).await;
    until_rows(&mut set.one, chat, &[("One", NOT_SENT), ("Two", NOT_SENT)]).await;
    set.one.until(|one| one.now(chat) == Some(Now::Idle)).await;
    let wanted = set.worktree(chat, Stage::Wanted).await;
    assert_eq!((&*wanted.folder, set.look(wanted.id).await.busy), ("", None));
    let left = fs::read_dir(set.folder.join(".simpleharness/worktrees")).unwrap();
    assert_eq!(left.count(), 0);

    let waiting = number(&set.one, chat, "One");
    set.one.done(Ask::SendNow { chat, waiting }).await;
    set.one.until_ended(chat, 1).await;
    assert_eq!(set.worktree(chat, Stage::Made).await.branch, "one");
  });
}

#[test]
fn runner_begins_what_is_sent_while_a_worktree_is_made_in_that_order() {
  let folder = tempfile::tempdir().unwrap();
  let [reached, go] = ["reached", "go"].map(|name| folder.path().join(name));
  let git = stand_in(folder.path(), "reset", &waits_for_go(&reached, &go), true);
  let once = git.with_extension("once");
  near_in(folder.path(), with_git(git), async |near| {
    let mut set = set(near, ["1", "2", "3", "4"].map(Say::text)).await;
    for by_key in [false, true] {
      let chat = set.begin(Mode::Write).await;
      set.one.say(chat, &set.account, "One").await;
      set.one.say(chat, &set.account, "Two").await;
      is_there(&reached).await;
      set.one.done(Ask::Stop(chat)).await;
      until_rows(&mut set.one, chat, &[("One", NOT_SENT), ("Two", NOT_SENT)]).await;
      set.one.until(|one| one.now(chat) == Some(Now::Idle)).await;
      set.worktree(chat, Stage::Wanted).await;
      for file in [&reached, &once] {
        fs::remove_file(file).unwrap();
      }

      for words in ["One", "Two"] {
        if by_key {
          assert_eq!(set.one.ask(Ask::SendFirst { chat }).await, Ok(Reply::SentFirst(true)));
        } else {
          let waiting = number(&set.one, chat, words);
          set.one.done(Ask::SendNow { chat, waiting }).await;
        }
      }
      let line = [("One", Goes::Now), ("Two", Goes::AfterTurn("Scripted".into()))];
      until_rows(&mut set.one, chat, &line).await;
      is_there(&reached).await;
      fs::write(&go, "").unwrap();
      set.one.until_ended(chat, 2).await;
      assert_eq!(super::waiting::said(&set.one, chat), ["One", "Two"]);
      for file in [&reached, &once, &go] {
        fs::remove_file(file).unwrap();
      }
    }
  });
}

#[test]
fn runner_keeps_the_message_if_a_worktree_cannot_be_made() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [Say::text("Here.")]).await;
    let chat = set.begin(Mode::Write).await;
    let in_the_way = set.folder.join(".simpleharness");
    fs::write(&in_the_way, "a file").unwrap();
    set.one.say(chat, &set.account, "One").await;
    let why = |one: &Screen| match one.open[&chat].waiting.as_ref()?.first()?.goes.clone() {
      Goes::NotSent(why) => why,
      _ => None,
    };
    set.one.until(|one| why(one).is_some()).await;
    let refusal = why(&set.one).unwrap();
    is_a_sentence(&refusal);
    assert!(refusal.told.sentence.contains(".simpleharness"), "{refusal:?}");
    is_quiet(&mut set.one, chat).await;
    fs::remove_file(in_the_way).unwrap();
    let waiting = number(&set.one, chat, "One");
    set.one.done(Ask::SendNow { chat, waiting }).await;
    set.one.until_ended(chat, 1).await;

    let project = set.folder.clone();
    fs::rename(project.join(".git"), project.join("git")).unwrap();
    let none = Ask::BeginInWorktree {
      project: set.project.clone(),
      mode: None,
      from: None,
      servers: Default::default(),
    };
    is_a_sentence(&set.one.refused(none).await);
    let unknown = Ask::BeginInWorktree {
      project: r"C:\nobody has added this".into(),
      mode: None,
      from: None,
      servers: Default::default(),
    };
    is_a_sentence(&set.one.refused(unknown).await);
  });
}

#[test]
fn runner_removes_a_worktree_only_when_nobody_works_in_it() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      writes("new.txt", "1"),
      Say::text("Written."),
      waits_for("go", false),
      Say::text("Went."),
      waits_for("go-on", true),
      Say::text("It runs."),
      Say::text("Again."),
    ];
    let mut set = set(near, script).await;
    let chat = set.begin(Mode::Autopilot).await;
    set.says(chat, "One").await;
    let made = set.worktree(chat, Stage::Made).await;
    let folder = PathBuf::from(&made.folder);
    set.one.say(chat, &set.account, "Two").await;
    set.one.until(|one| one.now(chat) == Some(Now::Working)).await;
    assert_eq!(set.look(made.id).await.busy, Some(Busy::Working));
    let refused = set.remove(made.id).await.unwrap_err();
    is_a_sentence(&refused);
    assert_eq!(refused.told.key, "worktree.busy");
    fs::write(folder.join("go"), "").unwrap();
    set.one.until_ended(chat, 2).await;
    is_quiet(&mut set.one, chat).await;

    set.says(chat, "Three").await;
    set.one.until(|one| one.commands(chat) == Some(1)).await;
    assert_eq!(set.look(made.id).await.busy, Some(Busy::Commands(1)));
    assert!(set.remove(made.id).await.is_err());
    fs::write(folder.join("go-on"), "").unwrap();
    set.one.until(|one| one.commands(chat) == Some(0)).await;
    // The agent is told of it, in a turn that begins by itself.
    set.one.until_ended(chat, 4).await;
    is_quiet(&mut set.one, chat).await;

    let look = set.look(made.id).await;
    assert_eq!((look.busy, look.chats), (None, vec![chat]));
    let contents = set.contents(made.id).await;
    assert_eq!(contents.uncommitted.first, ["go", "go-on", "new.txt"]);
    assert_eq!(set.remove(made.id).await, Ok(Reply::WorktreeRemoved(Vec::new())));
    assert!(!folder.exists());
    set.worktree(chat, Stage::Removed).await;
    assert_eq!(set.look(made.id).await.stand, Stand::Gone);
    let refused = set.one.refused(super::screen::say(chat, &set.account, "Four")).await;
    is_a_sentence(&refused);
    assert!(refused.told.sentence.contains("Restore it"), "{refused:?}");
    set.one.done(Ask::RestoreWorktree(made.id)).await;
    set.worktree(chat, Stage::Made).await;
    set.says(chat, "Four").await;
    assert!(folder.join("a.txt").exists());

    // Somebody gives the folder of the project another name, and its old one again.
    let elsewhere = set.folder.with_file_name("elsewhere");
    fs::rename(&set.folder, &elsewhere).unwrap();
    assert_eq!(set.look(made.id).await.stand, Stand::Gone);
    let refused = set.one.refused(Ask::RestoreWorktree(made.id)).await;
    assert_eq!(refused.told.key, "project.folder_gone");
    fs::rename(&elsewhere, &set.folder).unwrap();
    assert_eq!(set.contents(made.id).await.branch, Some(made.branch));
  });
}

#[test]
fn runner_tells_of_the_worktrees_of_all_projects() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [Say::text("Done.")]).await;
    let (all, in_project) = (Ask::AllWorktrees, Ask::WorktreesInProject(set.project.clone()));
    assert_eq!(set.one.ask(all.clone()).await, Ok(Reply::AllWorktrees(Vec::new())));
    let chat = set.begin(Mode::Autopilot).await;
    set.says(chat, "One").await;
    let worktree = set.worktree(chat, Stage::Made).await;
    let id = worktree.id;
    let kept = Kept {
      project: set.project.clone(),
      worktree,
      chat,
      name_of_helper: None,
    };
    assert_eq!(set.one.ask(all.clone()).await, Ok(Reply::AllWorktrees(vec![kept])));

    let by_hand = set.folder.with_file_name("by-hand");
    let folder = by_hand.to_str().unwrap().to_owned();
    git(&set.folder, &["worktree", "add", "--quiet", "-b", "by-hand", &folder]);
    let made = Found::MadeWithGit(MadeWithGit {
      folder: folder.clone(),
      branch: Some("by-hand".into()),
      commit: git(&set.folder, &["rev-parse", "HEAD"]),
    });
    let own = Found::Kept {
      worktree: id,
      is_lost: false,
    };
    let found = InProject {
      all: vec![made, own],
      why_not_all: None,
    };
    assert_eq!(
      set.one.ask(in_project.clone()).await,
      Ok(Reply::WorktreesInProject(found))
    );
    let look = |project: &str| Ask::LookAtMadeWithGit {
      project: project.to_owned(),
      folder: folder.clone(),
    };
    let looked = set.one.ask(look(&set.project)).await;
    assert!(
      matches!(&looked, Ok(Reply::MadeWithGit(stand)) if matches!(**stand, Stand::There(_))),
      "{looked:?}"
    );
    for elsewhere in [look(&folder), Ask::WorktreesInProject(folder.clone())] {
      let refused = set.one.refused(elsewhere).await;
      assert_eq!(refused.told.key, "project.not_in_settings");
    }

    let before = set.one.worktrees_changed;
    assert!(before > 0);
    let forget = Ask::ForgetWorktree(id);
    assert_eq!(set.one.refused(forget.clone()).await.told.key, "worktree.changed_since");
    fs::remove_dir_all(set.look(id).await.worktree.folder).unwrap();
    set.one.done(forget).await;
    set.one.until(|one| one.worktrees_changed > before).await;
    assert_eq!(set.one.ask(all).await, Ok(Reply::AllWorktrees(Vec::new())));
    fs::rename(&set.folder, set.folder.with_file_name("elsewhere")).unwrap();
    let refused = set.one.refused(in_project).await;
    assert_eq!(refused.told.key, "project.folder_gone");
  });
}

#[test]
fn runner_goes_on_in_no_folder_that_has_lost_its_worktree() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      waits_for("go", false),
      writes("lost.txt", "1"),
      run("git add --all; git commit --quiet -m lost"),
      Say::text("It is gone."),
    ];
    let mut set = set(near, script).await;
    let before = git(&set.folder, &["status", "--porcelain"]);
    let chat = set.begin(Mode::Autopilot).await;
    set.one.say(chat, &set.account, "One").await;
    let runs = |one: &Screen| one.open[&chat].tasks.as_ref().is_some_and(|tasks| !tasks.is_empty());
    set.one.until(runs).await;
    let made = set.worktree(chat, Stage::Made).await;
    let folder = PathBuf::from(&made.folder);
    fs::remove_file(folder.join(".git")).unwrap();
    fs::write(folder.join("go"), "").unwrap();
    set.one.until_ended(chat, 1).await;
    assert!(!folder.join("lost.txt").exists());
    // Git would have taken what is in there for a part of the project.
    assert_eq!(git(&set.folder, &["log", "--oneline"]).lines().count(), 1);
    assert_eq!(git(&set.folder, &["status", "--porcelain"]), before);
    assert_eq!(set.look(made.id).await.stand, Stand::Replaced);

    // Nor in one that somebody else has made there.
    fs::remove_dir_all(&folder).unwrap();
    git(&set.folder, &["worktree", "prune"]);
    git(
      &set.folder,
      &["worktree", "add", "--quiet", "-b", "theirs", &made.folder],
    );
    let refused = set.one.refused(super::screen::say(chat, &set.account, "Two")).await;
    assert_eq!(refused.told.key, "worktree.folder_gone");
    set.one.done(Ask::RestoreWorktree(made.id)).await;
    let is_another = |one: &Screen| {
      let worktree = one.shown(chat).chat.worktree.as_ref().unwrap();
      worktree.stage == Stage::Made && worktree.folder != made.folder
    };
    set.one.until(is_another).await;
    assert_eq!(set.one.shown(chat).chat.worktree.as_ref().unwrap().branch, "one");
  });
}

#[test]
fn runner_deletes_a_chat_with_its_worktree_only_as_the_person_was_told() {
  near(Arc::new(OfSettings), async |near| {
    let script = [writes("new.txt", "1"), Say::text("Written."), waits_for("never", false)];
    let mut set = set(near, script).await;
    let chat = set.begin(Mode::Autopilot).await;
    set.says(chat, "One").await;
    let made = set.worktree(chat, Stage::Made).await;
    let folder = PathBuf::from(&made.folder);
    let first = commit(&folder, &[]);
    fs::write(folder.join("more.txt"), "1").unwrap();
    let old = set.contents(made.id).await;
    fs::write(folder.join("even-more.txt"), "1").unwrap();

    // Another chat works in the same worktree: nothing goes as long as it is there.
    let until = Until::ThroughReply(set.one.open[&chat].last());
    let Ok(Reply::BegunFrom { chat: copy, .. }) = set.one.ask(Ask::BeginFrom { chat, until }).await else {
      panic!("it is a reply")
    };
    assert_eq!(copy.worktree.as_deref(), Some(&made));
    assert_eq!(set.look(made.id).await.chats, [chat, copy.id]);
    set.one.done(Ask::Delete(copy.id)).await;
    assert!(folder.join("more.txt").exists());

    set.one.say(chat, &set.account, "Two").await;
    let runs = |one: &Screen| one.open[&chat].tasks.as_ref().is_some_and(|tasks| !tasks.is_empty());
    set.one.until(runs).await;
    let refused = set.one.refused(Ask::Delete(chat)).await;
    assert_eq!(refused.told.key, "worktree.goes_with_chat");
    assert_eq!(set.one.now(chat), Some(Now::Working), "it was stopped for nothing");
    let delete = |seen: &Contents| Ask::DeleteWithWorktrees {
      chat,
      seen: BTreeMap::from([(made.id, seen.seen.clone())]),
    };
    let refused = set.one.refused(delete(&old)).await;
    assert_eq!(refused.told.key, "worktree.changed_since");
    assert!(folder.join("even-more.txt").exists());
    let seen = set.contents(made.id).await;
    assert_eq!(seen.uncommitted.first, ["even-more.txt", "more.txt"]);
    set.one.done(delete(&seen)).await;
    set
      .one
      .until(|one| !one.chats.as_ref().unwrap().contains_key(&chat))
      .await;
    assert!(!folder.exists());
    // What was committed is only there.
    assert_eq!(git(&set.folder, &["rev-parse", "one"]), first);
    is_a_sentence(&set.one.refused(Ask::LookAtWorktree(made.id)).await);

    let wanted = set.begin(Mode::Write).await;
    set.one.done(Ask::Delete(wanted)).await;
  });
}

#[test]
fn runner_goes_back_in_a_worktree_and_touches_nothing_outside_of_it() {
  near(Arc::new(OfSettings), async |near| {
    let trusted = near.folder.join("trusted");
    fs::create_dir(&trusted).unwrap();
    fs::write(near.folder.join("trusted").join("a.txt"), "as it was").unwrap();
    let project = super::project(&near.folder);
    let outside = [trusted.join("new.txt"), project.join("outside.txt")];
    let script = [
      writes("inside.txt", "1"),
      writes(outside[0].to_str().unwrap(), "1"),
      writes(outside[1].to_str().unwrap(), "1"),
      Say::text("Written."),
    ];
    let mut set = set(near, script).await;
    let chat = set.begin(Mode::Autopilot).await;
    set.says(chat, "One").await;
    let made = set.worktree(chat, Stage::Made).await;
    let inside = Path::new(&made.folder).join("inside.txt");
    assert!(inside.exists() && outside.iter().all(|file| file.exists()));
    let before = said(&set.one.open[&chat])[0];
    let Ok(Reply::FilesOfGoingBack(files)) = set.one.ask(Ask::FilesOfGoingBack { chat, before }).await else {
      panic!("it is a message")
    };
    let (stay, go): (Vec<_>, Vec<_>) = files.into_iter().partition(Returning::stays);
    assert_eq!((stay.len(), go.len(), &*go[0].path), (2, 1, "inside.txt"));
    let all = stay.iter().chain(&go).map(|file| file.path.clone()).collect();
    let back = Ask::GoBackWithFiles {
      chat,
      before,
      files: all,
    };
    assert!(matches!(set.one.ask(back).await, Ok(Reply::WentBackWithFiles { .. })));
    assert!(!inside.exists() && outside.iter().all(|file| file.exists()));
  });
}

#[test]
fn runner_begins_a_worktree_with_a_skill_that_was_picked_in_the_project() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [Say::text("Released.")]).await;
    let skill = (".claude/skills/release/SKILL.md", "Tag it as $1.");
    commit(&set.folder, &[skill]);
    let Ok(Reply::Commands(all)) = set.one.ask(Ask::Commands(set.project.clone())).await else {
      panic!("it is a project")
    };
    let [Offered { name, file, .. }] = &all[..] else {
      panic!("{all:?}")
    };
    assert!(file.starts_with(&set.project), "{file}");
    let chat = set.begin(Mode::Write).await;
    let message = Message {
      text: "/release v2".into(),
      images: Vec::new(),
      command: Some(Command::Skill {
        name: name.clone(),
        file: file.clone(),
      }),
      device: None,
    };
    set
      .one
      .done(Ask::Say {
        thinking_since: None,
        chat,
        message,
        with: with(&set.account),
        place: None,
      })
      .await;
    set.one.until_ended(chat, 1).await;
    assert_eq!(set.one.open[&chat].ends(), [Ended::Done]);
    let told = serde_json::to_string(&set._model.asked()[0].body).unwrap();
    assert!(told.contains("Tag it as v2."), "{told}");
  });
}

#[test]
fn runner_begins_a_worktree_with_a_command_in_javascript_and_runs_it_there() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, []).await;
    let tidy = "import { project, show } from 'app';
      export const manifest = { api: 1, uses: { project: { read: ['*'], write: ['*'] } } };
      export default async () => {
        await project.write('b.txt', await project.read('a.txt'));
        show(project.name);
        show(project.folder);
      };";
    let files = [
      (".simpleharness/commands/tidy.js", tidy),
      (
        ".simpleharness/commands/spin.js",
        "export default () => { while (true); };",
      ),
    ];
    commit(&set.folder, &files);
    let first = set.begin(Mode::Write).await;
    let in_first = (first, set.account.clone(), set.project.clone());
    starts(&set.one, &in_first, "/tidy all of it").await;
    let made = set.worktree(first, Stage::Made).await;
    assert_eq!(made.branch, "tidy-all-of-it");
    let (_, asked) = answers(&mut set.one, first, Answer::ToRun(Allows::UntilItChanges)).await;
    let Question::ToRun(to_run) = asked else {
      panic!("{asked:?}")
    };
    assert!(to_run.file.starts_with(&made.folder), "{}", to_run.file);
    until_ended(&mut set.one, first, 1).await;
    assert_eq!(ends(&set.one, first), [ScriptEnded::Done]);
    let name = set.folder.file_name().unwrap().to_str().unwrap();
    assert_eq!(shown(&set.one, first), [name, &made.folder]);
    assert_eq!(set.contents(made.id).await.uncommitted.first, ["b.txt"]);
    assert!(!set.folder.join("b.txt").exists());

    // The yes is one to this code in this project, wherever that is checked out.
    let second = set.begin(Mode::Write).await;
    let in_second = (second, set.account.clone(), set.project.clone());
    starts(&set.one, &in_second, "/tidy").await;
    until_ended(&mut set.one, second, 1).await;
    assert_eq!(ends(&set.one, second), [ScriptEnded::Done]);

    starts(&set.one, &in_first, "/spin").await;
    answers(&mut set.one, first, Answer::ToRun(Allows::Once)).await;
    assert_eq!(set.look(made.id).await.busy, Some(Busy::Working));
    assert_eq!(set.remove(made.id).await.unwrap_err().told.key, "worktree.busy");
    set.one.done(Ask::Stop(first)).await;
    until_ended(&mut set.one, first, 2).await;
    is_quiet(&mut set.one, first).await;

    fs::remove_file(Path::new(&made.folder).join(".git")).unwrap();
    let say = Ask::Say {
      thinking_since: None,
      chat: first,
      message: Message {
        text: "/tidy".into(),
        images: Vec::new(),
        command: Some(command(&set.one, &set.project, "tidy").await),
        device: None,
      },
      with: with(&set.account),
      place: None,
    };
    assert_eq!(set.one.refused(say).await.told.key, "worktree.folder_gone");
    assert_eq!(ends(&set.one, first).len(), 2);
  });
}

#[test]
fn runner_stops_the_making_of_a_worktree_for_a_command_in_javascript() {
  let folder = tempfile::tempdir().unwrap();
  let (reached, then) = waits_for_ever(folder.path());
  let git = stand_in(folder.path(), "reset", &then, true);
  near_in(folder.path(), with_git(git), async |near| {
    let mut set = set(near, []).await;
    let quiet = (".simpleharness/commands/quiet.js", "export default () => {};");
    commit(&set.folder, &[quiet]);
    let chat = set.begin(Mode::Write).await;
    let say = Ask::Say {
      thinking_since: None,
      chat,
      message: Message {
        text: "/quiet".into(),
        images: Vec::new(),
        command: Some(command(&set.one, &set.project, "quiet").await),
        device: None,
      },
      with: with(&set.account),
      place: None,
    };
    let stop = async {
      is_there(&reached).await;
      set.one.done(Ask::Stop(chat)).await;
    };
    let (refused, ()) = tokio::join!(set.one.refused(say), stop);
    assert_eq!(refused.told.key, "chat.message_stopped");
    set.worktree(chat, Stage::Wanted).await;
    is_quiet(&mut set.one, chat).await;

    let again = (chat, set.account.clone(), set.project.clone());
    starts(&set.one, &again, "/quiet").await;
    answers(&mut set.one, chat, Answer::ToRun(Allows::Once)).await;
    until_ended(&mut set.one, chat, 1).await;
    assert_eq!(ends(&set.one, chat), [ScriptEnded::Done]);
    assert_eq!(set.worktree(chat, Stage::Made).await.branch, "quiet");
  });
}

#[test]
fn runner_finishes_what_the_one_before_it_was_removing() {
  let folder = tempfile::tempdir().unwrap();
  let (mut chat, mut top) = (0, PathBuf::new());
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let mut set = set(near, [Say::text("Here.")]).await;
    chat = set.begin(Mode::Write).await;
    set.says(chat, "One").await;
    top = set.worktree(chat, Stage::Made).await.folder.into();
  });
  let aside = top.with_file_name(".gone-1");
  let database = Connection::open(folder.path().join("data").join("simpleharness.db")).unwrap();
  let removing = "UPDATE worktrees SET stage = 'removing', aside = ?";
  database.execute(removing, [aside.to_str().unwrap()]).unwrap();
  drop(database);
  fs::rename(&top, &aside).unwrap();
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    until(|| !aside.exists()).await;
    let mut one = Screen::following(near).await;
    let removed = |one: &Screen| one.shown(chat).chat.worktree.as_ref().unwrap().stage == Stage::Removed;
    one.until(removed).await;
    assert!(!top.exists());
  });
}

#[test]
fn runner_lets_a_message_wait_until_its_worktree_is_restored() {
  let folder = tempfile::tempdir().unwrap();
  let (reached, go) = (folder.path().join("reached"), folder.path().join("go"));
  let then = waits_for_go(&reached, &go);
  let program = stand_in(folder.path(), "reset", &then, false);
  // It is made without waiting.
  let once = program.with_extension("once");
  fs::write(&once, "").unwrap();
  near_in(folder.path(), with_git(program), async |near| {
    let mut set = set(near, [Say::text("Here."), Say::text("There.")]).await;
    let chat = set.begin(Mode::Write).await;
    set.says(chat, "One").await;
    let made = set.worktree(chat, Stage::Made).await;
    set.remove(made.id).await.unwrap();
    fs::remove_file(&once).unwrap();
    let restores = asks(&set.one, Ask::RestoreWorktree(made.id));
    is_there(&reached).await;
    let says = asks(&set.one, super::screen::say(chat, &set.account, "Two"));
    assert_eq!(set.look(made.id).await.busy, Some(Busy::Making));
    fs::write(&go, "").unwrap();
    assert_eq!(restores.reply().await, Ok(Reply::Done));
    assert_eq!(says.reply().await, Ok(Reply::Done));
    set.one.until_ended(chat, 2).await;
    assert_eq!(set.one.open[&chat].ends(), [Ended::Done, Ended::Done]);
    assert!(Path::new(&made.folder).join("a.txt").exists());
  });
}

#[test]
fn runner_goes_back_in_no_worktree_of_another_chat() {
  for by_hand in [false, true] {
    near(Arc::new(OfSettings), async |near| {
      let script = [writes("new.txt", "First."), Say::text("Written."), Say::text("Here.")];
      let mut set = set(near, script).await;
      let first = set.begin(Mode::Autopilot).await;
      set.says(first, "Fix tests").await;
      let made = set.worktree(first, Stage::Made).await;
      commit(Path::new(&made.folder), &[]);
      git(&set.folder, &["merge", "--quiet", "--ff-only", "fix-tests"]);
      if by_hand {
        git(&set.folder, &["worktree", "remove", &made.folder]);
        git(&set.folder, &["branch", "--quiet", "--delete", "fix-tests"]);
      } else {
        assert_eq!(set.remove(made.id).await, Ok(Reply::WorktreeRemoved(Vec::new())));
      }

      let second = set.begin(Mode::Autopilot).await;
      set.says(second, "Fix tests").await;
      let theirs = set.worktree(second, Stage::Made).await;
      assert_eq!((&theirs.folder, &theirs.branch), (&made.folder, &made.branch));
      let theirs = Path::new(&theirs.folder).join("new.txt");
      assert!(theirs.exists());

      let before = said(&set.one.open[&first])[0];
      let ask = Ask::FilesOfGoingBack { chat: first, before };
      let Ok(Reply::FilesOfGoingBack(files)) = set.one.ask(ask).await else {
        panic!("it is a message")
      };
      assert!(files.len() == 1 && files[0].stays(), "{files:?}");
      let back = Ask::GoBackWithFiles {
        chat: first,
        before,
        files: vec![files[0].path.clone()],
      };
      let went = set.one.ask(back).await;
      assert!(matches!(went, Ok(Reply::WentBackWithFiles { .. })), "{went:?}");
      assert!(theirs.exists());
    });
  }
}

#[test]
fn runner_changes_nothing_in_a_folder_that_has_become_another_worktree() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      waits_for("go", false),
      writes("lost.txt", "1"),
      Say::text("It is another one."),
    ];
    let mut set = set(near, script).await;
    let chat = set.begin(Mode::Autopilot).await;
    set.one.say(chat, &set.account, "One").await;
    let runs = |one: &Screen| one.open[&chat].tasks.as_ref().is_some_and(|tasks| !tasks.is_empty());
    set.one.until(runs).await;
    let made = set.worktree(chat, Stage::Made).await;
    fs::write(set.folder.join(".git/worktrees/one/simpleharness"), "of another").unwrap();
    fs::write(Path::new(&made.folder).join("go"), "").unwrap();
    set.one.until_ended(chat, 1).await;
    assert!(!Path::new(&made.folder).join("lost.txt").exists());
  });
}

#[test]
fn runner_deletes_a_chat_whose_worktree_is_at_a_branch_without_a_commit() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [writes("new.txt", "1"), Say::text("Written.")]).await;
    let chat = set.begin(Mode::Autopilot).await;
    set.says(chat, "One").await;
    let made = set.worktree(chat, Stage::Made).await;
    let folder = Path::new(&made.folder);
    git(folder, &["checkout", "--quiet", "--orphan", "clean"]);
    git(folder, &["branch", "--quiet", "--delete", "--force", "one"]);
    let seen = set.contents(made.id).await;
    set
      .one
      .done(Ask::DeleteWithWorktrees {
        chat,
        seen: BTreeMap::from([(made.id, seen.seen)]),
      })
      .await;
    assert!(!folder.exists());
  });
}

#[test]
fn runner_deletes_a_chat_whose_project_has_lost_its_repository() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [writes("new.txt", "1"), Say::text("Written.")]).await;
    let chat = set.begin(Mode::Autopilot).await;
    set.says(chat, "One").await;
    let made = set.worktree(chat, Stage::Made).await;
    fs::remove_dir_all(set.folder.join(".git")).unwrap();
    let Stand::Forgotten { unseen: Some(unseen) } = set.look(made.id).await.stand else {
      panic!("nobody can restore it")
    };
    let refused = set.one.refused(Ask::Delete(chat)).await;
    assert_eq!(refused.told.key, "worktree.goes_with_chat");
    set
      .one
      .done(Ask::DeleteWithWorktrees {
        chat,
        seen: BTreeMap::from([(made.id, unseen)]),
      })
      .await;
    assert!(!Path::new(&made.folder).exists());
  });
}

#[test]
fn runner_names_no_worktree_after_a_secret_in_the_message() {
  const CREDENTIAL: &str = "0123abcd4567ef";
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [Say::text("Done."), Say::text("Done.")]).await;
    let secret = NewSecret {
      name: "ALL".into(),
      value: Typed::new(CREDENTIAL),
      purpose: String::new(),
      project: None,
    };
    set.one.change(Change::AddSecret(secret)).await;
    for (text, name) in [
      (format!("Remove {CREDENTIAL} from it"), "remove-hidden-from-it"),
      // The title of the chat is cut in the middle of it, and the name has only ASCII.
      (format!("{}{CREDENTIAL}", "я".repeat(50)), "hidden"),
    ] {
      let chat = set.begin(Mode::Autopilot).await;
      set.says(chat, &text).await;
      let worktree = set.worktree(chat, Stage::Made).await;
      assert_eq!(worktree.branch, name);
      assert!(!worktree.folder.contains("0123"), "{}", worktree.folder);
    }
  });
}
