use std::collections::HashMap;
use std::ffi::CStr;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use simpleharness_link::address::of_chat;
use simpleharness_link::chat::ChatId;

use super::{Notice, Notifier};

/// Longer than macOS takes, unless it asks the person whether they want any notices.
const SOON: Duration = Duration::from_secs(5);
const SWITCHED_OFF: &str = "its notices are switched off for simpleharness";
const NOT_THE_APP: &str = "macOS takes notices only from simpleharness.app";

const AS_SOUND: usize = 1 << 1;
const AS_ALERT: usize = 1 << 2;
const UTF_8: usize = 4;

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}

#[derive(Default)]
pub struct MacNotices {
  /// The person can take hours to answer whether they want any, and by then a notice can be of no use.
  waiting: Arc<Mutex<HashMap<ChatId, Notice>>>,
}

type Done = Sender<Result<(), String>>;

impl MacNotices {
  fn waiting(&self) -> MutexGuard<'_, HashMap<ChatId, Notice>> {
    self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Notifier for MacNotices {
  fn show(&self, notice: &Notice) -> Result<(), String> {
    let (done, is_done) = mpsc::channel();
    autoreleasepool(|_| {
      let center = center().ok_or(NOT_THE_APP)?;
      self.waiting().insert(notice.chat, notice.clone());
      let (waiting, notice) = (self.waiting.clone(), notice.clone());
      let answered = RcBlock::new(move |is_allowed: Bool, _: *mut AnyObject| {
        // Whoever takes the notice away meanwhile waits until macOS has it.
        let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
        if waiting.get(&notice.chat) != Some(&notice) {
          return;
        }
        waiting.remove(&notice.chat);
        match is_allowed.as_bool() {
          true => add(&notice, done.clone()),
          false => _ = done.send(Err(SWITCHED_OFF.into())),
        }
      });
      // SAFETY: the center copies the block, which may be called on any thread: all that it holds may go to one.
      let _: () = unsafe {
        msg_send![&*center, requestAuthorizationWithOptions: AS_SOUND | AS_ALERT, completionHandler: &*answered]
      };
      Ok::<_, String>(())
    })?;
    match is_done.recv_timeout(SOON) {
      Ok(done) => done,
      // The person is being asked, or a newer one has taken its place.
      Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Ok(()),
    }
  }

  fn take_away(&self, chat: ChatId) -> Result<(), String> {
    self.waiting().remove(&chat);
    autoreleasepool(|_| {
      let Some(center) = center() else {
        return;
      };
      let name = text(&of_chat(chat));
      // SAFETY: an array of one text, which is what it takes.
      unsafe {
        let names: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*name];
        let _: () = msg_send![&*center, removeDeliveredNotificationsWithIdentifiers: &*names];
      }
    });
    Ok(())
  }
}

/// macOS ends a program that asks for it and belongs to no app.
fn center() -> Option<Retained<AnyObject>> {
  // SAFETY: both are there for every program, and the name is nil outside of an app.
  unsafe {
    let bundle: Retained<AnyObject> = msg_send![class!(NSBundle), mainBundle];
    let name: Option<Retained<AnyObject>> = msg_send![&*bundle, bundleIdentifier];
    name?;
    msg_send![class!(UNUserNotificationCenter), currentNotificationCenter]
  }
}

fn add(notice: &Notice, done: Done) {
  autoreleasepool(|_| {
    let Some(center) = center() else {
      return;
    };
    let (content, name) = (content(notice), text(&of_chat(notice.chat)));
    let added = RcBlock::new(move |error: *mut AnyObject| {
      // SAFETY: it is nil or an error that lives as long as this call.
      let error = unsafe { error.as_ref() };
      let _ = done.send(error.map_or(Ok(()), |error| Err(said_by(error))));
    });
    // SAFETY: without a trigger it shows at once. The center copies the block, and all that it holds may go to any thread.
    unsafe {
      let request: Retained<AnyObject> = msg_send![
        class!(UNNotificationRequest),
        requestWithIdentifier: &*name,
        content: &*content,
        trigger: std::ptr::null::<AnyObject>()
      ];
      let _: () = msg_send![&*center, addNotificationRequest: &*request, withCompletionHandler: &*added];
    }
  });
}

fn content(notice: &Notice) -> Retained<AnyObject> {
  // SAFETY: each takes a text, and the last one the sound that the system has for all.
  unsafe {
    let content: Retained<AnyObject> = msg_send![class!(UNMutableNotificationContent), new];
    let _: () = msg_send![&*content, setTitle: &*text(&notice.what)];
    let _: () = msg_send![&*content, setSubtitle: &*text(&notice.of)];
    if let Some(words) = &notice.words {
      let _: () = msg_send![&*content, setBody: &*text(words)];
    }
    let sound: Retained<AnyObject> = msg_send![class!(UNNotificationSound), defaultSound];
    let _: () = msg_send![&*content, setSound: &*sound];
    content
  }
}

fn text(text: &str) -> Retained<AnyObject> {
  // SAFETY: it copies as many bytes as are said, and they are UTF-8, so there is always a text.
  unsafe {
    let made: Allocated<AnyObject> = msg_send![class!(NSString), alloc];
    msg_send![made, initWithBytes: text.as_ptr().cast::<std::ffi::c_void>(), length: text.len(), encoding: UTF_8]
  }
}

fn said_by(error: &AnyObject) -> String {
  // SAFETY: every error has this text.
  read(&unsafe { msg_send![error, localizedDescription] })
}

fn read(text: &Retained<AnyObject>) -> String {
  // SAFETY: `text` is one of the system's texts, and what it points to ends with a zero and lives as long as the text.
  unsafe {
    let bytes: *const std::ffi::c_char = msg_send![&**text, UTF8String];
    match bytes.is_null() {
      true => String::new(),
      false => CStr::from_ptr(bytes).to_string_lossy().into_owned(),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn notice() -> Notice {
    Notice {
      chat: 12,
      what: "\"Claude\" & 'Code' is <b>done</b>".into(),
      of: "Gr\u{fc}\u{df}e \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{b7} caf\u{e9}".into(),
      words: Some("All 100% %@ of it.".into()),
      stays: true,
    }
  }

  /// Nothing is shown here: macOS only reads it.
  #[test]
  fn notice_reaches_macos_with_every_letter() {
    let mut notice = notice();
    let says = |notice: &Notice| {
      let content = content(notice);
      // SAFETY: it has these three texts, and one that was not given can be nil.
      let texts: [Option<Retained<AnyObject>>; 3] = unsafe {
        [
          msg_send![&*content, title],
          msg_send![&*content, subtitle],
          msg_send![&*content, body],
        ]
      };
      texts.map(|text| text.as_ref().map(read).unwrap_or_default())
    };
    assert_eq!(says(&notice), [&notice.what, &notice.of, "All 100% %@ of it."]);
    notice.words = None;
    assert_eq!(says(&notice), [&notice.what, &notice.of, ""]);
  }

  #[test]
  fn notice_of_a_program_outside_of_the_app_is_refused_and_does_not_end_it() {
    let notices = MacNotices::default();
    assert_eq!(notices.show(&notice()), Err(NOT_THE_APP.into()));
    assert_eq!(notices.take_away(12), Ok(()));
    assert!(notices.waiting().is_empty());
  }
}
