use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use simpleharness_link::approval::FarReaching;

use super::version;
use crate::hands::{App, Program};
use crate::tools::path::plain;

/// They count as well for what a file says of itself, and for the ID of a packaged app.
const FILES: [(Kind, &str); 4] = [
  (
    Kind::Ourselves,
    "simpleharness simpleharness-runner simpleharness-practice simpleharness-prove simpleharness-hands simpleharness-pdf",
  ),
  (
    Kind::Terminal,
    "alacritty bash cmd conemu conemu64 conemuc conemuc64 conhost electerm fluentterminal fluentterminal.app ghostty \
     git-bash git-cmd hyper kitty mintty mobaxterm msys2 nu openconsole powershell powershell_ise putty puttytel pwsh rio \
     securecrt sh tabby termius terminus ubuntu warp waveterm wezterm wezterm-gui windowsterminal wsl wslhost wt xshell",
  ),
  (
    Kind::Passwords,
    "1password bitwarden buttercup dashlane enpass keepass keepassxc keeper keeperpasswordmanager keeweb lastpass \
     lastpassapp lastpassbroker nordpass passwarden passwordsafe protonpass pwsafe robotaskbaricon roboform \
     stickypassword stpass",
  ),
  (
    Kind::WindowsAsks,
    "authhost consent credentialenrollmentmanager credentialuibroker credwiz lockapp logonui netplwiz sechealthui \
     securityhealthhost smartscreen useraccountcontrolsettings",
  ),
];
const BEGINNINGS_OF_APP_IDS: [(Kind, &str); 3] = [
  (
    Kind::Terminal,
    "53621fsapps.fluentterminal canonicalgrouplimited. kalilinux. microsoft.powershell microsoft.windowsterminal \
     microsoftcorporationii.windowssubsystemforlinux thedebianproject.",
  ),
  (
    Kind::Passwords,
    "8bitsolutionsllc. agilebits. bitwarden callpod dashlane. keepersecurity lastpass. nordpass nordsecurity.nordpass \
     protonag.protonpass sibersystems sinewsoftwaresystems.",
  ),
  (
    Kind::WindowsAsks,
    "microsoft.aad.brokerplugin microsoft.accountscontrol microsoft.bioenrollment microsoft.creddialoghost \
     microsoft.lockapp microsoft.sechealthui microsoft.windows.apprep microsoft.windows.assignedaccesslockapp \
     microsoft.windows.cloudexperiencehost microsoft.windows.sechealthui microsoft.windows.secureassessmentbrowser",
  ),
];
const NAMES_IN_A_FILE: [&str; 3] = ["InternalName", "OriginalFilename", "ProductName"];
const SIGNERS_OF_ONLY_PASSWORD_MANAGERS: [&str; 10] = [
  "1password",
  "8bit solutions",
  "agilebits",
  "bitwarden",
  "dashlane",
  "dominik reichl",
  "droidmonkey apps",
  "keeper security",
  "lastpass",
  "sinew software",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
  Ourselves,
  Terminal,
  Passwords,
  WindowsAsks,
}

/// Those in which a yes means more than a person may think of.
const FAR_REACHING: [(FarReaching, &str); 4] = [
  (
    FarReaching::Browser,
    "arc brave chrome chromium comet dia edge firefox floorp googlechrome iexplore librewolf microsoftedge mozillafirefox \
     msedge opera opera_gx palemoon thorium tor vivaldi waterfox zen",
  ),
  (
    FarReaching::Editor,
    "atom clion clion64 code code-insiders cursor datagrip datagrip64 devenv eclipse emacs fleet goland goland64 idea \
     idea64 kate kiro lapce neovide notepad++ nvim-qt phpstorm phpstorm64 positron pycharm pycharm64 rider rider64 rstudio \
     runemacs rustrover rustrover64 studio64 sublime_text trae visualstudiocode vscodium webstorm webstorm64 windsurf zed",
  ),
  (
    FarReaching::Explorer,
    "directoryopus dopus doublecmd explorer files filesapp freecommander onecommander totalcmd totalcmd64 xyplorer",
  ),
  (
    FarReaching::Settings,
    "control gpedit immersivecontrolpanel mmc msconfig regedit regedt32 systemsettings taskmgr",
  ),
];

