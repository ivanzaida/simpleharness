use std::path::Path;

use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
  AO_NONE, ApplicationActivationManager, IApplicationActivationManager, IShellBrowser, IShellDispatch2,
  IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
  ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
use windows::core::{self, BSTR, HSTRING, Interface};

use crate::hands::{App, Program, Trouble};

pub fn start(app: &App) -> Result<(), Trouble> {
  let started = match &app.program {
    Program::File(path) => {
      let path = Path::new(path);
      // Explorer would show the person a window that says so.
      if !path.is_file() {
        return Err(Trouble::Refused(format!(
          "{} is not installed any more: its program is gone.",
          app.name
        )));
      }
      if !crate::hands::look::at_original_path(path) {
        return Err(Trouble::Refused(format!(
          "{} is not at the verified location any more. Open it again.",
          app.name
        )));
      }
      by_explorer(path)
    }
    Program::AppId(id) => by_its_id(id),
  };
  started.map_err(|error| {
    Trouble::Refused(format!(
      "Windows could not start {}: {}",
      app.name,
      error.message().trim()
    ))
  })
}

fn by_its_id(id: &str) -> core::Result<()> {
  // SAFETY: only calls of COM.
  unsafe {
    let starts: IApplicationActivationManager =
      CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
    starts.ActivateApplication(&HSTRING::from(id), None, AO_NONE).map(drop)
  }
}

/// It asks the Explorer that shows the desktop, so the app is its child and runs with its rights.
fn by_explorer(path: &Path) -> core::Result<()> {
  let nothing = VARIANT::default();
  let folder = path
    .parent()
    .map(|folder| BSTR::from(folder.to_string_lossy().as_ref()));
  // SAFETY: only calls of COM.
  unsafe {
    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let mut handle = 0;
    let desktop = windows.FindWindowSW(&nothing, &nothing, SWC_DESKTOP, &mut handle, SWFO_NEEDDISPATCH)?;
    let browser: IShellBrowser = desktop
      .cast::<IServiceProvider>()?
      .QueryService(&SID_STopLevelBrowser)?;
    let view: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
    let explorer: IShellDispatch2 = view.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
    explorer.ShellExecute(
      &BSTR::from(path.to_string_lossy().as_ref()),
      &nothing,
      &folder.map(VARIANT::from).unwrap_or_default(),
      &nothing,
      &SW_SHOWNOACTIVATE.0.into(),
    )
  }
}
