use std::collections::HashSet;
use std::path::Path;

use simpleharness_core::conversation::{ChatError, Reach};
use simpleharness_core::tools::path::OwnData;
use simpleharness_link::changes::{Returning, Returns, Stays};
use simpleharness_link::messages::Until;

use super::*;
use crate::support::files::{self, junction};

fn told(files: &[Returning]) -> Vec<String> {
  let lines = |lines: &Option<Lines>| match lines {
    Some(Lines { added, removed }) => format!(" +{added} -{removed}"),
    None => " ?".into(),
  };
  let told = files.iter().map(|file| {
    let what = match &file.what {
      Returns::AsItWas(counted) => lines(counted),
      Returns::To { path, lines: counted } => format!(" to {path}{}", lines(counted)),
      Returns::IsDeleted => " goes".into(),
      Returns::ComesBack => " comes".into(),
      Returns::Stays(why) => format!(" stays: {why:?}"),
    };
    format!("{}{what}", file.path)
  });
  told.collect()
}

impl Runner {
  fn reach(&self) -> Reach {
    self.reach_with(&[])
  }

  fn reach_with(&self, trusted: &[&Path]) -> Reach {
    Reach {
      project: self.path(""),
      trusted: trusted.iter().map(PathBuf::from).collect(),
      data: OwnData::new(self.folder.path().join("data"), Vec::new()),
    }
  }

  fn has(&self, files: &[(&str, &str)]) {
    for (path, text) in files {
      let path = self.path(path);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, text).unwrap();
    }
  }

  fn folders(&self) -> Vec<String> {
    let mut folders = Vec::new();
    let mut open = vec![self.path("")];
    while let Some(folder) = open.pop() {
      let entries = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
      for path in entries.filter(|path| path.is_dir()) {
        let shown = path.strip_prefix(self.path("")).unwrap().to_string_lossy();
        folders.push(shown.replace('\\', "/"));
        open.push(path);
      }
    }
    folders.sort();
    folders
  }

  fn turn_texts(&self) -> Vec<String> {
    let look = self.look();
    let mut find = look.prepare("SELECT text FROM chat_turn_texts ORDER BY text").unwrap();
    let texts = find.query_map([], |row| row.get(0)).unwrap();
    texts.map(Result::unwrap).collect()
  }
}

struct WentBack {
  text: String,
  stay_after_all: Vec<String>,
}

impl Room {
  /// What is changed after this counts as changed in this turn, for a helper can go on after the end of it.
  async fn message(&self) -> u64 {
    let newest = self.chat.newest();
    self.begins(async |_, _| {}).await;
    let mut watch = self.chat.watch(newest);
    let mut said = None;
    loop {
      let (Next::Entries(entries) | Next::Waiting { entries, .. }) = in_time(watch.next()).await.unwrap() else {
        panic!("something was lost");
      };
      for entry in entries {
        match entry.what {
          What::Said(_) => said = Some(entry.number),
          What::Ended(_) => return said.unwrap(),
          _ => {}
        }
      }
    }
  }

  async fn would(&self, before: u64, reach: Reach) -> Vec<Returning> {
    in_time(self.chat.files_of_going_back(before, Some(reach)))
      .await
      .unwrap()
  }

  async fn goes_back_with(&self, before: u64, files: &[Returning], reach: Reach) -> Result<WentBack, ChatError> {
    let files: HashSet<_> = files.iter().map(|file| file.path.clone()).collect();
    let went_back = self.chat.go_back(before, files, Some(reach), |_| ());
    let (message, stay_after_all) = in_time(went_back).await?;
    Ok(WentBack {
      text: message.text,
      stay_after_all: told(&stay_after_all),
    })
  }

  async fn goes_back(&self, runner: &Runner, before: u64) -> Vec<String> {
    let files = self.would(before, runner.reach()).await;
    let returning = files.iter().filter(|file| !matches!(file.what, Returns::Stays(_)));
    let returning: Vec<_> = returning.cloned().collect();
    let went_back = self.goes_back_with(before, &returning, runner.reach()).await.unwrap();
    assert_eq!(went_back.text, "Tidy up.");
    assert_eq!(went_back.stay_after_all, [""; 0]);
    told(&files)
  }
}

