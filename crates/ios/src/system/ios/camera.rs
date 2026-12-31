use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;
use std::thread;

use block2::RcBlock;
use lurq::images::ImageData;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{AnyThread, DefinedClass, class, define_class, msg_send};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use tokio::sync::oneshot;

use super::{Everywhere, Eye, Obj, locked, yes};

/// `AVAuthorizationStatus`.
const NOT_ASKED: isize = 0;
const ALLOWED: isize = 3;
/// The sensor lies on its side.
const UPRIGHT: f64 = 90.0;
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
const ONLY_READ: u64 = 1;
const QUEUE: &CStr = c"dev.lurq.simpleharness.camera";

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
  static AVMediaTypeVideo: *const AnyObject;
  static AVCaptureSessionPreset1280x720: *const AnyObject;
  static AVMetadataObjectTypeQRCode: *const AnyObject;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
  fn CMSampleBufferGetImageBuffer(sample: *mut c_void) -> *mut c_void;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
  static kCVPixelBufferPixelFormatTypeKey: *const NSString;
  fn CVPixelBufferLockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
  fn CVPixelBufferUnlockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
  fn CVPixelBufferGetBaseAddress(buffer: *mut c_void) -> *const u8;
  fn CVPixelBufferGetBytesPerRow(buffer: *mut c_void) -> usize;
  fn CVPixelBufferGetWidth(buffer: *mut c_void) -> usize;
  fn CVPixelBufferGetHeight(buffer: *mut c_void) -> usize;
}

unsafe extern "C" {
  fn dispatch_queue_create(label: *const c_char, attributes: *const c_void) -> *mut AnyObject;
}

pub async fn is_allowed() -> bool {
  let (says, said) = oneshot::channel();
  // SAFETY: it can be asked on every thread, and the block is called once.
  unsafe {
    let status: isize = msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeVideo];
    if status != NOT_ASKED {
      return status == ALLOWED;
    }
    let says = Mutex::new(Some(says));
    let answered = RcBlock::new(move |allowed: Bool| {
      if let Some(says) = locked(&says).take() {
        let _ = says.send(yes(allowed));
      }
    });
    let _: () = msg_send![
      class!(AVCaptureDevice),
      requestAccessForMediaType: AVMediaTypeVideo,
      completionHandler: &*answered
    ];
  }
  said.await.unwrap_or(false)
}

pub struct Camera {
  session: Everywhere,
  device: Everywhere,
  /// The outputs do not keep it.
  _hears: Retained<Hears>,
  picture: ImageData,
}

struct Heard {
  picture: ImageData,
  found: Box<dyn Fn(&str) + Send + Sync>,
}

define_class!(
  // SAFETY: an object of this class has nothing but what is in `Heard`, which can be used on every thread.
  #[unsafe(super(NSObject))]
  #[name = "SimpleharnessHearsTheCamera"]
  #[ivars = Heard]
  struct Hears;

  unsafe impl NSObjectProtocol for Hears {}

  impl Hears {
    #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
    fn sees(&self, _output: *mut AnyObject, sample: *mut c_void, _connection: *mut AnyObject) {
      // SAFETY: the sample lives as long as this call.
      if let Some(pixels) = unsafe { pixels(sample, &self.ivars().picture) } {
        self.ivars().picture.set_streaming_rgba(pixels);
      }
    }

    #[unsafe(method(captureOutput:didOutputMetadataObjects:fromConnection:))]
    fn finds(&self, _output: *mut AnyObject, found: &NSArray<AnyObject>, _connection: *mut AnyObject) {
      for code in found {
        // SAFETY: only codes were asked for, and each has this.
        let text: Option<Retained<NSString>> = unsafe { msg_send![&*code, stringValue] };
        if let Some(text) = text {
          (self.ivars().found)(&text.to_string());
        }
      }
    }
  }
);

/// `None` for one that has another size than what is shown.
unsafe fn pixels(sample: *mut c_void, shown: &ImageData) -> Option<Vec<u8>> {
  // SAFETY: the rows are read only while the buffer is locked, and only as far as it says that they reach.
  unsafe {
    let buffer = CMSampleBufferGetImageBuffer(sample);
    if buffer.is_null() || CVPixelBufferLockBaseAddress(buffer, ONLY_READ) != 0 {
      return None;
    }
    let (wide, high) = (CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer));
    let (from, row) = (CVPixelBufferGetBaseAddress(buffer), CVPixelBufferGetBytesPerRow(buffer));
    let fits = (wide, high) == (shown.width() as usize, shown.height() as usize) && !from.is_null() && row >= wide * 4;
    let pixels = fits.then(|| {
      let length = wide * high * 4;
      let mut pixels = shown.take_streaming_rgba_buffer().unwrap_or_default();
      pixels.resize(length, 0);
      for (line, into) in pixels.chunks_exact_mut(wide * 4).enumerate() {
        into.copy_from_slice(std::slice::from_raw_parts(from.add(line * row), wide * 4));
        for pixel in into.chunks_exact_mut(4) {
          pixel.swap(0, 2);
        }
      }
      pixels
    });
    CVPixelBufferUnlockBaseAddress(buffer, ONLY_READ);
    pixels
  }
}

