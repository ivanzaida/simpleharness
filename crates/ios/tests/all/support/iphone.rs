use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use lurq::app::biometry::AuthError;
use lurq::app::window::WindowHandle;
use lurq::images::ImageData;
use simpleharness_ios::system::{Eye, From, NoCamera, System};
use simpleharness_link::turn::Image;

use super::computer::{lock, picture};

type Found = Arc<dyn Fn(&str) + Send + Sync>;

/// In the place of what only iOS can do.
#[derive(Clone, Default)]
pub struct Iphone(Arc<Inner>);

#[derive(Default)]
struct Inner {
  stranger: Mutex<Option<AuthError>>,
  looked: Mutex<usize>,
  has_no_camera: Mutex<bool>,
  found: Mutex<Option<Found>>,
  did: Mutex<Vec<&'static str>>,
}

impl Iphone {
  pub fn sees_a_stranger(&self, why: impl Into<Option<AuthError>>) {
    *lock(&self.0.stranger) = why.into();
  }

  /// How often somebody had to show their face since the last time.
  pub fn looked(&self) -> usize {
    std::mem::take(&mut lock(&self.0.looked))
  }

  pub fn has_no_camera(&self) {
    *lock(&self.0.has_no_camera) = true;
  }

  /// A code comes before the camera.
  pub fn sees(&self, code: &str) {
    let found = lock(&self.0.found).clone().unwrap();
    found(code);
  }

  pub fn did(&self) -> Vec<&'static str> {
    std::mem::take(&mut lock(&self.0.did))
  }
}

struct Sees;

impl Eye for Sees {
  fn sees(&self) -> Option<ImageData> {
    None
  }

  fn lights(&self, _: bool) {}
}

impl System for Iphone {
  fn recognises(&self, _: &str) -> BoxFuture<'static, Result<(), AuthError>> {
    *lock(&self.0.looked) += 1;
    let stranger = lock(&self.0.stranger).clone();
    Box::pin(async move { stranger.map_or(Ok(()), Err) })
  }

  fn pictures(&self, _: &WindowHandle, _: From) -> BoxFuture<'static, Result<Vec<Image>, ()>> {
    Box::pin(async { Ok(picture("printed").into_iter().collect()) })
  }

  fn shares(&self, _: &Image) {
    lock(&self.0.did).push("shares");
  }

  fn opens_its_settings(&self) {
    lock(&self.0.did).push("opens its settings");
  }

  fn opens_the_eye(
    &self,
    found: Box<dyn Fn(&str) + Send + Sync>,
  ) -> BoxFuture<'static, Result<Arc<dyn Eye>, NoCamera>> {
    let opens: Result<Arc<dyn Eye>, NoCamera> = if *lock(&self.0.has_no_camera) {
      Err(NoCamera)
    } else {
      *lock(&self.0.found) = Some(found.into());
      Ok(Arc::new(Sees))
    };
    Box::pin(async { opens })
  }
}
