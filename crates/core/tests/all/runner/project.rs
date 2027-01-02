use crate::support::program::here;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::PathBuf;
#[cfg(windows)]
use std::process::Command;
use std::sync::Arc;

use image::{DynamicImage, GenericImageView, ImageFormat};
use serde_json::{Value, json};
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::{Decision, Mode, Need, Offer};
use simpleharness_link::chat::{ChatId, Question, Reply as Answer, What};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::{Contents, Page, Surroundings};
use simpleharness_link::question::{Picked, PlanReply};
use simpleharness_link::server::ServerState;
use simpleharness_link::settings::{Change, General, ServerForm};
use simpleharness_link::tools::{BUILT_IN, BuiltIn, on};
use simpleharness_link::turn::{Ended, Step};

use super::near::{Near, near};
use super::screen::{Screen, is_a_sentence};
#[cfg(windows)]
use crate::paths::raw_junction;
use crate::room::notes::Notes;
use crate::support::files::{junction, native};
use crate::support::model::{Model, Say};
use crate::support::project::edit;
#[cfg(windows)]
use crate::support::share::Share;

const MOST_TEXT: usize = 2 * 1024 * 1024;

struct Looking {
  screen: Screen,
  folder: PathBuf,
  project: String,
}

impl Looking {
  async fn new(near: &Near, files: &[(&str, &str)]) -> Self {
    let folder = near.folder.canonicalize().unwrap();
    fs::create_dir_all(folder.join("repo").join("app")).unwrap();
    let screen = Screen::following(near).await;
    let project = screen.add_project(&folder.join("repo").join("app")).await;
    let looking = Self {
      screen,
      folder,
      project,
    };
    for (path, text) in files {
      looking.write(path, text);
    }
    looking
  }

  fn path(&self, path: &str) -> PathBuf {
    self.folder.join(native(path))
  }

  fn whole(&self, path: &str) -> String {
    native(self.path(path).to_str().unwrap())
  }

  /// It leads to the same file, which would be found if somebody looked.
  fn on_a_share(&self, path: &str) -> String {
    format!(r"\\localhost\{}", self.whole(path).replacen(':', "$", 1))
  }

  fn write(&self, path: &str, contents: impl AsRef<[u8]>) {
    let path = self.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
  }

  async fn surroundings(&self) -> Surroundings {
    match self.screen.ask(Ask::Surroundings(self.project.clone())).await {
      Ok(Reply::Surroundings(surroundings)) => surroundings,
      other => panic!("{other:?}"),
    }
  }

  fn file(&self, path: &str) -> Ask {
    Ask::File {
      project: self.project.clone(),
      path: path.into(),
    }
  }

  async fn page(&self, path: &str) -> Page {
    match self.screen.ask(self.file(path)).await {
      Ok(Reply::File(page)) => page,
      other => panic!("{path}: {other:?}"),
    }
  }

  async fn text(&self, path: &str) -> (String, u64) {
    match self.page(path).await.contents {
      Contents::Text { text, missing } => (text, missing),
      other => panic!("{path}: {other:?}"),
    }
  }

  async fn refused(&self, path: &str) -> Refusal {
    self.screen.refused(self.file(path)).await
  }
}

