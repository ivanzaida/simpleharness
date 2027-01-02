use std::env;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::future::BoxFuture;
use rusqlite::Connection;
use serde_json::json;
use simpleharness_core::agent::{Agent, Browser};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, What};
use simpleharness_link::folders::{Folders, Inside, Subfolder};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::Change;
use simpleharness_link::turn::Ended;
use tokio::sync::watch;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::ends::{A_MOMENT, ends_of_helpers, running};
use super::near::{asks, near, until};
use super::screen::{Screen, is_a_sentence, say, with};
use super::{waits_for, writes};
use crate::support::files::{junction, native};
use crate::support::model::Say;

#[derive(Default)]
struct HeldAgents {
  held: watch::Sender<bool>,
  is_wanted: AtomicBool,
}

impl HeldAgents {
  fn hold(&self) {
    self.is_wanted.store(false, Ordering::SeqCst);
    self.held.send_replace(true);
  }

  fn let_go(&self) {
    self.held.send_replace(false);
  }

  async fn is_wanted(&self) {
    until(|| self.is_wanted.load(Ordering::SeqCst)).await;
  }
}

impl Agents for HeldAgents {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    Box::pin(async move {
      self.is_wanted.store(true, Ordering::SeqCst);
      let _ = self.held.subscribe().wait_for(|held| !held).await;
      OfSettings.agent(settings, account, browser).await
    })
  }
}

fn remove(project: &str) -> Ask {
  Ask::Change(Change::RemoveProject(project.into()))
}

fn add(project: &str) -> Ask {
  Ask::Change(Change::AddProject(project.into()))
}

fn try_again(chat: ChatId, account: &str) -> Ask {
  Ask::TryAgain {
    chat,
    with: with(account),
  }
}

#[track_caller]
fn is_of_a_removed_project(refusal: &Refusal, project: &str) {
  is_a_sentence(refusal);
  let said = format!("The project of this chat was removed: `{project}`.");
  assert!(refusal.told.sentence.starts_with(&said), "{refusal:?}");
}

#[test]
fn runner_stops_all_that_runs_in_a_removed_project() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      // The first chat, with a command behind the back of its agent and one that the agent waits for. That one leaves the folder
      // to the others.
      waits_for("never", true),
      waits_for("never", true),
      Say::call("task_output", json!({"task": 2, "wait_for": "end", "timeout": 600_000})),
      // The second one, with a helper.
      Say::call("delegate", json!({"agent": "Scripted", "task": "look"})),
      waits_for("never", false),
      // The third one asks, and the last one is in another project.
      writes("a.txt", "x"),
      waits_for("never", false),
      // Once the project is there again.
      Say::text("Here I am."),
    ];
    let (mut screen, model, account, project) = near.set_up(script).await;
    let other = near.folder.join("other");
    fs::create_dir(&other).unwrap();
    let other = screen.add_project(&other).await;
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
    assert_eq!(ends_of_helpers(&screen.open[&second]), [Ended::Stopped]);
    let asked = &screen.open[&third];
    assert!(asked.asked().is_empty());
    let withdrawn = What::Withdrawn { question };
    assert!(asked.entries.iter().any(|entry| entry.what == withdrawn), "{asked:?}");
    assert_eq!((running(&screen, elsewhere), near.work.works()), (1, true));
    assert_eq!(screen.open[&elsewhere].ends(), []);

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
      begun: None,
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
    assert!(!Path::new(&project).join("a.txt").exists());
  });
}