#[tokio::test]
async fn going_back_keeps_the_original_after_a_disk_refresh() {
  let runner = Runner::new().await;
  runner.has(&[("old", "one\n")]);
  let room = runner.chat().await;
  let first = room.message().await;
  room.reads("old").await;
  room.writes("old", "two\n").await;
  room.writes("temporary", "created").await;
  fs::remove_file(runner.path("temporary")).unwrap();
  fs::remove_file(runner.path("old")).unwrap();
  room.message().await;
  in_time(until(|| room.in_short() == ["-old"])).await;
  assert_eq!(
    told(&room.would(first, runner.reach()).await),
    ["old stays: ChangedSince"]
  );
  runner.has(&[("old", "two\n")]);
  assert_eq!(room.goes_back(&runner, first).await, ["old +1 -1"]);
  assert_eq!(fs::read_to_string(runner.path("old")).unwrap(), "one\n");
  assert!(room.files().is_empty());
}

#[tokio::test]
async fn going_back_puts_files_back_as_they_were() {
  let runner = Runner::new().await;
  let first = [
    ("csv.rs", "\u{feff}one\r\ntwo\r\n"),
    ("old/deleted.rs", "gone\n"),
    ("moved.rs", "a\nb\n"),
    ("stays.rs", "stays\n"),
    ("over.rs", "over\n"),
    ("under.rs", "under"),
  ];
  runner.has(&first);
  let room = runner.chat().await;
  let one = room.message().await;
  for path in ["csv.rs", "old/deleted.rs", "moved.rs", "over.rs", "under.rs"] {
    room.reads(path).await;
  }
  room.writes("csv.rs", "one\n2\n").await;
  room.writes("new/csv_rows.rs", "rows\n").await;
  room.patches("*** Delete File: old/deleted.rs").await;
  let after_one = runner.disk();
  let list_after_one = room.files();
  let two = room.message().await;
  room.writes("csv.rs", "1\n2\n3\n").await;
  room.writes("new/csv_rows.rs", "more rows\n").await;
  room
    .patches("*** Update File: moved.rs\n*** Move to: sub/moved.rs\n@@\n-b\n+c")
    .await;
  let over = "*** Update File: over.rs\n*** Move to: under.rs\n@@\n-over\n+OVER";
  room.patches(over).await;
  fs::remove_dir(runner.path("old")).unwrap();

  let expected = [
    "csv.rs +2 -1",
    "new/csv_rows.rs +1 -1",
    "over.rs comes",
    "sub/moved.rs to moved.rs +1 -1",
    "under.rs +1 -1",
  ];
  let before = (runner.disk(), room.files(), room.chat.newest());
  assert_eq!(told(&room.would(two, runner.reach()).await), expected);
  assert_eq!((runner.disk(), room.files(), room.chat.newest()), before);
  assert_eq!(room.goes_back(&runner, two).await, expected);
  assert_eq!(runner.disk(), after_one);
  assert_eq!(room.files(), list_after_one);
  assert_eq!(runner.count("chat_notes"), 0);

  let expected = ["csv.rs +1 -1", "new/csv_rows.rs goes", "old/deleted.rs comes"];
  assert_eq!(room.goes_back(&runner, one).await, expected);
  assert_eq!(runner.disk(), disk(first));
  assert_eq!(room.in_short(), [""; 0]);
  let left = [
    "chat_notes",
    "chat_turns",
    "chat_turn_texts",
    "chat_texts",
    "chat_entries",
  ];
  assert_eq!(left.map(|table| runner.count(table)), [0; 5]);
}