/// Why nobody may use this app, whatever the person has allowed. The disk is asked for the program, so it may block.
pub fn always_refused(app: &App) -> Option<String> {
  let name = &app.name;
  Some(match kind(app)? {
    Kind::Ourselves => {
      "simpleharness itself cannot be used, for an agent could allow itself something in it. Ask the user \
                        to do it there."
        .into()
    }
    Kind::Terminal => {
      format!("{name} is a terminal, and none can be used from here. Commands have a tool of their own, `run_command`.")
    }
    Kind::Passwords => {
      format!("{name} keeps passwords, and those are for the user alone. Ask them to do in it what has to be done.")
    }
    Kind::WindowsAsks => format!(
      "In {name} Windows asks about rights, accounts or safety, and only the user may answer. Ask them to do it."
    ),
  })
}

/// The disk is asked for the program, so it may block.
pub fn far_reaching(app: &App) -> Option<FarReaching> {
  let names = match &app.program {
    Program::AppId(id) => names_in(&id.to_lowercase()).collect(),
    Program::File(path) => names_of(Path::new(path), &real(Path::new(path))),
  };
  find(&FAR_REACHING, |known| names.iter().any(|name| name == known))
}

fn kind(app: &App) -> Option<Kind> {
  let signer = app.signer.as_deref().unwrap_or_default().to_lowercase();
  if SIGNERS_OF_ONLY_PASSWORD_MANAGERS
    .iter()
    .any(|known| signer.contains(known))
  {
    return Some(Kind::Passwords);
  }
  let path = match &app.program {
    Program::AppId(id) => {
      let id = id.to_lowercase();
      let known = find(&BEGINNINGS_OF_APP_IDS, |known| id.starts_with(known));
      return known.or_else(|| find(&FILES, |known| names_in(&id).any(|name| name == known)));
    }
    Program::File(path) => Path::new(path),
  };
  let real = real(path);
  if env::current_exe().is_ok_and(|own| is_one(&self::real(&own), &real)) {
    return Some(Kind::Ourselves);
  }
  let names = names_of(path, &real);
  find(&FILES, |known| names.iter().any(|name| name == known))
}

fn names_of(path: &Path, real: &Path) -> Vec<String> {
  let files = [path, real].into_iter().filter_map(Path::file_name);
  let names = files.map(|name| name.to_string_lossy().into_owned());
  let names = names.chain(version::fields(real, &NAMES_IN_A_FILE));
  names.map(|name| bare(&name)).collect()
}

fn find<K: Copy>(all: &[(K, &str)], is_it: impl Fn(&str) -> bool) -> Option<K> {
  let mut all = all.iter();
  all
    .find(|(_, known)| known.split_whitespace().any(&is_it))
    .map(|(kind, _)| *kind)
}

/// `Publisher.Name_8wekyb3d8bbwe!App`, and the publisher can be anybody.
fn names_in(app_id: &str) -> impl Iterator<Item = String> {
  let (package, app) = app_id.split_once('!').unwrap_or((app_id, ""));
  let package = package.split('_').next().unwrap_or_default();
  let name = package.split_once('.').map_or(package, |(_, name)| name);
  [package, name, app].into_iter().map(bare)
}

/// `Cmd.Exe.MUI` stands in the version information of `cmd.exe`.
fn bare(name: &str) -> String {
  let name: String = name.to_lowercase().split_whitespace().collect();
  let name = name.trim_end_matches(".mui");
  name.trim_end_matches(".exe").into()
}

pub fn is_same(one: &Program, other: &Program) -> bool {
  match (one, other) {
    (Program::File(one), Program::File(other)) => is_one(&real(one.as_ref()), &real(other.as_ref())),
    (Program::AppId(one), Program::AppId(other)) => one.eq_ignore_ascii_case(other),
    _ => false,
  }
}

fn is_one(one: &Path, other: &Path) -> bool {
  plain(one).to_lowercase() == plain(other).to_lowercase()
}

/// Behind links and in long names. As it is given if it is not there.
fn real(path: &Path) -> PathBuf {
  fs::canonicalize(path).unwrap_or_else(|_| path.into())
}

