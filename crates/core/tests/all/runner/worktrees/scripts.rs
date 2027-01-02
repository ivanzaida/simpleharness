use simpleharness_link::approval::Special;
use simpleharness_link::commands::Whose;
use simpleharness_link::later::{First, When};
use simpleharness_link::scripts::{InFolder, ScriptAnswer, ToRun, Want};
use simpleharness_link::turn::Image;

use super::*;
use crate::support::files::junction;
use crate::support::files::native;
use crate::support::program::here;
use crate::support::repository::write;

const TIDY: &str = ".simpleharness/commands/tidy.js";
const LIB: &str = ".simpleharness/commands/lib/a.js";
const SHOWS_ONE: &str = "import { show } from 'app';\nexport default () => show('one');";
const SHOWS_LIB: &str = "import { show } from 'app';\nimport { a } from './lib/a.js';\nexport default () => show(a);";
const NOTES: (&str, &str) = (".claude/skills/notes/SKILL.md", "Write the notes.");

impl Set {
  async fn in_a_folder_of_the_repository(
    near: &Near,
    files: &[(&str, &str)],
    script: impl IntoIterator<Item = Say>,
  ) -> Self {
    git(&near.folder, &["init", "--quiet", "--initial-branch=main"]);
    commit(&super::super::project(&near.folder), files);
    let (one, model, account, project) = near.set_up(script).await;
    Self {
      one,
      _model: model,
      account,
      folder: project.clone().into(),
      project,
    }
  }

  async fn runs(&self, chat: ChatId, text: &str) {
    let set = (chat, self.account.clone(), self.project.clone());
    starts(&self.one, &set, text).await;
  }

  async fn runs_unasked(&mut self, chat: ChatId, text: &str) -> String {
    let before = ends(&self.one, chat).len();
    self.runs(chat, text).await;
    until_ended(&mut self.one, chat, before + 1).await;
    assert_eq!(ends(&self.one, chat).pop(), Some(ScriptEnded::Done));
    shown(&self.one, chat).pop().unwrap()
  }

  async fn answers_to_run(&mut self, chat: ChatId, allows: Allows) -> ToRun {
    let (_, asked) = answers(&mut self.one, chat, Answer::ToRun(allows)).await;
    match asked {
      Question::ToRun(to_run) => to_run,
      other => panic!("{other:?}"),
    }
  }

  async fn is_asked_and_runs(&mut self, chat: ChatId, text: &str, allows: Allows) -> ToRun {
    let before = ends(&self.one, chat).len();
    self.runs(chat, text).await;
    let to_run = self.answers_to_run(chat, allows).await;
    until_ended(&mut self.one, chat, before + 1).await;
    assert_eq!(ends(&self.one, chat).pop(), Some(ScriptEnded::Done));
    to_run
  }

  async fn is_asked(&mut self, chat: ChatId, need: Need, decision: Decision) {
    let (who, asked) = answers(&mut self.one, chat, Answer::Decision(decision)).await;
    let Question::Approval(approval) = asked else {
      panic!("{asked:?}")
    };
    assert!(who.script.is_some() && approval.offers.is_empty(), "{approval:?}");
    assert_eq!(approval.needs, [need]);
  }

  async fn beside(&mut self) -> ChatId {
    let chat = self.one.begin(&self.project, Some(Mode::Write)).await;
    self.one.open(chat).await;
    chat
  }

  async fn in_settings(&self, folder: &str) -> InFolder {
    let Ok(Reply::Scripts(all)) = self.one.ask(Ask::Scripts(Some(folder.into()))).await else {
      panic!("{folder} is known")
    };
    let [one] = &all.scripts[..] else { panic!("{all:?}") };
    one.clone()
  }

  fn take_back(folder: &str) -> Ask {
    Ask::TakeBackScript {
      project: Some(folder.into()),
      name: "tidy".into(),
    }
  }