#[tokio::test]
async fn going_back_touches_only_what_is_as_an_agent_has_left_it() {
  let runner = Runner::new().await;
  let large = "x".repeat(1024 * 1024 + 1);
  let first = [
    ("a_edited.rs", "1"),
    ("b_removed.rs", "1"),
    ("c_there_again.rs", "1"),
    ("d_in_between.rs", "1"),
    ("e_large.rs", &*large),
    (".env", "KEY=1"),
    ("f_moved.rs", "1"),
    ("g_as_it_was.rs", "1"),
    ("h_returns.rs", "1"),
  ];
  runner.has(&first);
  let room = runner.chat().await;
  let one = room.message().await;
  for (path, _) in first {
    room.reads(path).await;
  }
  room.writes("a_edited.rs", "2").await;
  room.writes("b_removed.rs", "2").await;
  room.patches("*** Delete File: c_there_again.rs").await;
  room.writes("d_in_between.rs", "2").await;
  runner.has(&[("d_in_between.rs", "by a command")]);
  room.reads("d_in_between.rs").await;
  room.writes("d_in_between.rs", "3").await;
  room.writes("e_large.rs", "2").await;
  room.writes(".env", "KEY=2").await;
  room
    .patches("*** Update File: f_moved.rs\n*** Move to: z_moved.rs")
    .await;
  room.writes("g_as_it_was.rs", "2").await;
  room.writes("h_returns.rs", "2").await;
  room.writes("i_folder.rs", "2").await;
  let by_a_person = [
    ("a_edited.rs", "3"),
    ("c_there_again.rs", "1 and more"),
    ("g_as_it_was.rs", "1"),
    ("z_moved.rs", "3"),
  ];
  runner.has(&by_a_person);
  fs::remove_file(runner.path("b_removed.rs")).unwrap();
  fs::remove_file(runner.path("i_folder.rs")).unwrap();
  fs::create_dir(runner.path("i_folder.rs")).unwrap();
  let mut left = runner.disk();

  let expected = [
    ".env stays: MayHoldKeys",
    "a_edited.rs stays: ChangedSince",
    "b_removed.rs stays: ChangedSince",
    "c_there_again.rs stays: ChangedSince",
    "d_in_between.rs stays: ChangedSince",
    "e_large.rs stays: TooLarge",
    "i_folder.rs stays: ChangedSince",
    "z_moved.rs stays: ChangedSince",
    "h_returns.rs +1 -1",
  ];
  assert_eq!(room.goes_back(&runner, one).await, expected);
  left.insert("h_returns.rs".into(), "1".into());
  assert_eq!(runner.disk(), left);
  let list = [
    "~a_edited.rs +1 -1",
    "~b_removed.rs +1 -1",
    "-c_there_again.rs +0 -1",
    "~d_in_between.rs +1 -1",
    "~e_large.rs",
    "~.env",
    "~z_moved.rs from f_moved.rs +0 -0",
    "+i_folder.rs +1 -0",
  ];
  assert_eq!(room.in_short(), list);
}

#[tokio::test]
async fn going_back_looks_once_more_when_it_is_done() {
  let runner = Runner::new().await;
  runner.has(&[("a.rs", "1"), ("b.rs", "1"), ("held.rs", "1"), ("later.rs", "1")]);
  let room = runner.chat().await;
  let one = room.message().await;
  for path in ["a.rs", "b.rs", "held.rs", "later.rs"] {
    room.reads(path).await;
    room.writes(path, "2").await;
  }
  runner.has(&[("later.rs", "3")]);
  let files = room.would(one, runner.reach()).await;
  assert_eq!(
    told(&files),
    [
      "later.rs stays: ChangedSince",
      "a.rs +1 -1",
      "b.rs +1 -1",
      "held.rs +1 -1"
    ]
  );
  // The person was told that this one stays.
  runner.has(&[("later.rs", "2"), ("a.rs", "3")]);
  let held = nobody_changes(&runner.path("held.rs"));
  let still = room.would(one, runner.reach()).await;
  assert!(
    told(&still).contains(&"held.rs stays: CannotBeWritten".to_owned()),
    "{still:?}"
  );
  let went_back = room.goes_back_with(one, &files[1..], runner.reach()).await.unwrap();
  drop(held);
  assert_eq!(
    went_back.stay_after_all,
    ["a.rs stays: ChangedSince", "held.rs stays: CannotBeWritten"]
  );
  let expected = [("a.rs", "3"), ("b.rs", "1"), ("held.rs", "2"), ("later.rs", "2")];
  assert_eq!(runner.disk(), disk(expected));
  assert_eq!(room.in_short(), ["~a.rs +1 -1", "~held.rs +1 -1", "~later.rs +1 -1"]);

  let again = room.goes_back_with(one, &files, runner.reach()).await;
  assert!(matches!(again, Err(ChatError::MessageGone)));
  assert_eq!(runner.disk(), disk(expected));
}

