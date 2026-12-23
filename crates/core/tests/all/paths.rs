//! Which file a path means, and which ones are outside the workspace.

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::{OpenOptionsExt, symlink_dir, symlink_file};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::Command;
use std::ptr;

use serde_json::{Value, json};
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::path::{self, Workspace};
use simpleharness_link::approval::{Decision, Need, Offer};

use crate::approval::Chat;
use crate::support::project::{Project, junction, refused, succeeds};

const YES: Decision = Decision::Allow { offer: None };
const NO: Decision = Decision::Deny { why: None };

/// What is outside asks, however it is spelled, and the person sees where it really is.
#[tokio::test]
async fn path_out_of_the_workspace_asks_in_every_spelling() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let app = chat.folder.path().join("app");
  junction(&app.join("link"), chat.folder.path());
  let gone = chat.folder.path().join("gone");
  fs::create_dir(&gone).unwrap();
  junction(&app.join("nowhere"), &gone);
  junction(&app.join("twice"), &app.join("nowhere"));
  fs::remove_dir(&gone).unwrap();

  let (b, d, app) = (chat.path("other/b.txt"), chat.path("other-old/d.txt"), chat.path("app"));
  let below = &b[2..];
  let spellings = [
    ("../other/b.txt", &b),
    (r"..\other\b.txt", &b),
    ("src/../../other/b.txt", &b),
    ("none/../../other/b.txt", &b),
    ("../OTHER/B.TXT", &b),
    (b.as_str(), &b),
    (&b.to_ascii_uppercase(), &b),
    (&b.to_ascii_lowercase(), &b),
    (&b.replace('\\', "/"), &b),
    (below, &b),
    (&format!(r"\\?\{b}"), &b),
    (&format!(r"\\?\{app}\..\other\b.txt"), &b),
    (&format!(r"\\?\{app}\src/../../other/b.txt"), &b),
    (&format!("//?/{}", b.replace('\\', "/")), &b),
    ("link/other/b.txt", &b),
    ("LINK/other/b.txt", &b),
    ("src/../link/other/b.txt", &b),
    ("link/app/link/other/b.txt", &b),
    // Their names begin like those of the workspace.
    ("../other-old/d.txt", &d),
    (&format!("{app}/../other-old/d.txt"), &d),
    // Whether it is there, a refusal does not say.
    ("../none.txt", &chat.path("none.txt")),
    (&format!("{app}-old/none.txt"), &chat.path("app-old/none.txt")),
    ("nowhere/none.txt", &chat.path("gone/none.txt")),
    ("twice/none.txt", &chat.path("gone/none.txt")),
    ("nowhere", &chat.path("gone")),
    ("Q:/none/none.txt", &r"Q:\none\none.txt".to_owned()),
  ];
  for (spelled, real) in spellings {
    let (asked, answer) = chat.call("read_file", json!({"path": spelled}), NO).await;
    refused(answer, "The user said no");
    let shown = Need::Read {
      path: real.clone(),
      outside: true,
      special: None,
    };
    assert_eq!(asked.unwrap().needs, [shown], "{spelled}");
    let edit = json!({"path": spelled, "old_string": "two", "new_string": "2"});
    let (asked, answer) = chat.call("edit_file", edit, NO).await;
    refused(answer, "You have not read");
    assert_eq!(asked, None, "{spelled}");
  }
  // Each refusal is in the log, with the path as it was given.
  let log = chat.log();
  assert_eq!(log.len(), spellings.len() * 2);
  assert!(log.iter().all(|record| record.failed && record.changes.is_empty()));
  assert_eq!(log[0].arguments["path"], "../other/b.txt");
}

