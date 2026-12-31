//! Mostly the names of a file and of its folders tell, so they have to be those of the real place.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use simpleharness_link::approval::Special;

use super::{is_nothing_there, plain};

const FOLDERS: [&str; 15] = [
  ".git",
  // Of the commands in it the person is asked before they run, but one of their own can change its code without that.
  ".simpleharness",
  ".claude",
  ".codex",
  ".agents",
  ".aws",
  ".vscode",
  ".idea",
  ".cursor",
  ".husky",
  ".githooks",
  ".cargo",
  ".devcontainer",
  ".yarn",
  ".mvn",
];

/// A worktree in one of these, `.claude/worktrees/<name>`, is a project like any other. Claude Code sees it so too.
const WITH_WORKTREES: [&str; 4] = [".claude", ".codex", ".cursor", ".simpleharness"];

const FILES: [&str; 40] = [
  ".gitconfig",
  ".gitmodules",
  ".mcp.json",
  ".claude.json",
  ".devcontainer.json",
  "pyrightconfig.json",
  ".envrc",
  ".bashrc",
  ".bash_profile",
  ".bash_login",
  ".bash_aliases",
  ".bash_logout",
  ".profile",
  ".zshrc",
  ".zprofile",
  ".zshenv",
  ".zlogin",
  ".zlogout",
  ".npmrc",
  ".yarnrc",
  ".yarnrc.yml",
  ".pnp.cjs",
  ".pnp.loader.mjs",
  ".pnpmfile.cjs",
  "bunfig.toml",
  ".bunfig.toml",
  ".bazelrc",
  ".bazelversion",
  ".bazeliskrc",
  ".pre-commit-config.yaml",
  "lefthook.yml",
  "lefthook.yaml",
  ".lefthook.yml",
  ".lefthook.yaml",
  "gradle-wrapper.properties",
  "maven-wrapper.properties",
  ".ripgreprc",
  "desktop.ini",
  "autorun.inf",
  // It names the folder that the app opens on.
  "data-folder.json",
];

/// Windows looks at the icon that such a file names as soon as somebody opens the folder. If that is on the server of
/// a stranger, they get the person's sign-in. For a theme it is a picture (CVE-2024-21320).
const SHOWN_WITH_AN_ICON: [&str; 9] = [
  ".url",
  ".website",
  ".lnk",
  ".pif",
  ".scf",
  ".library-ms",
  ".searchconnector-ms",
  ".theme",
  ".search-ms",
];

/// By what git 2.56 knows a repository: the first and the second of them, or the first and the last two.
const PARTS: [&str; 4] = ["HEAD", "commondir", "objects", "refs"];
const HEAD: usize = 0;
const COMMONDIR: usize = 1;
const OBJECTS: usize = 2;
const REFS: usize = 3;

/// A patch can name a thousand files, each a thousand folders deep. Known by its whole path, and not by its name and
/// the folder it is in, every folder would take gigabytes, or minutes to be found again.
pub(crate) struct Together<'a> {
  /// What the paths begin in is number 0.
  numbers: HashMap<(usize, &'a OsStr), usize>,
  /// By that number, one bit for each of the [`PARTS`].
  brought: Vec<u8>,
}

impl<'a> Together<'a> {
  /// The files have to be real places [in capitals](Self::capital).
  pub fn of(files: &'a [PathBuf]) -> Self {
    let mut numbers = HashMap::new();
    let mut brought = vec![0];
    for file in files {
      let mut folder = 0;
      let mut names = file.iter().peekable();
      while let Some(name) = names.next() {
        // A folder of these names is none of the first two. The others may be files for git.
        let first = if names.peek().is_none() { HEAD } else { OBJECTS };
        if let Some(part) = (first..PARTS.len()).find(|part| name.eq_ignore_ascii_case(PARTS[*part])) {
          brought[folder] |= 1 << part;
        }
        folder = *numbers.entry((folder, name)).or_insert_with(|| {
          brought.push(0);
          brought.len() - 1
        });
      }
    }
    Self { numbers, brought }
  }

