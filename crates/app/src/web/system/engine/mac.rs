use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::sync::{Arc, Mutex};

use lurq::core::Effect;
use lurq_browser::{Area, End, JournalOptions, Level, Listening, Site, WebPage, What};
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use simpleharness_link::settings::Theme;

use super::{Came, Hears};
use crate::first_thread;
use crate::known::lock;
use crate::web::Missing;
use crate::web::system::heard::without_place;

const TELLS_THAT_IT_CAME: &str = include_str!("../scripts/tells_that_it_came.js");
const FORGETS: &str = include_str!("../scripts/forgets.js");

/// What lurq_browser says of a part that did not load, in place of the system's words.
const A_PART: &str = "it did not load";

/// The numbers of `NSURLErrorDomain`. `lurq_browser` gives only the text of an error, in the language of the system.
const WHY: [(i32, Missing); 8] = [
  (-1009, Missing::NoInternet),
  (-1018, Missing::NoInternet),
  (-1020, Missing::NoInternet),
  (-1003, Missing::NoSuchSite),
  (-1006, Missing::NoSuchSite),
  (-1001, Missing::NoAnswer),
  (-1004, Missing::NoAnswer),
  (-1005, Missing::NoAnswer),
];

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
  static NSApp: *mut AnyObject;
}

pub fn journal() -> JournalOptions {
  JournalOptions {
    network: true,
    console: true,
    errors: true,
    ..JournalOptions::default()
  }
}

/// WebKit has no DevTools, and `lurq_browser` does not tell that another page is there. So a script in each page does.
/// `lurq_browser` also says an address when the page is only on its way there, while the one before can still write what it likes.
/// So an address counts once its page has come, or where nothing is on its way.
pub struct Arrivals {
  secret: String,
  known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
  said: String,
  going: Option<String>,
  goings: u64,
  failed: Option<String>,
  comes_again_by: VecDeque<String>,
}

const MOST: usize = 1000;

pub type Listens = (Listening, Effect);

impl Arrivals {
  pub fn new() -> Self {
    let mut secret = [0; 16];
    getrandom::fill(&mut secret).expect("the system has chance to give");
    Self {
      secret: format!("{:032x}", u128::from_ne_bytes(secret)),
      known: Mutex::default(),
    }
  }

  pub fn scripts(&self) -> Vec<String> {
    vec![format!("{}('{}')", TELLS_THAT_IT_CAME.trim_end(), self.secret)]
  }

  /// Its script is in the view of this page and in no other.
  pub fn secret(&self) -> &str {
    &self.secret
  }

  pub fn goes_to(&self, address: &str) {
    let mut known = lock(&self.known);
    known.going = Some(address.to_owned());
    known.goings += 1;
    known.failed = None;
  }

  pub fn has_ended(&self) {
    lock(&self.known).going = None;
  }

  pub fn listen(self: &Arc<Self>, page: &WebPage, hears: Hears) -> Listens {
    let hears = Arc::new(hears);
    let listening = page.journal().listen({
      let (own, hears) = (self.clone(), hears.clone());
      move |entry| match &entry.what {
        What::Request {
          address,
          kind,
          end: End::Failed(why),
          ..
        } if kind == "Document" && why != A_PART => lock(&own.known).failed = Some(address.clone()),
        What::Console {
          level: Level::Debug,
          text,
          ..
        } => {
          if let Some(came) = own.came(text) {
            let (Came::Page { address } | Came::Why { going: address }) = &came;
            (hears.is_at)(address);
            (hears.comes)(came);
          }
        }
        _ => {}
      }
    });
    let follows = {
      let (own, page, address) = (self.clone(), page.clone(), page.address().clone());
      Effect::new(move || own.is_said_to_be_at(&page, address.get(), &hears))
    };
    (listening, follows)
  }

  fn came(&self, text: &str) -> Option<Came> {
    let mut known = lock(&self.known);
    let known = &mut *known;
    match text.strip_prefix(&self.secret) {
      Some(again) => {
        let again: Vec<_> = again.split_whitespace().map(str::to_owned).collect();
        // It is said twice.
        if again
          .last()
          .is_none_or(|last| known.comes_again_by.back() == Some(last))
        {
          return None;
        }
        known.comes_again_by.extend(again);
        let past = known.comes_again_by.len().saturating_sub(MOST);
        known.comes_again_by.drain(..past);
      }
      None => {
        let at = known.comes_again_by.iter().position(|again| again == text)?;
        known.comes_again_by.remove(at);
      }
    }
    let address = known.said.clone();
    known.going = None;
    Some(match known.failed.take() {
      Some(going) if without_place(&going) == without_place(&address) => Came::Why { going },
      _ => Came::Page { address },
    })
  }

