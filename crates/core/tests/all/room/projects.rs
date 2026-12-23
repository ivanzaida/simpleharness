//! What becomes of the chats when their project is removed, and what a folder is before it becomes a project.

use std::env;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use simpleharness_core::browser;
use simpleharness_core::tools::web_search::Engine;
use simpleharness_core::work::room::OfSettings;
use simpleharness_core::work::{Means, Work};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, What};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, serve_one};
use simpleharness_link::settings::Change;
use simpleharness_link::turn::{Ended, Helped, HelperNews};
use tokio::io::{DuplexStream, duplex};
use tokio::runtime::Runtime;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use self::screen::{Screen, is_a_sentence, say, soon, with};
use crate::support::keys::MemoryKeys;
use crate::support::model::{Model, Say};
use crate::support::project::junction;

// The window of the tests in `runner`, which keep it for themselves.
#[path = "../runner/screen.rs"]
#[allow(dead_code, clippy::duplicate_mod)]
mod screen;

/// Long enough for whatever was asked to be under way.
const A_MOMENT: Duration = Duration::from_millis(300);

/// A runner in this program, with nothing of the person's.
struct Near {
  work: Arc<Work>,
  folder: PathBuf,
}

impl Runner for Near {
  fn name(&self) -> &str {
    "Near"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (ours, theirs) = duplex(64 * 1024);
    tokio::spawn(serve_one(way(theirs), self.work.clone()));
    Box::pin(async { Ok(way(ours)) })
  }
}