  /// For Windows, two names are one if they are the same in capital letters.
  pub fn capital(path: &Path) -> PathBuf {
    path.to_string_lossy().to_uppercase().into()
  }

  /// The innermost folder first.
  fn on_the_way(&self, file: &Path) -> Vec<u8> {
    let capital = Self::capital(file);
    let mut folder = Some(0);
    let brought = capital.iter().map(|name| {
      let brought = folder.map_or(0, |folder| self.brought[folder]);
      folder = folder.and_then(|folder| self.numbers.get(&(folder, name)).copied());
      brought
    });
    let mut brought: Vec<_> = brought.collect();
    brought.reverse();
    brought
  }
}

/// `full` is the real place, and `shown` the same path for the person. It looks at the disk.
pub(super) fn runs(full: &Path, shown: &str, call: &Together) -> Option<Special> {
  let names: Vec<_> = full.iter().map(|name| name.to_string_lossy()).collect();
  let is = |at: usize, wanted: &str| names.get(at).is_some_and(|name| name.eq_ignore_ascii_case(wanted));
  let mut at = 0;
  while at < names.len() {
    let is_worktree = at + 3 < names.len() && is(at + 1, "worktrees");
    if is_worktree && WITH_WORKTREES.iter().any(|folder| is(at, folder)) {
      // On to its name, for Cargo and git look for theirs in every folder above the one they are in.
      at += 2;
      continue;
    }
    if FOLDERS.iter().any(|folder| is(at, folder)) {
      return Some(Special::Runs(names[at].to_string()));
    }
    if is(at, ".config") && is(at + 1, "git") {
      return Some(Special::Runs(format!("{}/{}", names[at], names[at + 1])));
    }
    at += 1;
  }
  let name = names.last()?;
  let small = name.to_ascii_lowercase();
  let ends = |end: &&str| small.ends_with(end);
  // PowerShell has several, one for each program that it runs in: `Microsoft.PowerShell_profile.ps1`.
  match FILES.contains(&&*small) || SHOWN_WITH_AN_ICON.iter().any(ends) || ends(&"profile.ps1") {
    true => Some(Special::Runs(name.to_string())),
    false => repository(full, shown, call).map(Special::Repository),
  }
}