  async fn message(&self, name: &str) -> Message {
    let Ok(Reply::Commands(offered)) = self.one.ask(Ask::Commands(self.project.clone())).await else {
      panic!("it is a project")
    };
    let Offered { file, is_script, .. } = offered.into_iter().find(|one| one.name == name).unwrap();
    let name = name.to_owned();
    Message {
      text: format!("/{name}"),
      images: Vec::new(),
      command: Some(match is_script {
        true => Command::Script { name, file },
        false => Command::Skill { name, file },
      }),
      device: None,
    }
  }

  async fn refused(&mut self, chat: ChatId, message: Message, account: &str) -> Refusal {
    let entries = self.one.open[&chat].entries.len();
    let say = Ask::Say {
      thinking_since: None,
      chat,
      message,
      with: with(account),
      place: None,
    };
    let refusal = self.one.refused(say).await;
    is_a_sentence(&refusal);
    assert_eq!(self.one.open[&chat].entries.len(), entries);
    refusal
  }

  async fn nothing_is_made(&mut self, chat: ChatId) {
    self.worktree(chat, Stage::Wanted).await;
    assert!(!self.folder.join(".simpleharness/worktrees").exists());
    assert_eq!(git(&self.folder, &["branch", "--format=%(refname:short)"]), "main");
  }

  async fn does_not_go(&mut self, chat: ChatId, message: Message, account: &str) -> Refusal {
    let plan = Ask::Plan {
      chat,
      message,
      with: with(account),
      when: When {
        first: First::InMinutes(60),
        every: None,
      },
    };
    self.one.done(plan).await;
    if account != self.account {
      self.one.change(Change::RemoveAccount(account.into())).await;
    }
    self.one.until(|one| !one.open[&chat].planned.is_empty()).await;
    let waiting = self.one.open[&chat].planned[0].number;
    self.one.done(Ask::SendNow { chat, waiting }).await;
    let why = |one: &Screen| match one.open[&chat].waiting.as_ref()?.first()?.goes.clone() {
      Goes::NotSent(why) => why,
      _ => None,
    };
    self.one.until(|one| why(one).is_some()).await;
    let refusal = why(&self.one).unwrap();
    is_a_sentence(&refusal);
    assert!(
      super::super::waiting::take_out(&self.one, chat, waiting)
        .await
        .is_some()
    );
    refusal
  }
}

