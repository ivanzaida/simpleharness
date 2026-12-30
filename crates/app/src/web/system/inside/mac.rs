use std::cell::Cell;
use std::ptr;
use std::sync::Weak;

use block2::RcBlock;
use lurq_browser::WebPage;
use lurq_browser::agent::Tool;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
  NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSColorSpace, NSDeviceRGBColorSpace,
  NSGraphicsContext, NSImage, NSRectFill, NSView,
};
use objc2_foundation::{NSData, NSDictionary, NSError, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{
  WKContentWorld, WKPDFConfiguration, WKScriptMessage, WKScriptMessageHandler, WKSnapshotConfiguration,
  WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
};
use serde_json::{Value, json};
use simpleharness_link::turn::Image;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::{
  Arc, Arrivals, HEARS, HIGHEST, Hands, Inside, NotDone, SECRETS, SILENCE, Spot, WIDEST, WORLD, between_two_documents,
  failed_in_the_page, is_told, words,
};
use crate::first_thread;

pub const TOOLS: [Tool; 4] = [Tool::Click, Tool::Type, Tool::Key, Tool::Scroll];
pub const CONTROL_OR_META: &str = "Meta";

/// WebKit has no DevTools, and `lurq_browser` asks a page only in the world of the page's own scripts, as if the person had pressed
/// there. So its view is asked itself. A page gets another view once it hung or was opened by another one, so the view is looked for
/// each time, by the script that `Arrivals` has put into it.
pub struct Eye(Arc<str>);

impl Eye {
  pub fn of(_page: &WebPage, arrivals: &Arrivals) -> Self {
    Self(arrivals.secret().into())
  }
}

fn first() -> MainThreadMarker {
  MainThreadMarker::new().expect("a view is asked for only on the first thread")
}

fn view_with(secret: &str) -> Option<Retained<WKWebView>> {
  let secret = NSString::from_str(secret);
  let windows = NSApplication::sharedApplication(first()).windows();
  windows
    .iter()
    .filter_map(|window| window.contentView())
    .flat_map(|content| views_in(&content))
    .find(|view| {
      // SAFETY: this is the first thread.
      let scripts = unsafe { view.configuration().userContentController().userScripts() };
      scripts
        .iter()
        .any(|script| unsafe { script.source() }.containsString(&secret))
    })
}

fn views_in(of: &NSView) -> Vec<Retained<WKWebView>> {
  let below = of.subviews();
  below
    .iter()
    .flat_map(|view| match view.downcast::<WKWebView>() {
      Ok(page) => vec![page],
      Err(other) => views_in(&other),
    })
    .collect()
}

fn world() -> Retained<WKContentWorld> {
  // SAFETY: of a name there is one for the whole program.
  unsafe { WKContentWorld::worldWithName(&NSString::from_str(WORLD), first()) }
}

define_class!(
  // SAFETY: an object of its own.
  #[unsafe(super(NSObject))]
  #[thread_kind = MainThreadOnly]
  #[ivars = Weak<Hands>]
  struct Ear;

  unsafe impl NSObjectProtocol for Ear {}

  unsafe impl WKScriptMessageHandler for Ear {
    #[unsafe(method(userContentController:didReceiveScriptMessage:))]
    fn hears(&self, _of: &WKUserContentController, said: &WKScriptMessage) {
      // SAFETY: WebKit gives a whole message.
      let said = unsafe { said.body() }.downcast::<NSString>();
      if let (Ok(said), Some(hands)) = (said, self.ivars().upgrade()) {
        is_told(&hands, &said.to_string());
      }
    }
  }
);

impl Ear {
  fn of(hands: &Arc<Hands>) -> Retained<Self> {
    let own = Self::alloc(first()).set_ivars(Arc::downgrade(hands));
    // SAFETY: `NSObject` has no other way to begin.
    unsafe { msg_send![super(own), init] }
  }
}

fn watches() -> String {
  format!("globalThis.{HEARS} = (said) => webkit.messageHandlers.{HEARS}.postMessage(said);\n{SECRETS}")
}

/// WebKit takes a name only once, so this looks first.
fn watch_in(view: &WKWebView, hands: &Arc<Hands>) {
  let watches = NSString::from_str(&watches());
  // SAFETY: this is the first thread, and the view holds what it is given.
  unsafe {
    let ours = view.configuration().userContentController();
    if ours.userScripts().iter().any(|script| *script.source() == *watches) {
      return;
    }
    let world = world();
    ours.addScriptMessageHandler_contentWorld_name(
      ProtocolObject::from_ref(&*Ear::of(hands)),
      &world,
      &NSString::from_str(HEARS),
    );
    let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
      WKUserScript::alloc(first()),
      &watches,
      WKUserScriptInjectionTime::AtDocumentStart,
      false,
      &world,
    );
    ours.addUserScript(&script);
    // What is there already it learns only from now on, and in a frame of it all counts as a secret.
    if view.URL().is_some() {
      view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&watches, None, &world, None);
    }
  }
}