#[tokio::test]
async fn going_back_leaves_all_as_it_is_if_the_chat_cannot() {
  let runner = Runner::new().await;
  runner.has(&[("a.rs", "1"), ("b.rs", "1"), ("c.rs", "1")]);
  let room = runner.chat().await;
  let one = room.message().await;
  for path in ["a.rs", "b.rs", "c.rs"] {
    room.reads(path).await;
  }
  room.writes("a.rs", "2").await;
  room.patches("*** Delete File: b.rs").await;
  room.patches("*** Update File: c.rs\n*** Move to: d.rs").await;
  room.writes("new.rs", "1").await;
  let files = room.would(one, runner.reach()).await;
  let before = (runner.disk(), room.files(), room.chat.newest());
  runner.is_saved().await;
  runner.refuse("chat_files", "files", "");
  let refused = room.goes_back_with(one, &files, runner.reach()).await;
  assert!(matches!(refused, Err(ChatError::Store(_))));
  assert_eq!((runner.disk(), room.files(), room.chat.newest()), before);
  assert_eq!(runner.count("chat_notes"), 0);
  runner.take_all_again();
  assert_eq!(told(&room.would(one, runner.reach()).await), told(&files));
  room.goes_back(&runner, one).await;
  assert_eq!(runner.disk(), disk([("a.rs", "1"), ("b.rs", "1"), ("c.rs", "1")]));
}

#[tokio::test]
async fn going_back_that_a_crash_cut_off_can_be_done_again() {
  let runner = Runner::new().await;
  runner.has(&[("a.rs", "1"), ("b.rs", "1")]);
  let room = runner.chat().await;
  let one = room.message().await;
  for path in ["a.rs", "b.rs"] {
    room.reads(path).await;
    room.writes(path, "2").await;
  }
  runner.is_saved().await;
  let files = room.would(one, runner.reach()).await;
  let keep_notes = "CREATE TRIGGER full BEFORE DELETE ON chat_notes BEGIN SELECT RAISE(ABORT, 'the disk is full'); END";
  runner.look().execute_batch(keep_notes).unwrap();
  assert!(room.goes_back_with(one, &files, runner.reach()).await.is_err());
  assert_eq!(runner.disk(), disk([("a.rs", "2"), ("b.rs", "2")]));
  assert_eq!(runner.count("chat_notes"), 2);

  runner.has(&[("a.rs", "1")]);
  let chat = room.chat.id();
  drop(room);
  let runner = runner.crash().await;
  let room = runner.room(runner.chats.chat(chat).await.unwrap());
  assert_eq!(room.in_short(), ["~b.rs +1 -1"]);
  assert_eq!(room.goes_back(&runner, one).await, ["b.rs +1 -1"]);
  assert_eq!(runner.disk(), disk([("a.rs", "1"), ("b.rs", "1")]));
  assert_eq!(room.in_short(), [""; 0]);
}

#[tokio::test]
async fn going_back_reaches_only_the_project_and_its_trusted_folders() {
  let runner = Runner::new().await;
  let outside = runner.folder.path().join("outside");
  fs::create_dir(&outside).unwrap();
  let file = outside.join("a.rs");
  fs::write(&file, "1").unwrap();
  runner.has(&[("linked/b.rs", "1")]);
  let room = runner.chat().await;
  let one = room.message().await;
  let path = &*files::whole(&outside, "a.rs");
  for path in [path, "linked/b.rs"] {
    room.reads(path).await;
    room.writes(path, "2").await;
  }
  let (linked, elsewhere) = (runner.path("linked"), runner.folder.path().join("elsewhere"));
  fs::rename(&linked, &elsewhere).unwrap();
  junction(&linked, &elsewhere);

  // TEMP can use an 8.3 alias. The runner shows the full spelling on disk.
  let shown = simpleharness_core::tools::path::plain(&file.canonicalize().unwrap());
  let stays = |path: &str| format!("{path} stays: OutOfReach");
  let mut nothing = [stays(&shown), stays("linked/b.rs")];
  nothing.sort_by_key(|line| line.to_lowercase());
  assert_eq!(told(&room.would(one, runner.reach()).await), nothing);
  let without = in_time(room.chat.files_of_going_back(one, None)).await.unwrap();
  assert_eq!(told(&without), nothing);
  let trusted = || runner.reach_with(&[&outside]);
  let files = room.would(one, trusted()).await;
  assert_eq!(told(&files), [stays("linked/b.rs"), format!("{shown} +1 -1")]);
  let went_back = room.goes_back_with(one, &files, runner.reach()).await.unwrap();
  assert_eq!(went_back.stay_after_all, nothing);
  assert_eq!(fs::read_to_string(&file).unwrap(), "2");
  assert_eq!(fs::read_to_string(elsewhere.join("b.rs")).unwrap(), "2");
}