#[test]
fn runner_lets_no_command_into_what_only_an_agent_was_let_into() {
  near(Arc::new(OfSettings), async |near| {
    let project = super::super::project(&near.folder).canonicalize().unwrap();
    let project = project.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
    let script = [
      writes(&native(&format!("{project}/by-the-agent.txt")), "1"),
      Say::text("Done."),
    ];
    let mut set = set(near, script).await;
    let reach = "import { args, project, show } from 'app';
      export const manifest = { api: 1, uses: { project: { read: ['**'], write: ['**'], run: ['PROGRAM OPTION echo'] } } };
      export default async () => {
        const [folder] = args.words;
        const [file, none, keys] = ['a.txt', 'none.txt', '.env'].map((name) => `${folder}/${name}`);
        const codes = [];
        for (const attempt of [
          () => project.read(file), () => project.read(none), () => project.search('one', { in: folder }),
          () => project.search('(', { in: file }), () => project.search('(', { in: none }), () => project.search('one', { in: keys }),
          () => project.write(file, 'one\\n'),
          () => project.edit(file, 'not in it', 'two'), () => project.edit(none, 'one', 'two'), () => project.edit(file, 'one', 'two'),
          () => project.write(file, 'three'), () => project.write(folder, 'three'), () => project.run('PROGRAM', ['OPTION', 'echo', 'a'], { folder }),
        ]) try { await attempt(); codes.push('done'); } catch (error) { codes.push(error.code); }
        show(codes.join(' '));
      };";
    let (program, option) = (here("cmd", "env"), here("/c", "-i"));
    let reach = reach.replace("PROGRAM", program).replace("OPTION", option);
    let peek = "import { project, show } from 'app';
      export const manifest = { api: 1, uses: { project: { read: ['**/*.txt'], write: ['**'] } } };
      export default async () => {
        const told = [];
        for (const path of ['far', 'far/a.txt', 'far/none.txt'])
          for (const pattern of ['.', '('])
            try { told.push((await project.search(pattern, { in: path })).length); } catch (error) { told.push(error.code); }
        show(told.join(' '));
      };";
    let commands =
      [("reach", &*reach), ("peek", peek)].map(|(name, text)| (format!(".simpleharness/commands/{name}.js"), text));
    commit(&set.folder, &commands.each_ref().map(|(file, text)| (&**file, *text)));
    let chat = set.begin(Mode::Write).await;
    set.one.say(chat, &set.account, "Outside").await;
    let question = set.one.until_asked(chat).await;
    let (_, offers) = needs(&set.one, chat, question);
    let offer = offers.iter().position(|offer| matches!(offer, Offer::Folder(_)));
    assert!(offer.is_some());
    let reply = Answer::Decision(Decision::Allow { offer });
    set.one.done(Ask::Answer { chat, question, reply }).await;
    set.one.until_ended(chat, 1).await;
    is_quiet(&mut set.one, chat).await;
    assert!(set.folder.join("by-the-agent.txt").exists());

    let path = |name: &str| set.folder.join(name).to_str().unwrap().to_owned();
    let read = |path: String| Need::Read {
      path,
      outside: true,
      special: None,
    };
    let change = |path: String| Need::Change {
      path,
      outside: true,
      special: None,
    };
    let needs = [
      read(path("a.txt")),
      read(path("none.txt")),
      read(project.clone()),
      // What is wrong with a search is said with a word for what is not there, and that a write changes nothing with none.
      read(path("a.txt")),
      read(path("none.txt")),
      Need::Read {
        path: path(".env"),
        outside: true,
        special: Some(Special::Keys),
      },
      read(path("a.txt")),
      // Whether an edit fails would tell what is in there, letter by letter.
      read(path("a.txt")),
      read(path("none.txt")),
      change(path("a.txt")),
      change(path("a.txt")),
      read(project.clone()),
      Need::Command {
        command: format!("{program} {option} echo a"),
        shell: String::new(),
        folder: project.clone(),
        is_own_folder: false,
        background: false,
        secrets: Vec::new(),
      },
    ];
    let text = format!("/reach \"{project}\"");
    for (mode, decision, codes) in [
      (Mode::Write, Decision::Deny { why: None }, ["denied"; 13]),
      (
        Mode::Autopilot,
        Decision::Allow { offer: None },
        [
          "done",
          "not-found",
          "done",
          "failed",
          "not-found",
          "not-found",
          "done",
          "failed",
          "not-found",
          "done",
          "done",
          "failed",
          "done",
        ],
      ),
    ] {
      set.one.done(Ask::Mode { chat, mode }).await;
      let before = ends(&set.one, chat).len();
      set.runs(chat, &text).await;
      if mode == Mode::Write {
        let to_run = set.answers_to_run(chat, Allows::UntilItChanges).await;
        assert_eq!(to_run.trusted_folders, 0);
      }
      for need in &needs {
        set.is_asked(chat, need.clone(), decision.clone()).await;
      }
      until_ended(&mut set.one, chat, before + 1).await;
      assert_eq!(shown(&set.one, chat).pop().unwrap(), codes.join(" "), "{mode:?}");
    }
    assert_eq!(fs::read_to_string(set.folder.join("a.txt")).unwrap(), "three");

    let made = set.worktree(chat, Stage::Made).await;
    junction(&Path::new(&made.folder).join("far"), &set.folder);
    set.is_asked_and_runs(chat, "/peek", Allows::Once).await;
    assert_eq!(shown(&set.one, chat).pop().unwrap(), "0 failed 0 failed 0 failed");
  });
}

