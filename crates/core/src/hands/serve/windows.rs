use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::UI::HiDpi::{
  AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetThreadDpiAwarenessContext,
  SetProcessDpiAwarenessContext,
};

pub fn prepare() -> Result<(), String> {
  // SAFETY: both only set how this process works, and nothing was asked of Windows before that would depend on it.
  unsafe {
    let set = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if !AreDpiAwarenessContextsEqual(
      GetThreadDpiAwarenessContext(),
      DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    )
    .as_bool()
    {
      let why = set.err().map(|error| error.to_string()).unwrap_or_default();
      return Err(format!("It cannot see each monitor in its own scale: {why}"));
    }
    // With this every thread that says nothing of COM is in the apartment for many threads, as UI Automation wants it.
    CoIncrementMTAUsage().map_err(|error| format!("Windows does not let it use COM: {error}"))?;
  }
  Ok(())
}
