use lurq::raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};

/// The Mac makes a window only on the first thread of a program, and no test runs on that one.
pub struct Aside(());

impl Aside {
  pub fn hidden() -> Self {
    Self::past_every_screen((0, 0))
  }

  pub fn past_every_screen(_: (u32, u32)) -> Self {
    unimplemented!("on a Mac no test has a window yet, and so none takes a picture or shows a page of the browser")
  }
}

impl HasWindowHandle for Aside {
  fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
    Err(HandleError::Unavailable)
  }
}

impl HasDisplayHandle for Aside {
  fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
    Err(HandleError::Unavailable)
  }
}
