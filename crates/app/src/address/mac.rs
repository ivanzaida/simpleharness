//! macOS starts no second program: it tells the one that runs, or that it has just started, what was pressed.

use std::ffi::{CStr, c_char};

use block2::DynBlock;
use lurq::app::window::AppEvent;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, DefinedClass, class, define_class, msg_send};

use super::comes_with;
use crate::computers::Computers;

const WITH_SOUND: usize = 1 << 1;
const IN_THE_LIST: usize = 1 << 3;
const AS_BANNER: usize = 1 << 4;

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}

define_class!(
  // SAFETY: `NSObject` asks nothing of what is made from it, and there is no `Drop`.
  #[unsafe(super(NSObject))]
  #[name = "SimpleharnessHearsNotices"]
  #[ivars = Computers]
  struct Hears;

  impl Hears {
    #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
    fn is_pressed(&self, _: &AnyObject, response: &AnyObject, done: &DynBlock<dyn Fn()>) {
      if let Some(address) = address_of(response) {
        comes_with(self.ivars(), &address);
      }
      done.call(());
    }

    /// Without it macOS shows none while the app is in front, and the person can be in another chat.
    #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
    fn is_to_be_shown(&self, _: &AnyObject, _: &AnyObject, answers: &DynBlock<dyn Fn(usize)>) {
      answers.call((WITH_SOUND | IN_THE_LIST | AS_BANNER,));
    }
  }
);

/// Before the window runs, for macOS tells what it was started with only once.
pub fn hears(computers: &Computers) {
  let own = computers.clone();
  computers.here().window.on_app_event(move |event| {
    if let AppEvent::OpenUrl(address) = event {
      comes_with(&own, address);
    }
  });
  // SAFETY: macOS ends a program that asks for the center and belongs to no app, and only an app has a name here.
  unsafe {
    let bundle: Retained<AnyObject> = msg_send![class!(NSBundle), mainBundle];
    let name: Option<Retained<AnyObject>> = msg_send![&*bundle, bundleIdentifier];
    if name.is_none() {
      return;
    }
    let hears: Retained<Hears> = msg_send![super(Hears::alloc().set_ivars(computers.clone())), init];
    let center: Retained<AnyObject> = msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
    let _: () = msg_send![&*center, setDelegate: &*hears];
    // The center does not keep it.
    std::mem::forget(hears);
  }
}

fn address_of(response: &AnyObject) -> Option<String> {
  // SAFETY: a response has a notice, that a request and that a name, which the runner has made of the address of the chat.
  unsafe {
    let notice: Retained<AnyObject> = msg_send![response, notification];
    let request: Retained<AnyObject> = msg_send![&*notice, request];
    let name: Retained<AnyObject> = msg_send![&*request, identifier];
    let bytes: *const c_char = msg_send![&*name, UTF8String];
    (!bytes.is_null()).then(|| CStr::from_ptr(bytes).to_string_lossy().into_owned())
  }
}