#[test]
fn runner_stops_with_a_project_what_is_only_about_to_begin() {
  let agents = Arc::new(HeldAgents::default());
  near(agents.clone(), async |near| {
    let (mut screen, _model, account, project) = near.set_up([waits_for("never", false)]).await;
    let mut other = Screen::following(near).await;
    let (chat, empty) = (screen.begin(&project, None).await, screen.begin(&project, None).await);
    screen.open(chat).await;
    agents.hold();
    let said = asks(&screen, say(chat, &account, "go"));
    agents.is_wanted().await;
    let removed = asks(&other, remove(&project));
    other
      .until(|other| other.settings.as_ref().unwrap().projects.is_empty())
      .await;
    let late = asks(&screen, say(chat, &account, "go on"));
    is_of_a_removed_project(&other.refused(say(empty, &account, "go")).await, &project);
    sleep(A_MOMENT).await;
    assert!(said.waits() && removed.waits(), "it may still begin");

    agents.let_go();
    assert_eq!(removed.reply().await, Ok(Reply::Changed(None)));
    assert!(!near.work.works());
    assert_eq!(said.reply().await, Ok(Reply::Done));
    is_of_a_removed_project(&late.reply().await.unwrap_err(), &project);
    screen.until_ended(chat, 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);

    let refusal = other.refused(remove(&project)).await;
    is_a_sentence(&refusal);
    assert!(refusal.told.sentence.starts_with("There is no project"), "{refusal:?}");
  });
}

#[test]
fn runner_lets_nothing_go_on_in_a_removed_project() {
  const ROUNDS: usize = 100;
  near(Arc::new(OfSettings), async |near| {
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

#[test]
fn runner_keeps_a_project_that_is_added_again_while_its_chats_are_stopped() {
  let agents = Arc::new(HeldAgents::default());
  near(agents.clone(), async |near| {
    let script = [
      waits_for("never", true),
      Say::text("It runs."),
      // Whether the one that is stopped comes as far as to the model is a matter of time, so both get the same.
      waits_for("never", false),
      waits_for("never", false),
    ];
    let (mut screen, _model, account, project) = near.set_up(script).await;
    let other = Screen::following(near).await;
    let beside = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(beside).await;
    screen.say(beside, &account, "start it").await;
    screen.until_ended(beside, 1).await;
    screen.until(|screen| running(screen, beside) == 1).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    agents.hold();
    let said = asks(&screen, say(chat, &account, "go"));
    agents.is_wanted().await;
    let removed = asks(&screen, remove(&project));
    // All chats of a project are stopped at the same time.
    screen.until(|screen| running(screen, beside) == 0).await;
    assert_eq!(
      other.ask(add(&project)).await,
      Ok(Reply::Changed(Some(project.clone())))
    );
    let again = asks(&other, say(chat, &account, "go on"));
    sleep(A_MOMENT).await;
    assert!(removed.waits() && again.waits(), "the first one may still begin");
    agents.let_go();
    assert_eq!(removed.reply().await, Ok(Reply::Changed(None)));
    for asked in [said, again] {
      assert_eq!(asked.reply().await, Ok(Reply::Done));
    }
    screen.until(|screen| running(screen, chat) == 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);

    // One window does not even wait for the reply. What it asks counts in the order in which it asks.
    for _ in 0..20 {
      let (removed, added) = tokio::join!(screen.ask(remove(&project)), screen.ask(add(&project)));
      assert_eq!(
        (removed, added),
        (Ok(Reply::Changed(None)), Ok(Reply::Changed(Some(project.clone()))))
      );
      screen.begin(&project, None).await;
    }
  });
}

#[test]
fn runner_stops_nothing_in_a_project_that_cannot_be_removed() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, _model, account, project) = near.set_up([waits_for("never", false)]).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "go").await;
    screen.until(|screen| running(screen, chat) == 1).await;

    let database = Connection::open(near.data().join("simpleharness.db")).unwrap();
    let full = "CREATE TRIGGER full BEFORE DELETE ON setting BEGIN SELECT RAISE(ABORT, 'the disk is full'); END";
    database.execute_batch(full).unwrap();
    let refusal = screen.refused(remove(&project)).await;
    is_a_sentence(&refusal);
    assert!(refusal.told.sentence.contains("the disk is full"), "{refusal:?}");
    assert_eq!((running(&screen, chat), near.work.works()), (1, true));
    assert_eq!(screen.open[&chat].ends(), []);

    database.execute_batch("DROP TRIGGER full").unwrap();
    assert_eq!(screen.ask(remove(&project)).await, Ok(Reply::Changed(None)));
    screen.until_ended(chat, 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);
  });
}