#[tokio::test]
async fn going_back_removes_a_new_folder_only_if_nothing_is_left_in_it() {
  let runner = Runner::new().await;
  fs::create_dir(runner.path("there")).unwrap();
  let room = runner.chat().await;
  let one = room.message().await;
  for path in [
    "there/a.rs",
    "new/deep/a.rs",
    "new/deep/b.rs",
    "shared/a.rs",
    "emptied/a.rs",
  ] {
    room.writes(path, "1\n").await;
  }
  room.patches("*** Delete File: emptied/a.rs").await;
  runner.has(&[("shared/by_a_person.txt", "mine")]);
  let two = room.message().await;
  room.writes("new/deep/c.rs", "1\n").await;
  room.writes("new/deeper/still/a.rs", "1\n").await;

  let expected = ["new/deep/c.rs goes", "new/deeper/still/a.rs goes"];
  assert_eq!(room.goes_back(&runner, two).await, expected);
  assert_eq!(runner.folders(), ["emptied", "new", "new/deep", "shared", "there"]);
  let expected = ["new/deep/a.rs", "new/deep/b.rs", "shared/a.rs", "there/a.rs"].map(|path| format!("{path} goes"));
  assert_eq!(room.goes_back(&runner, one).await, expected);
  assert_eq!(runner.folders(), ["shared", "there"]);
  assert_eq!(runner.disk(), disk([("shared/by_a_person.txt", "mine")]));
}

#[tokio::test]
async fn going_back_keeps_new_folders_with_the_files_and_still_knows_them_later() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  let zero = room.message().await;
  let one = room.message().await;
  room.writes("new/a.rs", "1\n").await;
  room.writes("emptied/a.rs", "1\n").await;
  room.patches("*** Delete File: emptied/a.rs").await;
  let files = room.would(one, runner.reach()).await;
  runner.is_saved().await;
  runner.refuse("chat_files", "files", "");
  let refused = room.goes_back_with(one, &files, runner.reach()).await;
  assert!(matches!(refused, Err(ChatError::Store(_))));
  runner.take_all_again();
  assert_eq!(runner.folders(), ["emptied", "new"]);
  room.goes_back_with(one, &[], runner.reach()).await.unwrap();
  assert_eq!(runner.folders(), ["emptied", "new"]);

  let chat = room.chat.id();
  drop(room);
  let runner = runner.crash().await;
  let room = runner.room(runner.chats.chat(chat).await.unwrap());
  assert_eq!(room.goes_back(&runner, zero).await, ["new/a.rs goes"]);
  assert_eq!(runner.folders(), [""; 0]);
  assert_eq!(runner.count("chat_turns"), 0);
}

#[tokio::test]
async fn going_back_knows_the_new_folder_of_a_call_that_a_crash_has_cut_off() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  let one = room.message().await;
  runner.is_saved().await;
  runner.loses_changes();
  room.writes("new/a.rs", "1\n").await;
  let (runner, room) = runner.next(room).await;
  assert_eq!(room.goes_back(&runner, one).await, ["new/a.rs goes"]);
  assert_eq!(runner.folders(), [""; 0]);
}

#[tokio::test]
async fn going_back_removes_no_link_that_has_come_where_a_new_folder_was() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  let one = room.message().await;
  room.writes("new/a.rs", "1\n").await;
  fs::remove_dir_all(runner.path("new")).unwrap();
  let elsewhere = runner.folder.path().join("elsewhere");
  fs::create_dir(&elsewhere).unwrap();
  junction(&runner.path("new"), &elsewhere);
  room.goes_back(&runner, one).await;
  assert_eq!(runner.folders(), ["new"]);
}