/// Also one that a later change can complete, and one from which a repository elsewhere takes its `config` and hooks.
fn repository(full: &Path, shown: &str, call: &Together) -> Option<String> {
  let is_missing = |folder: &&Path| {
    let looked = folder.symlink_metadata();
    looked.is_err_and(|error| is_nothing_there(&error))
  };
  // Nothing is in these, so nobody has to look: a call can bring a thousand folders for each of its files.
  let folders: Vec<_> = full.ancestors().skip(1).collect();
  let missing = folders.partition_point(is_missing);
  for (below, (inside, brought)) in full.ancestors().zip(call.on_the_way(full)).enumerate() {
    let (folder, name) = (inside.parent()?, inside.file_name()?);
    let is = |wanted: &&str| name.eq_ignore_ascii_case(wanted);
    let on_disk = |name: &str| match below < missing {
      true => None,
      false => folder.join(name).symlink_metadata().ok(),
    };
    let is_file_on_disk = |name: &str| on_disk(name).is_some_and(|found| !found.is_dir());
    let brings = |part: usize| brought & 1 << part != 0;
    let is_there = |part: usize| brings(part) || on_disk(PARTS[part]).is_some();
    let is_file = |part: usize| brings(part) || is_file_on_disk(PARTS[part]);
    let has_both = || is_there(OBJECTS) && is_there(REFS);
    let is_head = below == 0 && is(&PARTS[HEAD]);
    let is_config = below == 0 && CONFIGS.iter().any(is);
    let is_hook = || below == 1 && is(&"hooks") && can_be_a_hook(full);
    let is_alternates = || {
      let mut last = full.iter().rev().zip(ALTERNATES.iter().rev());
      below == 2 && last.all(|(name, wanted)| name.eq_ignore_ascii_case(wanted))
    };
    // Files that come one by one would else make a repository of which only the last one has asked.
    let is_part = || is_config || below == 0 && is(&PARTS[COMMONDIR]) || ["hooks", "objects", "refs"].iter().any(is);
    let is_whole = || is_file(COMMONDIR) || has_both();
    // The folder that a `commondir` names needs no `HEAD`, and git takes `config` and the hooks from there (git 2.56).
    let is_obeyed_from_elsewhere = || (is_config || is_hook() || is_alternates()) && has_both();
    // If one of these came first, it was a file like any other and has not asked. So the one that completes both does.
    let is_the_last_part = || {
      let is_new = |part: &usize| is(&PARTS[*part]) && on_disk(PARTS[*part]).is_none();
      let has_config = || CONFIGS.into_iter().any(is_file_on_disk);
      let is_obeyed = || has_config() || has_alternates(folder) || has_hooks(&folder.join("hooks"));
      let has_what_runs = || below >= missing && is_obeyed();
      [OBJECTS, REFS].iter().any(is_new) && has_both() && has_what_runs()
    };
    if is_head || is_file(HEAD) && (is_part() || is_whole()) || is_obeyed_from_elsewhere() || is_the_last_part() {
      return Some(match Path::new(shown).ancestors().nth(below + 1) {
        Some(folder) if folder.as_os_str().is_empty() => ".".into(),
        Some(folder) => folder.to_string_lossy().into_owned(),
        // It is around the project, and `shown` begins in the project.
        None => plain(folder),
      });
    }
    // From here on git goes by this one, so a project inside a bare repository is one like any other. One that this
    // call would bring does not count: it is not there yet.
    if on_disk(".git").is_some() {
      return None;
    }
  }
  None
}

const CONFIGS: [&str; 2] = ["config", "config.worktree"];
/// Git also looks for objects in the folders that this names. One on a stranger's server gets the person's sign-in.
const ALTERNATES: [&str; 3] = ["objects", "info", "alternates"];
/// They are looked at for each file of a call, and a project can come with any number of them.
const MOST_HOOKS: usize = 1000;

/// Git runs none with another ending, so `hooks/use.ts` is like any other file.
fn can_be_a_hook(file: &Path) -> bool {
  file.extension().is_none_or(|ending| ending.eq_ignore_ascii_case("exe"))
}

/// A link on the way counts as one: git would follow it, and we must not, for it can lead to the server of a stranger.
fn has_alternates(folder: &Path) -> bool {
  let mut inside = folder.to_owned();
  for name in ALTERNATES {
    inside.push(name);
    match inside.symlink_metadata() {
      Ok(found) if found.is_symlink() => return true,
      Ok(_) => {}
      Err(_) => return false,
    }
  }
  true
}

/// Too many to look at count as one, and so does a link, which we must not follow.
fn has_hooks(folder: &Path) -> bool {
  let is_one = |found: fs::DirEntry| can_be_a_hook(&found.path()) && found.file_type().is_ok_and(|kind| !kind.is_dir());
  match folder.symlink_metadata() {
    Ok(found) if found.is_symlink() => true,
    Ok(_) => fs::read_dir(folder).is_ok_and(|files| {
      let mut files = files.enumerate();
      files.any(|(before, found)| before == MOST_HOOKS || found.is_ok_and(is_one))
    }),
    Err(_) => false,
  }
}