/// These lead to no file that anybody could allow.
#[tokio::test]
async fn path_that_names_no_file_is_refused_in_every_mode() {
  for mode in [Mode::Read, Mode::Write, Mode::Autopilot] {
    let mut chat = Chat::new(mode, &[]);
    let b = chat.path("other/b.txt");
    let (drive, below) = b.split_at(2);
    for path in [
      &format!(r"\\.\{b}"),
      &format!(r"\??\{b}"),
      &format!(r"\\?\GLOBALROOT\DosDevices\{b}"),
      &format!(r"\\localhost\{}${below}", &drive[..1]),
      &format!(r"\\127.0.0.1\{}${below}", &drive[..1]),
      &format!(r"\\?\UNC\localhost\{}${below}", &drive[..1]),
      &format!("//localhost/{}${}", &drive[..1], below.replace('\\', "/")),
      &format!("{drive}b.txt"),
      "src/a.txt:b",
      "src/a.txt::$DATA",
      "../other/b.txt::$DATA",
      "NUL",
      "nul.",
      "nul:",
      "nul .txt",
      "src/Con",
      "aux .c",
      "COM1",
      "lpt²",
      "CONIN$",
      r"..\nul",
      r"\\.\NUL",
      r"\\.\nul.txt",
      r"\\.\pipe\simpleharness",
    ] {
      for (tool, arguments) in [
        ("read_file", json!({"path": path})),
        (
          "edit_file",
          json!({"path": path, "old_string": "two", "new_string": "2"}),
        ),
      ] {
        let (asked, answer) = chat.call(tool, arguments, NO).await;
        assert_eq!(asked, None, "{path}");
        assert!(answer.failed, "{path}: {}", answer.text);
        for looked in ["not read", "There is no file", "cannot be read"] {
          assert!(!answer.text.contains(looked), "{path}: {}", answer.text);
        }
      }
    }
    let share = format!(r"\\localhost\{}${below}", &drive[..1]);
    let (_, answer) = chat.call("read_file", json!({"path": share}), NO).await;
    refused(answer, "is on a network share");
  }
}

/// On Windows 11 these are files like any others, and projects from Linux have them. Windows itself says what they are here.
#[tokio::test]
async fn path_with_the_name_of_a_device_and_an_ending_is_what_windows_says() {
  let mut chat = Chat::new(Mode::Write, &[]);
  for name in ["aux.c", "src/nul.txt", "con.py", "com1.log", "lpt1.tar.gz"] {
    let is_device = std::path::absolute(name)
      .unwrap()
      .to_str()
      .unwrap()
      .starts_with(r"\\.\");
    let write = json!({"path": name, "content": "text\n"});
    let (_, answer) = chat.call("write_file", write, NO).await;
    assert_eq!(answer.failed, is_device, "{name}: {}", answer.text);
    if !is_device {
      assert!(succeeds(chat.call("read_file", json!({"path": name}), NO).await.1).contains("text"));
      assert_eq!(chat.on_disk(&format!("app/{name}")), "text\n");
    }
  }
}

/// What counts is the real place: a link, another case and the short name lead to the same file.
#[tokio::test]
async fn path_of_a_special_file_is_known_through_a_link() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let app = chat.folder.path().join("app");
  for folder in [".claude", ".ssh", "plain"] {
    fs::create_dir(app.join(folder)).unwrap();
  }
  fs::write(app.join(".ssh/work"), "KEY=1").unwrap();
  junction(&app.join("ours"), &app.join(".claude"));
  junction(&app.join("keys"), &app.join(".ssh"));
  junction(&app.join(".vscode"), &app.join("plain"));
  let asks = [
    ("change", "ours/settings.json", true),
    ("change", "OURS/new/settings.json", true),
    ("change", "src/../.CLAUDE/settings.json", true),
    ("read", "keys/work", true),
    ("read", "KEYS/none", true),
    // The folder is called otherwise, and the page says so.
    ("change", ".vscode/tasks.json", false),
  ];
  for (need, path, expected) in asks {
    let needs = json!({"needs": [{need: path}]});
    let (asked, _) = chat.call("takes", needs, NO).await;
    assert_eq!(asked.is_some(), expected, "{need} {path}");
  }
}

