use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use block2::RcBlock;
use futures_util::future::BoxFuture;
use lurq::app::biometry::{self, AuthError, AuthPolicy};
use lurq::app::open_url;
use lurq::app::window::WindowHandle;
use lurq::files::{FileDialog, FileKind, FileSource};
use objc2::encode::{Encode, Encoding};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool};
use objc2::{MainThreadMarker, class, msg_send};
use objc2_foundation::{NSArray, NSData};
use simpleharness_link::turn::Image;
use tokio::sync::oneshot;
use tokio::task::spawn_blocking;

use super::{Eye, From, NoCamera, System};

mod camera;

type Obj = Retained<AnyObject>;

/// A model sees no more of a larger one.
const LONGEST: f64 = 2048.0;
const QUALITY: f64 = 0.85;

#[link(name = "UIKit", kind = "framework")]
unsafe extern "C" {
  fn UIImageJPEGRepresentation(image: *const AnyObject, quality: f64) -> *mut NSData;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
  wide: f64,
  high: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
  x: f64,
  y: f64,
  size: Size,
}

// SAFETY: they are laid out as `CGSize` and `CGRect`.
unsafe impl Encode for Size {
  const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

// SAFETY: as above, `CGPoint` first.
unsafe impl Encode for Rect {
  const ENCODING: Encoding = Encoding::Struct(
    "CGRect",
    &[
      Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]),
      Size::ENCODING,
    ],
  );
}

#[derive(Default)]
pub struct Iphone;

impl System for Iphone {
  fn recognises(&self, reason: &str) -> BoxFuture<'static, Result<(), AuthError>> {
    let (says, said) = oneshot::channel();
    biometry::authenticate(reason, AuthPolicy::BiometryOrPasscode, move |recognised| {
      let _ = says.send(recognised);
    });
    Box::pin(async { said.await.unwrap_or(Err(AuthError::Cancelled)) })
  }

  fn pictures(&self, window: &WindowHandle, from: From) -> BoxFuture<'static, Result<Vec<Image>, ()>> {
    let source = match from {
      From::Library => FileSource::PhotoLibrary,
      From::Camera => FileSource::Camera,
      From::File => FileSource::Files,
    };
    let dialog = FileDialog::new()
      .sources([source])
      .filter("", FileKind::Image.extensions())
      .multiple(true);
    let picks = dialog.pick(window);
    Box::pin(async move {
      let picked = picks.await;
      let read = spawn_blocking(move || {
        let read = picked
          .iter()
          .map(|file| file.read().ok().as_deref().and_then(for_a_model));
        read.collect::<Option<Vec<_>>>()
      });
      read.await.ok().flatten().ok_or(())
    })
  }

  fn shares(&self, picture: &Image) {
    // It is asked for by a press, which comes there.
    if let Some(main) = MainThreadMarker::new() {
      shares(main, picture);
    }
  }

  fn opens_its_settings(&self) {
    if let Err(error) = open_url("app-settings:") {
      tracing::warn!(%error, "the settings of the iPhone can't be opened");
    }
  }

  fn opens_the_eye(
    &self,
    found: Box<dyn Fn(&str) + Send + Sync>,
  ) -> BoxFuture<'static, Result<Arc<dyn Eye>, NoCamera>> {
    Box::pin(async move {
      if !camera::is_allowed().await {
        return Err(NoCamera);
      }
      let opened = spawn_blocking(move || camera::Camera::opens(found)).await;
      match opened {
        Ok(Some(camera)) => Ok(Arc::new(camera) as Arc<dyn Eye>),
        Ok(None) | Err(_) => Err(NoCamera),
      }
    })
  }
}