#[tokio::test]
async fn going_back_undoes_what_two_agents_have_done_in_three_turns() {
  let runner = Runner::new().await;
  runner.has(&[("Csv.rs", "0\n"), ("a.rs", "a\n"), ("b.rs", "b\n")]);
  let room = runner.chat().await;
  room.message().await;
  for path in ["Csv.rs", "a.rs", "b.rs"] {
    room.reads(path).await;
  }
  room.writes("Csv.rs", "1\n").await;
  let two = room.message().await;
  let helper = async |content: &str| {
    for (tool, arguments) in [
      ("read_file", json!({"path": "CSV.rs"})),
      ("write_file", json!({"path": "CSV.rs", "content": content})),
    ] {
      let call = ToolCall {
        id: "of a helper".into(),
        tool: tool.into(),
        arguments,
      };
      let answer = in_time(room.door.call("Claude Code", call)).await;
      assert!(!answer.failed, "{}", answer.text);
    }
  };
  helper("2\n").await;
  room.message().await;
  room.reads("Csv.rs").await;
  room.writes("csv.rs", "3\n").await;
  helper("4\n").await;
  for (from, to) in [("a.rs", "c.rs"), ("b.rs", "a.rs"), ("c.rs", "b.rs")] {
    room
      .patches(&format!("*** Update File: {from}\n*** Move to: {to}"))
      .await;
  }
  let by = |room: &Room| {
    let files = room.files().into_iter();
    files.map(|file| (file.path, file.who.agent)).collect::<Vec<_>>()
  };
  assert_eq!(by(&room)[0], ("Csv.rs".into(), "Claude Code".into()));
  let expected = ["a.rs to b.rs +0 -0", "b.rs to a.rs +0 -0", "Csv.rs +1 -1"];
  assert_eq!(room.goes_back(&runner, two).await, expected);
  assert_eq!(
    runner.disk(),
    disk([("Csv.rs", "1\n"), ("a.rs", "a\n"), ("b.rs", "b\n")])
  );
  assert_eq!(room.in_short(), ["~Csv.rs +1 -1"]);
  assert_eq!(by(&room), [("Csv.rs".into(), "Codex".into())]);
  assert_eq!(
    room.compared("Csv.rs").await,
    shown("Csv.rs", whole("0\n"), whole("1\n"))
  );
}

#[tokio::test]
async fn going_back_takes_out_of_the_list_what_a_person_has_undone_whatever_else_stays() {
  for (says_instead, another_stays) in [(false, false), (false, true), (true, false), (true, true)] {
    let runner = Runner::new().await;
    runner.has(&[("a.rs", "1\n"), ("b.rs", "1\n")]);
    let room = runner.chat().await;
    let one = room.message().await;
    room.reads("a.rs").await;
    room.writes("a.rs", "2\n").await;
    let two = room.message().await;
    room.writes("a.rs", "3\n").await;
    room.writes("new.rs", "1\n").await;
    if another_stays {
      room.reads("b.rs").await;
      room.writes("b.rs", "2\n").await;
      runner.has(&[("b.rs", "by a person\n")]);
    }
    runner.has(&[("a.rs", "2\n")]);
    fs::remove_file(runner.path("new.rs")).unwrap();
    let left = runner.disk();

    room.chat.refresh_changes();
    in_time(until(|| {
      room
        .files()
        .iter()
        .all(|file| file.path != "new.rs" && file.lines.is_none())
    }))
    .await;

    let stay = [("~b.rs", "b.rs stays: ChangedSince")];
    let (listed, stays): (Vec<_>, Vec<_>) = stay.into_iter().filter(|_| another_stays).unzip();
    let goes = async |before: u64| {
      assert_eq!(told(&room.would(before, runner.reach()).await), stays);
      match says_instead {
        true => {
          let nothing: Work = Box::new(|_, _| Box::pin(async {}));
          let by = room.by(Arc::new(Does(Mutex::new(Some(nothing)))));
          let said = room
            .chat
            .say_instead(before, tidy_up(), by, Some(runner.reach()), |_| ());
          in_time(said).await.unwrap();
          runner.is_saved().await;
        }
        false => _ = room.goes_back_with(before, &[], runner.reach()).await.unwrap(),
      }
    };
    goes(two).await;
    assert_eq!(room.in_short(), [&["~a.rs +1 -1"], &listed[..]].concat());
    let compared = shown("a.rs", whole("1\n"), whole("2\n"));
    assert_eq!(room.compared("a.rs").await, compared);
    assert_eq!(runner.disk(), left);

    runner.has(&[("a.rs", "1\n")]);
    goes(one).await;
    assert_eq!(room.in_short(), listed);
    let kept = usize::from(another_stays) as i64;
    assert_eq!(runner.count("chat_turns"), kept);
    assert_eq!(runner.count("chat_texts"), 2 * kept);
    let chat = room.chat.id();
    drop(room);
    let runner = runner.crash().await;
    let room = runner.room(runner.chats.chat(chat).await.unwrap());
    assert_eq!(room.in_short(), listed);
  }
}

