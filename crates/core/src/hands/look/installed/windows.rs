use std::path::Path;
use std::thread;

use windows::ApplicationModel::Package;
use windows::Management::Deployment::PackageManager;
use windows::Win32::Storage::EnhancedStorage::{
  PKEY_AppUserModel_ID, PKEY_Link_Arguments, PKEY_Link_TargetParsingPath,
};
use windows::Win32::Storage::Packaging::Appx::{AppxFactory, IAppxFactory, IAppxManifestApplicationsEnumerator};
use windows::Win32::System::Com::{
  CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
  STGM_READ,
};
use windows::Win32::UI::Shell::{
  BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, KF_FLAG_DEFAULT,
  SHCreateStreamOnFileEx, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY,
};
use windows::core::{HSTRING, PWSTR, Result, w};

use super::Listed;
use crate::hands::Program;
use crate::hands::look::whose::{explorer, package_folder, real_path};
use crate::tools::computer::version;

const EXPLORER: &str = "Microsoft.Windows.Explorer";

pub fn listed() -> Vec<Listed> {
  let asking = thread::spawn(|| {
    // SAFETY: this thread does nothing else, and all that came from COM is dropped before it leaves the apartment.
    unsafe {
      if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
        return Vec::new();
      }
      let found = ask_the_shell().unwrap_or_default();
      CoUninitialize();
      found
    }
  });
  asking.join().unwrap_or_default()
}

/// # Safety
/// The thread is in an apartment of its own, which the shell needs.
unsafe fn ask_the_shell() -> Result<Vec<Listed>> {
  let mut found = Vec::new();
  // SAFETY: the texts that it gives are freed after they were copied.
  unsafe {
    let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
    let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    loop {
      let (mut next, mut count) = ([None], 0);
      if items.Next(&mut next, Some(&mut count)).is_err() || count == 0 {
        return Ok(found);
      }
      let Some(item) = next[0].take() else { continue };
      let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(|name| copied(name)) else {
        continue;
      };
      let item: IShellItem2 = windows::core::Interface::cast(&item)?;
      let text = |key| item.GetString(key).ok().map(|text| copied(text));
      let id = text(&PKEY_AppUserModel_ID).unwrap_or_default();
      found.push(Listed {
        name,
        program: program(id, text(&PKEY_Link_TargetParsingPath)),
        has_arguments: text(&PKEY_Link_Arguments).is_some_and(|arguments| !arguments.trim().is_empty()),
      });
    }
  }
}

/// # Safety
/// It is a text that COM has made and that nobody else has.
unsafe fn copied(text: PWSTR) -> String {
  // SAFETY: that is what the caller has promised.
  unsafe {
    let copy = String::from_utf16_lossy(text.as_wide());
    CoTaskMemFree(Some(text.0.cast()));
    copy
  }
}

fn program(id: String, target: Option<String>) -> Option<Program> {
  match target {
    _ if id == EXPLORER => Some(Program::File(explorer())),
    Some(target) => {
      let path = Path::new(&target);
      let is_program = path.is_absolute()
        && path
          .extension()
          .is_some_and(|ending| ending.eq_ignore_ascii_case("exe"));
      is_program.then(|| Program::File(real_path(path)))
    }
    None => id.contains('!').then_some(Program::AppId(id)),
  }
}

fn family(app_id: &str) -> &str {
  app_id.split('!').next().unwrap_or_default()
}

pub fn package(app_id: &str) -> Option<Package> {
  let family = HSTRING::from(family(app_id));
  // An empty name is the user who asks. For anybody else Windows wants an administrator.
  let found = PackageManager::new().ok()?;
  let found = found.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &family);
  found.ok()?.into_iter().next()
}

/// What stands before the first `_`, in words: `Microsoft.WindowsCalculator` holds `Calculator`, whatever the language of
/// Windows is.
pub fn package_words(app_id: &str) -> String {
  let name = family(app_id).split('_').next().unwrap_or_default();
  let mut words = String::new();
  let mut was_small = false;
  for letter in name.chars() {
    if letter == '.' || was_small && letter.is_uppercase() {
      words.push(' ');
    }
    if letter != '.' {
      words.push(letter);
    }
    was_small = letter.is_lowercase();
  }
  words
}

/// Only the manifest of a packaged app says it.
pub fn packaged_file(app_id: &str) -> Option<String> {
  let name = package(app_id)?.Id().ok()?.FullName().ok()?.to_string();
  let manifest = HSTRING::from(Path::new(&package_folder(&name)?).join("AppxManifest.xml").as_os_str());
  // SAFETY: the texts that it gives are freed after they were copied.
  unsafe {
    let stream = SHCreateStreamOnFileEx(&manifest, STGM_READ.0, 0, false, None).ok()?;
    let factory: IAppxFactory = CoCreateInstance(&AppxFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let apps: IAppxManifestApplicationsEnumerator =
      factory.CreateManifestReader(&stream).ok()?.GetApplications().ok()?;
    while apps.GetHasCurrent().ok()?.as_bool() {
      let app = apps.GetCurrent().ok()?;
      let is_this = app
        .GetAppUserModelId()
        .is_ok_and(|id| copied(id).eq_ignore_ascii_case(app_id));
      if is_this {
        let file = app.GetStringValue(w!("Executable")).ok()?;
        return (!file.is_null()).then(|| copied(file));
      }
      let _ = apps.MoveNext().ok()?;
    }
  }
  None
}

pub fn description(file: &str) -> Option<String> {
  version::fields(Path::new(file), &["FileDescription"])
    .into_iter()
    .next()
}

/// What it says of itself, where Windows has no name for it in its list.
pub fn own_name(program: &Program) -> Option<String> {
  match program {
    Program::File(file) => description(file),
    Program::AppId(id) => Some(package(id)?.DisplayName().ok()?.to_string()),
  }
}

pub fn other_names(program: &Program) -> Vec<String> {
  match program {
    // The names that everybody knows, whatever the language of Windows is.
    Program::File(file) if *file == explorer() => vec!["File Explorer".into(), "Windows Explorer".into()],
    Program::File(file) => description(file).into_iter().collect(),
    Program::AppId(id) => {
      let file = packaged_file(id).and_then(|file| stem(&file));
      file.into_iter().chain([package_words(id)]).collect()
    }
  }
}

pub fn stem(file: &str) -> Option<String> {
  let stem = Path::new(file).file_stem()?.to_string_lossy();
  (!stem.is_empty()).then(|| stem.into_owned())
}

pub fn is_a_program(file: &Path) -> bool {
  let is_one = file
    .extension()
    .is_some_and(|ending| ending.eq_ignore_ascii_case("exe"));
  is_one && file.is_file()
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::hands::look::whose::windows_folder;

  #[test]
  fn look_reads_the_words_in_the_name_of_a_package() {
    assert_eq!(
      package_words("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
      "Microsoft Windows Calculator"
    );
    assert_eq!(
      package_words("windows.immersivecontrolpanel_x!y"),
      "windows immersivecontrolpanel"
    );
  }

  #[test]
  fn look_reads_what_a_file_says_of_itself() {
    let explorer = windows_folder().join("explorer.exe");
    assert!(description(&explorer.to_string_lossy()).is_some());
    assert_eq!(description(r"C:\not there.exe"), None);
  }

  #[test]
  fn look_knows_explorer_as_windows_lists_it() {
    let listed = listed();
    let explorer = Program::File(explorer());
    assert!(
      listed
        .iter()
        .any(|app| app.program.as_ref() == Some(&explorer) && !app.has_arguments)
    );
  }
}
