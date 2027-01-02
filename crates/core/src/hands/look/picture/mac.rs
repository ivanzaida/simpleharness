use std::collections::HashMap;
use std::convert::Infallible;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
  CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::NSError;
use objc2_screen_capture_kit::{
  SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow,
};

use super::{NoPicture, Shot, Stands, Tiles};
use crate::hands::mac::server;
use crate::hands::patience::Free;
use crate::hands::{Area, Handle, Stop, Trouble};

const CAPTURE: Duration = Duration::from_secs(3);
const BEAT: Duration = Duration::from_millis(50);

/// macOS is asked for each window once, and again when it has another size.
#[derive(Default)]
pub struct Source {
  known: HashMap<Handle, (Area, Retained<SCWindow>)>,
}

/// None: a picture of one window takes about as long as the next one of a film would.
pub struct Watching(Box<Infallible>);

impl Watching {
  pub fn current(&mut self, _: &Stop) -> Result<Option<Rc<Tiles>>, Trouble> {
    match *self.0 {}
  }
}

impl Source {
  pub fn watch(&mut self, _: Handle, _: &Stop) -> Result<Option<Watching>, Trouble> {
    Ok(None)
  }

  /// In points, so that a place in it is one on the screen.
  pub fn shoot(&mut self, window: Handle, _: Stands, stop: &Stop) -> Result<Shot, NoPicture> {
    let about = server::one(window).ok_or(NoPicture::Failed)?;
    if about.is_kept {
      return Err(NoPicture::Kept);
    }
    let was_known = self.known.contains_key(&window);
    let shot = autoreleasepool(|_| {
      let known = self.window(window, about.place, stop)?;
      shoot(&known, about.place, stop)
    });
    if shot.is_some() || !was_known {
      return shot.ok_or(NoPicture::Failed);
    }
    self.known.remove(&window);
    let again = autoreleasepool(|_| {
      let known = self.window(window, about.place, stop)?;
      shoot(&known, about.place, stop)
    });
    again.ok_or(NoPicture::Failed)
  }

  fn window(&mut self, window: Handle, place: Area, stop: &Stop) -> Option<Retained<SCWindow>> {
    let is_same = |(then, _): &&(Area, Retained<SCWindow>)| (then.width, then.height) == (place.width, place.height);
    if let Some((_, known)) = self.known.get(&window).filter(is_same) {
      return Some(known.clone());
    }
    let (tell, told) = mpsc::channel();
    let block = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
      // SAFETY: it is nothing or such an object, which is kept from here on.
      let _ = tell.send(unsafe { Retained::retain(content) }.map(Free::new));
    });
    // SAFETY: it only asks, and the block may be called on any thread.
    unsafe {
      SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
        true, true, &block,
      );
    }
    let content = wait(&told, stop)??.take();
    self.known.retain(|known, _| server::one(*known).is_some());
    // SAFETY: they only read what is there already.
    let all = unsafe { content.windows() };
    let found = all
      .iter()
      .find(|other| unsafe { other.windowID() } as isize == window.0)?;
    self.known.insert(window, (place, found.clone()));
    Some(found)
  }
}

fn wait<T>(told: &Receiver<T>, stop: &Stop) -> Option<T> {
  let ends = Instant::now() + CAPTURE;
  while stop.check().is_ok() && Instant::now() < ends {
    match told.recv_timeout(BEAT) {
      Ok(told) => return Some(told),
      Err(RecvTimeoutError::Timeout) => {}
      Err(RecvTimeoutError::Disconnected) => return None,
    }
  }
  None
}

fn shoot(window: &SCWindow, place: Area, stop: &Stop) -> Option<Shot> {
  let (width, height) = (usize::try_from(place.width).ok()?, usize::try_from(place.height).ok()?);
  if width == 0 || height == 0 {
    return None;
  }
  let (tell, told): (Sender<Option<Free<CFRetained<CGImage>>>>, _) = mpsc::channel();
  let block = RcBlock::new(move |image: *mut CGImage, _: *mut NSError| {
    let image = std::ptr::NonNull::new(image);
    // SAFETY: it is nothing or such an image, which is kept from here on.
    let _ = tell.send(image.map(|image| Free::new(unsafe { CFRetained::retain(image) })));
  });
  // SAFETY: all of it is ours, and the block may be called on any thread.
  unsafe {
    let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window);
    let how = SCStreamConfiguration::new();
    how.setWidth(width);
    how.setHeight(height);
    how.setScalesToFit(true);
    how.setShowsCursor(false);
    how.setIgnoreShadowsSingleWindow(true);
    SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(&filter, &how, Some(&block));
  }
  let image = wait(&told, stop)??.take();
  drawn(&image, width, height)
}

fn drawn(image: &CGImage, width: usize, height: usize) -> Option<Shot> {
  let mut pixels = vec![0u32; width * height];
  // SAFETY: the pixels are as many as is said, and outlive what draws into them.
  unsafe {
    let colours = CGColorSpace::with_name(Some(kCGColorSpaceSRGB))?;
    let how = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    let to = CGBitmapContextCreate(
      pixels.as_mut_ptr().cast(),
      width,
      height,
      8,
      width * 4,
      Some(&colours),
      how,
    )?;
    let all = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width as f64, height as f64));
    CGContext::draw_image(Some(&to), all, Some(image));
  }
  Some(Shot {
    pixels,
    unsure: Vec::new(),
    width,
    height,
  })
}
