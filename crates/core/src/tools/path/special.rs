//! Files that are not like the others: those that are likely to hold keys, and those that other programs run or obey by
//! themselves. Mostly the names of a file and of its folders tell, so they have to be those of the real place.

use std::path::Path;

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

const FILES: [&str; 37] = [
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
];

/// Whether other programs run or obey this file by themselves, by its real place, so that to write there is like running a
/// command. `shown` is the same path for the person. It looks at the disk: a folder can be a repository by what is in it.
pub(super) fn runs(full: &Path, shown: &str) -> Option<Special> {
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
  // PowerShell has several, one for each program that it runs in: `Microsoft.PowerShell_profile.ps1`.
  let is_one = FILES.contains(&&*name.to_ascii_lowercase()) || name.to_ascii_lowercase().ends_with("profile.ps1");
  match is_one {
    true => Some(Special::Runs(name.to_string())),
    false => repository(full, shown).map(Special::Repository),
  }
}

/// The folder that git takes for a repository because of what is in it, whatever it is called, or can take for one after
/// this change: it only needs a file `HEAD`, `objects` and `refs`.
fn repository(full: &Path, shown: &str) -> Option<String> {
  for (depth, folder) in full.ancestors().enumerate().skip(1) {
    let is_there = |name: &str| folder.join(name).symlink_metadata();
    // What this file brings into the folder counts as well: `objects/ab/12` makes `objects`.
    let brought = full.strip_prefix(folder).ok()?.iter().next()?;
    let has = |name: &str| brought.eq_ignore_ascii_case(name) || is_there(name).is_ok();
    let is_head = depth == 1 && brought.eq_ignore_ascii_case("HEAD");
    let has_head = || is_there("HEAD").is_ok_and(|head| !head.is_dir());
    if is_head || has_head() && has("objects") && has("refs") {
      return Some(match Path::new(shown).ancestors().nth(depth) {
        Some(folder) if folder.as_os_str().is_empty() => ".".into(),
        Some(folder) => folder.to_string_lossy().into_owned(),
        // It is around the project, and `shown` begins in the project.
        None => plain(folder),
      });
    }
    // From here on git goes by this one. So a project that is checked out inside a bare repository, where some keep all
    // their worktrees, is one like any other.
    if is_there(".git").is_ok() {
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

  #[test]
  fn path_that_other_programs_run_is_known_by_its_names() {
    let runs = |path: &str| runs(Path::new(path), path);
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
    let runs = |path: &str| runs(&top.join(path.replace('/', "\\")), path);
    let of = |folder: &str| Some(Special::Repository(folder.into()));

    // The first of the three is known by its name, for the next change could bring the others.
    assert_eq!(runs("kept/HEAD"), of("kept"));
    assert_eq!(runs("head"), of("."));
    assert_eq!((runs("kept/config"), runs("kept/HEAD/a")), (None, None));
    make("kept/HEAD");
    assert_eq!((runs("kept/config"), runs("kept/objects/ab/12")), (None, None));
    make("kept/refs/heads/master");
    assert_eq!(runs("kept/config"), None);
    // This one makes it whole.
    assert_eq!(runs("kept/Objects/ab/12"), of("kept"));
    make("kept/objects/ab/12");
    for path in ["kept/config", "kept/hooks/pre-commit", "kept/HEAD"] {
      assert_eq!(runs(path), of("kept"), "{path}");
    }
    assert_eq!(runs("beside/config"), None);

    // The project itself is in there, so its paths do not lead up to it.
    let inside = |path: &str| super::runs(&top.join(r"kept\sub").join(path), path);
    assert_eq!(inside("a.txt"), of(&plain(&top.join("kept"))));
    // A worktree in it has a file that leads git elsewhere.
    make("kept/sub/.git");
    assert_eq!(inside("a.txt"), None);
    assert_eq!(inside(".git"), Some(Special::Runs(".git".into())));
  }
}
