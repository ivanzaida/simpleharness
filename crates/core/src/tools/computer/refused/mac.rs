use std::iter;
use std::path::Path;

use simpleharness_link::approval::FarReaching;

use super::{Kind, is_one};
use crate::hands::mac::bundle;

/// By the name of the app, of its file or of its program, and by its identifier.
pub const FILES: [(Kind, &str); 4] = [
  (
    Kind::Ourselves,
    "simpleharness simpleharness-runner simpleharness-remote simpleharness-practice simpleharness-prove simpleharness-hands \
     simpleharness-pdf",
  ),
  // The last ones run whatever is written into them.
  (
    Kind::Terminal,
    "alacritty com.apple.terminal com.github.wez.wezterm com.googlecode.iterm2 com.mitchellh.ghostty \
     com.termius-dmg.mac electerm ghostty hyper iterm iterm2 kitty mobaxterm net.kovidgoyal.kitty nu org.alacritty \
     rio royaltsx securecrt tabby terminal termius warp waveterm wezterm wezterm-gui \
     automator com.apple.automator com.apple.scripteditor2 com.apple.shortcuts scripteditor shortcuts",
  ),
  (
    Kind::Passwords,
    "1password 1password7 bitwarden buttercup com.apple.keychainaccess com.apple.passwords dashlane enpass keepassium \
     keepassx keepassxc keeper keeperpasswordmanager keeweb keychainaccess lastpass macpass nordpass passwarden \
     passwords protonpass roboform secrets stickypassword strongbox",
  ),
  (
    Kind::SystemAsks,
    "accessibilityvisualsagent authenticationservicesagent coreautha coreauthui coreservicesuiagent \
     keychaincircleenotification localauthenticationremoteservice loginwindow screensaverengine securityagent \
     universalaccessauthwarn usernotificationcenter",
  ),
];

/// Those in which a yes means more than a person may think of.
pub const FAR_REACHING: [(FarReaching, &str); 4] = [
  (
    FarReaching::Browser,
    "arc bravebrowser chromium comet company.thebrowser.browser dia duckduckgo firefox firefoxdeveloperedition floorp \
     googlechrome googlechromecanary librewolf microsoftedge opera operagx orion safari safaritechnologypreview thorium \
     torbrowser vivaldi waterfox zen",
  ),
  (
    FarReaching::Editor,
    "androidstudio atom bbedit clion com.apple.dt.xcode coteditor cursor datagrip eclipse emacs fleet goland \
     intellijidea intellijideace kate kiro lapce macvim neovide nova phpstorm positron pycharm pycharmce rider rstudio \
     rubymine rustrover sublimetext textmate trae visualstudiocode visualstudiocode-insiders vscodium webstorm windsurf \
     xcode zed",
  ),
  (
    FarReaching::Explorer,
    "com.apple.finder commanderone cyberduck finder forklift marta nimblecommander pathfinder transmit",
  ),
  (
    FarReaching::Settings,
    "activitymonitor com.apple.activitymonitor com.apple.systempreferences directoryutility diskutility installer \
     systempreferences systemsettings",
  ),
];

/// Only Windows has apps that go by an ID alone.
pub fn kind_of_package(_: &str) -> Option<Kind> {
  None
}

pub fn names_in(_: &str) -> impl Iterator<Item = String> {
  iter::empty()
}

/// Our programs lie side by side in one app.
pub fn is_ours(own: &Path, other: &Path) -> bool {
  let around = bundle::around(own);
  is_one(own, other) || around.is_some_and(|around| is_one(around, other))
}

pub fn names_of(path: &Path, real: &Path) -> Vec<String> {
  let files = [path, real].into_iter().filter_map(Path::file_stem);
  let names = files.map(|name| name.to_string_lossy().into_owned());
  let said = [
    "CFBundleIdentifier",
    "CFBundleName",
    "CFBundleDisplayName",
    "CFBundleExecutable",
  ];
  let said = said.into_iter().filter_map(|key| bundle::says(real, key));
  names.chain(said).map(|name| bare(&name)).collect()
}