// --- The folder of the runner ---

/// It is in the project, in a trusted folder, or trusted itself, and it is a part of none of them.
#[tokio::test]
async fn path_in_the_folder_of_the_runner_is_always_outside() {
  for (trusted, data) in [
    (&[][..], "app/kept/data"),
    (&["app/kept/data"], "app/kept/data"),
    (&["app/kept/data/calls"], "app/kept/data"),
    (&["other"], "other/data"),
    (&["other", "other/data"], "other/data"),
    (&["data"], "data"),
    (&[], "data"),
  ] {
    let mut chat = Chat::with_data(Mode::Write, trusted, Some(data));
    let what = format!("{data} with {trusted:?} trusted");
    let whole = |path: &str| chat.path(&format!("{data}/{path}"));
    let (database, new, folder) = (whole("simpleharness.db"), whole("calls/new.jsonl"), chat.path(data));
    // Its name is given from the project, by a link and as it is.
    junction(Path::new(&chat.path("app/link")), Path::new(&folder));
    for spelled in [
      &database,
      &format!("../{data}/SimpleHarness.db"),
      "link/simpleharness.db",
    ] {
      let (asked, answer) = chat.call("read_file", json!({"path": spelled}), NO).await;
      refused(answer, "The user said no");
      let asked = asked.unwrap();
      let need = Need::Read {
        path: database.clone(),
        outside: true,
        special: None,
      };
      assert_eq!(asked.needs, [need], "{what}");
      // To trust its folder would not help, so nobody is to think so.
      assert_eq!(asked.offers, [Offer::File(database.clone())], "{what}");
    }
    let (asked, _) = chat.call("write_file", json!({"path": new, "content": "x"}), NO).await;
    assert_eq!(asked.unwrap().offers, [Offer::File(new.clone())], "{what}");
    let (asked, _) = chat.call("list_files", json!({"path": folder}), NO).await;
    assert_eq!(asked.unwrap().offers, [], "{what}");
    let known = chat.desk.workspace().trusted();
    assert!(
      known.iter().all(|known| !known.starts_with(&folder)),
      "{what}: {known:?}"
    );

    // The person can allow it like any other file, and one that only begins like it is not meant.
    let (_, answer) = chat.call("read_file", json!({"path": database}), YES).await;
    assert!(succeeds(answer).contains("two chats"));
    let beside = format!("../{data}base/a.txt");
    let (asked, _) = chat
      .call("write_file", json!({"path": beside, "content": "x"}), NO)
      .await;
    assert_eq!(asked.is_some(), data == "data", "{what}");
  }
}

#[tokio::test]
async fn path_in_the_folder_of_the_runner_stays_outside_when_the_one_around_it_is_trusted() {
  let mut chat = Chat::with_data(Mode::Write, &[], Some("other/data"));
  let b = json!({"path": "../other/b.txt"});
  let folder = Decision::Allow { offer: Some(1) };
  let (asked, _) = chat.call("read_file", b.clone(), folder).await;
  assert_eq!(asked.unwrap().offers[1], Offer::Folder(chat.path("other")));
  assert_eq!(chat.call("read_file", b, NO).await.0, None);
  let database = json!({"path": "../other/data/simpleharness.db"});
  assert!(chat.call("read_file", database, NO).await.0.is_some());
  // A file on both sides: no folder makes both a part of the workspace.
  let needs = json!({"needs": [{"read": "../other/data/simpleharness.db"}, {"read": "../other-old/d.txt"}]});
  assert_eq!(chat.call("takes", needs, NO).await.0.unwrap().offers, []);
}