#[tokio::test]
async fn going_back_tells_of_a_moved_file_as_new_once_there_is_one_where_it_was() {
  let runner = Runner::new().await;
  runner.has(&[("a.rs", "1\n")]);
  let room = runner.chat().await;
  let one = room.message().await;
  let two = room.message().await;
  room.reads("a.rs").await;
  room.patches("*** Update File: a.rs\n*** Move to: b.rs").await;
  assert_eq!(room.in_short(), ["~b.rs from a.rs +0 -0"]);
  runner.has(&[("a.rs", "1\n")]);
  assert_eq!(told(&room.would(two, runner.reach()).await), ["b.rs goes"]);
  room.goes_back_with(two, &[], runner.reach()).await.unwrap();
  assert_eq!(room.in_short(), ["+b.rs +1 -0"]);
  assert_eq!(room.goes_back(&runner, one).await, ["b.rs goes"]);
  assert_eq!(room.in_short(), [""; 0]);
  assert_eq!(runner.disk(), disk([("a.rs", "1\n")]));
}

#[tokio::test]
async fn going_back_without_the_files_still_knows_them_later() {
  let runner = Runner::new().await;
  runner.has(&[("a.rs", "1"), ("b.rs", "1")]);
  let room = runner.chat().await;
  let one = room.message().await;
  room.reads("a.rs").await;
  room.writes("a.rs", "2").await;
  let two = room.message().await;
  room.writes("a.rs", "3").await;
  room.writes("a.rs", "4").await;
  room.reads("b.rs").await;
  room.writes("b.rs", "2").await;
  room.goes_back_with(two, &[], runner.reach()).await.unwrap();
  assert_eq!(room.in_short(), ["~a.rs +1 -1", "~b.rs +1 -1"]);

  let chat = room.chat.id();
  drop(room);
  let runner = runner.crash().await;
  let room = runner.room(runner.chats.chat(chat).await.unwrap());
  let copy = in_time(runner.chats.begin_from(chat, Until::BeforeMessage(one))).await;
  assert_eq!(copy.unwrap().left_out.unwrap().text, "Tidy up.");
  let three = room.message().await;
  room.reads("a.rs").await;
  room.writes("a.rs", "5").await;
  let copy = in_time(runner.chats.begin_from(chat, Until::ThroughReply(three + 1))).await;
  let copy = runner.room(runner.chats.chat(copy.unwrap().chat.id).await.unwrap());

  let files = ["a.rs +1 -1", "b.rs +1 -1"];
  // What the message has changed that is gone is no change of the new chat.
  assert_eq!(copy.in_short(), files.map(|file| format!("~{file}"))[..1]);
  assert_eq!(told(&copy.would(one, runner.reach()).await), files[..1]);
  assert_eq!(told(&room.would(three, runner.reach()).await), files[..1]);
  assert_eq!(room.goes_back(&runner, one).await, files);
  assert_eq!(runner.disk(), disk([("a.rs", "1"), ("b.rs", "1")]));
  assert_eq!(copy.goes_back(&runner, one).await, [""; 0]);
  assert_eq!(copy.in_short(), [""; 0]);
}