#[test]
fn runner_knows_a_yes_to_a_command_whichever_worktree_of_the_project_is_named() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = Set::in_a_folder_of_the_repository(near, &[(TIDY, SHOWS_ONE)], []).await;
    let chat = set.begin(Mode::Write).await;
    set.is_asked_and_runs(chat, "/tidy", Allows::UntilItChanges).await;
    let made = set.worktree(chat, Stage::Made).await;
    assert!(
      made.folder.ends_with(&native("/worktrees/tidy/ferry-times")),
      "{}",
      made.folder
    );
    let project = set.project.clone();
    for (asked, taken) in [
      (&*made.folder, &*project),
      (&*project, &*made.folder),
      (&*made.folder, &*made.folder),
    ] {
      let there = set.in_settings(asked).await;
      assert_eq!((there.allowed, there.asks_again), (Some(Vec::new()), false), "{asked}");
      assert!(there.file.starts_with(asked), "{}", there.file);
      set.one.done(Set::take_back(taken)).await;
      for folder in [&*project, &*made.folder] {
        assert_eq!(set.in_settings(folder).await.allowed, None, "{folder}");
      }
      set.is_asked_and_runs(chat, "/tidy", Allows::UntilItChanges).await;
    }

    set.remove(made.id).await.unwrap();
    is_a_sentence(&set.one.refused(Set::take_back(&made.folder)).await);
    assert!(set.in_settings(&project).await.allowed.is_some());
    // Another one of the same name is one of the project again.
    let again = set.begin(Mode::Write).await;
    assert_eq!(set.runs_unasked(again, "/tidy").await, "one");
    assert_eq!(set.worktree(again, Stage::Made).await.folder, made.folder);
    set.one.done(Set::take_back(&made.folder)).await;
    assert_eq!(set.in_settings(&project).await.allowed, None);
  });
}

#[test]
fn runner_keeps_a_yes_for_each_version_of_a_command_in_the_branches() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, []).await;
    let lib = |text: &str| format!("export const a = '{text}';");
    commit(&set.folder, &[(TIDY, SHOWS_LIB), (LIB, &lib("one"))]);
    let (chat, beside) = (set.begin(Mode::Write).await, set.beside().await);
    let to_run = set.is_asked_and_runs(chat, "/tidy", Allows::UntilItChanges).await;
    assert_eq!(to_run.since, None);
    let made = set.worktree(chat, Stage::Made).await;
    let (project, there) = (set.project.clone(), PathBuf::from(&made.folder));

    write(&there, &[(LIB, &lib("two"))]);
    assert_eq!(set.runs_unasked(beside, "/tidy").await, "one");
    let to_run = set.is_asked_and_runs(chat, "/tidy", Allows::UntilItChanges).await;
    let since = to_run.since.unwrap();
    assert!(since.new.is_empty() && since.gone.is_empty());
    assert_eq!(set.runs_unasked(beside, "/tidy").await, "one");
    assert_eq!(set.runs_unasked(chat, "/tidy").await, "two");

    let wants_more = SHOWS_LIB.replace(
      "export default",
      "export const manifest = { api: 1, uses: { chat: 'read' } };\nexport default",
    );
    write(&there, &[(TIDY, &wants_more)]);
    let both = async |set: &Set| {
      let all = [set.in_settings(&project).await, set.in_settings(&made.folder).await];
      all.map(|one| (one.allowed, one.asks_again))
    };
    let nothing = Some(Vec::new());
    assert_eq!(both(&set).await, [(nothing.clone(), false), (nothing.clone(), true)]);
    let to_run = set.is_asked_and_runs(chat, "/tidy", Allows::UntilItChanges).await;
    assert_eq!(to_run.since.unwrap().new, [Want::ReadChat]);
    assert_eq!(
      both(&set).await,
      [(nothing, false), (Some(vec![Want::ReadChat]), false)]
    );
    write(&set.folder, &[(LIB, &lib("three"))]);
    assert!(set.in_settings(&project).await.asks_again);
    assert_eq!(set.runs_unasked(chat, "/tidy").await, "two");
    write(&set.folder, &[(LIB, &lib("one"))]);

    for gone in [
      Set::take_back(&project),
      Ask::Change(Change::RemoveProject(project.clone())),
    ] {
      set.one.ask(gone).await.unwrap();
      set.one.change(Change::AddProject(project.clone())).await;
      assert_eq!(both(&set).await, [(None, false), (None, false)]);
      for chat in [chat, beside] {
        set.is_asked_and_runs(chat, "/tidy", Allows::UntilItChanges).await;
      }
      assert!(
        both(&set)
          .await
          .iter()
          .all(|(allowed, asks)| allowed.is_some() && !asks)
      );
    }

    // Its file is only on the branch, and it can be taken back all the same.
    fs::remove_file(set.folder.join(TIDY)).unwrap();
    let gone = set.in_settings(&project).await;
    assert!(
      gone.why_not.is_some() && gone.allowed.is_some() && gone.asks_again,
      "{gone:?}"
    );
  });
}