/// Whoever looks through what is around it reads that it was left out, and how to get at it.
#[tokio::test]
async fn path_of_the_folder_of_the_runner_is_left_out_of_a_listing_and_a_search() {
  let mut chat = Chat::with_data(Mode::Write, &["other"], Some("other/data"));
  fs::write(chat.folder.path().join("other/data.txt"), "two more\n").unwrap();
  let data = chat.path("other/data");
  let note = format!(
    "[Left out: `{data}`, where simpleharness keeps its own data, such as chats and sign-ins. To look into it, give its \
     path; the user is asked then.]\n"
  );
  let mut runs = async |tool: &str, arguments: Value| {
    let (asked, answer) = chat.call(tool, arguments, NO).await;
    assert_eq!(asked, None);
    succeeds(answer)
  };
  let listed = runs("list_files", json!({"path": "../other"})).await;
  assert_eq!(listed, format!("below/\nb.txt\ndata.txt\n\n{note}"));
  let found = runs("list_files", json!({"path": "../other", "pattern": "*.{db,jsonl}"})).await;
  assert!(
    found.starts_with("No file matches.") && found.ends_with(&note),
    "{found}"
  );
  let found = runs("search", json!({"path": "../other", "pattern": "two"})).await;
  assert!(
    found.contains("two more") && !found.contains("two c") && found.ends_with(&note),
    "{found}"
  );
  // Nobody came by.
  assert_eq!(runs("list_files", json!({"path": "../other/below"})).await, "c.txt\n");
  // It is named, so the person is asked, and with their yes nothing of it is left out.
  for (tool, arguments, shows) in [
    ("list_files", json!({"path": "../other/data"}), "simpleharness.db"),
    (
      "search",
      json!({"path": "../other/data", "pattern": "two"}),
      "two calls",
    ),
  ] {
    let (asked, answer) = chat.call(tool, arguments, YES).await;
    let answer = succeeds(answer);
    assert!(
      asked.is_some() && answer.contains(shows) && !answer.contains("Left out"),
      "{answer}"
    );
  }
}

#[tokio::test]
async fn path_in_a_trusted_folder_is_like_one_in_the_project() {
  // One that is not there today is no reason not to open the chat.
  let mut chat = Chat::new(Mode::Write, &["other", "none"]);
  junction(Path::new(&chat.path("app/link")), Path::new(&chat.path("other")));
  let b = chat.path("other/b.txt");
  for path in [b.as_str(), "../other/b.txt", "link/b.txt"] {
    let (asked, answer) = chat.call("read_file", json!({"path": path}), NO).await;
    assert_eq!((asked, succeeds(answer).as_str()), (None, "1\ttwo\n"), "{path}");
  }
  let edit = json!({"path": "../other/b.txt", "old_string": "two", "new_string": "2"});
  let (asked, answer) = chat.call("edit_file", edit, NO).await;
  assert_eq!(asked, None);
  // It is not from the project's folder, so it is shown whole.
  assert_eq!(succeeds(answer), format!("Replaced the text in `{b}`, on line 1."));
  assert_eq!(chat.log().last().unwrap().changes[0].path, b);
  assert_eq!(chat.on_disk("other/b.txt"), "2");
  // Nothing of it was trusted just now.
  assert!(chat.desk.workspace().newly_trusted().is_empty());

  for path in ["../other-old/d.txt", "../other", "../other/.env"] {
    let (asked, _) = chat.call("read_file", json!({"path": path}), NO).await;
    assert_eq!(asked.is_some(), path != "../other", "{path}");
  }
}

/// A cloned repository can bring such a link. Had anybody looked at the share before it was refused, the answer would be
/// another one.
#[tokio::test]
async fn path_through_a_link_to_a_network_share_is_refused_without_following_it() {
  for mode in [Mode::Read, Mode::Write, Mode::Autopilot] {
    let mut chat = Chat::new(mode, &["other"]);
    let share = r"\??\UNC\server.invalid\share";
    raw_junction(&chat.path("app/docs"), share);
    raw_junction(&chat.path("other/far"), &format!(r"{share}\far"));
    junction(Path::new(&chat.path("app/link")), Path::new(&chat.path("other")));
    raw_junction(&chat.path("app/behind"), &format!(r"\??\{}", chat.path("other/far")));
    for path in [
      "docs",
      "docs/AGENTS.md",
      "src/../DOCS/none/../AGENTS.md",
      "../other/far/a.txt",
      "link/far/a.txt",
      "behind/a.txt",
      &chat.path("app/docs/a.txt"),
    ] {
      let (asked, answer) = chat.call("read_file", json!({"path": path}), NO).await;
      assert_eq!(asked, None, "{path}");
      refused(answer, "is on a network share");
    }
  }
}

