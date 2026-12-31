use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use simpleharness_core::commands::{Commands, OfProject, SoFar};
use simpleharness_core::tools::path::OwnData;
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::commands::{Command, Offered, Whose};
use simpleharness_link::question::Who;
use tempfile::TempDir;

use crate::support::files::native;
use crate::support::files::{junction, nobody_opens};
use crate::support::work::thread_time;

/// What this system says to whoever may not open a file.
const CLOSED: &str = if cfg!(windows) {
  "another process"
} else {
  "Permission denied"
};

const APP: &str = "repo/packages/app";

struct Place {
  folder: TempDir,
  trusted: Vec<PathBuf>,
}

impl Place {
  fn new(files: &[(&str, &str)]) -> Self {
    let place = Self {
      folder: tempfile::tempdir().unwrap(),
      trusted: Vec::new(),
    };
    for folder in ["repo/.git", APP, "elsewhere", "home", "data"] {
      fs::create_dir_all(place.path(folder)).unwrap();
    }
    files.iter().for_each(|(path, text)| place.write(path, text));
    place
  }

  fn with_skills(skills: &[(&str, &str)]) -> Self {
    let place = Self::new(&[]);
    for (name, text) in skills {
      place.write(&skill(name), text);
    }
    place
  }

  fn path(&self, path: &str) -> PathBuf {
    let folder = self.folder.path().canonicalize().unwrap();
    folder.join(native(path))
  }

  fn shown(&self, path: &str) -> String {
    self.path(path).to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
  }

  fn write(&self, path: &str, text: impl AsRef<[u8]>) {
    let path = self.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
  }

  fn commands(&self) -> OfProject {
    OfProject {
      project: self.path(APP),
      trusted: self.trusted.clone(),
      data: OwnData::new(self.path("data"), Vec::new()),
      home: Some(self.path("home")),
      worktree: None,
    }
  }

  fn offered(&self) -> Vec<Offered> {
    self.commands().offered()
  }

  fn one(&self) -> Offered {
    let offered = self.offered();
    let [one] = &offered[..] else { panic!("{offered:?}") };
    one.clone()
  }

  fn told(&self, name: &str, words: &str) -> Result<String, String> {
    let offered = self.offered().into_iter().find(|offered| offered.name == name);
    let Offered { name, file, .. } = offered.unwrap_or_else(|| panic!("no {name}"));
    let text = format!("/{name} {words}");
    let told = self
      .commands()
      .told(&Command::Skill { name, file }, &text, &SoFar::default());
    told.map_err(|why| why.sentence)
  }
}

fn skill(name: &str) -> String {
  format!("{APP}/.claude/skills/{name}/SKILL.md")
}

fn why_not(offered: &Offered) -> &str {
  &offered
    .why_not
    .as_ref()
    .unwrap_or_else(|| panic!("{offered:?}"))
    .sentence
}