impl Camera {
  /// Takes a while. `None` if there is none, as in the simulator.
  pub fn opens(found: Box<dyn Fn(&str) + Send + Sync>) -> Option<Self> {
    const WIDE: u32 = 720;
    const HIGH: u32 = 1280;
    let picture = ImageData::streaming_rgba(vec![0; (WIDE * HIGH * 4) as usize], WIDE, HIGH);
    let hears = Hears::alloc().set_ivars(Heard {
      picture: picture.clone(),
      found,
    });
    // SAFETY: a session can be made on every thread as long as it is only one, and nobody else has it yet. The outputs are
    // told of `hears` only as long as it is there: `Drop` ends the session before it goes.
    unsafe {
      let hears: Retained<Hears> = msg_send![super(hears), init];
      let device: Option<Obj> = msg_send![class!(AVCaptureDevice), defaultDeviceWithMediaType: AVMediaTypeVideo];
      let device = device?;
      let none: *mut *mut AnyObject = std::ptr::null_mut();
      let input: Option<Obj> = msg_send![class!(AVCaptureDeviceInput), deviceInputWithDevice: &*device, error: none];
      let input = input?;
      let session: Obj = msg_send![class!(AVCaptureSession), new];
      let frames: Obj = msg_send![class!(AVCaptureVideoDataOutput), new];
      let codes: Obj = msg_send![class!(AVCaptureMetadataOutput), new];
      let queue = Retained::from_raw(dispatch_queue_create(QUEUE.as_ptr(), std::ptr::null()))?;

      let _: () = msg_send![&*session, beginConfiguration];
      let _: () = msg_send![&*session, setSessionPreset: AVCaptureSessionPreset1280x720];
      let takes: Bool = msg_send![&*session, canAddInput: &*input];
      if !yes(takes) {
        return None;
      }
      let _: () = msg_send![&*session, addInput: &*input];
      for output in [&frames, &codes] {
        let takes: Bool = msg_send![&*session, canAddOutput: &**output];
        if !yes(takes) {
          return None;
        }
        let _: () = msg_send![&*session, addOutput: &**output];
      }
      let format = NSDictionary::from_retained_objects(
        &[&*kCVPixelBufferPixelFormatTypeKey],
        &[NSNumber::new_u32(BGRA)],
      );
      let _: () = msg_send![&*frames, setVideoSettings: &*format];
      let _: () = msg_send![&*frames, setSampleBufferDelegate: &*hears, queue: &*queue];
      let connection: Option<Obj> = msg_send![&*frames, connectionWithMediaType: AVMediaTypeVideo];
      if let Some(connection) = connection {
        let can: Bool = msg_send![&*connection, isVideoRotationAngleSupported: UPRIGHT];
        if yes(can) {
          let _: () = msg_send![&*connection, setVideoRotationAngle: UPRIGHT];
        }
      }
      let _: () = msg_send![&*codes, setMetadataObjectsDelegate: &*hears, queue: &*queue];
      // Only once it is part of the session does it know of any kind of code.
      let kinds = NSArray::from_slice(&[&*AVMetadataObjectTypeQRCode]);
      let _: () = msg_send![&*codes, setMetadataObjectTypes: &*kinds];
      let _: () = msg_send![&*session, commitConfiguration];
      let _: () = msg_send![&*session, startRunning];
      Some(Self {
        session: Everywhere(session),
        device: Everywhere(device),
        _hears: hears,
        picture,
      })
    }
  }
}

// SAFETY: a session and a device can be used on every thread, and `Hears` holds only what can be.
unsafe impl Send for Camera {}
// SAFETY: as above.
unsafe impl Sync for Camera {}

impl Eye for Camera {
  fn sees(&self) -> Option<ImageData> {
    Some(self.picture.clone())
  }

  fn lights(&self, on: bool) {
    let device = &self.device.0;
    // SAFETY: the light is only changed while the device is locked for it.
    unsafe {
      let has: Bool = msg_send![&**device, hasTorch];
      let none: *mut *mut AnyObject = std::ptr::null_mut();
      let locked: Bool = msg_send![&**device, lockForConfiguration: none];
      if !yes(locked) {
        return;
      }
      if yes(has) {
        let _: () = msg_send![&**device, setTorchMode: isize::from(on)];
      }
      let _: () = msg_send![&**device, unlockForConfiguration];
    }
  }
}

struct Ends(Obj, #[expect(dead_code, reason = "it goes only once the session has ended")] Retained<Hears>);

// SAFETY: as for `Camera`, from which they are.
unsafe impl Send for Ends {}

impl Drop for Camera {
  fn drop(&mut self) {
    let ends = Ends(self.session.0.clone(), self._hears.clone());
    // It waits for the camera, and this may be the thread that draws.
    thread::spawn(move || {
      let ends = ends;
      // SAFETY: it can be ended on every thread.
      let _: () = unsafe { msg_send![&*ends.0, stopRunning] };
    });
  }
}