#[test]
fn runner_tells_the_branch_of_a_project() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(near, &[]).await;
    let branch = async || looking.surroundings().await.branch;
    assert_eq!(branch().await, None);
    let commit = "974b667c3e013c823512197358fd8a60afa2aefb";
    let long = "6f252d39f9f395f55947c9a541fd36e58f54e982ec876121ef6a0edca889ecfb";
    for (head, expected) in [
      ("ref: refs/heads/main\n", Some("main")),
      ("ref: refs/heads/winter/times\r\n", Some("winter/times")),
      ("ref: refs/bisect/bad\n", Some("refs/bisect/bad")),
      (commit, Some("974b667")),
      (long, Some("6f252d3")),
      // What Git 2.56 writes with `--ref-format=reftable`: the name is in there, and not here.
      ("ref: refs/heads/.invalid\n", None),
      ("ref: ", None),
      ("974b667", None),
      ("a secret", None),
      ("", None),
    ] {
      looking.write("repo/.git/HEAD", head);
      assert_eq!(branch().await.as_deref(), expected, "{head:?}");
    }
    fs::remove_dir_all(looking.path("repo/.git")).unwrap();

    looking.write("main/.git/HEAD", "ref: refs/heads/main\n");
    looking.write("main/.git/worktrees/app/HEAD", "ref: refs/heads/tides\n");
    let tides = "main/.git/worktrees/app";
    for (git, expected) in [
      (
        format!("gitdir: {}\n", looking.whole(tides).replace('\\', "/")),
        Some("tides"),
      ),
      (format!("gitdir: ../{tides}\r\n"), Some("tides")),
      ("gitdir: ../main/.git".into(), Some("main")),
      ("gitdir: ../none".into(), None),
      ("gitdir: ".into(), None),
      ("gitdir: NUL".into(), None),
      (format!("gitdir: {}", looking.on_a_share(tides)), None),
      (
        format!("gitdir: {}", looking.on_a_share(tides).replace('\\', "/")),
        None,
      ),
      ("gitdir: //server.invalid/share".into(), None),
      (looking.whole(tides), None),
    ] {
      looking.write("repo/.git", &git);
      assert_eq!(branch().await.as_deref(), expected, "{git:?}");
    }

    let git = looking.path("repo/.git");
    fs::remove_file(&git).unwrap();
    junction(&git, &looking.path("main/.git"));
    assert_eq!(branch().await.as_deref(), Some("main"));
    #[cfg(windows)]
    {
      fs::remove_dir(&git).unwrap();
      let share = looking.on_a_share("main/.git");
      raw_junction(git.to_str().unwrap(), &format!(r"\??\UNC\{}", &share[2..]));
      assert_eq!(branch().await, None);
    }
  });
}

#[cfg(windows)]
#[test]
fn runner_does_not_look_where_the_git_link_of_a_project_leads() {
  near(Arc::new(OfSettings), async |near| {
    let files = [("repo/AGENTS.md", "of the repository"), ("repo/app/a.txt", "one")];
    let looking = Looking::new(near, &files).await;
    let mut share = Share::open().await;
    let git = looking.path("repo/.git");
    raw_junction(git.to_str().unwrap(), &format!(r"\??\UNC\{}\git", &share.path[2..]));
    let expected = Surroundings {
      branch: None,
      instructions: vec![looking.whole("repo/AGENTS.md")],
    };
    assert_eq!(looking.surroundings().await, expected);
    assert_eq!(looking.text("a.txt").await.0, "one");
    assert_eq!(share.came(), [""; 0]);
  });
}

#[test]
fn runner_and_tools_find_a_repository_on_a_share_that_is_trusted() {
  near(Arc::new(OfSettings), async |near| {
    let files = [
      ("main/.git/worktrees/app/HEAD", "ref: refs/heads/tides\n"),
      ("main/.git/worktrees/app/commondir", "../..\n"),
      ("main/.git/info/exclude", "*.log\n"),
      ("repo/app/a.log", ""),
      ("repo/app/a.txt", ""),
    ];
    let mut looking = Looking::new(near, &files).await;
    let share = looking.on_a_share("main");
    if let Err(error) = fs::metadata(&share) {
      eprintln!("skipped: this account cannot open {share}: {error}");
      return;
    }
    looking.write("repo/.git", format!(r"gitdir: {share}\.git\worktrees\app"));

    let model = Model::start([
      Say::call("list_files", json!({})),
      Say::text("Two."),
      Say::call("list_files", json!({})),
      Say::text("One."),
    ])
    .await;
    let account = looking.screen.add_account("Main", &model.url).await;
    let chat = looking.screen.begin(&looking.project, None).await;
    looking.screen.open(chat).await;
    for (turn, branch, listed) in [(1, None, "a.log\na.txt\n"), (2, Some("tides"), "a.txt\n")] {
      assert_eq!(looking.surroundings().await.branch.as_deref(), branch);
      looking.screen.say(chat, &account, "What is there?").await;
      looking.screen.until_ended(chat, turn).await;
      let steps = looking.screen.open[&chat].entries.iter();
      let mut answers = steps.filter_map(|entry| match &entry.what {
        What::Step(Step::ToolResult { answer, .. }) => Some(&*answer.text),
        _ => None,
      });
      assert_eq!(answers.next_back(), Some(listed));
      let trust = Change::Trust {
        project: looking.project.clone(),
        folder: share.clone(),
      };
      looking.screen.change(trust).await;
    }
  });
}