#[test]
fn slash_offers_skills_and_commands_with_whose_they_are() {
  let place = Place::new(&[
    (
      &skill("release"),
      "---\nname: release\ndescription: Publishes it\n---\nTag it.",
    ),
    (
      &skill("mine"),
      "---\ndescription: Only by name\ndisable-model-invocation: true\n---\nDo it.",
    ),
    (
      &skill("theirs"),
      "---\ndescription: No\nuser-invocable: false\n---\nDo it.",
    ),
    (&skill("first"), "\n\n## The first line \n\nAnd more."),
    (
      "repo/packages/app/.claude/commands/deploy/site.md",
      "Build the site.\n\nThen copy it.",
    ),
    (
      "repo/packages/app/.claude/commands/status.MD",
      "---\nname: not this\ndescription: Says what is going on\n---\nNow: !`git status`",
    ),
    ("repo/packages/app/.claude/commands/notes.txt", "no command"),
    ("repo/packages/app/.claude/commands/.hidden.md", "no command"),
    (
      "repo/packages/app/.agents/skills/a/SKILL.md",
      "---\nname: a\ndescription: a\n---\na",
    ),
    ("repo/.codex/skills/b/SKILL.md", "---\nname: b\ndescription: b\n---\nb"),
    ("repo/.claude/commands/b.md", "Another b."),
    ("home/.claude/commands/commit.md", "Write a message."),
    (
      "home/.agents/skills/A/SKILL.md",
      "---\nname: A\ndescription: another a\n---\na",
    ),
    (
      "home/.agents/skills/plan/SKILL.md",
      "---\ndescription: Plans a trip\n---\nPlan.",
    ),
  ]);
  let offered = place.offered();
  let shown: Vec<_> = offered
    .iter()
    .map(|one| (&*one.name, &*one.description, one.whose.clone(), one.has_commands))
    .collect();
  let above = || Whose::Above(place.shown("repo"));
  let expected = [
    ("a", "a", Whose::Project, false),
    ("first", "The first line", Whose::Project, false),
    ("mine", "Only by name", Whose::Project, false),
    ("release", "Publishes it", Whose::Project, false),
    ("status", "Says what is going on", Whose::Project, true),
    ("deploy:site", "Build the site.", Whose::Project, false),
    ("b", "b", above(), false),
    ("plan", "Plans a trip", Whose::Person, false),
    ("commit", "Write a message.", Whose::Person, false),
  ];
  assert_eq!(shown, expected);
  assert!(offered.iter().all(|one| one.why_not.is_none()), "{offered:?}");
  let file = |name: &str| offered.iter().find(|one| one.name == name).unwrap().file.clone();
  assert_eq!(file("release"), place.shown(&skill("release")));
  assert_eq!(
    file("deploy:site"),
    place.shown("repo/packages/app/.claude/commands/deploy/site.md")
  );
}

#[test]
fn slash_shows_every_name_on_one_line_and_none_that_hides_something() {
  let front = |name: &str| format!("---\nname: {name}\ndescription: d\n---\nDo it.");
  let long = "x".repeat(300);
  for (name, shown) in [
    ("Release Notes", "Release Notes"),
    ("a/b", "a/b"),
    ("../../etc", "../../etc"),
    ("\"two\\nlines\"", "two lines"),
    ("re\u{202e}esa\u{200b}el", "reesael"),
    (
      "\u{645}\u{631}\u{62d}\u{628}\u{627}",
      "\u{645}\u{631}\u{62d}\u{628}\u{627}",
    ),
    ("plan", "plan"),
    ("''", "folder"),
    ("\u{200b}\u{202e}", "folder"),
  ] {
    let place = Place::with_skills(&[("folder", &front(name))]);
    let one = place.one();
    assert_eq!((one.name.as_str(), one.why_not.as_ref()), (shown, None), "{name}");
    let told = place.told(shown, "now").unwrap();
    assert!(
      told.contains("What the user has written behind the name:\n\nnow"),
      "{told}"
    );
  }
  let place = Place::with_skills(&[("folder", &front(&long))]);
  let one = place.one();
  assert_eq!(why_not(&one), "its name is longer than 64 characters");
  assert_eq!(one.name, format!("{}\u{2026}", &long[..63]));
  assert!(
    place
      .told(&one.name, "")
      .unwrap_err()
      .contains("cannot be used: its name")
  );
}