fn way(stream: DuplexStream) -> Way {
  let (incoming, outgoing) = tokio::io::split(stream);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

/// Runs a test with one. Its folder goes last, when nobody works in it any more.
fn near(test: impl AsyncFnOnce(&Near)) {
  let folder = tempfile::tempdir().unwrap();
  for name in ["data", "ferry-times", "other"] {
    fs::create_dir(folder.path().join(name)).unwrap();
  }
  let means = Means {
    keys: Arc::new(MemoryKeys::default()),
    home: None,
    agents: Arc::new(OfSettings),
    browser: browser::Options {
      program: Some("no-browser-in-this-test".into()),
      ..browser::Options::default()
    },
    engine: Engine::google(),
  };
  let runtime = Runtime::new().unwrap();
  runtime.block_on(async {
    let work = Work::open(&folder.path().join("data"), means).await.unwrap();
    let near = Near {
      work: Arc::new(work),
      folder: folder.path().canonicalize().unwrap(),
    };
    test(&near).await;
    soon(near.work.close()).await;
  });
}

impl Near {
  /// As people write it.
  fn path(&self, name: &str) -> String {
    let path = self.folder.join(name).to_str().unwrap().to_owned();
    path.trim_start_matches(r"\\?\").to_owned()
  }

  /// With an account at a model that follows this script, and a project.
  async fn set_up(&self, script: impl IntoIterator<Item = Say>) -> (Screen, Model, String, String) {
    let model = Model::start(script).await;
    let screen = Screen::following(self).await;
    let account = screen.add_account("Main", &model.url).await;
    let project = screen.add_project(self.path("ferry-times").as_ref()).await;
    assert_eq!(project, self.path("ferry-times"));
    (screen, model, account, project)
  }
}

/// Asks, and goes on.
fn asks(screen: &Screen, ask: Ask) -> AbortOnDropHandle<Result<Reply, Refusal>> {
  let link = screen.link.clone();
  AbortOnDropHandle::new(tokio::spawn(async move { soon(link.ask(ask)).await.unwrap() }))
}

fn remove(project: &str) -> Ask {
  Ask::Change(Change::RemoveProject(project.into()))
}

fn try_again(chat: ChatId, account: &str) -> Ask {
  Ask::TryAgain {
    chat,
    with: with(account),
  }
}

/// A command that prints `ready` and then has no end.
fn waits(background: bool) -> Say {
  let command = "'ready'; while ($true) { Start-Sleep -Milliseconds 50 }";
  let arguments: Value = json!({"command": command, "run_in_background": background});
  Say::call("run_command", arguments)
}

/// How many commands of an open chat are not over.
fn running(screen: &Screen, chat: ChatId) -> usize {
  let tasks = screen.open[&chat].tasks.iter().flatten();
  tasks.filter(|task| !task.state.is_over()).count()
}

#[track_caller]
fn is_of_a_removed_project(refusal: &Refusal, project: &str) {
  is_a_sentence(refusal);
  let said = format!("The project of this chat was removed: `{project}`.");
  assert!(refusal.sentence.starts_with(&said), "{refusal:?}");
}

#[test]
fn room_of_a_removed_project_is_stopped_with_all_that_runs() {
  near(async |near| {
    let script = [
      // The first chat, with a command behind the back of its agent and one that the agent waits for.
      waits(true),
      waits(false),
      // The second one, with a helper.
      Say::call("delegate", json!({"agent": "Scripted", "task": "look"})),
      waits(false),
      // The third one asks, and the last one is in another project.
      Say::call("write_file", json!({"path": "a.txt", "content": "x"})),
      waits(false),
      // Once the project is there again.
      Say::text("Here I am."),
    ];
    let (mut screen, model, account, project) = near.set_up(script).await;
    let other = screen.add_project(near.path("other").as_ref()).await;
    let begins = async |screen: &mut Screen, project: &str, mode| {
      let chat = screen.begin(project, Some(mode)).await;
      screen.open(chat).await;
      screen.say(chat, &account, "go").await;
      chat
    };
    let first = begins(&mut screen, &project, Mode::Autopilot).await;
    screen.until(|screen| running(screen, first) == 2).await;
    let second = begins(&mut screen, &project, Mode::Autopilot).await;
    screen.until(|screen| running(screen, second) == 1).await;
    let third = begins(&mut screen, &project, Mode::Read).await;
    let question = screen.until_asked(third).await;
    let elsewhere = begins(&mut screen, &other, Mode::Autopilot).await;
    screen.until(|screen| running(screen, elsewhere) == 1).await;

    screen.change(Change::RemoveProject(project.clone())).await;
    for chat in [first, second, third] {
      screen.until_ended(chat, 1).await;
      assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);
      screen
        .until(|screen| running(screen, chat) == 0 && screen.commands(chat) == Some(0))
        .await;
    }
    let helped = screen.open[&second]
      .entries
      .iter()
      .filter_map(|entry| match &entry.what {
        What::Helped(Helped {
          what: HelperNews::Ended(ended),
          ..
        }) => Some(ended.clone()),
        _ => None,
      });
    assert_eq!(helped.collect::<Vec<_>>(), [Ended::Stopped]);
    let asked = &screen.open[&third];
    assert!(asked.asked().is_empty());
    let withdrawn = What::Withdrawn { question };
    assert!(asked.entries.iter().any(|entry| entry.what == withdrawn), "{asked:?}");
    // The others do not notice.
    assert_eq!((running(&screen, elsewhere), near.work.works()), (1, true));
    assert_eq!(screen.open[&elsewhere].ends(), []);

    // They stay as they are, and nothing begins in them.
    let never = screen.open.clone();
    for chat in [first, second, third] {
      for ask in [say(chat, &account, "go on"), try_again(chat, &account)] {
        is_of_a_removed_project(&screen.refused(ask).await, &project);
      }
      assert_eq!(
        (&*screen.shown(chat).chat.title, &screen.shown(chat).chat.project),
        ("go", &project)
      );
    }
    let printed = Ask::Output {
      chat: first,
      task: 1,
      from: 0,
    };
    let Ok(Reply::Output(Some(_))) = screen.ask(printed).await else {
      panic!("what its command has printed is gone")
    };
    screen
      .done(Ask::Mode {
        chat: third,
        mode: Mode::Write,
      })
      .await;

    assert_eq!(screen.add_project(project.to_uppercase().as_ref()).await, project);
    let words = model.asked().len();
    screen.say(third, &account, "And now?").await;
    screen.until_ended(third, 2).await;
    assert_eq!(screen.open[&third].ends(), [Ended::Stopped, Ended::Done]);
    assert_eq!(screen.open[&third].text(), "Here I am.");
    let [asked] = &model.asked()[words..] else {
      panic!("somebody else asked the model as well")
    };
    let asked = asked.body["messages"].to_string();
    assert!(asked.contains("a.txt") && asked.contains("And now?"), "{asked}");
    for chat in [first, second] {
      assert_eq!(screen.open[&chat].entries, never[&chat].entries);
    }
    assert!(!Path::new(&near.path("ferry-times/a.txt")).exists());
  });
}

/// Nobody else can open the log, so the room of this chat is not ready before this is dropped.
fn hold_log(near: &Near, chat: ChatId) -> fs::File {
  let log = near.path(&format!(r"data\calls\{chat}.jsonl"));
  let mut open = OpenOptions::new();
  open.write(true).create(true).truncate(false).share_mode(0);
  open.open(log).unwrap()
}

#[test]
fn room_that_is_only_about_to_begin_is_stopped_with_its_project() {
  near(async |near| {
    let (mut screen, _model, account, project) = near.set_up([waits(false)]).await;
    let other = Screen::following(near).await;
    let (chat, empty) = (screen.begin(&project, None).await, screen.begin(&project, None).await);
    screen.open(chat).await;
    let log = hold_log(near, chat);
    let said = asks(&screen, say(chat, &account, "go"));
    sleep(A_MOMENT).await;
    let removed = asks(&other, remove(&project));
    sleep(A_MOMENT).await;
    assert!(!said.is_finished() && !removed.is_finished(), "it may still begin");
    // Whoever comes now is too late, in any chat of the project.
    let late = asks(&screen, say(chat, &account, "go on"));
    is_of_a_removed_project(&other.refused(say(empty, &account, "go")).await, &project);
    assert!(!removed.is_finished());

    drop(log);
    assert_eq!(removed.await.unwrap(), Ok(Reply::Changed(None)));
    assert!(!near.work.works());
    assert_eq!(said.await.unwrap(), Ok(Reply::Done));
    is_of_a_removed_project(&late.await.unwrap().unwrap_err(), &project);
    screen.until_ended(chat, 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);

    // There is nothing to remove any more, and that is said as before.
    let refusal = other.refused(remove(&project)).await;
    is_a_sentence(&refusal);
    assert!(refusal.sentence.starts_with("There is no project"), "{refusal:?}");
  });
}

/// Without waiting for a reply, as fast as it can be asked.
#[test]
fn room_never_begins_between_the_stop_and_the_end_of_its_project() {
  const ROUNDS: usize = 100;
  near(async |near| {
    let never = CancellationToken::new();
    let script = (0..ROUNDS).map(|_| Say::after(&never, Say::text("Too late.")));
    let (mut screen, _model, account, project) = near.set_up(script).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let mut turns = 0;
    for round in 0..ROUNDS {
      let begins = match round % 4 {
        0 | 1 => say(chat, &account, "go"),
        _ if turns == 0 => say(chat, &account, "go"),
        _ => try_again(chat, &account),
      };
      let (said, removed) = if round % 2 == 0 {
        tokio::join!(screen.ask(begins), screen.ask(remove(&project)))
      } else {
        let (removed, said) = tokio::join!(screen.ask(remove(&project)), screen.ask(begins));
        assert!(said.is_err(), "it was asked later");
        (said, removed)
      };
      assert_eq!(removed, Ok(Reply::Changed(None)));
      assert!(!near.work.works(), "{round}");
      match said {
        Ok(_) => {
          turns += 1;
          screen.until_ended(chat, turns).await;
        }
        Err(refusal) => is_of_a_removed_project(&refusal, &project),
      }
      screen.add_project(project.as_ref()).await;
    }
    assert_eq!(screen.open[&chat].ends(), vec![Ended::Stopped; turns]);
  });
}

/// The person's own folder is only looked at.
#[test]
fn room_of_a_new_project_knows_how_much_is_in_its_folder() {
  near(async |near| {
    let (mut screen, _model, _, project) = near.set_up([]).await;
    let folder = async |screen: &Screen, path: &str| match screen.ask(Ask::Folder(path.into())).await {
      Ok(Reply::Folder(Folder { path, kind })) => (path, kind),
      other => panic!("{path}: {other:?}"),
    };
    junction(near.path("link").as_ref(), project.as_ref());
    for spelled in [
      project.clone(),
      project.to_uppercase(),
      project.to_lowercase().replace('\\', "/"),
      format!(r"{project}\"),
      format!(r"{project}\..\ferry-times"),
      format!(r"\\?\{project}"),
      near.path("link"),
      near.path(r"LINK\..\link"),
    ] {
      let expected = (project.clone(), FolderKind::Ordinary);
      assert_eq!(folder(&screen, &spelled).await, expected, "{spelled}");
    }

    let home = env::home_dir().unwrap().canonicalize().unwrap();
    let home = home.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
    let drive = &home[..3];
    let above = Path::new(&home).parent().unwrap().to_str().unwrap();
    let mut all = vec![
      (home.clone(), home.clone(), FolderKind::Home),
      (format!(r"\\?\{}", home.to_lowercase()), home.clone(), FolderKind::Home),
      (above.replace('\\', "/"), above.into(), FolderKind::Home),
      (drive.into(), drive.into(), FolderKind::Drive),
      (drive.to_lowercase(), drive.into(), FolderKind::Drive),
    ];
    let share = format!(r"\\localhost\{}$", &drive[..1]);
    match fs::metadata(&share) {
      Ok(_) => {
        let there = format!(r"{share}\{}", &home[3..]);
        all.push((
          there.to_uppercase().replace("LOCALHOST", "localhost"),
          there,
          FolderKind::Home,
        ));
        all.push((format!(r"{share}\"), share, FolderKind::Drive));
      }
      Err(_) => eprintln!("skipped: this account may not look at {share}"),
    }
    for (spelled, path, kind) in all {
      assert_eq!(folder(&screen, &spelled).await, (path, kind), "{spelled}");
    }

    let gone = near.path("gone");
    for none in [&*gone, "ferry-times", "", &near.path(r"data\simpleharness.db")] {
      let refusal = screen.refused(Ask::Folder(none.into())).await;
      is_a_sentence(&refusal);
      assert!(
        refusal.sentence.starts_with("There is no folder"),
        "{none}: {refusal:?}"
      );
    }

    // Whoever was only asked has changed nothing.
    let folders = |screen: &Screen| {
      let projects = &screen.settings.as_ref().unwrap().projects;
      projects
        .iter()
        .map(|project| project.folder.clone())
        .collect::<Vec<_>>()
    };
    let own = screen.add_project(home.as_ref()).await;
    screen.until(|screen| folders(screen).len() > 1).await;
    assert_eq!(folders(&screen), [&*project, &home]);
    for (project, mode) in [(own, Mode::Read), (project, Mode::Write)] {
      let chat = screen.begin(&project, None).await;
      screen.until(|screen| screen.now(chat).is_some()).await;
      assert_eq!(screen.shown(chat).chat.mode, mode, "{project}");
    }
  });
}