#[test]
fn runner_names_the_instructions_that_an_agent_gets() {
  near(Arc::new(OfSettings), async |near| {
    let files = [
      ("AGENTS.md", "above the repository"),
      ("repo/.git/HEAD", "ref: refs/heads/main\n"),
      ("repo/AGENTS.md", "of the repository"),
      ("repo/secret.md", "not in the project"),
      (
        "repo/app/CLAUDE.md",
        "of the app: @docs/style.md @.env @../secret.md @none.md",
      ),
      ("repo/app/docs/style.md", "the style"),
      ("repo/app/.env", "KEY=1"),
      ("repo/app/src/AGENTS.md", "further down"),
    ];
    let mut looking = Looking::new(near, &files).await;
    let of_the_repository = looking.whole("repo/AGENTS.md");
    let named = looking.surroundings().await.instructions;
    assert_eq!(named, ["CLAUDE.md", "docs/style.md", &of_the_repository]);

    let model = Model::start([Say::text("Yes.")]).await;
    let account = looking.screen.add_account("Main", &model.url).await;
    let chat = looking.screen.begin(&looking.project, None).await;
    looking.screen.open(chat).await;
    looking.screen.say(chat, &account, "Do you know them?").await;
    looking.screen.until_ended(chat, 1).await;
    let told = model.asked()[0].body["messages"][0]["content"]
      .as_str()
      .unwrap()
      .to_owned();
    let told: Vec<_> = told.split("<file path=\"").skip(1).collect();
    assert_eq!(told.len(), named.len());
    for path in &named {
      let (text, _) = looking.text(path).await;
      let whole = format!("{path}\">\n{text}\n</file>");
      assert!(told.iter().any(|file| file.starts_with(&whole)), "{path}: {told:#?}");
    }

    for file in ["repo/AGENTS.md", "repo/app/CLAUDE.md"] {
      fs::remove_file(looking.path(file)).unwrap();
    }
    assert_eq!(looking.surroundings().await.instructions, [""; 0]);
  });
}

#[test]
fn runner_shows_a_file_by_every_path_that_a_tool_takes() {
  near(Arc::new(OfSettings), async |near| {
    let files = [
      ("repo/app/src/Main.rs", "main"),
      ("repo/app/.env", "KEY=1"),
      ("repo/README.md", "above"),
      ("trusted/a.txt", "trusted"),
      ("other/b.txt", "other"),
    ];
    let looking = Looking::new(near, &files).await;
    let trust = Change::Trust {
      project: looking.project.clone(),
      folder: looking.whole("trusted"),
    };
    looking.screen.change(trust).await;
    junction(&looking.path("repo/app/link"), &looking.path("other"));
    let whole = |path| looking.whole(path);
    for (path, shown, said) in [
      ("src/Main.rs", "src/Main.rs".to_owned(), "main"),
      (&native(r".\SRC\none\..\main.rs"), "src/Main.rs".into(), "main"),
      (&whole("repo/app/src/Main.rs"), "src/Main.rs".into(), "main"),
      #[cfg(windows)]
      (
        &format!(r"\\?\{}", whole("repo/app/src/Main.rs")),
        "src/Main.rs".into(),
        "main",
      ),
      (".env", ".env".into(), "KEY=1"),
      ("../README.md", whole("repo/README.md"), "above"),
      (&whole("trusted/a.txt"), whole("trusted/a.txt"), "trusted"),
      (&whole("other/b.txt"), whole("other/b.txt"), "other"),
      ("link/b.txt", whole("other/b.txt"), "other"),
    ] {
      let expected = Page {
        path: shown,
        contents: Contents::Text {
          text: said.into(),
          missing: 0,
        },
      };
      assert_eq!(looking.page(path).await, expected, "{path}");
    }
  });
}

