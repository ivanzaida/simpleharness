use std::thread;

use windows::Win32::System::Com::{
  CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch,
  IServiceProvider,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
  IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser, SVGIO_BACKGROUND,
  SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::core::{self, BSTR, Interface};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

/// Whatever a program of the runner starts ends with the runner. What Explorer starts for us does not.
pub fn by_explorer(address: String) {
  // Windows lets only a program come to the front that the person has just used, and that is this one by their press on the sign.
  // SAFETY: it only passes this on.
  unsafe {
    AllowSetForegroundWindow(ASFW_ANY);
  }
  // Explorer can take its time.
  thread::spawn(move || {
    if let Err(error) = asks_explorer(&address) {
      tracing::warn!("Explorer does not open the chat: {}", error.message().trim());
    }
  });
}

/// The Explorer that shows the desktop, so what it starts is its own child.
fn asks_explorer(address: &str) -> core::Result<()> {
  let nothing = VARIANT::default();
  // SAFETY: only calls of COM, on a thread that has it from here to the last of them.
  unsafe {
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let asked = (|| {
      let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
      let mut handle = 0;
      let desktop = windows.FindWindowSW(&nothing, &nothing, SWC_DESKTOP, &mut handle, SWFO_NEEDDISPATCH)?;
      let browser: IShellBrowser = desktop
        .cast::<IServiceProvider>()?
        .QueryService(&SID_STopLevelBrowser)?;
      let view: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
      let explorer: IShellDispatch2 = view.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
      explorer.ShellExecute(&BSTR::from(address), &nothing, &nothing, &nothing, &nothing)
    })();
    CoUninitialize();
    asked
  }
}