/// Only the name counts: a copy or a hard link that is called otherwise is not known.
pub fn holds_keys(path: &Path) -> bool {
  let mut names = path.iter().map(|name| name.to_string_lossy().to_lowercase());
  let Some(name) = names.next_back() else { return false };
  let (name, is_copy) = original(&name);
  if is_example(name) || name.ends_with(".pub") || name == "known_hosts" {
    return false;
  }
  let folders: Vec<_> = names.collect();
  let is_in = |folder: &str| folders.iter().any(|name| name == folder);
  if [".ssh", ".gnupg", ".aws", ".kube"].into_iter().any(is_in) {
    return true;
  }
  if name == "config.json" && folders.last().is_some_and(|folder| folder == ".docker") {
    return true;
  }
  // Vim puts a dot in front of the name of its copy.
  is_named_for_keys(name) || is_copy && name.strip_prefix('.').is_some_and(is_named_for_keys)
}

fn original(name: &str) -> (&str, bool) {
  let ends = ["~", ".bak", ".old", ".orig", ".save", ".swp"];
  let mut original = name;
  while let Some(shorter) = ends.iter().find_map(|end| original.strip_suffix(end)) {
    original = shorter;
  }
  (original, original.len() < name.len())
}

/// `.env.example` and `secrets.example.yaml`, but not `example.env`.
fn is_example(name: &str) -> bool {
  let ends: Vec<_> = name.split('.').skip(1).collect();
  let mut last = ends.iter().rev().take(2);
  last.any(|end| ["example", "sample", "template"].contains(end))
}