fn bare(name: &str) -> String {
  name.to_lowercase().split_whitespace().collect()
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;
  use std::{env, fs};

  use super::super::*;
  use super::*;

  fn file(path: impl AsRef<Path>) -> App {
    App {
      name: "Notes".into(),
      program: Program::File(path.as_ref().to_string_lossy().into_owned()),
      signer: None,
    }
  }

  #[test]
  fn computer_never_uses_ourselves_a_terminal_or_what_keeps_passwords() {
    for (path, kind) in [
      ("/apps/simpleharness.app", Some(Kind::Ourselves)),
      ("/apps/SimpleHarness.app", Some(Kind::Ourselves)),
      ("/apps/simpleharness-runner", Some(Kind::Ourselves)),
      ("/System/Applications/Utilities/Terminal.app", Some(Kind::Terminal)),
      (
        "/System/Applications/Utilities/../Utilities/Terminal.app",
        Some(Kind::Terminal),
      ),
      ("/System/Applications/Utilities/Script Editor.app", Some(Kind::Terminal)),
      ("/System/Applications/Automator.app", Some(Kind::Terminal)),
      ("/apps/iTerm.app", Some(Kind::Terminal)),
      ("/apps/1Password.app", Some(Kind::Passwords)),
      (
        "/System/Library/Frameworks/Security.framework/Versions/A/MachServices/SecurityAgent.bundle",
        Some(Kind::SystemAsks),
      ),
      ("/System/Library/CoreServices/Finder.app", None),
      ("/System/Applications/TextEdit.app", None),
      ("/apps/Terminal.app/Notes.app", None),
    ] {
      assert_eq!(super::super::kind(&file(path)), kind, "{path}");
    }
    let signed = App {
      signer: Some("AgileBits Inc. (2BUA8C4S2C)".into()),
      ..file("/apps/Notes.app")
    };
    assert!(always_refused(&signed).unwrap().contains("passwords"));
    let far = |path| far_reaching(&file(path));
    assert_eq!(
      far("/System/Library/CoreServices/Finder.app"),
      Some(FarReaching::Explorer)
    );
    assert_eq!(far("/apps/Google Chrome.app"), Some(FarReaching::Browser));
    assert_eq!(far("/apps/Visual Studio Code.app"), Some(FarReaching::Editor));
    assert_eq!(
      far("/System/Applications/System Settings.app"),
      Some(FarReaching::Settings)
    );
    assert_eq!(far("/System/Applications/TextEdit.app"), None);
  }

  #[test]
  fn computer_knows_a_program_whose_file_was_given_another_name() {
    let folder = tempfile::tempdir().unwrap();
    let app = folder.path().join("Notes.app");
    let inside = |file: &str| app.join("Contents").join(file);
    fs::create_dir_all(inside("")).unwrap();
    let terminal = Path::new("/System/Applications/Utilities/Terminal.app/Contents/Info.plist");
    fs::copy(terminal, inside("Info.plist")).unwrap();
    assert_eq!(kind(&file(&app)), Some(Kind::Terminal));
    let link = folder.path().join("Other.app");
    std::os::unix::fs::symlink("/System/Applications/Utilities/Terminal.app", &link).unwrap();
    assert_eq!(kind(&file(&link)), Some(Kind::Terminal));
    assert_eq!(kind(&file(env::current_exe().unwrap())), Some(Kind::Ourselves));
  }

  #[test]
  fn computer_never_uses_the_app_that_it_runs_in() {
    let own = PathBuf::from("/apps/Other.app/Contents/MacOS/simpleharness-runner");
    assert!(is_ours(&own, Path::new("/apps/Other.app")));
    assert!(!is_ours(&own, Path::new("/apps")));
    assert!(!is_ours(&own, Path::new("/apps/Notes.app")));
  }

  #[test]
  fn computer_compares_programs_and_not_how_they_are_written() {
    let program = |path: &str| Program::File(path.into());
    let editor = program("/System/Applications/TextEdit.app");
    for other in [
      "/system/applications/textedit.app",
      "/System/Applications/../Applications/./TextEdit.app",
      "/System/Applications/TextEdit.app/",
    ] {
      assert!(is_same(&editor, &program(other)), "{other}");
    }
    assert!(!is_same(&editor, &program("/System/Applications/Notes.app")));
  }
}