#[test]
fn runner_asks_in_two_worktrees_at_once_and_takes_both_yeses_back() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, []).await;
    let asks = "import { show, you } from 'app';\nexport default async () => show(await you.ask('Go on?'));";
    commit(&set.folder, &[(TIDY, asks)]);
    let chats = [set.begin(Mode::Write).await, set.begin(Mode::Write).await];
    for chat in chats {
      set.runs(chat, "/tidy").await;
    }
    // Both questions are there, and a yes to one is none to the other.
    for chat in chats {
      set.one.until(|one| one.now(chat) == Some(Now::Waiting)).await;
    }
    set.answers_to_run(chats[0], Allows::UntilItChanges).await;
    set.answers_to_run(chats[1], Allows::UntilItChanges).await;
    let project = set.project.clone();
    // While they run: that goes on, and the next run asks.
    set.one.done(Set::take_back(&project)).await;
    let words = || Answer::OfScript(ScriptAnswer::Words("on".into()));
    for chat in chats {
      answers(&mut set.one, chat, words()).await;
      until_ended(&mut set.one, chat, 1).await;
      assert_eq!(shown(&set.one, chat), ["on"]);
    }
    for chat in chats {
      set.runs(chat, "/tidy").await;
    }
    set.answers_to_run(chats[0], Allows::Once).await;
    // While a question is open: whoever says yes after that says a new one.
    set.one.done(Set::take_back(&project)).await;
    set.answers_to_run(chats[1], Allows::UntilItChanges).await;
    assert!(!set.in_settings(&project).await.asks_again);
    for chat in chats {
      answers(&mut set.one, chat, words()).await;
      until_ended(&mut set.one, chat, 2).await;
    }
  });
}