#[test]
fn runner_stops_a_removed_project_whose_chats_cannot_be_read() {
  near(Arc::new(OfSettings), async |near| {
    let script = [waits_for("never", true), waits_for("never", false)];
    let (mut screen, _model, account, project) = near.set_up(script).await;
    let unreadable = screen.begin(&project, None).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "go").await;
    screen.until(|screen| running(screen, chat) == 2).await;

    let database = Connection::open(near.data().join("simpleharness.db")).unwrap();
    let spoil = format!(
      "CREATE TRIGGER spoil AFTER DELETE ON setting
       BEGIN UPDATE chats SET title = CAST(x'ff' AS TEXT) WHERE id = {unreadable}; END"
    );
    database.execute_batch(&spoil).unwrap();
    assert_eq!(screen.ask(remove(&project)).await, Ok(Reply::Changed(None)));
    assert!(!near.work.works());
    screen.until_ended(chat, 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);
    screen.until(|screen| running(screen, chat) == 0).await;
    is_of_a_removed_project(&screen.refused(say(chat, &account, "go on")).await, &project);

    let unread = screen.refused(Ask::Surroundings(project)).await;
    assert!(unread.told.sentence.contains("database cannot be used"), "{unread:?}");
  });
}

#[test]
fn runner_knows_how_much_is_in_a_folder() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, _model, _, project) = near.set_up([]).await;
    let folder = async |screen: &Screen, path: &str| match screen.ask(Ask::Folder(path.into())).await {
      Ok(Reply::Folder(Folder { path, kind })) => (path, kind),
      other => panic!("{path}: {other:?}"),
    };
    let beside = Path::new(&project).parent().unwrap();
    let path = |name: &str| beside.join(name).to_str().unwrap().to_owned();
    junction(path("link").as_ref(), project.as_ref());
    for spelled in [
      project.clone(),
      project.to_uppercase(),
      project.to_lowercase().replace('\\', "/"),
      native(&format!("{project}/")),
      native(&format!("{project}/../ferry-times")),
      #[cfg(windows)]
      format!(r"\\?\{project}"),
      path("link"),
      #[cfg(windows)]
      path(r"LINK\..\link"),
    ] {
      let expected = (project.clone(), FolderKind::Ordinary);
      assert_eq!(folder(&screen, &spelled).await, expected, "{spelled}");
    }

    let home = env::home_dir().unwrap().canonicalize().unwrap();
    let home = home.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
    let drive = &home[..if cfg!(windows) { 3 } else { 1 }];
    let above = Path::new(&home).parent().unwrap().to_str().unwrap();
    #[cfg_attr(not(windows), expect(unused_mut, reason = "only Windows has shares of its disks"))]
    let mut all = vec![
      (home.clone(), home.clone(), FolderKind::Home),
      #[cfg(windows)]
      (format!(r"\\?\{}", home.to_lowercase()), home.clone(), FolderKind::Home),
      (above.replace('\\', "/"), above.into(), FolderKind::AroundHome),
      (drive.into(), drive.into(), FolderKind::Drive),
      (drive.to_lowercase(), drive.into(), FolderKind::Drive),
    ];
    #[cfg(windows)]
    {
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
    }
    for (spelled, path, kind) in all {
      assert_eq!(folder(&screen, &spelled).await, (path, kind), "{spelled}");
    }

    let gone = path("gone");
    for none in [&*gone, "ferry-times", "", &path("data/simpleharness.db")] {
      let refusal = screen.refused(Ask::Folder(none.into())).await;
      is_a_sentence(&refusal);
      assert!(
        refusal.told.sentence.starts_with("There is no folder"),
        "{none}: {refusal:?}"
      );
    }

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
    for (project, mode) in [(own, Mode::Read), (project, Mode::Autopilot)] {
      let chat = screen.begin(&project, None).await;
      screen.until(|screen| screen.now(chat).is_some()).await;
      assert_eq!(screen.shown(chat).chat.mode, mode, "{project}");
    }
  });
}

