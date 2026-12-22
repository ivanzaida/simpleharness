//! What a window can look at: the surroundings of a project and its files.

use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use image::{DynamicImage, GenericImageView, ImageFormat};
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::{Contents, Page, Surroundings};
use simpleharness_link::settings::Change;

use super::near::{Near, near};
use super::screen::{Screen, is_a_sentence};
use crate::paths::raw_junction;
use crate::support::model::{Model, Say};
use crate::support::project::junction;

const MOST_TEXT: usize = 2 * 1024 * 1024;

/// A window that looks at the project `repo/app`. Beside the repository there is room for other folders.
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
    self.folder.join(path.replace('/', "\\"))
  }

  /// Whole, as people write it.
  fn whole(&self, path: &str) -> String {
    let path = self.path(path).to_str().unwrap().to_owned();
    path.trim_start_matches(r"\\?\").to_owned()
  }

  /// The same on a share of this computer. It would be found if somebody looked.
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

    // A worktree, as Git writes it, also with `--relative-paths`, and a submodule.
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

    // Links lead there as well.
    let git = looking.path("repo/.git");
    fs::remove_file(&git).unwrap();
    junction(&git, &looking.path("main/.git"));
    assert_eq!(branch().await.as_deref(), Some("main"));
    fs::remove_dir(&git).unwrap();
    let share = looking.on_a_share("main/.git");
    raw_junction(git.to_str().unwrap(), &format!(r"\??\UNC\{}", &share[2..]));
    assert_eq!(branch().await, None);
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
      (r".\SRC\none\..\main.rs", "src/Main.rs".into(), "main"),
      (&whole("repo/app/src/Main.rs"), "src/Main.rs".into(), "main"),
      (
        &format!(r"\\?\{}", whole("repo/app/src/Main.rs")),
        "src/Main.rs".into(),
        "main",
      ),
      // The person's own, wherever it is and whatever is in it.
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
    // The limit is in the middle of a character, and that one is missing whole.
    let long = format!("a{}", "ж".repeat(MOST_TEXT));
    let (text, missing) = show(long.as_bytes()).await;
    assert_eq!(text.len(), MOST_TEXT - 1);
    assert_eq!(text.len() + missing as usize, long.len());
    assert!(long.starts_with(&text));
    // In bytes of the file, whatever they are as UTF-8.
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
    // The rest of the second letter is on its way.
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
      // What it is, its contents decide.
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
    // One that is larger than the text could be is read whole all the same, and made smaller.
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
    let huge = OpenOptions::new()
      .write(true)
      .open(looking.path("repo/app/huge.png"))
      .unwrap();
    let bytes = 128 * 1024 * 1024 + 1;
    huge.set_len(bytes).unwrap();
    assert_eq!(looking.page("huge.png").await.contents, Contents::Other { bytes });
  });
}

#[test]
fn runner_tells_the_person_why_a_file_is_not_shown() {
  near(Arc::new(OfSettings), async |near| {
    let looking = Looking::new(near, &[("repo/app/src/a.txt", "one"), ("repo/app/mine.txt", "one")]).await;
    let app = |path: &str| looking.path("repo/app").join(path);
    let _held = OpenOptions::new()
      .write(true)
      .create(true)
      .truncate(true)
      .share_mode(0)
      .open(app("held.txt"))
      .unwrap();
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
      ("src/con.txt", "is the name of a device"),
      (r"\\.\pipe\simpleharness", "is the name of a device"),
      ("src/a.txt:b", "a stream inside a file"),
      ("C:a.txt", "the current folder of the drive"),
      ("one/a.txt", "a link that cannot be followed"),
      ("held.txt", "Another program has `held.txt` open"),
      ("mine.txt", "Windows does not let you read `mine.txt`"),
      ("a\0b", "cannot be read"),
    ] {
      let refusal = looking.refused(path).await;
      is_a_sentence(&refusal);
      let said = refusal.sentence;
      assert!(said.contains(because), "{path:?}: {said}");
      // Those are for a model.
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
        assert!(refusal.sentence.starts_with("There is no project"), "{refusal:?}");
      }
    }

    // Its chats stay when it is taken from the settings, and with them what there is to see.
    let chat = screen.begin(project, None).await;
    screen.change(Change::RemoveProject(project.clone())).await;
    assert_eq!(looking.surroundings().await.branch.as_deref(), Some("main"));
    assert_eq!(looking.text("a.txt").await.0, "one");

    fs::remove_dir_all(looking.path("repo/app")).unwrap();
    for ask in [Ask::Surroundings(project.clone()), looking.file("a.txt")] {
      let refusal = screen.refused(ask).await;
      is_a_sentence(&refusal);
      assert!(refusal.sentence.contains("is no longer there"), "{refusal:?}");
    }
    screen.done(Ask::Delete(chat)).await;
    assert!(
      looking
        .refused("a.txt")
        .await
        .sentence
        .starts_with("There is no project")
    );
  });
}