type Answered<T> = oneshot::Sender<Result<T, NotDone>>;

/// WebKit may call a block again, and an answer comes once.
fn once<T>(answered: Answered<T>) -> impl Fn(Result<T, NotDone>) {
  let answered = Cell::new(Some(answered));
  move |given| {
    if let Some(answered) = answered.take() {
      // Nobody waits any more where it took too long.
      let _ = answered.send(given);
    }
  }
}

impl Inside {
  pub fn watches_from_the_start(&self) {
    let (secret, hands) = (self.0.eye.0.clone(), self.0.hands.clone());
    first_thread::does(move || {
      autoreleasepool(|_| {
        if let Some(view) = view_with(&secret) {
          watch_in(&view, &hands);
        }
      });
    });
  }

  /// It can have come in another view.
  pub fn has_another_document(&self) {
    self.watches_from_the_start();
  }

  async fn asks<T: Send + 'static>(
    &self,
    asks: impl FnOnce(&WKWebView, Answered<T>) + Send + 'static,
  ) -> Result<T, NotDone> {
    let (answered, answer) = oneshot::channel();
    let secret = self.0.eye.0.clone();
    first_thread::does(move || {
      autoreleasepool(|_| {
        if let Some(view) = view_with(&secret) {
          asks(&view, answered);
        }
      });
    });
    match timeout(SILENCE, answer).await {
      Err(_) => Err(NotDone::Never(words::NO_ANSWER.into())),
      Ok(Err(_)) => Err(between_two_documents()),
      Ok(Ok(given)) => given,
    }
  }

  pub(super) async fn evaluates(&self, call: &str) -> Result<Value, NotDone> {
    let script = self.script(call);
    let body = format!("try {{ return JSON.stringify(await {script}) }} catch {{ return false }}");
    let given = self.asks(move |view, answered| {
      let answered = once(answered);
      let given = RcBlock::new(move |given: *mut AnyObject, _why: *mut NSError| {
        // SAFETY: WebKit gives a whole object, or none where the document went away meanwhile.
        let given = unsafe { Retained::retain(given) }.ok_or_else(between_two_documents);
        let text = given.and_then(|given| given.downcast::<NSString>().map_err(|_| failed_in_the_page()));
        answered(text.map(|text| text.to_string()));
      });
      // SAFETY: this is the first thread, and the block takes what WebKit gives.
      unsafe {
        view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
          &NSString::from_str(&body),
          None,
          None,
          &world(),
          Some(&given),
        );
      }
    });
    serde_json::from_str(&given.await?).map_err(|_| failed_in_the_page())
  }

  pub(super) async fn evaluates_unless_the_person_is_there(&self, call: &str) -> Result<Value, NotDone> {
    self.is_free_of_the_person().await?;
    self.evaluates(call).await
  }

  /// The desk asks for the person before all else, and only then finds that this press says no place.
  async fn is_free_of_the_person(&self) -> Result<(), NotDone> {
    match self.by_the_desk(Tool::Click, json!({})).await {
      Err(NotDone::Never(why)) if why == words::BROKE_OFF => Ok(()),
      other => other.map(drop),
    }
  }

  /// An agent only ever turns the wheel in the middle, which is where the desk does it.
  pub(super) async fn scrolls(&self, _spot: Spot, (right, down): (f64, f64)) -> Result<(), NotDone> {
    if (right, down) == (0.0, 0.0) {
      return self.is_free_of_the_person().await;
    }
    let far = json!({"right": right, "down": down});
    self.by_the_desk(Tool::Scroll, far).await.map(drop)
  }

  /// Of the part of the page, or of what is in sight. With whether something of it was cut off.
  pub(super) async fn takes(&self, part: Option<&Value>, _ratio: f64) -> Result<(Image, bool), NotDone> {
    let part = part.map(|part| ["x", "y", "width", "height"].map(|side| part[side].as_f64().unwrap_or_default()));
    let is_cut = part.is_some_and(|[_, _, width, height]| height > HIGHEST || width > WIDEST);
    let part = part.map(|[x, y, width, height]| [x, y, width.clamp(1.0, WIDEST), height.clamp(1.0, HIGHEST)]);
    let bytes = self.asks(move |view, answered| match part {
      Some(part) => draws(view, part, answered),
      None => takes_what_is_in_sight(view, answered),
    });
    let picture = Image {
      media_type: "image/png".into(),
      bytes: bytes.await?.into(),
    };
    Ok((picture, is_cut))
  }
}

