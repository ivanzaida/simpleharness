use std::ffi::c_void;
use std::ptr;

use objc2::ffi::{class_getInstanceMethod, class_replaceMethod, method_getTypeEncoding, object_getClass};
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::sel;

#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
  fn MTLCreateSystemDefaultDevice() -> *mut AnyObject;
}

unsafe extern "C-unwind" fn gives_none(
  _device: *mut AnyObject,
  _asked: Sel,
  _like: *mut c_void,
  _count: usize,
  _options: usize,
) -> *mut AnyObject {
  ptr::null_mut()
}

/// wgpu 31.0.1 tries them on each new device, and the simulator ends the program for it. With none it draws in its other way.
pub fn has_no_indirect_commands() {
  let asked = sel!(newIndirectCommandBufferWithDescriptor:maxCommandCount:options:);
  // SAFETY: what takes its place has the arguments of the method, and "no buffer" is an answer that wgpu expects. The device is
  // never released, for the simulator has only one.
  unsafe {
    let device = MTLCreateSystemDefaultDevice();
    if device.is_null() {
      return;
    }
    let class = object_getClass(device).cast_mut();
    let method = class_getInstanceMethod(class, asked);
    if method.is_null() {
      return;
    }
    type Gives = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut c_void, usize, usize) -> *mut AnyObject;
    let instead = std::mem::transmute::<Gives, Imp>(gives_none);
    class_replaceMethod(class, asked, instead, method_getTypeEncoding(method));
  }
}