pub fn name(program: &Program) -> String {
  match program {
    Program::File(path) => {
      let name = Path::new(path).file_name();
      name.map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned())
    }
    Program::AppId(id) => id.clone(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn file(path: impl AsRef<Path>) -> App {
    App {
      name: "Notes".into(),
      program: Program::File(path.as_ref().to_string_lossy().into_owned()),
      signer: None,
    }
  }

  fn packaged(id: &str) -> App {
    App {
      program: Program::AppId(id.into()),
      ..file("")
    }
  }

  #[test]
  fn computer_never_uses_ourselves_a_terminal_or_what_keeps_passwords() {
    for (path, kind) in [
      (r"D:\apps\simpleharness.exe", Some(Kind::Ourselves)),
      (r"D:\apps\SimpleHarness-Runner.EXE", Some(Kind::Ourselves)),
      (r"D:\apps\simpleharness-hands.exe", Some(Kind::Ourselves)),
      (r"D:\apps\simpleharness-handbook.exe", None),
      (r"C:\Windows\System32\cmd.exe", Some(Kind::Terminal)),
      (r"\\?\C:\Windows\System32\..\System32\CMD.exe", Some(Kind::Terminal)),
      (
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        Some(Kind::Terminal),
      ),
      (r"C:\Windows\System32\consent.exe", Some(Kind::WindowsAsks)),
      (r"C:\Windows\System32\CredentialUIBroker.exe", Some(Kind::WindowsAsks)),
      (r"D:\apps\KeePassXC.exe", Some(Kind::Passwords)),
      (r"C:\Windows\explorer.exe", None),
      (r"C:\Windows\System32\notepad.exe", None),
      (r"D:\cmd.exe\notes.exe", None),
    ] {
      assert_eq!(super::kind(&file(path)), kind, "{path}");
    }
    for (id, kind) in [
      ("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", Some(Kind::Terminal)),
      (
        "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe!App",
        Some(Kind::Terminal),
      ),
      (
        "SinewSoftwareSystems.EnpassPasswordManager_fwdy0m65qb6h2!Enpass",
        Some(Kind::Passwords),
      ),
      (
        "Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI",
        Some(Kind::WindowsAsks),
      ),
      ("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", None),
      ("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", None),
      ("53621FSApps.FluentTerminal_87x1pks76srcp!App", Some(Kind::Terminal)),
      ("Contoso.FluentTerminal.App_8wekyb3d8bbwe!App", Some(Kind::Terminal)),
      ("Contoso.Tools_8wekyb3d8bbwe!PuTTY.exe", Some(Kind::Terminal)),
      ("Contoso.Bitwarden_8wekyb3d8bbwe!App", Some(Kind::Passwords)),
      ("KeePassXC_8wekyb3d8bbwe!App", Some(Kind::Passwords)),
      ("Contoso.SimpleHarness_8wekyb3d8bbwe!App", Some(Kind::Ourselves)),
      ("Bitwarden.Notes_8wekyb3d8bbwe!App", Some(Kind::Passwords)),
      ("Contoso.Hyperlinks_8wekyb3d8bbwe!App", None),
    ] {
      assert_eq!(super::kind(&packaged(id)), kind, "{id}");
    }
    let signed = App {
      signer: Some("AgileBits Inc.".into()),
      ..file(r"D:\apps\notes.exe")
    };
    assert!(always_refused(&signed).unwrap().contains("passwords"));
  }

  #[test]
  fn computer_knows_a_program_whose_file_was_given_another_name() {
    let folder = tempfile::tempdir().unwrap();
    let copied = folder.path().join("notes.exe");
    fs::copy(r"C:\Windows\System32\cmd.exe", &copied).unwrap();
    assert_eq!(kind(&file(&copied)), Some(Kind::Terminal));
    // One that says nothing of itself and has nobody's name is an app like any other.
    fs::write(&copied, "MZ").unwrap();
    assert_eq!(kind(&file(&copied)), None);
    assert_eq!(kind(&file(env::current_exe().unwrap())), Some(Kind::Ourselves));
  }

  #[test]
  fn computer_compares_programs_and_not_how_they_are_written() {
    let program = |path: &str| Program::File(path.into());
    let notepad = program(r"C:\Windows\System32\notepad.exe");
    for other in [
      r"c:\windows\system32\NOTEPAD.EXE",
      r"C:\Windows\System32\..\System32\.\notepad.exe",
      r"\\?\C:\Windows\System32\notepad.exe",
      r"C:/Windows/System32/notepad.exe",
    ] {
      assert!(is_same(&notepad, &program(other)), "{other}");
    }
    assert!(!is_same(&notepad, &program(r"C:\Windows\explorer.exe")));
    assert!(!is_same(&notepad, &program(r"D:\System32\notepad.exe")));
    let calculator = |id: &str| Program::AppId(id.into());
    let id = "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
    assert!(is_same(&calculator(id), &calculator(&id.to_lowercase())));
    assert!(!is_same(&calculator(id), &program(id)));
  }
}