fn takes_what_is_in_sight(view: &WKWebView, answered: Answered<Vec<u8>>) {
  let answered = once(answered);
  // SAFETY: this is the first thread.
  let (whole, zoom) = (view.bounds(), unsafe { view.pageZoom() });
  let size = NSSize::new(whole.size.width / zoom, whole.size.height / zoom);
  let taken = RcBlock::new(move |image: *mut NSImage, _why: *mut NSError| {
    // SAFETY: WebKit gives a whole picture, or none.
    let image = unsafe { Retained::retain(image) };
    answered(
      image
        .and_then(|image| png(&image, size))
        .ok_or_else(between_two_documents),
    );
  });
  // SAFETY: as above, and the block takes what WebKit gives.
  unsafe {
    let set = WKSnapshotConfiguration::new(first());
    view.takeSnapshotWithConfiguration_completionHandler(Some(&set), &taken);
  }
}

/// A snapshot has nothing of what is out of sight, and a document that WebKit makes of the page has it.
fn draws(view: &WKWebView, [x, y, width, height]: [f64; 4], answered: Answered<Vec<u8>>) {
  let answered = once(answered);
  // SAFETY: this is the first thread.
  let zoom = unsafe { view.pageZoom() };
  let size = NSSize::new(width, height);
  let drawn = RcBlock::new(move |pages: *mut NSData, _why: *mut NSError| {
    // SAFETY: WebKit gives a whole document, or none.
    let pages = unsafe { Retained::retain(pages) };
    let image = pages.and_then(|pages| NSImage::initWithData(NSImage::alloc(), &pages));
    answered(
      image
        .and_then(|image| png(&image, size))
        .ok_or_else(between_two_documents),
    );
  });
  // SAFETY: as above, and the block takes what WebKit gives.
  unsafe {
    let set = WKPDFConfiguration::new(first());
    set.setRect(NSRect::new(
      NSPoint::new(x * zoom, y * zoom),
      NSSize::new(width * zoom, height * zoom),
    ));
    view.createPDFWithConfiguration_completionHandler(Some(&set), &drawn);
  }
}

/// With one pixel for each of the page's, as on Windows.
fn png(image: &NSImage, size: NSSize) -> Option<Vec<u8>> {
  let (width, height) = (size.width.round().max(1.0), size.height.round().max(1.0));
  let whole = NSRect::new(NSPoint::ZERO, NSSize::new(width, height));
  // SAFETY: the picture gets memory of its own, and the name of the colours is AppKit's.
  unsafe {
    let drawn = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
      NSBitmapImageRep::alloc(),
      ptr::null_mut(),
      width as isize,
      height as isize,
      8,
      4,
      true,
      false,
      NSDeviceRGBColorSpace,
      0,
      0,
    )?;
    let drawn = drawn.bitmapImageRepByRetaggingWithColorSpace(&NSColorSpace::sRGBColorSpace())?;
    let into = NSGraphicsContext::graphicsContextWithBitmapImageRep(&drawn)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&into));
    NSColor::whiteColor().setFill();
    NSRectFill(whole);
    image.drawInRect(whole);
    into.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    let written = drawn.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?;
    Some(written.to_vec())
  }
}

pub fn listens(_page: &WebPage, _hands: &Arc<Hands>) {}

/// `Arrivals` tells of each.
pub fn follows_documents(
  _page: &WebPage,
  _if_it_is_there: impl Fn() -> Option<WebPage> + Clone + Send + 'static,
  _nothing_watches: impl Fn() + Clone + Send + 'static,
) {
}