#[test]
fn runner_keeps_its_own_folder_out_of_a_project_around_it() {
  near(Arc::new(OfSettings), async |near| {
    let database = "data/simpleharness.db";
    let read = Say::call("read_file", json!({"path": database}));
    let model = Model::start([read, Say::text("Then not.")]).await;
    let mut screen = Screen::following(near).await;
    let account = screen.add_account("Main", &model.url).await;
    let project = screen.add_project(&near.folder).await;
    let whole = |path: &str| native(&format!("{project}/{path}"));
    for (path, text) in [
      ("CLAUDE.md", "The rules. @data/more.md"),
      ("data/more.md", "The chats."),
      (
        ".agents/skills/open/SKILL.md",
        "---\nname: open\ndescription: For everybody.\n---\n",
      ),
      (
        "data/skill/SKILL.md",
        "---\nname: hidden\ndescription: For nobody.\n---\n",
      ),
    ] {
      let path = PathBuf::from(whole(path));
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, text).unwrap();
    }
    junction(whole(".agents/skills/hidden").as_ref(), whole("data/skill").as_ref());

    let chat = screen.begin(&project, Some(Mode::Write)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Read the chats.").await;
    let question = screen.until_asked(chat).await;
    let mut entries = screen.open[&chat].entries.iter();
    let asked = entries.find(|entry| entry.number == question);
    let What::Asked {
      question: Question::Approval(asked),
      ..
    } = &asked.unwrap().what
    else {
      panic!("{asked:?}")
    };
    let expected = Need::Read {
      path: whole(database),
      outside: true,
      special: None,
    };
    assert_eq!(asked.needs, [expected]);
    assert_eq!(asked.offers, [Offer::File(whole(database))]);
    let reply = Answer::Decision(Decision::Deny { why: None });
    screen.done(Ask::Answer { chat, question, reply }).await;
    screen.until_ended(chat, 1).await;

    let told = model.asked()[0].body.to_string();
    for (text, is_told) in [
      ("The rules.", true),
      ("The chats.", false),
      ("For everybody.", true),
      ("For nobody.", false),
    ] {
      assert_eq!(told.contains(text), is_told, "{text}");
    }

    let looking = Looking {
      screen,
      folder: near.folder.clone(),
      project: project.clone(),
    };
    assert_eq!(looking.surroundings().await.instructions, ["CLAUDE.md"]);
    assert_eq!(looking.page("data/more.md").await.path, whole("data/more.md"));
  });
}

#[test]
fn runner_shows_text_as_far_as_there_is_room() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(near, &[]).await;
    let wide = |text: &str, unit: fn(u16) -> [u8; 2]| -> Vec<u8> {
      let units = text.encode_utf16();
      [0xfeff].into_iter().chain(units).flat_map(unit).collect()
    };
    let show = async |bytes: &[u8]| {
      looking.write("repo/app/a.txt", bytes);
      looking.text("a.txt").await
    };
    let said = "Паром\r\n18:40\r\n";
    for bytes in [
      said.as_bytes().to_vec(),
      format!("\u{feff}{said}").into_bytes(),
      wide(said, u16::to_le_bytes),
      wide(said, u16::to_be_bytes),
    ] {
      assert_eq!(show(&bytes).await, (said.to_owned(), 0));
    }
    assert_eq!(show(b"").await, (String::new(), 0));

    let whole = "x".repeat(MOST_TEXT);
    assert_eq!(show(whole.as_bytes()).await, (whole.clone(), 0));
    let long = format!("a{}", "ж".repeat(MOST_TEXT));
    let (text, missing) = show(long.as_bytes()).await;
    assert_eq!(text.len(), MOST_TEXT - 1);
    assert_eq!(text.len() + missing as usize, long.len());
    assert!(long.starts_with(&text));
    let (text, missing) = show(&wide(&"ж".repeat(MOST_TEXT), u16::to_le_bytes)).await;
    assert_eq!(text.chars().count(), MOST_TEXT / 2 - 1);
    assert_eq!(missing as usize, MOST_TEXT + 2);
  });
}

#[test]
fn runner_shows_a_file_that_another_program_writes() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(near, &[]).await;
    let mut writes = File::create(looking.path("repo/app/run.log")).unwrap();
    let line = "готово\n".as_bytes();
    let (begin, rest) = line.split_at(3);
    writes.write_all(begin).unwrap();
    assert_eq!(looking.text("run.log").await, ("г".to_owned(), 1));
    writes.write_all(rest).unwrap();
    assert_eq!(looking.text("run.log").await, ("готово\n".to_owned(), 0));
  });
}