  /// It is a move within the page, unless the page asks where it goes before it answers.
  fn is_said_to_be_at(self: &Arc<Self>, page: &WebPage, address: String, hears: &Arc<Hears>) {
    let goings = {
      let mut known = lock(&self.known);
      known.said.clone_from(&address);
      if known.going.is_some() {
        return;
      }
      known.goings
    };
    let (own, hears) = (self.clone(), hears.clone());
    page.storage(Area::Page).then(move |_| {
      let stays = {
        let known = lock(&own.known);
        known.goings == goings && known.said == address
      };
      if stays && !address.is_empty() {
        (hears.is_at)(&address);
        (hears.moves)(&address);
      }
    });
  }
}

/// A page looks like the app that shows it.
pub fn tell_the_theme(_page: &WebPage, theme: Theme) {
  first_thread::does(move || {
    let name = match theme {
      Theme::Dark => c"NSAppearanceNameDarkAqua",
      Theme::Light => c"NSAppearanceNameAqua",
    };
    // SAFETY: this is the first thread, and the pool outlives all that is made here.
    autoreleasepool(|_| unsafe {
      let looks: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: text(name)];
      if !NSApp.is_null() && !looks.is_null() {
        let _: () = msg_send![NSApp, setAppearance: looks];
      }
    });
  });
}

/// For some seconds the page may do what it may after a press.
pub fn is_so(page: &WebPage, script: &str) -> impl Future<Output = Option<bool>> + Send + 'static {
  let said = page.eval(script);
  async move { said.await.ok()?.as_bool() }
}

/// WebKit asks before it sends one again, and `lurq_browser` answers no, but not where the address names a place in the page.
pub fn no_form_is_sent_again(_page: &WebPage, then: impl FnOnce(Option<&str>) + Send + 'static) {
  then(None);
}

pub fn may_not_start(_page: &WebPage, _tells: impl FnOnce() + Send + 'static) {}

/// Of a step in a frame, or to the same address, WebKit tells nothing. The page answers only once it has begun the step.
pub fn after_a_step_through_history(page: &WebPage, tells: impl FnOnce() + Send + 'static) {
  page.storage(Area::Page).then(move |_| tells());
}

/// All but its cookies and what is the page's alone. WebKit forgets only for all sites at once.
pub async fn forget_site(page: &WebPage, _site: &Site) {
  if let Ok(items) = page.storage(Area::Local).await {
    let gone = items.into_keys().map(|name| (name, None));
    let _ = page.change_storage(Area::Local, gone).await;
  }
  let _ = page.eval(FORGETS).await;
}

/// It is told only of a page that did not come. One that was stopped, or is a file, is not among them.
pub fn missing(why: &str) -> Option<Missing> {
  let of_it = WHY
    .iter()
    .find(|(number, _)| in_the_words_of_the_system(*number).as_deref() == Some(why));
  Some(of_it.map_or(Missing::Other, |(_, missing)| *missing))
}

fn in_the_words_of_the_system(number: i32) -> Option<String> {
  let key = CString::new(format!("Err{number}")).ok()?;
  // SAFETY: the pool outlives all that is made here, and the text is copied before it is drained.
  autoreleasepool(|_| unsafe {
    let network: *mut AnyObject = msg_send![class!(NSBundle), bundleWithIdentifier: text(c"com.apple.CFNetwork")];
    let nothing = std::ptr::null::<AnyObject>();
    let said: *mut AnyObject = msg_send![network, localizedStringForKey: text(&key), value: nothing, table: nothing];
    let said: *const std::ffi::c_char = msg_send![said, UTF8String];
    (!said.is_null()).then(|| CStr::from_ptr(said).to_string_lossy().into_owned())
  })
}

/// # Safety
/// It lasts as long as the pool around it.
unsafe fn text(of: &CStr) -> *mut AnyObject {
  // SAFETY: the text ends with a zero, and is copied.
  unsafe { msg_send![class!(NSString), stringWithUTF8String: of.as_ptr()] }
}