#[test]
fn slash_takes_front_matter_as_people_write_it() {
  for (text, name, description) in [
    (
      "\u{feff}---\r\nname: a\r\ndescription: On Windows\r\n---\r\n\r\nDo it.\r\n".to_owned(),
      "a",
      "On Windows".to_owned(),
    ),
    ("Only a text.".into(), "folder", "Only a text.".into()),
    ("---\nname: a\n---\n\n# Title #1\nDo it.".into(), "a", "Title #1".into()),
    (
      format!("---\nname: a\ndescription: {}\n---\nDo it.", "word ".repeat(1000)),
      "a",
      format!("{}\u{2026}", "word ".repeat(1000)[..999].trim_end()),
    ),
    (
      "---\nname: a\ndescription: \u{646}\u{634}\u{631} \u{625}\u{635}\u{62f}\u{627}\u{631}\u{202e}\n---\nDo it."
        .into(),
      "a",
      "\u{646}\u{634}\u{631} \u{625}\u{635}\u{62f}\u{627}\u{631}".into(),
    ),
  ] {
    let place = Place::with_skills(&[("folder", &text)]);
    let one = place.one();
    assert_eq!((&*one.name, &*one.description), (name, &*description));
    assert_eq!(one.why_not, None);
    assert!(!place.told(name, "").unwrap().contains("---"), "only its text");
  }

  let million = format!("---\ndescription: a\n{}", "x: 1\n".repeat(200_000));
  for (text, why) in [
    (
      "---\nname: a\nno field\n---\nDo it.".as_bytes(),
      "line 3 is no `name: value`",
    ),
    (
      b"---\nname: \"a\n---\nDo it.",
      "the quotes of `name` do not close at its end",
    ),
    (
      b"---\nname: a\ndescription: 'a\n---\nDo it.",
      "the quotes of `description` do not close at its end",
    ),
    (b"---\nname: a\n---\n\n \n", "there is no text in it"),
    (b"", "there is no text in it"),
    (b"---\nname: a\n", "its front matter does not end with `---`"),
    (million.as_bytes(), "its front matter does not end with `---`"),
    (b"\xff\xfe-\0-\0-\0", "it is not UTF-8 text"),
  ] {
    let place = Place::new(&[]);
    place.write(&skill("folder"), text);
    let one = place.one();
    assert_eq!(why_not(&one), why);
    let told = place.told(&one.name, "").unwrap_err();
    assert_eq!(told, format!("`/{}` cannot be used: {why}", one.name));
  }
}

#[test]
fn slash_brings_in_nothing_that_an_agent_would_have_to_ask_for() {
  let mut place = Place::new(&[
    ("elsewhere/secret/SKILL.md", "---\nname: secret\n---\nLIGHTHOUSE"),
    ("elsewhere/more/secret.md", "LIGHTHOUSE"),
    ("repo/packages/app/.claude/commands/.env.md", "LIGHTHOUSE"),
    ("repo/packages/app/.claude/commands/prod.env/a.md", "Do it."),
    ("repo/packages/app/.ssh/a/SKILL.md", "LIGHTHOUSE"),
    ("data/hidden/SKILL.md", "LIGHTHOUSE"),
  ]);
  place.write("repo/packages/app/.claude/commands/id_rsa.md", "Not a key.");
  for (link, target) in [
    (".claude/skills/out", "elsewhere/secret"),
    (".claude/skills/data", "data/hidden"),
    (".claude/skills/keys", "repo/packages/app/.ssh/a"),
    (".claude/commands/more", "elsewhere/more"),
  ] {
    let link = place.path(&format!("{APP}/{link}"));
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    junction(&link, &place.path(target));
  }
  let reasons = |place: &Place| -> Vec<(String, Option<String>)> {
    let offered = place.offered();
    assert!(!format!("{offered:?}").contains("LIGHTHOUSE"), "{offered:?}");
    let reasons = offered.into_iter();
    reasons
      .map(|one| (one.name, one.why_not.map(|why| why.sentence)))
      .collect()
  };
  let out = || Some("it is a link that leads out of the project".to_owned());
  let keys = || Some("it is called like a file with keys".to_owned());
  let expected = [
    ("data", out()),
    ("a", keys()),
    ("out", out()),
    ("id_rsa", keys()),
    ("more", out()),
    ("prod.env:a", None),
  ];
  let expected: Vec<_> = expected.map(|(name, why)| (name.to_owned(), why)).into();
  assert_eq!(reasons(&place), expected);
  for name in ["out", "a", "more"] {
    assert!(place.told(name, "").unwrap_err().contains("cannot be used"));
  }

  place.trusted = vec![place.path("elsewhere")];
  let offered = place.offered();
  let usable = offered.iter().filter(|one| one.why_not.is_none());
  let usable: Vec<_> = usable.map(|one| &*one.name).collect();
  assert_eq!(usable, ["secret", "more:secret", "prod.env:a"]);
}