#[tokio::test]
async fn going_back_keeps_no_text_of_a_file_that_has_keys_later() {
  let runner = Runner::new().await;
  runner.has(&[("settings", "KEY=1"), ("other.rs", "1")]);
  let room = runner.chat().await;
  let one = room.message().await;
  for path in ["settings", "other.rs"] {
    room.reads(path).await;
    room.writes(path, "KEY=2").await;
  }
  room
    .patches("*** Update File: settings\n*** Move to: more_settings")
    .await;
  runner.is_saved().await;
  assert_eq!(runner.turn_texts(), ["1", "KEY=1"]);
  room.message().await;
  room.writes("more_settings", "KEY=3").await;
  runner.is_saved().await;
  assert_eq!(runner.turn_texts(), ["1", "KEY=1", "KEY=2"]);
  room.patches("*** Update File: more_settings\n*** Move to: .env").await;
  runner.is_saved().await;
  assert_eq!(runner.turn_texts(), ["1"]);
  let expected = [".env stays: MayHoldKeys", "other.rs +1 -1"];
  assert_eq!(room.goes_back(&runner, one).await, expected);
}

#[tokio::test]
async fn going_back_says_what_was_changed_before_anything_was_kept() {
  let runner = Runner::new().await;
  let first = ["a.rs", "b.rs", "c.rs", "d.rs", "f.rs"].map(|path| (path, "1"));
  runner.has(&first);
  let room = runner.chat().await;
  let zero = room.message().await;
  let one = room.message().await;
  for path in ["a.rs", "b.rs"] {
    room.reads(path).await;
    room.writes(path, "2").await;
  }
  for (from, to) in [("d.rs", "e.rs"), ("f.rs", "g.rs"), ("g.rs", "h.rs")] {
    room.reads(from).await;
    room
      .patches(&format!("*** Update File: {from}\n*** Move to: {to}"))
      .await;
  }
  runner.is_saved().await;
  let older = "DELETE FROM chat_turns; UPDATE chats SET turns_kept_after = (SELECT max(number) FROM chat_entries);";
  runner.look().execute_batch(older).unwrap();
  let two = room.message().await;
  room.writes("a.rs", "3").await;
  room.reads("c.rs").await;
  room.writes("c.rs", "2").await;
  room.writes("d.rs", "new").await;
  let expected = ["a.rs +1 -1", "c.rs +1 -1", "d.rs goes"];
  assert_eq!(told(&room.would(two, runner.reach()).await), expected);
  room.goes_back_with(two, &[], runner.reach()).await.unwrap();
  let three = room.message().await;
  for path in ["b.rs", "c.rs"] {
    room.reads(path).await;
    room.writes(path, "3").await;
  }
  runner.has(&[("b.rs", "2")]);
  let expected = [
    "a.rs stays: NotKept",
    "b.rs stays: NotKept",
    "d.rs stays: NotKept",
    "e.rs stays: NotKept",
    "h.rs stays: NotKept",
    "c.rs +1 -1",
  ];
  assert_eq!(told(&room.would(one, runner.reach()).await), expected);
  assert_eq!(room.goes_back(&runner, three).await, ["c.rs +1 -1"]);
  assert_eq!(room.goes_back(&runner, one).await, expected);
  assert_eq!(room.goes_back(&runner, zero).await, expected[..5]);
  let left = [
    ("a.rs", "3"),
    ("b.rs", "2"),
    ("c.rs", "1"),
    ("d.rs", "new"),
    ("e.rs", "1"),
    ("h.rs", "1"),
  ];
  assert_eq!(runner.disk(), disk(left));
}

#[tokio::test]
async fn going_back_waits_for_nobody_that_works() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  let one = room.message().await;
  room.writes("a.rs", "1").await;
  room.begins(async |_, _| pending().await).await;
  let asked = in_time(room.chat.files_of_going_back(one, Some(runner.reach()))).await;
  assert!(matches!(asked, Err(ChatError::Working)));
  let files = [Returning {
    path: "a.rs".into(),
    what: Returns::Stays(Stays::ChangedSince),
  }];
  let refused = room.goes_back_with(one, &files, runner.reach()).await;
  assert!(matches!(refused, Err(ChatError::Working)));
  assert!(runner.path("a.rs").exists());
  in_time(room.chat.stop()).await;
  assert_eq!(room.goes_back(&runner, one).await, ["a.rs goes"]);
  assert!(!runner.path("a.rs").exists());
}