fn packed(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
  let mut packed = Cursor::new(Vec::new());
  let image = DynamicImage::new_rgb8(width, height);
  image.write_to(&mut packed, format).unwrap();
  packed.into_inner()
}

#[test]
fn runner_shows_pictures_and_says_how_large_the_rest_is() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(near, &[]).await;
    let show = async |bytes: &[u8]| {
      looking.write("repo/app/a.txt", bytes);
      looking.page("a.txt").await.contents
    };
    for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP] {
      let bytes = packed(30, 20, format);
      let Contents::Picture(image) = show(&bytes).await else {
        panic!("{format:?}")
      };
      assert_eq!((&*image.media_type, &*image.bytes), (format.to_mime_type(), &*bytes));
    }
    let mut large = Cursor::new(Vec::new());
    let mut seed = 1_u32;
    let noise = image::RgbImage::from_fn(3000, 1000, |_, _| {
      seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
      let [_, a, b, c] = seed.to_le_bytes();
      image::Rgb([a, b, c])
    });
    noise.write_to(&mut large, ImageFormat::Png).unwrap();
    assert!(large.get_ref().len() > MOST_TEXT);
    let Contents::Picture(image) = show(large.get_ref()).await else {
      panic!("it is a picture")
    };
    let shown = image::load_from_memory(&image.bytes).unwrap();
    assert_eq!(shown.dimensions(), (2576, 858));

    let mut broken = packed(30, 20, ImageFormat::Png);
    broken.truncate(40);
    for bytes in [&broken[..], b"MZ\0\0\xff\xff", b"d\xe9j\xe0 vu"] {
      let bytes_of_it = bytes.len() as u64;
      assert_eq!(show(bytes).await, Contents::Other { bytes: bytes_of_it }, "{bytes:?}");
    }
    looking.write("repo/app/huge.png", packed(30, 20, ImageFormat::Png));
    let huge = File::options()
      .write(true)
      .open(looking.path("repo/app/huge.png"))
      .unwrap();
    let bytes = 128 * 1024 * 1024 + 1;
    huge.set_len(bytes).unwrap();
    assert_eq!(looking.page("huge.png").await.contents, Contents::Other { bytes });
  });
}

#[cfg(not(windows))]
#[test]
fn runner_tells_the_person_why_a_file_is_not_shown() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(near, &[("repo/app/src/a.txt", "one"), ("repo/app/mine.txt", "one")]).await;
    let app = |path: &str| looking.path("repo/app").join(path);
    let _closed = crate::support::files::nobody_opens(&app("mine.txt"));
    junction(&app("one"), &app("two"));
    junction(&app("two"), &app("one"));
    let long = "x".repeat(100_000);
    for (path, because) in [
      ("none.txt", "`none.txt` is not there"),
      ("src/a.txt/b", "is not there"),
      (&looking.whole("none/a.txt"), "is not there"),
      ("src", "`src` is a folder"),
      ("..", "is a folder"),
      ("/dev/null", "`/dev/null` is a device and not a file"),
      ("src/a.txt/..namedfork/rsrc", "a stream inside a file"),
      ("one/a.txt", "a link that cannot be followed"),
      (&"d/".repeat(10_000), "leads deeper than 1000 folders"),
      ("mine.txt", "This Mac does not let you read `mine.txt`"),
      ("a\0b", "cannot be read"),
      (&long, "cannot be read"),
      (&format!("one/{long}"), "a link that cannot be followed"),
    ] {
      let refusal = looking.refused(path).await;
      is_a_sentence(&refusal);
      let said = refusal.told.sentence;
      assert!(said.len() < 500 && said.contains(because), "{path:?}: {said}");
    }
  });
}