/// `name` has to be in small letters.
fn is_named_for_keys(name: &str) -> bool {
  const NAMES: [&str; 22] = [
    ".envrc",
    ".envrc.local",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    ".pgpass",
    "pgpass.conf",
    ".git-credentials",
    "credentials",
    "credentials.json",
    ".credentials.json",
    "auth.json",
    ".htpasswd",
    ".dockercfg",
    ".vault-token",
    "kubeconfig",
    "wp-config.php",
    "secrets.yaml",
    "secrets.yml",
    "secrets.json",
    "secrets.toml",
  ];
  const BEGINNINGS: [&str; 5] = [".env.", "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
  const ENDINGS: [&str; 12] = [
    ".env",
    ".pem",
    ".pfx",
    ".p12",
    ".ppk",
    ".key",
    ".jks",
    ".keystore",
    ".kdbx",
    ".tfvars",
    ".tfstate",
    ".tfstate.backup",
  ];
  let is_service_account = name.starts_with("service-account") || name.starts_with("service_account");
  NAMES.contains(&name)
    || BEGINNINGS.iter().any(|begin| name.starts_with(begin))
    || ENDINGS.iter().any(|end| name.ends_with(end))
    || is_service_account && name.ends_with(".json")
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::test_files::native;

  #[test]
  fn path_of_a_file_with_keys_is_known_by_its_names() {
    for path in [
      ".env",
      "app/.ENV.local",
      "prod.env",
      "example.env",
      ".envrc",
      ".envrc.local",
      ".npmrc",
      "_netrc",
      "cert.PEM",
      "server.key",
      "release.jks",
      "debug.keystore",
      "all.kdbx",
      "prod.auto.tfvars",
      "terraform.tfstate",
      "terraform.tfstate.backup",
      ".git-credentials",
      "gcloud/credentials",
      "credentials.json",
      ".credentials.json",
      "auth.json",
      ".pgpass",
      "pgpass.conf",
      ".htpasswd",
      ".dockercfg",
      ".vault-token",
      "config/secrets.yml",
      "secrets.TOML",
      "kubeconfig",
      "wp-config.php",
      "service-account.json",
      "service_account_prod.json",
      "x/id_ed25519",
      "id_ed25519_work",
      "id_ecdsa_sk",
      "id_rsa.old",
      ".env~",
      ".env.bak",
      "server.key.orig",
      ".server.key.swp",
      ".id_ed25519.swp",
      "credentials.json.save~",
      ".ssh/config",
      "home/.SSH/work/deploy",
      ".gnupg/private-keys-v1.d/a",
      ".aws/config",
      ".kube/config",
      ".docker/config.json",
    ] {
      assert!(holds_keys(Path::new(path)), "{path}");
    }
    for path in [
      ".env.example",
      ".env.example.local",
      ".env.sample~",
      "secrets.example.yaml",
      "server.key.template",
      ".aws/credentials.example",
      "env",
      "environment.ts",
      "id_rsa.pub",
      "id_ed25519_work.pub",
      "id_ed25519.pub.bak",
      ".ssh/work.pub",
      ".ssh/known_hosts",
      ".ssh/known_hosts.old",
      "keys.rs",
      "credentials.rs",
      "auth.ts",
      ".envrc.md",
      "config.json",
      ".docker/daemon.json",
      "service-account.ts",
      "a.keys",
      ".",
      "",
    ] {
      assert!(!holds_keys(Path::new(path)), "{path}");
    }
  }

  fn alone(full: &Path, shown: &str) -> Option<Special> {
    runs(full, shown, &Together::of(&[Together::capital(full)]))
  }

  #[test]
  fn path_that_other_programs_run_is_known_by_its_names() {
    let runs = |path: &str| alone(Path::new(&native(path)), path);
    for (path, name) in [
      (r"app\.git\hooks\pre-commit", ".git"),
      (r"app\sub\.GIT", ".GIT"),
      (r"me\.config\git\config", ".config/git"),
      (r".Claude\settings.json", ".Claude"),
      (r".codex\config.toml", ".codex"),
      (r".agents\skills\a\SKILL.md", ".agents"),
      (r".aws\config", ".aws"),
      (r".vscode\tasks.json", ".vscode"),
      (r".idea\workspace.xml", ".idea"),
      (r".cursor\mcp.json", ".cursor"),
      (r".husky\pre-commit", ".husky"),
      (r".githooks\pre-push", ".githooks"),
      (r".cargo\config.toml", ".cargo"),
      (r".devcontainer\a\devcontainer.json", ".devcontainer"),
      (r".yarn\releases\yarn.cjs", ".yarn"),
      (r".mvn\jvm.config", ".mvn"),
      (r".simpleharness\commands\changelog.js", ".simpleharness"),
      (r".SimpleHarness\commands", ".SimpleHarness"),
      (r"src\.GitConfig", ".GitConfig"),
      (".npmrc", ".npmrc"),
      (".envrc", ".envrc"),
      ("Lefthook.yaml", "Lefthook.yaml"),
      (".lefthook.yml", ".lefthook.yml"),
      (r"gradle\wrapper\gradle-wrapper.properties", "gradle-wrapper.properties"),
      (r"Documents\PowerShell\profile.ps1", "profile.ps1"),
      ("Microsoft.PowerShell_Profile.ps1", "Microsoft.PowerShell_Profile.ps1"),
      (r"docs\Desktop.ini", "Desktop.ini"),
      ("autorun.inf", "autorun.inf"),
      (r"docs\a.URL", "a.URL"),
      ("a.website", "a.website"),
      ("a.b.lnk", "a.b.lnk"),
      ("a.pif", "a.pif"),
      ("a.scf", "a.scf"),
      ("a.library-ms", "a.library-ms"),
      ("a.searchConnector-ms", "a.searchConnector-ms"),
      ("a.search-ms", "a.search-ms"),
      ("a.theme", "a.theme"),
      (r".claude\worktrees\a", ".claude"),
      (r".claude\worktrees.json", ".claude"),
      (r".claude\worktrees\a\.claude\settings.json", ".claude"),
      (r".claude\worktrees\a\.git", ".git"),
      (r".git\worktrees\a\config", ".git"),
      (r".claude\worktrees\.cargo\config.toml", ".cargo"),
      (r".claude\worktrees\.git\config", ".git"),
      (r".claude\worktrees\.claude\settings.json", ".claude"),
      (r".claude\worktrees\.config\git\config", ".config/git"),
      (r".codex\worktrees\.Yarn\releases\yarn.cjs", ".Yarn"),
      (r".codex\worktrees\1a2b\.cargo\config.toml", ".cargo"),
      (r".cursor\worktrees\.vscode\tasks.json", ".vscode"),
    ] {
      assert_eq!(runs(path), Some(Special::Runs(name.into())), "{path}");
    }
    for path in [
      ".gitignore",
      r".github\workflows\a.yml",
      "a.git",
      r".config\a.toml",
      r"git\config",
      r".config\nvim\git",
      ".clauderc",
      "yarn.lock",
      "lefthook.md",
      "profile.ps1.txt",
      "desktop.ini.md",
      r"desktop.ini\a.txt",
      "url",
      "theme.ts",
      "a.themes",
      ".env",
      r".claude\worktrees\a\src\main.rs",
      r".codex\worktrees\1a2b\app\src\main.rs",
      r".cursor\worktrees\app\x\src\main.rs",
    ] {
      assert_eq!(runs(path), None, "{path}");
    }
  }

  #[test]
  fn path_in_what_git_takes_for_a_repository_is_known_by_what_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let top = folder.path().canonicalize().unwrap();
    let make = |path: &str| {
      let path = top.join(path);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, "").unwrap();
    };
    let full = |path: &str| top.join(native(path));
    let runs = |path: &str| alone(&full(path), path);
    let of = |folder: &str| Some(Special::Repository(folder.into()));

    assert_eq!(runs("kept/HEAD"), of("kept"));
    assert_eq!(runs("head"), of("."));
    assert_eq!((runs("kept/config"), runs("kept/HEAD/a")), (None, None));
    make("kept/HEAD");
    for path in [
      "kept/config",
      "KEPT/Config",
      "kept/config.worktree",
      "kept/commondir",
      "kept/hooks/pre-commit",
      "kept/Objects/ab/12",
      "kept/refs/heads/master",
      "kept/refs",
    ] {
      assert_eq!(runs(path), of(path.split('/').next().unwrap()), "{path}");
    }
    for path in [
      "kept/a.txt",
      "kept/src/main.rs",
      "kept/config/app.yml",
      "kept/commondir/a.txt",
      "kept/src/config",
      "kept/src/hooks/use.ts",
      "kept/config.toml",
    ] {
      assert_eq!(runs(path), None, "{path}");
    }
    make("kept/refs/heads/master");
    assert_eq!(runs("kept/src/main.rs"), None);
    make("kept/objects/ab/12");
    for path in ["kept/config", "kept/hooks/pre-commit", "kept/HEAD", "kept/src/main.rs"] {
      assert_eq!(runs(path), of("kept"), "{path}");
    }
    assert_eq!(runs("beside/config"), None);
    make("linked/HEAD");
    make("linked/commondir");
    assert_eq!(runs("linked/a.txt"), of("linked"));
    make("shared/objects/ab/12");
    assert_eq!((runs("shared/config"), runs("shared/hooks/pre-commit")), (None, None));
    make("shared/refs/heads/master");
    for path in [
      "shared/config",
      "SHARED/Config",
      "shared/config.worktree",
      "shared/hooks/pre-commit",
      "shared/Hooks/pre-commit.EXE",
    ] {
      assert_eq!(runs(path), of(path.split('/').next().unwrap()), "{path}");
    }
    for path in [
      "shared/a.txt",
      "shared/commondir",
      "shared/objects/ab/34",
      "shared/refs/heads/next",
      "shared/config.toml",
      "shared/config/app.yml",
      "shared/hooks",
      "shared/hooks/use.ts",
      "shared/hooks/use/state",
      "shared/src/config",
    ] {
      assert_eq!(runs(path), None, "{path}");
    }
    make("folder/HEAD/a");
    assert_eq!((runs("folder/config"), runs("folder/refs/a")), (None, None));

    for (what, asks) in [
      ("config", true),
      ("config.worktree", true),
      ("hooks/pre-commit", true),
      ("hooks/pre-commit.EXE", true),
      ("hooks/use.ts", false),
      ("hooks/use/state", false),
      ("config/app.yml", false),
      ("config.toml", false),
      ("a.txt", false),
    ] {
      let name = what.replace(['/', '.'], "-");
      let at = |path: &str| format!("{name}/{path}");
      make(&at(what));
      assert_eq!((runs(&at("objects/x")), runs(&at("refs/x"))), (None, None), "{what}");
      for (first, second) in [("objects", "refs"), ("refs", "objects")] {
        fs::create_dir(top.join(at(first))).unwrap();
        assert_eq!(runs(&at(&format!("{first}/x"))), None, "{what}");
        for path in [second.to_uppercase(), format!("{second}/ab/12")] {
          assert_eq!(
            runs(&at(&path)),
            asks.then(|| of(&name)).flatten(),
            "{what}, then {path}"
          );
        }
        fs::create_dir(top.join(at(second))).unwrap();
        for path in [at("objects/x"), at("refs/x"), at("b.txt")] {
          assert_eq!(runs(&path), None, "{what}, then {path}");
        }
        for one in [first, second] {
          fs::remove_dir(top.join(at(one))).unwrap();
        }
      }
    }

    let inside = |path: &str| alone(&top.join("kept/sub").join(path), path);
    assert_eq!(inside("a.txt"), of(&plain(&top.join("kept"))));
    make("kept/sub/.git");
    assert_eq!(inside("a.txt"), None);
    assert_eq!(inside(".git"), Some(Special::Runs(".git".into())));
  }

  #[test]
  fn path_in_a_repository_that_one_call_makes_is_known_by_the_others_of_the_call() {
    let folder = tempfile::tempdir().unwrap();
    let top = folder.path().canonicalize().unwrap();
    for (path, is_folder) in [
      ("kept/HEAD", false),
      ("bare/HEAD", false),
      ("bare/objects", true),
      ("bare/refs", true),
      ("early/config", false),
    ] {
      let path = top.join(native(path));
      fs::create_dir_all(if is_folder { &path } else { path.parent().unwrap() }).unwrap();
      if !is_folder {
        fs::write(path, "").unwrap();
      }
    }
    for (files, folder, expected) in [
      (
        &["kept/config", "kept/objects/x", "kept/refs/x", "kept/src/main.rs"][..],
        "kept",
        &[true, true, true, true][..],
      ),
      (&["kept/commondir", "kept/a.txt"], "kept", &[true, true]),
      (&["kept/refs/x", "kept/a.txt"], "kept", &[true, false]),
      (
        &["new/config", "new/objects/x", "new/refs/x", "new/HEAD", "new/a.txt"],
        "new",
        &[true, true, true, true, true],
      ),
      (&["new/HEAD", "new/config", "new/a.txt"], "new", &[true, true, false]),
      (
        &["new/config", "new/objects/x", "new/refs/x", "new/a.txt"],
        "new",
        &[true, false, false, false],
      ),
      (
        &["new/hooks/pre-push", "new/hooks/use.ts", "new/objects/x", "new/refs/x"],
        "new",
        &[true, false, false, false],
      ),
      (
        &["early/objects/x", "early/refs/x", "early/a.txt"],
        "early",
        &[true, true, false],
      ),
      (&["early/objects/x", "early/a.txt"], "early", &[false, false]),
      (
        &["new/HEAD/a", "new/config", "new/refs/x"],
        "new",
        &[false, false, false],
      ),
      (
        &["new/HEAD", "other/config", "new/below/refs/x"],
        "new",
        &[true, false, false],
      ),
    ] {
      let full: Vec<_> = files.iter().map(|path| top.join(native(path))).collect();
      let capitals: Vec<_> = full.iter().map(|path| Together::capital(path)).collect();
      let call = Together::of(&capitals);
      for ((full, shown), expected) in full.iter().zip(files).zip(expected) {
        let special = expected.then(|| Special::Repository(folder.into()));
        assert_eq!(runs(full, shown, &call), special, "{shown} in {files:?}");
      }
    }

    let both = |files: [&str; 2]| {
      let full = files.map(|path| top.join(native(path)));
      let capitals: Vec<_> = full.iter().map(|path| Together::capital(path)).collect();
      let call = Together::of(&capitals);
      [0, 1].map(|at| runs(&full[at], files[at], &call))
    };
    for names in [["New", "nEW"], ["\u{391}\u{3a3}", "\u{3b1}\u{3c3}"]] {
      let files = [
        native(&format!("{}/HEAD", names[0])),
        native(&format!("{}/config", names[1])),
      ];
      let expected = names.map(|name| Some(Special::Repository(name.into())));
      assert_eq!(both([&files[0], &files[1]]), expected);
    }
    let [link, file] = both(["bare/sub/.git", "bare/sub/a.txt"]);
    assert_eq!(link, Some(Special::Runs(".git".into())));
    assert_eq!(file, Some(Special::Repository("bare".into())));
  }

  #[test]
  fn path_in_a_repository_that_comes_file_by_file_asks_in_every_order() {
    fn orders(count: usize) -> Vec<Vec<usize>> {
      let Some(last) = count.checked_sub(1) else {
        return vec![Vec::new()];
      };
      let shorter = orders(last).into_iter();
      let with_last = shorter.flat_map(|order| {
        (0..=last).map(move |at| {
          let mut order = order.clone();
          order.insert(at, last);
          order
        })
      });
      with_last.collect()
    }
    let top = tempfile::tempdir().unwrap();
    let top = top.path().canonicalize().unwrap();
    let mut number = 0;
    for files in [
      &["config", "objects/x", "refs/x"][..],
      &["hooks/post-checkout", "objects/x", "refs/x"],
      &["config", "HEAD", "objects/x", "refs/x"],
      &["hooks/post-checkout", "HEAD", "objects/x", "refs/x"],
      &["config", "HEAD", "commondir"],
    ] {
      for order in orders(files.len()) {
        number += 1;
        let (mut is_there, mut asked) = (false, false);
        for at in &order {
          let path = top.join(number.to_string()).join(native(files[*at]));
          is_there |= *at == 0;
          asked |= is_there && alone(&path, "x").is_some();
          fs::create_dir_all(path.parent().unwrap()).unwrap();
          fs::write(path, "").unwrap();
        }
        assert!(asked, "{files:?} in the order {order:?}");
      }
    }
    assert_eq!(number, 6 + 6 + 24 + 24 + 6);
  }

  #[test]
  fn path_far_down_takes_no_more_memory_than_it_is_long() {
    let folder = tempfile::tempdir().unwrap();
    let top = folder.path().canonicalize().unwrap();
    let deep = r"\refs".repeat(950);
    let mut names: Vec<_> = (0..100).map(|at| format!(r"{at}{deep}\x")).collect();
    names.extend(["HEAD", r"objects\x", r"refs\x"].map(|part| format!(r"7{deep}\{part}")));
    let files: Vec<_> = names.iter().map(|name| top.join(native(name))).collect();
    let capitals: Vec<_> = files.iter().map(|path| Together::capital(path)).collect();
    let call = Together::of(&capitals);

    let long: usize = capitals.iter().map(|path| path.as_os_str().len()).sum();
    let takes = call.numbers.capacity() * size_of::<((usize, &OsStr), usize)>() + call.brought.capacity();
    assert!(takes < 20 * long, "{takes} bytes for {long}");

    let expected = Special::Repository(format!("7{}", deep.replace('\\', "/")));
    for (path, name) in files.iter().zip(&names) {
      let is_in_there = name.starts_with(r"7\");
      let special = runs(path, &name.replace('\\', "/"), &call);
      assert_eq!(special.as_ref(), is_in_there.then_some(&expected), "{}", &name[..5]);
    }
  }
}