#[test]
fn runner_tells_which_folders_its_computer_has() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, _model, _, project) = near.set_up([]).await;
    let look = async |screen: &Screen, path: Option<&str>| match screen.ask(Ask::Folders(path.map(str::to_owned))).await
    {
      Ok(Reply::Folders(folders)) => *folders,
      other => panic!("{path:?}: {other:?}"),
    };
    let beside = Path::new(&project).parent().unwrap().join("beside");
    for name in ["Zebra/.git", "apples", ".hidden"] {
      fs::create_dir_all(beside.join(name)).unwrap();
    }
    fs::write(beside.join("notes.txt"), "").unwrap();
    junction(&beside.join("link"), project.as_ref());
    symlink_to_nothing(&beside.join("lost"));
    let whole = beside.to_str().unwrap();
    let added = beside.join("apples").to_str().unwrap().to_owned();
    screen.add_project(added.as_ref()).await;
    screen
      .until(|screen| screen.settings.as_ref().is_some_and(|all| all.projects.len() > 1))
      .await;

    // It begins beside the project that was chosen last.
    let begins = look(&screen, None).await;
    assert_eq!(begins, look(&screen, Some(&native(&format!("{whole}/Zebra/..")))).await);
    let Folders {
      path,
      above,
      places,
      inside,
    } = begins;
    assert_eq!(path, whole);
    assert_eq!(above.as_deref(), beside.parent().unwrap().to_str());
    assert!(places.home.is_some() && places.own.len() == 2 && !places.drives.is_empty());
    let folder = |name: &str| Subfolder {
      name: name.to_owned(),
      ..Subfolder::default()
    };
    let hidden = cfg!(windows).then(|| folder(".hidden"));
    let apples = Subfolder {
      is_project: true,
      ..folder("apples")
    };
    let link = Subfolder {
      is_link: true,
      ..folder("link")
    };
    let zebra = Subfolder {
      has_git: true,
      ..folder("Zebra")
    };
    let all = hidden.into_iter().chain([apples, link, zebra]).collect();
    assert_eq!(inside, Inside::Folders { all, left_out: 0 });
    let through = look(&screen, beside.join("link").to_str()).await;
    assert_eq!(through.path, project);

    for none in [
      "ferry-times",
      &native(&format!("{whole}/gone")),
      &native(&format!("{whole}/notes.txt")),
    ] {
      let Inside::NotOpened(why) = look(&screen, Some(none)).await.inside else {
        panic!("{none} is opened");
      };
      assert!(why.sentence.starts_with("There is no folder"), "{none}: {why:?}");
    }

    let make = |name: &str| Ask::NewFolder {
      within: whole.to_owned(),
      name: name.to_owned(),
    };
    for (name, says) in [
      ("", "folder"),
      ("..", "folder"),
      ("a/b", "folder"),
      ("apples", "already"),
      #[cfg(windows)]
      ("nul", "Windows does not allow"),
      #[cfg(windows)]
      ("what?", "Windows does not allow"),
    ] {
      let refusal = screen.refused(make(name)).await;
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.contains(says), "{name}: {refusal:?}");
    }
    let new = beside.join("tide alerts");
    let made = Folder {
      path: new.to_str().unwrap().to_owned(),
      kind: FolderKind::Ordinary,
    };
    assert_eq!(screen.ask(make(" tide alerts ")).await, Ok(Reply::Folder(made)));
    assert!(new.is_dir());
  });
}

fn symlink_to_nothing(link: &Path) {
  #[cfg(unix)]
  std::os::unix::fs::symlink("gone", link).unwrap();
  #[cfg(windows)]
  let _ = link;
}
