use serde::{Deserialize, Serialize};
use simpleharness_link::scripts as shown;
use simpleharness_link::scripts::{Only, Want};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;

use crate::settings::secrets::{can_be_name, is_same_name};

pub const MOST: usize = 12;
const LONGEST: usize = 200;

/// The last two are only there for a manifest that names them, for of the others none can do harm by itself.
pub const PARTS: [&str; 8] = ["args", "you", "chat", "store", "show", "AppError", "chats", "project"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uses {
  #[serde(default)]
  pub agents: bool,
  pub chat: Option<OfChat>,
  pub opens_chats: bool,
  pub project: Option<OfProject>,
  /// What was kept before there were any has none.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub secrets: Vec<Secret>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secret {
  pub name: String,
  pub purpose: String,
}

impl Secret {
  pub fn new(name: &str, purpose: &str) -> Result<Self, Told> {
    can_be_name(name)?;
    let is_good = !purpose.trim().is_empty()
      && purpose.chars().count() <= LONGEST
      && written_out(purpose) == purpose
      && !purpose.contains(['\n', '\t']);
    match is_good {
      true => Ok(Self {
        name: name.into(),
        purpose: purpose.into(),
      }),
      false => Err(told!("script.no_purpose", name)),
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfChat {
  Read,
  Send,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfProject {
  pub read: Vec<Pattern>,
  pub write: Vec<Pattern>,
  pub run: Vec<Program>,
}

/// `*` and `?` stay within a name, `**` stands for any number of folders, and all other signs for themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Pattern(String);

impl Pattern {
  pub fn new(text: &str) -> Result<Self, Told> {
    let is_name = |name: &str| !matches!(name, "" | "." | "..") && (name == "**" || !name.contains("**"));
    let is_good = text.chars().count() <= LONGEST
      && !text.contains(['\\', ':', '"', '<', '>', '|'])
      && written_out(text) == text
      && !text.contains(['\n', '\t'])
      && text.split('/').all(is_name);
    match is_good {
      true => Ok(Self(text.into())),
      false => Err(told!("script.no_pattern", pattern = cut(text))),
    }
  }

  /// Also one that leaves out the shortest names, `**/??*`: that is as good as every file, and the person has to know.
  pub fn is_every(&self) -> bool {
    let is_any = |name: &str| name.contains('*') && name.chars().all(|sign| matches!(sign, '*' | '?'));
    let mut names = self.0.split('/');
    names.clone().all(is_any) && names.any(|name| name == "**")
  }

  /// `path` counts from the project, and is as the disk spells it.
  pub fn takes_in(&self, path: &str) -> bool {
    let path: Vec<_> = path.split('/').collect();
    // How many names of the path the pattern can have taken so far.
    let mut taken = vec![false; path.len() + 1];
    taken[0] = true;
    let mut names = self.0.split('/').peekable();
    while let Some(name) = names.next() {
      if name == "**" {
        // At the end it means what is in the folder, and not the folder.
        let least = usize::from(names.peek().is_none());
        let first = taken.iter().position(|taken| *taken).unwrap_or(taken.len());
        for (count, taken) in taken.iter_mut().enumerate() {
          *taken = count >= first + least;
        }
      } else {
        for (count, own) in path.iter().enumerate().rev() {
          taken[count + 1] = taken[count] && fits(name, own);
        }
        taken[0] = false;
      }
    }
    taken[path.len()]
  }
}

/// Only the letters of ASCII count as the same in both cases. Of others a disk can tell apart what Unicode takes for one, such
/// as the long `ſ` from `s`.
pub fn fits(pattern: &str, name: &str) -> bool {
  let (pattern, name): (Vec<_>, Vec<_>) = (pattern.chars().collect(), name.chars().collect());
  let (mut at, mut own, mut star) = (0, 0, None);
  while own < name.len() {
    match pattern.get(at) {
      Some('*') => {
        star = Some((at, own));
        at += 1;
      }
      Some(sign) if *sign == '?' || sign.eq_ignore_ascii_case(&name[own]) => (at, own) = (at + 1, own + 1),
      _ => {
        let Some((place, taken)) = star else { return false };
        star = Some((place, taken + 1));
        (at, own) = (place + 1, taken + 1);
      }
    }
  }
  pattern[at..].iter().all(|sign| *sign == '*')
}

impl TryFrom<String> for Pattern {
  type Error = Told;

  fn try_from(text: String) -> Result<Self, Told> {
    Self::new(&text)
  }
}

impl From<Pattern> for String {
  fn from(pattern: Pattern) -> Self {
    pattern.0
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Program(String);

impl Program {
  pub fn new(text: &str) -> Result<Self, Told> {
    let name = text.split(' ').next().unwrap_or_default();
    let is_in_name = |letter: char| letter.is_ascii_alphanumeric() || "._-+".contains(letter);
    let is_good = text.chars().count() <= LONGEST
      && name.starts_with(|first: char| first.is_ascii_alphanumeric())
      && name.chars().all(is_in_name)
      && text.split(' ').all(|word| !word.is_empty())
      && !text.contains(['"', '\'', '`', ';', '|', '&', '<', '>', '^', '\n', '\t'])
      && written_out(text) == text;
    match is_good {
      true => Ok(Self(text.into())),
      false => Err(told!("script.no_program", program = cut(text))),
    }
  }

  fn words(&self) -> Vec<&str> {
    self.0.split(' ').collect()
  }

  fn takes_in(&self, words: &[&str]) -> bool {
    words.starts_with(&self.words())
  }

  fn only(&self) -> Option<Only> {
    known(&self.words())
  }
}

impl TryFrom<String> for Program {
  type Error = Told;

  fn try_from(text: String) -> Result<Self, Told> {
    Self::new(&text)
  }
}

impl From<Program> for String {
  fn from(program: Program) -> Self {
    program.0
  }
}

fn cut(text: &str) -> String {
  let mut letters = text.chars();
  let shown: String = letters.by_ref().take(60).collect();
  let more = if letters.next().is_some() { "…" } else { "" };
  written_out(&(shown + more)).into_owned()
}

const LOG: &[&str] = &[
  "--oneline",
  "--stat",
  "--shortstat",
  "--numstat",
  "--name-only",
  "--name-status",
  "--all",
  "--branches",
  "--tags",
  "--remotes",
  "--merges",
  "--no-merges",
  "--first-parent",
  "--reverse",
  "--graph",
  "--decorate",
  "--no-decorate",
  "--abbrev-commit",
  "-i",
  "-n",
  "-z",
  "--",
  "--max-count=",
  "--skip=",
  "--since=",
  "--after=",
  "--until=",
  "--before=",
  "--author=",
  "--committer=",
  "--grep=",
  "--date=",
  "--format=",
  "--pretty=",
  "--abbrev=",
  "--decorate=",
];
const DESCRIBE: &[&str] = &[
  "--tags",
  "--all",
  "--long",
  "--always",
  "--first-parent",
  "--abbrev=",
  "--match=",
  "--exclude=",
];
const TAG: &[&str] = &[
  "-l",
  "--list",
  "-n",
  "-i",
  "--merged",
  "--no-merged",
  "--contains",
  "--no-contains",
  "--points-at",
  "--sort=",
  "--format=",
  "-a",
  "--annotate",
  "-m",
  "--message=",
];
const STATUS: &[&str] = &[
  "-s",
  "--short",
  "-b",
  "--branch",
  "--porcelain",
  "--porcelain=",
  "--untracked-files",
  "--untracked-files=",
  "--ignored",
  "-u",
  "-uno",
  "-uall",
  "-z",
  "--",
];
const BRANCH: &[&str] = &[
  "--show-current",
  "-a",
  "--all",
  "-r",
  "--remotes",
  "-v",
  "-vv",
  "--merged",
  "--no-merged",
  "--sort=",
  "--format=",
  "-l",
  "--list",
];

/// With others, such as `signature`, git starts a program.
const FIELDS: &[&str] = &[
  "refname",
  "objecttype",
  "objectname",
  "upstream",
  "HEAD",
  "author",
  "authorname",
  "authoremail",
  "authordate",
  "committer",
  "committername",
  "committeremail",
  "committerdate",
  "tagger",
  "taggername",
  "taggeremail",
  "taggerdate",
  "creator",
  "creatordate",
  "subject",
  "body",
  "contents",
];

/// `*` in front of it means what the tag points to.
fn is_field(text: &str) -> bool {
  let text = text.strip_prefix('*').unwrap_or(text);
  FIELDS.contains(&text.split(':').next().unwrap_or_default())
}

fn has_only_fields(format: &str) -> bool {
  let mut rest = format.split("%(").skip(1);
  rest.all(|rest| rest.split_once(')').is_some_and(|(field, _)| is_field(field)))
}

fn sorts_by_a_field(key: &str) -> bool {
  let key = key.strip_prefix('-').unwrap_or(key);
  let is_version = ["version:", "v:"].iter().find_map(|begins| key.strip_prefix(begins));
  is_field(is_version.unwrap_or(key))
}

/// It holds only if git is told to run nothing by itself, see [`QUIET_GIT`]. What prints the text of a file is not in here, for that
/// can be one with keys.
pub fn known(words: &[&str]) -> Option<Only> {
  let ["git", command, given @ ..] = words else {
    return None;
  };
  let (only, all) = match *command {
    "log" => (Only::ReadHistory, LOG),
    "describe" => (Only::ReadHistory, DESCRIBE),
    "tag" => (Only::AddTags, TAG),
    "status" => (Only::ReadState, STATUS),
    "branch" => (Only::ListBranches, BRANCH),
    _ => return None,
  };
  // A name behind `git branch` makes one of it, unless it is to list them.
  let takes_names = *command != "branch" || given.iter().any(|word| ["-l", "--list"].contains(word));
  let mut is_message = false;
  let is_known = |word: &&str| {
    if std::mem::take(&mut is_message) {
      return true;
    }
    is_message = *command == "tag" && *word == "-m";
    if !word.starts_with('-') {
      return takes_names && is_a_name(word);
    }
    let is_number = word[1..].bytes().all(|digit| digit.is_ascii_digit()) && word.len() > 1;
    let (option, value) = match word.split_once('=') {
      Some((option, value)) => (format!("{option}="), value),
      None => (String::from(*word), ""),
    };
    let is_good = match (*command, &*option) {
      ("tag" | "branch", "--format=") => has_only_fields(value),
      ("tag" | "branch", "--sort=") => sorts_by_a_field(value),
      // `%G` has git start `gpg`.
      _ => !value.contains("%G"),
    };
    is_number && *command == "log" || all.contains(&&*option) && is_good
  };
  given.iter().all(is_known).then_some(only)
}

/// `:` would name what is in a file.
fn is_a_name(word: &str) -> bool {
  !word.is_empty()
    && word
      .chars()
      .all(|letter| letter.is_alphanumeric() || "._/~^@{}-+*?".contains(letter))
}

/// A folder of a project can look like a repository, and its `config` can name programs that git starts for these commands. It can
/// also have a format or an order for them that needs `gpg`, so there is none.
pub const QUIET_GIT: [(&str, &str); 23] = [
  ("GIT_CONFIG_COUNT", "10"),
  ("GIT_CONFIG_KEY_0", "safe.bareRepository"),
  ("GIT_CONFIG_VALUE_0", "explicit"),
  ("GIT_CONFIG_KEY_1", "core.fsmonitor"),
  ("GIT_CONFIG_VALUE_1", "false"),
  ("GIT_CONFIG_KEY_2", "core.hooksPath"),
  ("GIT_CONFIG_VALUE_2", "/dev/null"),
  ("GIT_CONFIG_KEY_3", "log.showSignature"),
  ("GIT_CONFIG_VALUE_3", "false"),
  ("GIT_CONFIG_KEY_4", "tag.gpgSign"),
  ("GIT_CONFIG_VALUE_4", "false"),
  ("GIT_CONFIG_KEY_5", "tag.forceSignAnnotated"),
  ("GIT_CONFIG_VALUE_5", "false"),
  ("GIT_CONFIG_KEY_6", "gpg.program"),
  ("GIT_CONFIG_VALUE_6", "/dev/null"),
  ("GIT_CONFIG_KEY_7", "gpg.openpgp.program"),
  ("GIT_CONFIG_VALUE_7", "/dev/null"),
  ("GIT_CONFIG_KEY_8", "gpg.x509.program"),
  ("GIT_CONFIG_VALUE_8", "/dev/null"),
  ("GIT_CONFIG_KEY_9", "gpg.ssh.program"),
  ("GIT_CONFIG_VALUE_9", "/dev/null"),
  ("GIT_OPTIONAL_LOCKS", "0"),
  // What is missing in a repository git would get from where that says, and by a program that it names.
  ("GIT_NO_LAZY_FETCH", "1"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
  Not,
  ForAnything,
  Only(Only),
  /// The person was told what little it does, and with these arguments that is not known.
  ButNotSo,
}

impl Uses {
  pub fn parts(&self) -> Vec<&'static str> {
    let is_here = |part: &&str| match *part {
      "chats" => self.opens_chats,
      "project" => self.project.is_some(),
      _ => true,
    };
    PARTS.into_iter().filter(is_here).collect()
  }

  pub fn may_read(&self, path: &str) -> bool {
    self.project.iter().any(|project| takes_in(&project.read, path))
  }

  pub fn reads(&self) -> Vec<String> {
    let reads = self.project.iter().flat_map(|project| &project.read);
    reads.map(|pattern| pattern.0.clone()).collect()
  }

  pub fn may_change(&self, path: &str) -> bool {
    self.project.iter().any(|project| takes_in(&project.write, path))
  }

  pub fn may_run(&self, words: &[&str]) -> Named {
    let programs = self.project.iter().flat_map(|project| &project.run);
    let named: Vec<_> = programs.filter(|program| program.takes_in(words)).collect();
    if named.is_empty() {
      return Named::Not;
    }
    if named.iter().any(|program| program.only().is_none()) {
      return Named::ForAnything;
    }
    known(words).map_or(Named::ButNotSo, Named::Only)
  }

  pub fn may_use(&self, secret: &str) -> bool {
    self.secrets.iter().any(|named| is_same_name(&named.name, secret))
  }

  pub fn names_program(&self, program: &str) -> bool {
    let mut programs = self.project.iter().flat_map(|project| &project.run);
    programs.any(|named| named.words()[0] == program)
  }

  pub fn wants_nothing(&self) -> bool {
    self.wants().is_empty()
  }

  /// First what can do harm in whichever mode.
  pub fn wants(&self) -> Vec<Want> {
    let project = self.project.clone().unwrap_or_default();
    let run = project.run.iter().map(|program| {
      Want::Run(shown::Program {
        command: program.0.clone(),
        only: program.only(),
      })
    });
    let (harmful, harmless): (Vec<_>, Vec<_>) = run.partition(|want| want.can_do_harm(Default::default()));
    let files = |patterns: &[Pattern]| {
      let shown = patterns.iter().map(|pattern| shown::Pattern {
        pattern: pattern.0.clone(),
        now: None,
      });
      (!patterns.is_empty()).then(|| shown::Files {
        patterns: shown.collect(),
        every: patterns.iter().any(Pattern::is_every),
        now: None,
      })
    };
    let (every, some) = match files(&project.write) {
      Some(files) if files.every => (Some(Want::Change(files)), None),
      files => (None, files.map(Want::Change)),
    };
    let chat = |wanted: OfChat, want: Want| (self.chat == Some(wanted)).then_some(want);
    let secrets = self.secrets.iter().map(|secret| shown::Secret {
      name: secret.name.clone(),
      purpose: secret.purpose.clone(),
    });
    let secrets: Vec<_> = secrets.collect();
    let mut wants = harmful;
    wants.extend(self.agents.then_some(Want::Agents));
    wants.extend((!secrets.is_empty()).then_some(Want::Secrets(secrets)));
    wants.extend(every);
    wants.extend(chat(OfChat::Send, Want::TellAgent));
    wants.extend(harmless);
    wants.extend(some);
    wants.extend(self.opens_chats.then_some(Want::OpenChats));
    wants.extend(chat(OfChat::Read, Want::ReadChat));
    wants.extend(files(&project.read).map(Want::Read));
    wants
  }

  pub fn new_since(&self, before: &Self) -> Self {
    let old = before.project.clone().unwrap_or_default();
    let patterns = |new: &[Pattern], old: &[Pattern]| -> Vec<Pattern> {
      let has_every = old.iter().any(Pattern::is_every);
      let new = new.iter().filter(|pattern| !has_every && !old.contains(pattern));
      new.cloned().collect()
    };
    let is_new = |program: &&Program| {
      let covers = |old: &Program| old.only().is_none() && old.takes_in(&program.words());
      !old.run.contains(program) && !old.run.iter().any(covers)
    };
    Self {
      chat: self.chat.filter(|chat| Some(*chat) > before.chat),
      agents: self.agents && !before.agents,
      opens_chats: self.opens_chats && !before.opens_chats,
      project: self.project.as_ref().map(|project| OfProject {
        read: patterns(&project.read, &old.read),
        write: patterns(&project.write, &old.write),
        run: project.run.iter().filter(is_new).cloned().collect(),
      }),
      secrets: {
        let new = self.secrets.iter().filter(|secret| !before.may_use(&secret.name));
        new.cloned().collect()
      },
    }
  }

  pub fn wants_more_than(&self, before: &Self) -> bool {
    !self.new_since(before).wants_nothing()
  }
}

/// A path that does not count from the project is whole, and only a pattern for every file takes it in.
/// For [`Uses::reads`] of a run that is over.
pub fn one_takes_in(reads: &[String], path: &str) -> bool {
  let patterns: Vec<_> = reads.iter().filter_map(|text| Pattern::new(text).ok()).collect();
  takes_in(&patterns, path)
}

fn takes_in(patterns: &[Pattern], path: &str) -> bool {
  let is_whole = path.starts_with('/') || path.contains([':', '\\']);
  let mut patterns = patterns.iter();
  patterns.any(|pattern| pattern.is_every() || !is_whole && pattern.takes_in(path))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn pattern(text: &str) -> Pattern {
    Pattern::new(text).unwrap_or_else(|why| panic!("{why}"))
  }

  fn uses(read: &[&str], write: &[&str], run: &[&str]) -> Uses {
    let patterns = |all: &[&str]| all.iter().map(|text| pattern(text)).collect();
    Uses {
      project: Some(OfProject {
        read: patterns(read),
        write: patterns(write),
        run: run.iter().map(|text| Program::new(text).unwrap()).collect(),
      }),
      ..Uses::default()
    }
  }

  #[test]
  fn script_pattern_takes_in_what_it_says_and_nothing_beside_it() {
    for (text, inside, outside) in [
      (
        "docs/**",
        &["docs/a.md", "DOCS/A.md", "docs/a/b/c.md", "docs/.a"][..],
        &[
          "docs",
          "docs-old/a.md",
          "docs2/a",
          "a/docs/b",
          "doc/a",
          "docſ/a.md",
          "docs.md",
        ][..],
      ),
      (
        "*.toml",
        &["a.toml", ".toml", "A.TOML"],
        &["src/a.toml", "a.toml/b", "a.tom", "a.toml.bak"],
      ),
      (
        "CHANGELOG.md",
        &["changelog.md"],
        &["CHANGELOG.md/a", "a/CHANGELOG.md", "CHANGELOG.md2", "CHANGELOG-md"],
      ),
      (
        "src/**/*.rs",
        &["src/a.rs", "src/a/b/c.rs"],
        &["src/a.rsx", "a.rs", "src.rs", "srcs/a.rs"],
      ),
      ("**/a/*", &["a/b", "x/a/b", "x/y/a/b"], &["a", "a/b/c", "xa/b"]),
      ("a?c/*", &["abc/x", "a\u{e9}c/x"], &["ac/x", "abbc/x", "a/c/x"]),
      ("a*b*c", &["abc", "aXbYc", "abbcbc"], &["ab", "abcd", "a/bc"]),
      ("app/[slug]/{a,b}", &["app/[slug]/{a,b}"], &["app/s/a", "app/s/{a,b}"]),
      ("Ünter/*", &["Ünter/a"], &["ünter/a", "UNTER/a"]),
    ] {
      for path in inside {
        assert!(pattern(text).takes_in(path), "{text}: {path}");
      }
      for path in outside {
        assert!(!pattern(text).takes_in(path), "{text}: {path}");
      }
      assert!(!pattern(text).is_every());
    }
    for text in [
      "**", "**/*", "*/**", "**/**", "**/?*", "**/*?", "**/**/?*", "?*/**", "**/??*", "**/*?*",
    ] {
      let pattern = pattern(text);
      assert!(pattern.is_every(), "{text}");
      let uses = uses(&[], &[text], &[]);
      let wants = uses.wants();
      assert!(wants[0].can_do_harm(Default::default()), "{text}: {wants:?}");
    }
    for text in ["*", "?", "**/?", "*/*", "**/a*", "**/*.md"] {
      assert!(!pattern(text).is_every(), "{text}");
    }
    // It would take years with each star tried in every place.
    let many = pattern(&"*a".repeat(90));
    assert!(!many.takes_in(&"a".repeat(5000).replace("aa", "ab")));
  }

  #[test]
  fn script_pattern_that_leads_elsewhere_or_hides_something_is_none() {
    for text in [
      "",
      "/",
      "/etc",
      "..",
      "../a",
      "docs/../src/**",
      "docs/..",
      "./docs",
      "docs/",
      "docs//a",
      r"docs\**",
      "C:/Windows/**",
      "a.txt:stream",
      "docs/a**",
      "***",
      "do\u{200b}cs/**",
      "txt.\u{202e}exe",
      "a\nb",
      "a\tb",
      &"a".repeat(201),
    ] {
      let why = Pattern::new(text).unwrap_err();
      assert_eq!(why.key, "script.no_pattern", "{text:?}");
      assert!(!why.sentence.contains('\u{202e}') && why.sentence.len() < 300);
    }
    assert!(Pattern::new(&"a".repeat(200)).is_ok());
  }

  #[test]
  fn script_reads_and_changes_only_what_it_names() {
    let uses = uses(&["docs/**"], &["CHANGELOG.md"], &[]);
    assert!(uses.may_read("docs/a.md") && !uses.may_change("docs/a.md"));
    assert!(uses.may_change("CHANGELOG.md") && !uses.may_read("CHANGELOG.md"));
    let every = self::uses(&["**"], &[], &[]);
    let anywhere = self::uses(&["**/a.md", "**/docs/**", "*/shared/docs/*"], &[], &[]);
    for trusted in [
      r"C:\code\shared\docs\a.md",
      "/code/shared/docs/a.md",
      "/shared/docs/a.md",
    ] {
      assert!(!uses.may_read(trusted) && !anywhere.may_read(trusted), "{trusted}");
      assert!(every.may_read(trusted) && !every.may_change(trusted), "{trusted}");
    }
    assert!(!Uses::default().may_read("docs/a.md"));
  }

  #[test]
  fn script_runs_a_program_only_as_it_names_it() {
    let uses = uses(&[], &[], &["git log", "node scripts/notes.js"]);
    for words in [
      &["git"][..],
      &["git", "push"],
      &["git", "status", "log"],
      &["git", "-c", "core.pager=calc", "log"],
      &["git", "--exec-path=.", "log"],
      &["git", "log; del *"],
      &["git", "log&del"],
      &["git", "LOG"],
      &["git log"],
      &["git log", "log"],
      &["Git", "log"],
      &["git.exe", "log"],
      &["./git", "log"],
      &[r"C:\evil\git", "log"],
      &["git ", "log"],
      &["node"],
      &["node", "scripts/notes.js.evil"],
      &["node", "-e", "scripts/notes.js"],
      &["npm", "run", "git", "log"],
      &[""],
      &[],
    ] {
      assert_eq!(uses.may_run(words), Named::Not, "{words:?}");
    }
    let harmless = Named::Only(Only::ReadHistory);
    for words in [
      &["git", "log"][..],
      &["git", "log", "--oneline", "v0.4.0..HEAD"],
      &["git", "log", "-n", "5", "--format=%H %s", "--", "src/main.rs"],
      &["git", "log", "-20", "--since=2 weeks ago", "origin/main~3"],
    ] {
      assert_eq!(uses.may_run(words), harmless, "{words:?}");
    }
    for words in [
      &["git", "log", "--output=.git/hooks/pre-commit"][..],
      &["git", "log", "--output", "a"],
      &["git", "log", "-p"],
      &["git", "log", "--patch"],
      &["git", "log", "--ext-diff"],
      &["git", "log", "--textconv"],
      &["git", "log", "--show-signature"],
      &["git", "log", "--format=%G?"],
      &["git", "log", "-L1,5:.env"],
      &["git", "log", "HEAD:.env"],
      &["git", "log", "--onelin"],
      &["git", "log", "--oneline=x"],
      &["git", "log", ""],
      &["git", "log", "a b"],
    ] {
      assert_eq!(uses.may_run(words), Named::ButNotSo, "{words:?}");
    }
    assert_eq!(
      uses.may_run(&["node", "scripts/notes.js", "; del *"]),
      Named::ForAnything
    );
    assert!(uses.names_program("git") && !uses.names_program("npm"));
  }

  #[test]
  fn script_program_is_harmless_only_with_the_arguments_that_are_known() {
    for (words, only) in [
      ("git tag", Some(Only::AddTags)),
      ("git tag v0.4.1", Some(Only::AddTags)),
      ("git tag --list v*", Some(Only::AddTags)),
      ("git tag -d v0.4.0", None),
      ("git tag -f v0.4.0", None),
      ("git tag -s v1", None),
      ("git tag -F notes.md v1", None),
      ("git status --short", Some(Only::ReadState)),
      ("git branch --show-current", Some(Only::ListBranches)),
      ("git branch --list release/*", Some(Only::ListBranches)),
      ("git branch next", None),
      ("git branch -D main", None),
      ("git tag --sort=-version:refname", Some(Only::AddTags)),
      ("git tag --sort=*committerdate", Some(Only::AddTags)),
      (
        "git tag --format=%(refname:short)%(*objectname)%(contents:subject)",
        Some(Only::AddTags),
      ),
      (
        "git branch --format=%(refname:short)%09%(HEAD)",
        Some(Only::ListBranches),
      ),
      ("git tag --format=%(signature)", None),
      ("git tag --format=%(refname)%(*signature:grade)", None),
      ("git tag --format=%(refname)%%(signature)", None),
      ("git tag --format=%(refname", None),
      ("git tag --sort=signature", None),
      ("git tag --sort=-*signature:key", None),
      ("git tag --sort=v:signature", None),
      ("git branch --format=%(signature:signer)", None),
      ("git branch --sort=-signature", None),
      ("git branch --sort=", None),
      ("git describe --tags --abbrev=0", Some(Only::ReadHistory)),
      ("git describe --dirty", None),
      ("git diff", None),
      ("git show", None),
      ("git push", None),
      ("git", None),
      ("powershell", None),
      ("npx", None),
    ] {
      assert_eq!(Program::new(words).unwrap().only(), only, "{words}");
    }
    let message = ["git", "tag", "-a", "v1", "-m", "-d; %G? of \"it\""];
    assert_eq!(known(&message), Some(Only::AddTags));
    assert_eq!(known(&["git", "tag", "-m", "a", "-d", "v1"]), None);
  }

  #[test]
  fn script_program_has_a_name_and_no_path_and_no_shell_signs() {
    for text in [
      "",
      " git",
      "git  log",
      "git log ",
      "./gradlew",
      r"C:\tools\a.exe",
      "scripts/build",
      "git log; del *",
      "git log && a",
      "git log | a",
      "a > b",
      "node -e \"1\"",
      "node -e '1'",
      "git\tlog",
      "git\nlog",
      "gi\u{200b}t log",
      "-git",
      &format!("git {}", "a".repeat(200)),
    ] {
      assert_eq!(Program::new(text).unwrap_err().key, "script.no_program", "{text:?}");
    }
    for text in [
      "npm run build:all",
      "python3.12 -m http.server",
      "g++ -O2",
      "cargo test --all",
    ] {
      assert!(Program::new(text).is_ok(), "{text}");
    }
  }

  #[test]
  fn script_wants_first_what_can_do_harm() {
    let mut uses = uses(&["docs/**", "*.toml"], &["**"], &["git log", "node a.js"]);
    (uses.chat, uses.opens_chats) = (Some(OfChat::Send), true);
    let kinds: Vec<_> = uses
      .wants()
      .iter()
      .map(|want| match want {
        Want::Run(program) => program.command.clone(),
        Want::Change(files) => format!("changes {}", files.every),
        Want::Read(files) => format!("reads {}", files.patterns.len()),
        other => format!("{other:?}"),
      })
      .collect();
    assert_eq!(
      kinds,
      [
        "node a.js",
        "changes true",
        "TellAgent",
        "git log",
        "OpenChats",
        "reads 2"
      ]
    );
    assert!(Uses::default().wants_nothing());
    assert!(self::uses(&[], &[], &[]).wants_nothing());
  }

  #[test]
  fn script_asks_again_for_all_that_is_more_than_before() {
    let before = Uses {
      chat: Some(OfChat::Read),
      ..uses(&["docs/**"], &["a.md"], &["git log", "node a.js"])
    };
    assert!(!before.wants_more_than(&before));
    let less = uses(&["docs/**"], &[], &["node a.js --fast"]);
    assert!(!less.wants_more_than(&before));
    for more in [
      uses(&["docs/**", "src/**"], &[], &[]),
      uses(&["**"], &[], &[]),
      uses(&[], &["docs/**"], &[]),
      uses(&[], &[], &["git log --output=a"]),
      uses(&[], &[], &["git"]),
      uses(&[], &[], &["node"]),
      uses(&[], &[], &["node b.js"]),
      Uses {
        chat: Some(OfChat::Send),
        ..Uses::default()
      },
      Uses {
        opens_chats: true,
        ..Uses::default()
      },
    ] {
      assert!(more.wants_more_than(&before), "{more:?}");
    }
    let every = uses(&["**"], &["**"], &[]);
    assert!(!uses(&["src/**"], &["a"], &[]).wants_more_than(&every));
  }

  #[test]
  fn script_asks_again_for_another_secret_and_not_for_other_words_about_it() {
    let secrets = |all: &[(&str, &str)]| Uses {
      secrets: all
        .iter()
        .map(|(name, purpose)| Secret::new(name, purpose).unwrap())
        .collect(),
      ..Uses::default()
    };
    let before = secrets(&[("TOKEN", "a")]);
    assert!(!secrets(&[("TOKEN", "b")]).wants_more_than(&before));
    let more = secrets(&[("TOKEN", "a"), ("OTHER", "b")]);
    assert!(more.wants_more_than(&before) && !before.wants_more_than(&more));
    assert!(before.wants()[0].can_do_harm(Default::default()));
    assert!(before.may_use("TOKEN") && !before.may_use("OTHER"));
    let agents = Uses {
      agents: true,
      ..Uses::default()
    };
    assert!(agents.wants_more_than(&Uses::default()));
    assert_eq!(agents.wants(), [Want::Agents]);
    assert!(!agents.wants_more_than(&agents));
    let as_before = r#"{"chat":null,"opens_chats":false,"project":null}"#;
    assert_eq!(serde_json::from_str::<Uses>(as_before).unwrap(), Uses::default());
  }

  #[test]
  fn script_uses_are_kept_and_read_back_whole() {
    let mut uses = uses(&["docs/**"], &["a.md"], &["git log"]);
    uses.secrets.push(Secret::new("TOKEN", "a").unwrap());
    let kept = serde_json::to_string(&uses).unwrap();
    assert_eq!(serde_json::from_str::<Uses>(&kept).unwrap(), uses);
    let wrong = kept.replace("docs/**", "../**");
    assert!(serde_json::from_str::<Uses>(&wrong).is_err());
  }
}