#[cfg(windows)]
#[test]
fn runner_tells_the_person_why_a_file_is_not_shown() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(near, &[("repo/app/src/a.txt", "one"), ("repo/app/mine.txt", "one")]).await;
    let app = |path: &str| looking.path("repo/app").join(path);
    let _held = crate::support::files::log_in_use(&app("held.txt"));
    let deny = Command::new("icacls")
      .arg(app("mine.txt"))
      .args(["/deny", "*S-1-1-0:(RD)"])
      .output()
      .unwrap();
    assert!(deny.status.success(), "{deny:?}");
    raw_junction(app("docs").to_str().unwrap(), r"\??\UNC\server.invalid\share");
    fs::create_dir(app("two")).unwrap();
    junction(&app("one"), &app("two"));
    fs::remove_dir(app("two")).unwrap();
    junction(&app("two"), &app("one"));

    let share = looking.on_a_share("repo/app/src/a.txt");
    let below = format!("{}src", &share[..12]);
    let long = "x".repeat(100_000);
    for (path, because) in [
      ("none.txt", "`none.txt` is not there"),
      ("none/none.txt", "is not there"),
      ("src/a.txt/b", "is not there"),
      (&looking.whole("none/a.txt"), "is not there"),
      ("src", "`src` is a folder"),
      (".", "is a folder"),
      ("", "is a folder"),
      ("..", "is a folder"),
      (&share, "is on a network share"),
      (&share.replace('\\', "/"), "is on a network share"),
      (&format!(r"\\?\UNC\{}", &share[2..]), "is on a network share"),
      (&below, "is on a network share"),
      ("//server.invalid/share/a.txt", "is on a network share"),
      ("docs/a.txt", "is on a network share"),
      ("NUL", "is the name of a device"),
      ("src/con", "is the name of a device"),
      (r"\\.\pipe\simpleharness", "is the name of a device"),
      ("src/a.txt:b", "a stream inside a file"),
      ("C:a.txt", "the current folder of the drive"),
      ("one/a.txt", "a link that cannot be followed"),
      (&"d/".repeat(10_000), "leads deeper than 1000 folders"),
      ("held.txt", "Another program has `held.txt` open"),
      ("mine.txt", "Windows does not let you read `mine.txt`"),
      ("a\0b", "cannot be read"),
      (&long, "cannot be read"),
      (&"d/".repeat(900), "is not there"),
      (&format!("//server.invalid/{long}"), "is on a network share"),
      (&format!("NUL/{long}"), "is the name of a device"),
      (&format!("{long}:b"), "a stream inside a file"),
      (&format!("C:{long}"), "the current folder of the drive"),
      (&format!("one/{long}"), "a link that cannot be followed"),
    ] {
      let refusal = looking.refused(path).await;
      is_a_sentence(&refusal);
      let said = refusal.told.sentence;
      assert!(said.len() < 500, "{said}");
      assert!(said.contains(because), "{path:?}: {said}");
      // These words are for a model and not for the person.
      for word in ["workspace", "the user", "Give ", "Take "] {
        assert!(!said.contains(word), "{path:?}: {said}");
      }
    }
  });
}

#[test]
fn runner_looks_only_at_projects_that_it_knows() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(
      near,
      &[("repo/app/a.txt", "one"), ("repo/.git/HEAD", "ref: refs/heads/main")],
    )
    .await;
    let Looking { screen, project, .. } = &looking;
    let elsewhere = [
      looking.whole("repo"),
      looking.on_a_share("repo/app"),
      r"\\server.invalid\share".into(),
      String::new(),
      "x".repeat(100_000),
    ];
    for project in elsewhere {
      for ask in [
        Ask::Surroundings(project.clone()),
        Ask::File {
          project: project.clone(),
          path: "a.txt".into(),
        },
      ] {
        let refusal = screen.refused(ask).await;
        is_a_sentence(&refusal);
        assert!(refusal.told.sentence.starts_with("There is no project"), "{refusal:?}");
        assert!(refusal.told.sentence.len() < 500);
      }
    }

    let chat = screen.begin(project, None).await;
    screen.change(Change::RemoveProject(project.clone())).await;
    assert_eq!(looking.surroundings().await.branch.as_deref(), Some("main"));
    assert_eq!(looking.text("a.txt").await.0, "one");

    fs::remove_dir_all(looking.path("repo/app")).unwrap();
    for ask in [Ask::Surroundings(project.clone()), looking.file("a.txt")] {
      let refusal = screen.refused(ask).await;
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.contains("is no longer there"), "{refusal:?}");
    }
    screen.done(Ask::Delete(chat)).await;
    assert!(
      looking
        .refused("a.txt")
        .await
        .told
        .sentence
        .starts_with("There is no project")
    );
  });
}

