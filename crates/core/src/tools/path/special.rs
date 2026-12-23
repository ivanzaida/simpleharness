//! Files that are not like the others: those that are likely to hold keys, and those that other programs run or obey by
//! themselves. Mostly the names of a file and of its folders tell, so they have to be those of the real place.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use simpleharness_link::approval::Special;

use super::plain;

/// Folders in which some program runs or obeys everything: git, the CLIs of the agents, AWS, the editors, the tools that
/// keep hooks of git, Cargo, dev containers, Yarn and Maven.
const FOLDERS: [&str; 14] = [
  ".git",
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

/// In which agents keep worktrees, each in a folder of its own: `.claude/worktrees/<name>`. That is a project like any
/// other, and nothing in it runs because of where it is, as long as it is not itself called like one of [`FOLDERS`]. Claude
/// Code makes the same exception for its own (code.claude.com/docs/en/permission-modes).
const WITH_WORKTREES: [&str; 3] = [".claude", ".codex", ".cursor"];

const FILES: [&str; 39] = [
  // Git.
  ".gitconfig",
  ".gitmodules",
  // Agents and editors.
  ".mcp.json",
  ".claude.json",
  ".devcontainer.json",
  "pyrightconfig.json",
  // Shells, and what they load by themselves.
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
  // Package managers.
  ".npmrc",
  ".yarnrc",
  ".yarnrc.yml",
  ".pnp.cjs",
  ".pnp.loader.mjs",
  ".pnpmfile.cjs",
  "bunfig.toml",
  ".bunfig.toml",
  // What builds, checks and searches.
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
  // Explorer, for its folder and for the disk that it is on.
  "desktop.ini",
  "autorun.inf",
];

/// How the files end of which Windows looks at the icon that they name as soon as somebody opens the folder. If that is on
/// the server of a stranger, they get the person's sign-in. Tried on 2026-12-23 with Windows 11 26300 by asking the shell for
/// the icon; `.pif` is a shortcut for it like `.lnk`. The last two show nothing in that way: a theme names pictures
/// (CVE-2024-21320), and a saved search is here to be on the safe side.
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

/// What the files of one call bring into their folders of all that makes a repository. For each file of the call it counts as
/// if it were there already.
pub(in crate::tools) struct Together(HashMap<PathBuf, HashSet<&'static str>>);

impl Together {
  /// The files that the call writes, moves or deletes, by their real places.
  pub fn of<'a>(files: impl IntoIterator<Item = &'a Path>) -> Self {
    let mut brought = HashMap::<_, HashSet<_>>::new();
    for file in files {
      for (below, inside) in capital(file).ancestors().enumerate() {
        let (Some(folder), Some(name)) = (inside.parent(), inside.file_name()) else {
          break;
        };
        // A folder of these names is none of the first two. The others may be files for git.
        let of_it = if below == 0 { &PARTS[..] } else { &PARTS[2..] };
        if let Some(part) = of_it.iter().find(|part| name.eq_ignore_ascii_case(part)) {
          brought.entry(folder.to_owned()).or_default().insert(*part);
        }
      }
    }
    Self(brought)
  }

  /// `folder` in capital letters.
  fn brings(&self, folder: &Path, part: &str) -> bool {
    self.0.get(folder).is_some_and(|parts| parts.contains(part))
  }
}

/// For Windows, two names are one if they are the same in capital letters. A folder that is not there yet can be spelled in
/// two ways by one call.
fn capital(path: &Path) -> PathBuf {
  path.to_string_lossy().to_uppercase().into()
}

/// Whether other programs run or obey this file by themselves, by its real place, so that to write there is like running a
/// command. `shown` is the same path for the person, and `call` is made of all files of the call, this one among them. It
/// looks at the disk: a folder can be a repository by what is in it.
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

/// The folder that git takes for a repository because of what is in it, whatever it is called, or can take for one after
/// this change or a later one. Or a repository can be somewhere else and have its `config` and its hooks in this folder.
fn repository(full: &Path, shown: &str, call: &Together) -> Option<String> {
  let capital = capital(full);
  for (below, (inside, capital)) in full.ancestors().zip(capital.ancestors()).enumerate() {
    let (folder, name, capital) = (inside.parent()?, inside.file_name()?, capital.parent()?);
    let is = |wanted: &&str| name.eq_ignore_ascii_case(wanted);
    let on_disk = |part: &str| folder.join(part).symlink_metadata();
    let is_there = |part: &str| call.brings(capital, part) || on_disk(part).is_ok();
    let is_file = |part: &str| call.brings(capital, part) || on_disk(part).is_ok_and(|found| !found.is_dir());
    let has_both = || is_there("objects") && is_there("refs");
    let is_head = below == 0 && is(&"HEAD");
    let is_config = below == 0 && ["config", "config.worktree"].iter().any(is);
    // Of another ending git runs none, so `hooks/use.ts` is like any other file.
    let is_hook =
      || below == 1 && is(&"hooks") && full.extension().is_none_or(|ending| ending.eq_ignore_ascii_case("exe"));
    // Files that come one by one would else make a repository of which only the last one has asked, and what runs is in
    // another one. A folder with a file `HEAD` and none of these can be anything.
    let is_part = || is_config || below == 0 && is(&"commondir") || ["hooks", "objects", "refs"].iter().any(is);
    let is_whole = || is_file("commondir") || has_both();
    // The folder that a `commondir` names needs no `HEAD`. Git takes `config` and the hooks from there and not from beside the
    // `commondir`, so these ask by themselves. Tried with git 2.56.0.windows.3.
    let is_obeyed_from_elsewhere = || (is_config || is_hook()) && has_both();
    if is_head || is_file("HEAD") && (is_part() || is_whole()) || is_obeyed_from_elsewhere() {
      return Some(match Path::new(shown).ancestors().nth(below + 1) {
        Some(folder) if folder.as_os_str().is_empty() => ".".into(),
        Some(folder) => folder.to_string_lossy().into_owned(),
        // It is around the project, and `shown` begins in the project.
        None => plain(folder),
      });
    }
    // From here on git goes by this one. So a project that is checked out inside a bare repository, where some keep all
    // their worktrees, is one like any other. One that this call would bring does not count: it is not there yet.
    if on_disk(".git").is_ok() {
      return None;
    }
  }
  None
}

/// Whether a file with this path is likely to hold keys. It asks before it is read, and a search leaves it out. A folder can
/// be called so as well, and is not meant.
///
/// The names are all that there is to go by: a copy or a hard link that is called otherwise is not known.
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

/// The name of the file that this is a copy of, as editors and people leave them, and whether it is one: `.env~`,
/// `server.key.bak`.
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

/// The name in small letters.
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
  use std::fs;

  use super::*;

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
      // Private keys by any name that begins like the usual ones.
      "x/id_ed25519",
      "id_ed25519_work",
      "id_ecdsa_sk",
      "id_rsa.old",
      // What editors and people leave of them.
      ".env~",
      ".env.bak",
      "server.key.orig",
      ".server.key.swp",
      ".id_ed25519.swp",
      "credentials.json.save~",
      // Folders where nearly everything is one.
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

  /// As the only file of its call.
  fn alone(full: &Path, shown: &str) -> Option<Special> {
    runs(full, shown, &Together::of([full]))
  }

  #[test]
  fn path_that_other_programs_run_is_known_by_its_names() {
    let runs = |path: &str| alone(Path::new(path), path);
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
      (r"src\.GitConfig", ".GitConfig"),
      (".npmrc", ".npmrc"),
      (".envrc", ".envrc"),
      ("Lefthook.yaml", "Lefthook.yaml"),
      (".lefthook.yml", ".lefthook.yml"),
      (r"gradle\wrapper\gradle-wrapper.properties", "gradle-wrapper.properties"),
      (r"Documents\PowerShell\profile.ps1", "profile.ps1"),
      ("Microsoft.PowerShell_Profile.ps1", "Microsoft.PowerShell_Profile.ps1"),
      // What Explorer obeys as soon as somebody looks at the folder.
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
      // Only what is in the folder of one worktree is a project.
      (r".claude\worktrees\a", ".claude"),
      (r".claude\worktrees.json", ".claude"),
      (r".claude\worktrees\a\.claude\settings.json", ".claude"),
      (r".claude\worktrees\a\.git", ".git"),
      (r".git\worktrees\a\config", ".git"),
      // One that is called like these is none.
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
    let full = |path: &str| top.join(path.replace('/', "\\"));
    let runs = |path: &str| alone(&full(path), path);
    let of = |folder: &str| Some(Special::Repository(folder.into()));

    // The first of the three is known by its name, for the next change could bring the others.
    assert_eq!(runs("kept/HEAD"), of("kept"));
    assert_eq!(runs("head"), of("."));
    assert_eq!((runs("kept/config"), runs("kept/HEAD/a")), (None, None));
    // From then on all that would be a part of it does, or else the last of them would be the only one.
    make("kept/HEAD");
    for path in [
      "kept/config",
      "KEPT/Config",
      "kept/config.worktree",
      "kept/commondir",
      "kept/hooks/pre-commit",
      "kept/Objects/ab/12",
      "kept/refs/heads/master",
      // Git only looks whether there is something of this name.
      "kept/refs",
    ] {
      assert_eq!(runs(path), of(path.split('/').next().unwrap()), "{path}");
    }
    // Many a project has a file of that name, and is no repository.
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
    // This one makes it whole, and then everything in it does.
    make("kept/objects/ab/12");
    for path in ["kept/config", "kept/hooks/pre-commit", "kept/HEAD", "kept/src/main.rs"] {
      assert_eq!(runs(path), of("kept"), "{path}");
    }
    assert_eq!(runs("beside/config"), None);
    // So does one whose other parts are somewhere else.
    make("linked/HEAD");
    make("linked/commondir");
    assert_eq!(runs("linked/a.txt"), of("linked"));
    // This is what such another place looks like. It has no `HEAD`, and git takes from it what it runs.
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
    // A folder is no such file.
    make("folder/HEAD/a");
    assert_eq!((runs("folder/config"), runs("folder/refs/a")), (None, None));

    // The project itself is in there, so its paths do not lead up to it.
    let inside = |path: &str| alone(&top.join(r"kept\sub").join(path), path);
    assert_eq!(inside("a.txt"), of(&plain(&top.join("kept"))));
    // A worktree in it has a file that leads git elsewhere.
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
    ] {
      let path = top.join(path.replace('/', "\\"));
      fs::create_dir_all(if is_folder { &path } else { path.parent().unwrap() }).unwrap();
      if !is_folder {
        fs::write(path, "").unwrap();
      }
    }
    // The files of a call, and which of them are in a repository then.
    for (files, folder, expected) in [
      // Each of the first three would ask by itself.
      (
        &["kept/config", "kept/objects/x", "kept/refs/x", "kept/src/main.rs"][..],
        "kept",
        &[true, true, true, true][..],
      ),
      (&["kept/commondir", "kept/a.txt"], "kept", &[true, true]),
      (&["kept/refs/x", "kept/a.txt"], "kept", &[true, false]),
      // Nothing of it is there yet.
      (
        &["new/config", "new/objects/x", "new/refs/x", "new/HEAD", "new/a.txt"],
        "new",
        &[true, true, true, true, true],
      ),
      (&["new/HEAD", "new/config", "new/a.txt"], "new", &[true, true, false]),
      // Without a `HEAD` it can be where another one has its parts, and then only what git runs asks.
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
        &["new/HEAD/a", "new/config", "new/refs/x"],
        "new",
        &[false, false, false],
      ),
      // What one brings into a folder says nothing about another one.
      (
        &["new/HEAD", "other/config", "new/below/refs/x"],
        "new",
        &[true, false, false],
      ),
    ] {
      let full: Vec<_> = files.iter().map(|path| top.join(path.replace('/', "\\"))).collect();
      let call = Together::of(full.iter().map(PathBuf::as_path));
      for ((full, shown), expected) in full.iter().zip(files).zip(expected) {
        let special = expected.then(|| Special::Repository(folder.into()));
        assert_eq!(runs(full, shown, &call), special, "{shown} in {files:?}");
      }
    }

    let both = |files: [&str; 2]| {
      let full = files.map(|path| top.join(path));
      let call = Together::of(full.iter().map(PathBuf::as_path));
      [0, 1].map(|at| runs(&full[at], files[at], &call))
    };
    // Windows makes one folder of the two.
    for names in [["New", "nEW"], ["\u{391}\u{3a3}", "\u{3b1}\u{3c3}"]] {
      let files = [format!(r"{}\HEAD", names[0]), format!(r"{}\config", names[1])];
      let expected = names.map(|name| Some(Special::Repository(name.into())));
      assert_eq!(both([&files[0], &files[1]]), expected);
    }
    // What would lead git elsewhere is not there yet.
    let [link, file] = both([r"bare\sub\.git", r"bare\sub\a.txt"]);
    assert_eq!(link, Some(Special::Runs(".git".into())));
    assert_eq!(file, Some(Special::Repository("bare".into())));
  }
}