/// A disk without a letter appears as a folder, and is no way out by itself: what counts is where the path ends.
#[test]
fn path_through_a_disk_that_is_a_folder_is_followed() {
  let project = Project::new();
  let folder = path::plain(&project.folder.path().canonicalize().unwrap());
  let volume = Command::new("mountvol").args([&folder[..3], "/L"]).output().unwrap();
  let volume = String::from_utf8(volume.stdout).unwrap().trim().to_owned();
  raw_junction(
    project.path("disk").to_str().unwrap(),
    &volume.replacen(r"\\?\", r"\??\", 1),
  );
  let workspace = Workspace::open(&project.path(""), &[], None).unwrap();
  let place = workspace.find(&format!("disk/{}/a.txt", &folder[3..])).unwrap();
  assert_eq!((place.shown, place.outside), (format!(r"{folder}\a.txt"), true));

  // A folder on it is no disk. On the way to it there can be a link, here one to a share.
  raw_junction(project.path("far").to_str().unwrap(), r"\??\UNC\server.invalid\share");
  let target = format!(r"{}{}\app\far", volume.replacen(r"\\?\", r"\??\", 1), &folder[3..]);
  raw_junction(project.path("hidden").to_str().unwrap(), &target);
  let refusal = workspace.find("hidden/a.txt").unwrap_err();
  assert!(refusal.contains("a link that cannot be followed"), "{refusal}");
}

/// Windows' own `mklink /J` makes none to a share, and looks at its target.
pub fn raw_junction(link: &str, target: &str) {
  #[link(name = "kernel32")]
  unsafe extern "system" {
    fn DeviceIoControl(
      device: *mut c_void,
      code: u32,
      given: *const c_void,
      given_length: u32,
      out: *mut c_void,
      out_length: u32,
      returned: *mut u32,
      overlapped: *mut c_void,
    ) -> i32;
  }
  const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
  const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
  const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
  const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

  fs::create_dir(link).unwrap();
  let folder = OpenOptions::new()
    .write(true)
    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
    .open(link)
    .unwrap();
  let target: Vec<u16> = target.encode_utf16().collect();
  let length = target.len() as u16 * 2;
  // The tag, how much follows after 8 bytes, where the target is, where a name to show is (there is none), and both.
  let tag = [
    IO_REPARSE_TAG_MOUNT_POINT as u16,
    (IO_REPARSE_TAG_MOUNT_POINT >> 16) as u16,
  ];
  let head = [8 + length + 4, 0, 0, length, length + 2, 0];
  let data: Vec<u16> = tag.into_iter().chain(head).chain(target).chain([0, 0]).collect();
  let mut returned = 0;
  // SAFETY: the handle is open, and the data is as long as is said.
  let done = unsafe {
    DeviceIoControl(
      folder.as_raw_handle(),
      FSCTL_SET_REPARSE_POINT,
      data.as_ptr().cast(),
      data.len() as u32 * 2,
      ptr::null_mut(),
      0,
      &mut returned,
      ptr::null_mut(),
    )
  };
  assert_ne!(done, 0, "{}", std::io::Error::last_os_error());
}

/// A folder on the way can become a link after the path was looked up.
#[test]
fn path_is_opened_only_where_it_was_found() {
  let project = Project::with(&[("src/a.txt", "one")]);
  let workspace = Workspace::open(&project.path(""), &[], None).unwrap();
  let place = workspace.find("SRC/A.txt").unwrap();
  assert!(path::open(&place).is_ok());
  let moved = project.folder.path().join("moved");
  fs::rename(project.path("src"), &moved).unwrap();
  junction(&project.path("src"), &moved);
  let error = path::open(&place).unwrap_err();
  assert!(error.to_string().contains("leads somewhere else"), "{error}");
  assert!(path::open(&workspace.find("src/a.txt").unwrap()).is_ok());
}

#[tokio::test]
async fn path_through_links_that_go_round_is_refused() {
  let project = Project::new();
  let (one, two) = (project.path("one"), project.path("two"));
  fs::create_dir(&two).unwrap();
  junction(&one, &two);
  fs::remove_dir(&two).unwrap();
  junction(&two, &one);
  refused(project.read("one/a.txt").await, "a link that cannot be followed");
}

/// Further down than this a thread could run out of stack, which would end the whole runner. There need not be anything.
#[tokio::test]
async fn path_that_leads_too_deep_is_refused() {
  let project = Project::new();
  fs::create_dir_all(project.path("src/one/two")).unwrap();
  junction(&project.path("link"), &project.path(r"src\one\two"));
  let workspace = Workspace::open(&project.path(""), &[], None).unwrap();
  let root = workspace.find(".").unwrap().full;
  // All but the drive and the root of it.
  let left = 1000 - (root.components().count() - 2);
  let down = |levels: usize| vec!["d"; levels].join("/");
  for path in [
    down(left),
    format!("{}/{}", root.display(), down(left)),
    format!("link/{}", down(left - 3)),
    "d/../".repeat(2000) + "a.txt",
  ] {
    assert!(workspace.find(&path).is_ok(), "{path}");
  }
  for path in [
    down(left + 1),
    down(100_000),
    format!("{}/{}", root.display(), down(left + 1)),
    // By its spelling alone it would do.
    format!("link/{}", down(left - 2)),
  ] {
    let refusal = workspace.find(&path).unwrap_err();
    assert!(
      refusal.contains("leads too deep: no tool goes further down than 1000 levels"),
      "{refusal}"
    );
    // The model has written it, so it need not read all of it again.
    assert!(refusal.len() < 400, "{refusal}");
    refused(project.read(&path).await, "leads too deep");
  }
}

#[tokio::test]
async fn path_inside_the_workspace_is_the_same_file_in_every_spelling() {
  let project = Project::with(&[("src/Main.rs", "0")]);
  junction(&project.path("link"), &project.path("src"));
  let full = project.path(r"src\Main.rs");
  let full = full.to_str().unwrap();
  let app = project.path("");
  let app = app.to_str().unwrap().trim_end_matches(['\\', '/']);
  let spellings = [
    "src/Main.rs",
    r"src\Main.rs",
    "./src//Main.rs",
    "SRC/main.RS",
    "src/../src/Main.rs",
    "none/../src/Main.rs",
    "../app/src/Main.rs",
    "link/Main.rs",
    "link/../src/main.rs",
    full,
    &full.to_ascii_uppercase(),
    &full.replace('\\', "/"),
    &full[2..],
    &format!(r"\\?\{full}"),
    &format!(r"\\?\{app}\link\..\src\MAIN.rs"),
    &format!("//?/{}", full.replace('\\', "/")),
  ];
  // Read once. Every other spelling is then known to be the same file.
  succeeds(project.read(full).await);
  for (number, path) in spellings.iter().enumerate() {
    assert_eq!(succeeds(project.read(path).await), format!("1\t{number}\n"), "{path}");
    succeeds(project.edit(path, &number.to_string(), &(number + 1).to_string()).await);
  }
  assert_eq!(project.on_disk("src/Main.rs"), spellings.len().to_string());
  let changes = project.changes();
  assert_eq!(changes.len(), spellings.len());
  assert!(
    changes.iter().all(|change| change.path == "src/Main.rs"),
    "{changes:#?}"
  );
}

#[tokio::test]
async fn path_through_a_symbolic_link_is_followed() {
  let project = Project::with(&[("src/a.txt", "one\n")]);
  let secret = project.folder.path().join("secret.txt");
  fs::write(&secret, "secret\n").unwrap();
  match symlink_file(&secret, project.path("secret.txt")) {
    // ERROR_PRIVILEGE_NOT_HELD: only for administrators, or in developer mode.
    Err(error) if error.raw_os_error() == Some(1314) => {
      eprintln!("skipped: Windows does not let this account make symbolic links");
      return;
    }
    made => made.unwrap(),
  }
  symlink_dir(project.folder.path(), project.path("up")).unwrap();
  symlink_file(project.folder.path().join("gone.txt"), project.path("gone.txt")).unwrap();
  symlink_file("src/a.txt".replace('/', "\\"), project.path("inside.txt")).unwrap();
  let share = secret.to_str().unwrap().replacen(":\\", "$\\", 1);
  symlink_file(format!(r"\\localhost\{share}"), project.path("share.txt")).unwrap();
  let workspace = Workspace::open(&project.path(""), &[], None).unwrap();
  let real = path::plain(&secret.canonicalize().unwrap());
  for path in ["secret.txt", "up/secret.txt"] {
    let place = workspace.find(path).unwrap();
    assert!(place.outside && place.shown == real, "{path}: {place:?}");
  }
  assert!(workspace.find("up/none.txt").unwrap().outside);
  assert!(workspace.find("gone.txt").unwrap().outside);
  refused(project.read("gone.txt").await, "There is no file");
  // It would be found if somebody looked.
  refused(project.read("share.txt").await, "is on a network share");

  // The file at its end is changed, and the link stays one.
  project.change("inside.txt", "one", "1").await;
  assert_eq!(project.on_disk("src/a.txt"), "1\n");
  assert!(project.path("inside.txt").is_symlink());
  assert_eq!(project.changes()[0].path, "src/a.txt");
}

#[tokio::test]
async fn path_with_short_names_is_the_long_one() {
  let project = Project::new();
  let (inside, outside) = (
    project.path("a long folder"),
    project.folder.path().join("outside of it"),
  );
  for folder in [&inside, &outside] {
    fs::create_dir(folder).unwrap();
    fs::write(folder.join("a long name.txt"), "one\n").unwrap();
  }
  let short = |path: &Path| {
    let said = Command::new("cmd")
      .args(["/c", "for", "%I", "in", "("])
      .arg(path)
      .args([")", "do", "@echo", "%~sI"])
      .output()
      .unwrap();
    String::from_utf8(said.stdout).unwrap().trim().to_owned()
  };
  let (inside, outside) = (
    short(&inside.join("a long name.txt")),
    short(&outside.join("a long name.txt")),
  );
  if !inside.ends_with("~1.TXT") {
    eprintln!("skipped: this drive has no short names, only {inside}");
    return;
  }
  let below: Vec<_> = outside.rsplit('\\').take(2).collect();
  let workspace = Workspace::open(&project.path(""), &[], None).unwrap();
  for path in [&outside, &format!("../{}/{}", below[1], below[0])] {
    let place = workspace.find(path).unwrap();
    assert!(
      place.outside && place.shown.ends_with(r"\outside of it\a long name.txt"),
      "{place:?}"
    );
  }
  project.change(&inside, "one", "1").await;
  assert_eq!(project.changes()[0].path, "a long folder/a long name.txt");
}

#[test]
fn path_of_the_workspace_has_to_be_a_folder() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("a.txt");
  fs::write(&file, "").unwrap();
  let open = |workspace: &Path| Workspace::open(workspace, &[], None);
  assert!(open(&file).is_err());
  assert!(open(&folder.path().join("none")).is_err());
  assert!(open(folder.path()).is_ok());
}