#[test]
fn slash_offers_the_first_of_a_name_and_every_reason() {
  let good = |what: &str| format!("---\nname: tidy\ndescription: {what}\n---\nDo it.");
  let place = Place::new(&[
    (&skill("tidy"), "---\nname: \"tidy\n---\nDo it."),
    ("repo/.claude/skills/tidy/SKILL.md", &good("of the repository")),
    ("home/.claude/skills/tidy/SKILL.md", &good("mine")),
  ]);
  let offered = place.offered();
  let shown: Vec<_> = offered
    .iter()
    .map(|one| (&*one.description, one.why_not.is_some()))
    .collect();
  assert_eq!(shown, [("", true), ("of the repository", false)]);
}

#[test]
fn slash_offers_five_hundred_at_once() {
  let place = Place::new(&[]);
  for number in 0..500 {
    let text = format!(
      "---\nname: skill-{number}\ndescription: What it does\n---\n{}",
      "Do it.\n".repeat(300)
    );
    place.write(&skill(&format!("{number:03}")), text);
  }
  assert_eq!(place.offered().len(), 500);
  let began = thread_time();
  assert_eq!(place.offered().len(), 500);
  let took = thread_time() - began;
  println!("500 skills in {took:?}");
  assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn slash_gives_a_skill_whole_with_the_words_of_the_person() {
  let text =
    "---\nname: release\ndescription: a\n---\n\n# Steps\n\nFor $ARGUMENTS, see ${CLAUDE_SKILL_DIR}/notes.md.\n";
  let place = Place::with_skills(&[("release", text), ("now", "Look: !`git status`\n\nThen say it.")]);
  let folder = place.shown(&format!("{APP}/.claude/skills/release"));
  let told = place.told("release", "only a \"patch\"\nfor $1").unwrap();
  assert_eq!(
    told,
    format!(
      "/release only a \"patch\"\nfor $1\n\nThe skill `release` is in `{folder}`. A relative path in it begins there. The user \
       has picked this for the message above. So it is loaded already, and you do what it says. What the user has written \
       behind the name stands in it where it belongs.\n\n<skill>\n# Steps\n\nFor only a \"patch\"\nfor $1, see \
       {folder}/notes.md.\n</skill>"
    )
  );
  let told = place.told("release", "").unwrap();
  assert!(
    told.contains("For , see") && !told.contains("behind the name"),
    "{told}"
  );

  let told = place.told("now", "in German").unwrap();
  assert!(
    told.contains("Look: !`git status`"),
    "it stands there as it was: {told}"
  );
  assert!(told.contains("None of them was run.") && told.contains("run it yourself with `run_command`"));
  assert!(
    told.ends_with("</skill>\n\nWhat the user has written behind the name:\n\nin German"),
    "{told}"
  );
}

#[test]
fn slash_gives_a_command_of_ones_own_and_says_where_it_is() {
  let file = "repo/packages/app/.claude/commands/deploy/site.md";
  let place = Place::new(&[(file, "Copy it to $1 and to $2.")]);
  let told = place.told("deploy:site", "\"the server\" b").unwrap();
  assert!(told.starts_with(&format!(
    "/deploy:site \"the server\" b\n\nThe command `deploy:site` is in `{}`.",
    place.shown(file)
  )));
  assert!(
    told.ends_with("<skill>\nCopy it to the server and to b.\n</skill>"),
    "{told}"
  );
}

#[test]
fn slash_reads_a_skill_anew_when_it_goes() {
  let place = Place::with_skills(&[("a", "First."), ("b", "Other.")]);
  let command = Command::Skill {
    name: "a".into(),
    file: place.shown(&skill("a")),
  };
  let told = || {
    let told = place.commands().told(&command, "/a", &SoFar::default());
    told.map_err(|why| why.sentence)
  };
  assert!(told().unwrap().contains("\nFirst.\n"));
  place.write(&skill("a"), "Second.");
  assert!(told().unwrap().contains("\nSecond.\n"));

  let file = place.path(&skill("a"));
  let held = nobody_opens(&file);
  let why = told().unwrap_err();
  assert!(
    why.starts_with("`/a` cannot be used: ") && why.contains(CLOSED),
    "{why}"
  );
  drop(held);
  place.write(&skill("a"), "---\nname: a\n");
  assert!(told().unwrap_err().contains("does not end with `---`"));
  fs::remove_file(&file).unwrap();
  assert_eq!(
    told().unwrap_err(),
    format!("`/a` is no longer there: `{}`", place.shown(&skill("a")))
  );
}

#[test]
fn slash_reads_no_file_that_is_not_offered() {
  let place = Place::new(&[
    ("elsewhere/a.md", "LIGHTHOUSE"),
    ("repo/packages/app/notes.md", "LIGHTHOUSE"),
  ]);
  for file in ["elsewhere/a.md", "repo/packages/app/notes.md"] {
    let command = Command::Skill {
      name: "a".into(),
      file: place.shown(file),
    };
    let why = place
      .commands()
      .told(&command, "/a", &SoFar::default())
      .unwrap_err()
      .sentence;
    assert!(why.contains("no longer there") && !why.contains("LIGHTHOUSE"), "{why}");
  }
}

#[test]
fn slash_cuts_a_skill_that_is_too_long_and_says_so() {
  let long = format!("Begin.\n{}", "x".repeat(300_000));
  let place = Place::with_skills(&[("long", &long)]);
  let told = place.told("long", "now").unwrap();
  let missing = long.len() - 256 * 1024;
  let cut = format!(
    "[Cut here: {missing} more bytes are in `{}`.]",
    place.shown(&skill("long"))
  );
  assert!(told.contains(&cut), "{}", &told[told.len() - 400..]);
  assert!(told.ends_with("\n\nnow"));
}

#[test]
fn slash_review_names_what_the_chat_has_changed() {
  let place = Place::new(&[]);
  let edited = |path: &str, from: Option<&str>, how, lines: Option<(u64, u64)>| Edited {
    path: path.into(),
    from: from.map(Into::into),
    how,
    lines: lines.map(|(added, removed)| Lines { added, removed }),
    who: Who {
      agent: "Codex".into(),
      helper_of: None,
      helper: None,
      script: None,
    },
  };
  let told = |changed: &[Edited]| {
    let chat = SoFar {
      changed_files: changed.to_vec(),
      ..SoFar::default()
    };
    let told = place
      .commands()
      .told(&Command::Review, "/review the tests first", &chat);
    told.unwrap()
  };
  let changed = [
    edited("src/a.rs", None, How::Changed, Some((3, 1))),
    edited("src/b.rs", None, How::New, None),
    edited("c.rs", Some("old/c.rs"), How::Changed, None),
    edited("d.rs", None, How::Deleted, Some((0, 9))),
  ];
  let review = told(&changed);
  assert!(review.starts_with("/review the tests first\n\nThe user wants you to review"));
  assert!(
    review.ends_with(
      "\n- `src/a.rs`, changed, 3 lines added and 1 removed\n- `src/b.rs`, new\n- `c.rs`, moved from `old/c.rs`\n- `d.rs`, \
       deleted, 0 lines added and 9 removed"
    ),
    "{review}"
  );
  let many = vec![edited("a.rs", None, How::New, None); 205];
  assert!(told(&many).ends_with("\n- `a.rs`, new\n- and 5 more"));
  assert!(told(&[]).contains("no file was changed here"));
}