#[test]
fn runner_makes_no_worktree_for_a_command_that_would_not_be_in_it() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, [Say::text("Noted.")]).await;
    let first = git(&set.folder, &["rev-parse", "HEAD"]);
    let chat = set.begin(Mode::Write).await;
    let account = set.account.clone();
    write(
      &set.folder,
      &[(TIDY, SHOWS_LIB), (LIB, "export const a = 'lib';"), NOTES],
    );
    for name in ["tidy", "notes"] {
      let message = set.message(name).await;
      let refusal = set.refused(chat, message, &account).await;
      assert_eq!(refusal.told.key, "command.not_committed", "{refusal:?}");
      set.nothing_is_made(chat).await;
    }
    let notes = set.message("notes").await;
    let refusal = set.does_not_go(chat, notes.clone(), &account).await;
    assert_eq!(refusal.told.key, "command.not_committed");
    set.nothing_is_made(chat).await;

    git(&set.folder, &["add", TIDY, NOTES.0]);
    git(
      &set.folder,
      &["commit", "--quiet", "--message", "without what it imports"],
    );
    let tidy = set.message("tidy").await;
    let refusal = set.refused(chat, tidy.clone(), &account).await;
    assert_eq!(refusal.told.key, "command.unusable");
    let words = &refusal.told.sentence;
    assert!(words.contains("`lib/a.js` is not committed"), "{words}");
    set.nothing_is_made(chat).await;

    commit(&set.folder, &[]);
    let with_a_picture = Message {
      images: vec![Image {
        media_type: "image/png".into(),
        bytes: [0].as_slice().into(),
      }],
      ..tidy.clone()
    };
    let refusal = set.refused(chat, with_a_picture, &account).await;
    assert_eq!(refusal.told.key, "script.with_pictures");
    let without_its_value = Message {
      text: "/tidy [hidden]".into(),
      ..tidy.clone()
    };
    let refusal = set.refused(chat, without_its_value, &account).await;
    assert_eq!(refusal.told.key, "script.value_missing");
    let refusal = set.refused(chat, tidy.clone(), "nobody").await;
    assert_eq!(refusal.told.key, "account.gone_take_another");
    let model = Model::start([]).await;
    let other_account = another_account(&set.one, "Other", &model).await;
    let refusal = set.does_not_go(chat, notes.clone(), &other_account).await;
    assert_eq!(refusal.told.key, "account.gone_take_another");
    set.nothing_is_made(chat).await;

    // In one from an earlier commit it is not either, committed or not.
    let from_earlier = set.begin_from(Mode::Write, Some(&first)).await;
    for name in ["tidy", "notes"] {
      let message = set.message(name).await;
      let refusal = set.refused(from_earlier, message, &account).await;
      assert_eq!(refusal.told.key, "command.not_in_commit");
      assert!(refusal.told.sentence.contains(&first[..7]), "{refusal:?}");
    }
    set.nothing_is_made(from_earlier).await;

    // What the project has changed since is not in it either, so that is not looked at.
    let changed = SHOWS_LIB.replace("./lib/a.js", "./lib/new.js");
    write(
      &set.folder,
      &[
        (TIDY, &changed),
        (".simpleharness/commands/lib/new.js", "export const a = 2;"),
      ],
    );
    set.is_asked_and_runs(chat, "/tidy", Allows::Once).await;
    assert_eq!(shown(&set.one, chat), ["lib"]);
    let say = Ask::Say {
      thinking_since: None,
      chat,
      message: notes,
      with: with(&account),
      place: None,
    };
    set.one.done(say).await;
    set.one.until_ended(chat, 1).await;
    assert_eq!(set.one.open[&chat].ends(), [Ended::Done]);
  });
}

#[test]
fn runner_names_no_worktree_after_a_part_of_a_secret_behind_a_command() {
  const CREDENTIAL: &str = "0123 abcd 4567";
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, []).await;
    commit(&set.folder, &[(TIDY, SHOWS_ONE)]);
    let secret = NewSecret {
      name: "ALL".into(),
      value: Typed::new(CREDENTIAL),
      purpose: String::new(),
      project: None,
    };
    set.one.change(Change::AddSecret(secret)).await;
    let chat = set.begin(Mode::Write).await;
    // The title of the chat is cut in the middle of it, and the name has only ASCII.
    let text = format!("/tidy {} {CREDENTIAL}", "я".repeat(40));
    set.is_asked_and_runs(chat, &text, Allows::Once).await;
    assert_eq!(set.worktree(chat, Stage::Made).await.branch, "tidy-hidden");
  });
}

