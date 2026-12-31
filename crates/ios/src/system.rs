use std::sync::Arc;

use futures_util::future::BoxFuture;
use lurq::app::biometry::AuthError;
use lurq::app::window::WindowHandle;
use lurq::images::ImageData;
use simpleharness_link::turn::Image;

#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
pub use self::ios::Iphone;

/// What only the iPhone itself can do.
pub trait System: Send + Sync + 'static {
  /// Whether it is the person who holds it. `reason` is shown to them.
  fn recognises(&self, reason: &str) -> BoxFuture<'static, Result<(), AuthError>>;
  /// Already as every model can take them. `Err` if one of them can't be read.
  fn pictures(&self, window: &WindowHandle, from: From) -> BoxFuture<'static, Result<Vec<Image>, ()>>;
  /// Over what the window shows.
  fn shares(&self, picture: &Image);
  fn opens_its_settings(&self);
  /// `found` is told each code that comes before the camera, as long as the eye is kept.
  fn opens_the_eye(&self, found: Box<dyn Fn(&str) + Send + Sync>)
  -> BoxFuture<'static, Result<Arc<dyn Eye>, NoCamera>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
  Library,
  Camera,
  File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoCamera;

pub trait Eye: Send + Sync {
  /// `None` if it sees nothing that could be shown.
  fn sees(&self) -> Option<ImageData>;
  fn lights(&self, on: bool);
}

/// For a build that is no iPhone's: it only shows how the app looks.
pub struct Nowhere;

impl System for Nowhere {
  fn recognises(&self, _: &str) -> BoxFuture<'static, Result<(), AuthError>> {
    Box::pin(async { Err(AuthError::Unavailable) })
  }

  fn pictures(&self, _: &WindowHandle, _: From) -> BoxFuture<'static, Result<Vec<Image>, ()>> {
    Box::pin(async { Ok(Vec::new()) })
  }

  fn shares(&self, _: &Image) {}

  fn opens_its_settings(&self) {}

  fn opens_the_eye(&self, _: Box<dyn Fn(&str) + Send + Sync>) -> BoxFuture<'static, Result<Arc<dyn Eye>, NoCamera>> {
    Box::pin(async { Err(NoCamera) })
  }
}