/// Upright and as a JPEG, for not every model takes what an iPhone takes pictures in.
fn for_a_model(bytes: &[u8]) -> Option<Image> {
  autoreleasepool(|_| {
    let data = NSData::with_bytes(bytes);
    // SAFETY: these can be used on every thread. The block is only called during `imageWithActions`, and the picture lives as
    // long.
    let jpeg = unsafe {
      let picture: Option<Obj> = msg_send![class!(UIImage), imageWithData: &*data];
      let picture = picture?;
      let size: Size = msg_send![&*picture, size];
      let scale: f64 = msg_send![&*picture, scale];
      let (wide, high) = (size.wide * scale, size.high * scale);
      let smaller = (LONGEST / wide.max(high)).min(1.0);
      let size = Size {
        wide: (wide * smaller).round().max(1.0),
        high: (high * smaller).round().max(1.0),
      };
      let format: Obj = msg_send![class!(UIGraphicsImageRendererFormat), preferredFormat];
      let _: () = msg_send![&*format, setScale: 1.0f64];
      let _: () = msg_send![&*format, setOpaque: true];
      let renderer = msg_send![class!(UIGraphicsImageRenderer), alloc];
      let renderer: Obj = msg_send![renderer, initWithSize: size, format: &*format];
      let whole = Rect { x: 0.0, y: 0.0, size };
      let from = picture.clone();
      let draws = RcBlock::new(move |_: *mut AnyObject| {
        let _: () = msg_send![&*from, drawInRect: whole];
      });
      let drawn: Option<Obj> = msg_send![&*renderer, imageWithActions: &*draws];
      Retained::from_raw(retained(UIImageJPEGRepresentation(&*drawn?, QUALITY)))?
    };
    Some(Image {
      media_type: "image/jpeg".into(),
      bytes: jpeg.to_vec().into(),
    })
  })
}

/// Of one that belongs to nobody yet.
unsafe fn retained(data: *mut NSData) -> *mut NSData {
  if !data.is_null() {
    // SAFETY: whoever calls has it from a function that gives it autoreleased.
    let _: *mut c_void = unsafe { msg_send![data, retain] };
  }
  data
}

fn shares(_: MainThreadMarker, picture: &Image) {
  let data = NSData::with_bytes(&picture.bytes);
  // SAFETY: on the main thread, with the classes of UIKit.
  unsafe {
    let picture: Option<Obj> = msg_send![class!(UIImage), imageWithData: &*data];
    let (Some(picture), Some(over)) = (picture, in_front()) else {
      return;
    };
    let all = NSArray::from_retained_slice(&[picture]);
    let sheet = msg_send![class!(UIActivityViewController), alloc];
    let none: Option<&NSArray<AnyObject>> = None;
    let sheet: Obj = msg_send![sheet, initWithActivityItems: &*all, applicationActivities: none];
    let then: Option<&block2::Block<dyn Fn()>> = None;
    let _: () = msg_send![&*over, presentViewController: &*sheet, animated: true, completion: then];
  }
}

/// SAFETY: only on the main thread.
unsafe fn in_front() -> Option<Obj> {
  // SAFETY: as said above. All of these can be missing, and then nothing is shown.
  unsafe {
    let app: Obj = msg_send![class!(UIApplication), sharedApplication];
    let delegate: Option<Obj> = msg_send![&*app, connectedScenes];
    let scene: Option<Obj> = msg_send![&*delegate?, anyObject];
    let window: Option<Obj> = msg_send![&*scene?, keyWindow];
    let mut front: Obj = {
      let root: Option<Obj> = msg_send![&*window?, rootViewController];
      root?
    };
    loop {
      let over: Option<Obj> = msg_send![&*front, presentedViewController];
      match over {
        Some(over) => front = over,
        None => return Some(front),
      }
    }
  }
}

fn locked<T>(of: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An object that can be used on every thread, but is not said to be so.
struct Everywhere(Obj);

// SAFETY: whoever makes one says so.
unsafe impl Send for Everywhere {}
// SAFETY: as above.
unsafe impl Sync for Everywhere {}

fn yes(of: Bool) -> bool {
  of.as_bool()
}