#[test]
fn runner_says_to_a_command_that_the_worktree_is_gone() {
  near(Arc::new(OfSettings), async |near| {
    let mut set = set(near, []).await;
    let waits = "import { you } from 'app';\nexport default () => you.ask('Go on?');";
    commit(
      &set.folder,
      &[(TIDY, SHOWS_ONE), (".simpleharness/commands/waits.js", waits), NOTES],
    );
    let chat = set.begin(Mode::Write).await;
    set.is_asked_and_runs(chat, "/tidy", Allows::UntilItChanges).await;
    let made = set.worktree(chat, Stage::Made).await;
    set.runs(chat, "/waits").await;
    set.answers_to_run(chat, Allows::Once).await;
    set.runs(chat, "/tidy").await;

    fs::remove_dir_all(&made.folder).unwrap();
    answers(&mut set.one, chat, Answer::Dropped).await;
    until_ended(&mut set.one, chat, 3).await;
    let [.., ScriptEnded::Unusable(why)] = &ends(&set.one, chat)[..] else {
      panic!("{:?}", ends(&set.one, chat))
    };
    assert_eq!(why.key, "worktree.folder_gone");
    let account = set.account.clone();
    for name in ["tidy", "notes"] {
      let message = set.message(name).await;
      let refusal = set.refused(chat, message, &account).await;
      assert_eq!(refusal.told.key, "worktree.folder_gone", "{refusal:?}");
      assert!(refusal.told.sentence.contains("Restore it"));
    }
    let later = Ask::Plan {
      chat,
      message: set.message("notes").await,
      with: with(&account),
      when: When {
        first: First::InMinutes(60),
        every: None,
      },
    };
    assert_eq!(set.one.refused(later.clone()).await.told.key, "worktree.folder_gone");
    set.one.done(Ask::RestoreWorktree(made.id)).await;
    set.worktree(chat, Stage::Made).await;
    set.one.done(later).await;
    assert_eq!(set.runs_unasked(chat, "/tidy").await, "one");
  });
}

#[test]
fn runner_finds_a_command_of_ones_own_in_a_user_folder_that_is_the_repository_around_the_project() {
  let folder = tempfile::tempdir().unwrap();
  let means = Means {
    home: Some(folder.path().into()),
    ..means(Arc::new(OfSettings))
  };
  near_in(folder.path(), means, async |near| {
    let skill = ".claude/skills/own/SKILL.md";
    let mine = [
      (".simpleharness/commands/mine.js", SHOWS_ONE),
      (skill, "Do it with care."),
    ];
    write(&near.folder, &mine);
    let script = [Say::text("Done."), Say::text("Done.")];
    let mut set = Set::in_a_folder_of_the_repository(near, &[("a.txt", "one\n")], script).await;
    for is_committed in [false, true] {
      if is_committed {
        git(&near.folder, &["add", ".simpleharness/commands", ".claude"]);
        git(&near.folder, &["commit", "--quiet", "--message", "mine"]);
        write(&near.folder, &[(skill, "Do it at once.")]);
      }
      let chat = set.begin(Mode::Write).await;
      let to_run = set.is_asked_and_runs(chat, "/mine", Allows::Once).await;
      let own = near.folder.canonicalize().unwrap().join(native(mine[0].0));
      assert_eq!(to_run.file, own.to_str().unwrap().trim_start_matches(r"\\?\"));
      let begun = set.one.open[&chat].entries.iter().find_map(|entry| match &entry.what {
        What::Runs { whose, .. } => Some(whose.clone()),
        _ => None,
      });
      assert_eq!(begun, Some(Whose::Person));

      let skill = set.begin(Mode::Write).await;
      let say = Ask::Say {
        thinking_since: None,
        chat: skill,
        message: set.message("own").await,
        with: with(&set.account),
        place: None,
      };
      set.one.done(say).await;
      set.one.until_ended(skill, 1).await;
      let told = serde_json::to_string(&set._model.asked().last().unwrap().body).unwrap();
      let (now, before) = ("Do it at once.", "Do it with care.");
      assert_eq!(
        (told.contains(now), told.contains(before)),
        (is_committed, !is_committed),
        "{told}"
      );
    }
  });
}