fn ordinary_calls(nobody: ChatId) -> [(&'static str, Value); 34] {
  [
    ("list_files", json!({})),
    ("search", json!({"pattern": "one"})),
    ("read_file", json!({"path": "a.txt"})),
    ("edit_file", edit("a.txt", "one", "two")),
    ("write_file", json!({"path": "b.txt", "content": "b"})),
    (
      "apply_patch",
      json!({"patch": "*** Begin Patch\n*** Add File: c.txt\n+three\n*** End Patch"}),
    ),
    (
      "run_command",
      json!({"command": here("[Console]::In.ReadLine(); Start-Sleep 600", "read; sleep 600"), "run_in_background": true}),
    ),
    ("send_to_task", json!({"task": 1, "text": "hello"})),
    ("task_output", json!({"task": 1})),
    ("list_tasks", json!({})),
    ("stop_task", json!({"task": 1})),
    ("terminal_output", json!({})),
    ("send_to_terminal", json!({"text": "hello"})),
    ("web_search", json!({"query": "ferries"})),
    ("web_fetch", json!({"url": "https://ferries.invalid/"})),
    ("browser", json!({"code": "await page.goto('https://example.com/');"})),
    ("ask_user", json!({"questions": [{"question": "Which one?"}]})),
    ("present_plan", json!({"title": "Look", "plan": "At all."})),
    (
      "update_plan",
      json!({"plan": [{"step": "Look.", "status": "in_progress"}]}),
    ),
    ("skill", json!({"skill": "greet"})),
    ("list_mcp_resources", json!({})),
    ("read_mcp_resource", json!({"server": "notes", "uri": "notes://a"})),
    ("delegate", json!({"agent": "Scripted", "task": "Say hello."})),
    ("helpers", json!({})),
    ("list_chats", json!({})),
    ("chat_history", json!({"search": "all"})),
    (
      "start_chat",
      json!({"name": "Harbour", "brief": "Look at the harbour."}),
    ),
    ("hold_file", json!({"files": ["d.txt"], "reason": "I write it."})),
    ("worktree_add", json!({"branch_name": "winter"})),
    ("worktree_delete", json!({"branch_name": "winter"})),
    ("send_message", json!({"chat": nobody, "message": "Hello?"})),
    (
      "schedule",
      json!({"action": "plan", "message": "Look again.", "at": "09:00"}),
    ),
    ("find_tools", json!({"query": "note 7"})),
    ("call_tool", json!({"name": "notes__note_7", "arguments": {}})),
  ]
}

async fn allow_all(screen: &mut Screen, chat: ChatId) -> [Vec<String>; 2] {
  let called = |tool: String| {
    if tool == "notes__note_7" {
      "call_tool".into()
    } else {
      tool
    }
  };
  let [mut asked, mut failed] = [Vec::new(), Vec::new()];
  let mut calls = Vec::new();
  let mut heard = 0;
  loop {
    screen.until(|screen| screen.open[&chat].entries.len() > heard).await;
    let entry = screen.open[&chat].entries[heard].clone();
    heard += 1;
    match entry.what {
      What::Asked {
        question: Question::Approval(approval),
        ..
      } => {
        asked.push(called(approval.call.tool));
        screen.allow(chat, entry.number).await;
      }
      What::Asked { question, .. } => {
        let picked = Picked {
          words: Some("The second.".into()),
          ..Picked::default()
        };
        let answer = Ask::Answer {
          chat,
          question: entry.number,
          reply: match question {
            Question::Plan(_) => Answer::Plan(PlanReply::Start { allow_edits: false }),
            Question::NewChat(_) => Answer::Dropped,
            _ => Answer::Picked(vec![picked]),
          },
        };
        screen.done(answer).await;
      }
      What::Step(Step::ToolCall(call)) => calls.push((call.id, called(call.tool))),
      What::Step(Step::ToolResult { id, answer }) if answer.failed => {
        let (_, tool) = calls.iter().find(|(call, _)| *call == id).unwrap();
        failed.push(tool.clone());
      }
      What::Ended(ended) => {
        assert_eq!(ended, Ended::Done);
        assert_eq!(calls.len(), ordinary_calls(chat).len());
        return [asked, failed];
      }
      _ => {}
    }
  }
}

#[test]
fn runner_offers_the_built_in_tools_of_the_settings_and_asks_as_they_say() {
  let modes = [Mode::Read, Mode::Write, Mode::Autopilot];
  near(Arc::new(OfSettings), async |near| {
    let script = (1..).step_by(2).take(modes.len()).flat_map(|nobody| {
      let calls = ordinary_calls(nobody).into_iter().flat_map(|(tool, arguments)| {
        // The next one that the model hears is the helper.
        let helper = (tool == "delegate").then(|| Say::text("Hello."));
        [Say::call(tool, arguments)].into_iter().chain(helper)
      });
      calls.chain([Say::text("Done.")])
    });
    let model = Model::start(script).await;
    let notes = Notes::start().await;
    let mut screen = Screen::following(near).await;
    let account = screen.add_account("Main", &model.url).await;
    let server = ServerForm {
      server: notes.server(),
      typed: Default::default(),
    };
    screen.change(Change::AddServer(server)).await;
    let is_ready = |screen: &Screen| {
      let servers = screen.servers.as_ref().unwrap();
      servers
        .iter()
        .any(|server| matches!(server.state, ServerState::Ready { .. }))
    };
    screen.until(is_ready).await;

    for mode in modes {
      let folder = near.folder.join(format!("{mode:?}"));
      fs::create_dir_all(folder.join(".agents/skills/greet")).unwrap();
      fs::write(folder.join("a.txt"), "one\n").unwrap();
      let skill = "---\nname: greet\ndescription: How to greet.\n---\nSay hello.";
      fs::write(folder.join(".agents/skills/greet/SKILL.md"), skill).unwrap();
      let project = screen.add_project(&folder).await;
      let nobody = screen.begin(&project, Some(mode)).await;
      let chat = screen.begin(&project, Some(mode)).await;
      assert_eq!(chat, nobody + 1);
      screen.open(chat).await;
      screen.say(chat, &account, "Use all of them.").await;
      let [mut asked, failed] = allow_all(&mut screen, chat).await;
      assert_eq!(
        failed,
        [
          // The person has opened none.
          "terminal_output",
          "send_to_terminal",
          "web_fetch",
          "browser",
          "start_chat",
          // The project has no repository.
          "worktree_add",
          "worktree_delete",
          "send_message"
        ],
        "{mode:?}"
      );
      let asks = |tool: &BuiltIn| match tool.asks_up_to {
        // It asks in the middle of its script, for which there is no browser here.
        _ if tool.name == "browser" => false,
        _ if tool.name == "send_to_terminal" => false,
        None => false,
        Some(Mode::Read) => mode == Mode::Read,
        Some(_) => mode != Mode::Autopilot,
      };
      let switched_off = General::default();
      let mut expected: Vec<_> = on(&switched_off).filter(asks).map(|tool| tool.name).collect();
      expected.sort_unstable();
      asked.sort_unstable();
      assert_eq!(asked, expected, "{mode:?}");
    }

    let offered = model.asked()[0].body["tools"].as_array().unwrap().clone();
    let text = |tool: &Value, field: &str| tool["function"][field].as_str().unwrap().to_owned();
    let mut names: BTreeSet<_> = offered.iter().map(|tool| text(tool, "name")).collect();
    let find = offered.iter().find(|tool| text(tool, "name") == "find_tools").unwrap();
    let on_demand = text(find, "description");
    let on_demand = on_demand.split('`').skip(1).step_by(2);
    names.extend(on_demand.filter(|name| !name.contains("__")).map(str::to_owned));
    let listed: Vec<_> = on(&General::default()).map(|tool| tool.name.to_owned()).collect();
    assert_eq!(names.len(), listed.len());
    assert_eq!(names, listed.into_iter().collect());
  });
}

#[test]
fn runner_has_the_built_in_tools_in_the_order_of_the_settings() {
  let rows = BUILT_IN.chunk_by(|one, other| one.asks_up_to == other.asks_up_to);
  let rows: Vec<_> = rows.map(|row| row[0].asks_up_to).collect();
  assert_eq!(rows, [None, Some(Mode::Read), Some(Mode::Write)]);
}
