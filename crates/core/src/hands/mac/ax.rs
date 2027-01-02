use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::fmt;
use std::ptr::{self, NonNull};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use objc2_core_foundation::{
  CFArray, CFBoolean, CFDate, CFEqual, CFGetTypeID, CFHash, CFNull, CFNumber, CFRange, CFRetained, CFString, CFType,
  CGPoint, CGRect, CGSize,
};

use crate::hands::{Area, Handle, Point};

/// An app that hangs answers nothing, and each question waits for it. So whoever has waited once asks it no more for a while.
pub const LONGEST: Duration = Duration::from_secs(2);
const RESTS: Duration = Duration::from_secs(2);

type Ref = *const c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
  fn AXUIElementGetTypeID() -> usize;
  fn AXUIElementCreateApplication(process: c_int) -> Ref;
  fn AXUIElementCreateSystemWide() -> Ref;
  fn AXUIElementGetPid(element: Ref, process: *mut c_int) -> c_int;
  fn AXUIElementSetMessagingTimeout(element: Ref, seconds: f32) -> c_int;
  fn AXUIElementCopyAttributeValue(element: Ref, attribute: Ref, value: *mut Ref) -> c_int;
  fn AXUIElementCopyMultipleAttributeValues(element: Ref, attributes: Ref, options: u32, values: *mut Ref) -> c_int;
  fn AXUIElementCopyParameterizedAttributeValue(element: Ref, attribute: Ref, parameter: Ref, value: *mut Ref)
  -> c_int;
  fn AXUIElementIsAttributeSettable(element: Ref, attribute: Ref, is_settable: *mut u8) -> c_int;
  fn AXUIElementSetAttributeValue(element: Ref, attribute: Ref, value: Ref) -> c_int;
  fn AXUIElementCopyActionNames(element: Ref, names: *mut Ref) -> c_int;
  fn AXUIElementPerformAction(element: Ref, action: Ref) -> c_int;
  fn AXUIElementCopyElementAtPosition(app: Ref, x: f32, y: f32, element: *mut Ref) -> c_int;
  fn AXValueGetTypeID() -> usize;
  fn AXValueGetType(value: Ref) -> u32;
  fn AXValueGetValue(value: Ref, kind: u32, to: *mut c_void) -> u8;
  fn AXValueCreate(kind: u32, from: *const c_void) -> Ref;
}

const POINT: u32 = 1;
const SIZE: u32 = 2;
const RANGE: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
  /// It hangs, or has more to do than it can.
  Late,
  Gone,
  /// It has no such thing, or none just now.
  HasNone,
  /// The person has not allowed us to ask.
  NotAllowed,
  Other(c_int),
}

impl Fault {
  fn of(code: c_int, took: Duration, limit: Duration) -> Result<(), Self> {
    match code {
      0 => Ok(()),
      -25202 => Err(Self::Gone),
      // It is said as well, and at once, of an app that tells nobody anything.
      -25204 if took >= limit.mul_f32(0.9) => Err(Self::Late),
      -25205 | -25206 | -25208 | -25212 | -25213 => Err(Self::HasNone),
      -25211 => Err(Self::NotAllowed),
      other => Err(Self::Other(other)),
    }
  }
}

impl fmt::Display for Fault {
  fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Late => to.write_str("it does not answer"),
      Self::Gone => to.write_str("it is gone"),
      Self::HasNone => to.write_str("it has no such thing"),
      Self::NotAllowed => to.write_str("macOS does not allow it"),
      Self::Other(code) => write!(to, "error {code}"),
    }
  }
}

pub type Answer<T> = Result<T, Fault>;

/// Something of another app. It is only the name of it: what it says is asked for each time.
#[derive(Clone)]
pub struct Element(CFRetained<CFType>);

// SAFETY: nothing in it ever changes, and any thread may ask by it.
unsafe impl Send for Element {}
// SAFETY: as above.
unsafe impl Sync for Element {}

impl PartialEq for Element {
  fn eq(&self, other: &Self) -> bool {
    CFEqual(Some(&self.0), Some(&other.0))
  }
}

impl fmt::Debug for Element {
  fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(to, "{:?}", self.id())
  }
}

#[derive(Clone)]
pub struct Value(CFRetained<CFType>);

/// Those that did not answer in time, and until when nobody asks them.
static SILENT: LazyLock<Mutex<HashMap<i32, Instant>>> = LazyLock::new(Mutex::default);

fn is_silent(process: i32) -> bool {
  let mut silent = SILENT.lock().unwrap_or_else(PoisonError::into_inner);
  silent.retain(|_, until| *until > Instant::now());
  silent.contains_key(&process)
}

fn as_ref(value: &CFType) -> Ref {
  ptr::from_ref(value).cast()
}

/// # Safety
/// It is nothing, or was given by a function that leaves it to whoever has called it.
unsafe fn owned(value: Ref) -> Option<CFRetained<CFType>> {
  let value = NonNull::new(value.cast_mut().cast::<CFType>())?;
  // SAFETY: that is what the caller has promised.
  Some(unsafe { CFRetained::from_raw(value) })
}

pub fn wait_no_longer_than_usual() {
  // SAFETY: the element is ours, and the time holds for all others as well.
  unsafe {
    if let Some(all) = owned(AXUIElementCreateSystemWide()) {
      AXUIElementSetMessagingTimeout(as_ref(&all), LONGEST.as_secs_f32());
    }
  }
}

pub fn app(process: u32) -> Option<Element> {
  // SAFETY: any number may be given, and what comes back is ours.
  unsafe { owned(AXUIElementCreateApplication(process as c_int)) }.map(Element)
}

/// Whether an app says anything at all in this time, whatever it says.
pub fn answers(process: u32, limit: Duration) -> bool {
  let Some(app) = app(process) else { return true };
  // SAFETY: the element is ours, and the time holds only for it.
  unsafe { AXUIElementSetMessagingTimeout(as_ref(&app.0), limit.as_secs_f32()) };
  !matches!(app.take("AXRole", limit), Err(Fault::Late))
}

impl Element {
  pub fn process(&self) -> u32 {
    let mut process = 0;
    // SAFETY: the number outlives the call.
    unsafe { AXUIElementGetPid(as_ref(&self.0), &mut process) };
    process as u32
  }

  /// The same for the same thing, for as long as it is there.
  pub fn id(&self) -> Vec<i32> {
    let hash = CFHash(Some(&self.0)) as u64;
    vec![self.process() as i32, hash as i32, (hash >> 32) as i32]
  }

  fn ask(&self, limit: Duration, question: impl FnOnce(Ref) -> c_int) -> Answer<()> {
    let process = self.process() as i32;
    if is_silent(process) {
      return Err(Fault::Late);
    }
    let began = Instant::now();
    let answer = Fault::of(question(as_ref(&self.0)), began.elapsed(), limit);
    if answer == Err(Fault::Late) {
      let mut silent = SILENT.lock().unwrap_or_else(PoisonError::into_inner);
      silent.insert(process, Instant::now() + RESTS);
    }
    answer
  }

  fn take(&self, attribute: &str, limit: Duration) -> Answer<Value> {
    let attribute = CFString::from_str(attribute);
    let mut value = ptr::null();
    let asked = self.ask(limit, |element| {
      // SAFETY: all that is pointed to outlives the call.
      unsafe { AXUIElementCopyAttributeValue(element, as_ref(&attribute), &mut value) }
    });
    // SAFETY: what it gives is ours.
    let value = unsafe { owned(value) };
    asked.and(value.map(Value).ok_or(Fault::HasNone))
  }

  pub fn get(&self, attribute: &str) -> Answer<Value> {
    self.take(attribute, LONGEST)
  }

  /// `None` where it has none of them, for an app says it of each by itself.
  pub fn get_all(&self, attributes: &[&str]) -> Answer<Vec<Option<Value>>> {
    let names: Vec<_> = attributes.iter().map(|name| CFString::from_str(name)).collect();
    let names = CFArray::from_retained_objects(&names);
    let mut values = ptr::null();
    self.ask(LONGEST, |element| {
      // SAFETY: all that is pointed to outlives the call.
      unsafe { AXUIElementCopyMultipleAttributeValues(element, as_ref(names.as_ref()), 0, &mut values) }
    })?;
    // SAFETY: what it gives is ours.
    let values = unsafe { owned(values) }.map(Value).ok_or(Fault::HasNone)?;
    let mut values: Vec<_> = values.all().into_iter().map(Value::if_it_is_one).collect();
    values.resize(attributes.len(), None);
    Ok(values)
  }

  pub fn text(&self, attribute: &str) -> Option<String> {
    self.get(attribute).ok()?.text()
  }

  pub fn flag(&self, attribute: &str) -> Option<bool> {
    self.get(attribute).ok()?.flag()
  }

  pub fn element(&self, attribute: &str) -> Option<Self> {
    self.get(attribute).ok()?.element()
  }

  pub fn elements(&self, attribute: &str) -> Vec<Self> {
    self.get(attribute).map(|value| value.elements()).unwrap_or_default()
  }

  pub fn role(&self) -> String {
    self.text("AXRole").unwrap_or_default()
  }

  pub fn area(&self) -> Option<Area> {
    let place = self.get_all(&["AXPosition", "AXSize"]).ok()?;
    area(place.first()?.as_ref(), place.get(1)?.as_ref())
  }

  /// From itself outwards.
  pub fn with_all_around(&self) -> impl Iterator<Item = Self> {
    const MOST: usize = 200;
    std::iter::successors(Some(self.clone()), |element| element.element("AXParent")).take(MOST)
  }

  pub fn can_set(&self, attribute: &str) -> bool {
    let attribute = CFString::from_str(attribute);
    let mut can = 0;
    let asked = self.ask(LONGEST, |element| {
      // SAFETY: all that is pointed to outlives the call.
      unsafe { AXUIElementIsAttributeSettable(element, as_ref(&attribute), &mut can) }
    });
    asked.is_ok() && can != 0
  }

  pub fn set(&self, attribute: &str, value: &Value) -> Answer<()> {
    let attribute = CFString::from_str(attribute);
    self.ask(LONGEST, |element| {
      // SAFETY: all that is pointed to outlives the call.
      unsafe { AXUIElementSetAttributeValue(element, as_ref(&attribute), as_ref(&value.0)) }
    })
  }

  pub fn actions(&self) -> Vec<String> {
    let mut names = ptr::null();
    let asked = self.ask(LONGEST, |element| {
      // SAFETY: all that is pointed to outlives the call.
      unsafe { AXUIElementCopyActionNames(element, &mut names) }
    });
    // SAFETY: what it gives is ours.
    let names = unsafe { owned(names) }.filter(|_| asked.is_ok()).map(Value);
    let names = names.map(|names| names.all()).unwrap_or_default();
    names.iter().filter_map(Value::text).collect()
  }

  /// `false` if it has begun and does not come back: a press that opens a menu or a dialog ends only once that is closed.
  pub fn does(&self, action: &str, limit: Duration) -> Answer<bool> {
    let process = self.process() as i32;
    if is_silent(process) {
      return Err(Fault::Late);
    }
    let action = CFString::from_str(action);
    let began = Instant::now();
    // SAFETY: the element is ours, the time holds only for it and is taken away again, and all outlives the calls.
    let answer = unsafe {
      let element = as_ref(&self.0);
      AXUIElementSetMessagingTimeout(element, limit.as_secs_f32());
      let answer = AXUIElementPerformAction(element, as_ref(&action));
      AXUIElementSetMessagingTimeout(element, 0.0);
      answer
    };
    match Fault::of(answer, began.elapsed(), limit) {
      Ok(()) => Ok(true),
      Err(Fault::Late) => Ok(false),
      Err(fault) => Err(fault),
    }
  }

  /// What the app has at this place of the screen.
  pub fn at(&self, point: Point) -> Option<Self> {
    let mut found = ptr::null();
    let asked = self.ask(LONGEST, |app| {
      // SAFETY: all that is pointed to outlives the call.
      unsafe { AXUIElementCopyElementAtPosition(app, point.x as f32, point.y as f32, &mut found) }
    });
    // SAFETY: what it gives is ours.
    unsafe { owned(found) }.filter(|_| asked.is_ok()).map(Self)
  }

  pub fn text_in(&self, range: (usize, usize)) -> Option<String> {
    let range = CFRange::new(range.0 as isize, range.1 as isize);
    let attribute = CFString::from_static_str("AXStringForRange");
    let mut text = ptr::null();
    // SAFETY: the kind of the value is what it points to, and all of it outlives the calls.
    unsafe {
      let range = owned(AXValueCreate(RANGE, (&raw const range).cast()))?;
      let asked = self.ask(LONGEST, |element| {
        AXUIElementCopyParameterizedAttributeValue(element, as_ref(&attribute), as_ref(&range), &mut text)
      });
      owned(text).filter(|_| asked.is_ok()).map(Value)?.text()
    }
  }

  /// `None` for what is no window, or if macOS does not know its number.
  pub fn window(&self) -> Option<Handle> {
    type Asks = unsafe extern "C" fn(Ref, *mut u32) -> c_int;
    static ASKS: LazyLock<Option<Asks>> = LazyLock::new(|| {
      // SAFETY: the name ends with a zero. No header has this function, but every program that moves windows asks it so.
      let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"_AXUIElementGetWindow".as_ptr()) };
      // SAFETY: that is what it takes and gives.
      (!found.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, Asks>(found) })
    });
    let asks = (*ASKS)?;
    let mut number = 0;
    // SAFETY: the number outlives the call.
    let asked = self.ask(LONGEST, |element| unsafe { asks(element, &mut number) });
    (asked.is_ok() && number != 0).then_some(Handle(number as isize))
  }
}

impl From<CFRetained<CFType>> for Value {
  fn from(value: CFRetained<CFType>) -> Self {
    Self(value)
  }
}

impl Value {
  pub fn of_flag(value: bool) -> Self {
    let value: &CFType = CFBoolean::new(value).as_ref();
    Self(value.into())
  }

  pub fn of_text(value: &str) -> Self {
    Self(CFString::from_str(value).into())
  }

  pub fn of_number(value: f64) -> Self {
    // Some apps take a whole number for one only if it comes as one.
    Self(match value.fract() == 0.0 && value.abs() < i32::MAX.into() {
      true => CFNumber::new_i64(value as i64).into(),
      false => CFNumber::new_f64(value).into(),
    })
  }

  pub fn of_elements(elements: &[Element]) -> Self {
    let elements: Vec<_> = elements.iter().map(|element| element.0.clone()).collect();
    let all: &CFType = &CFArray::from_retained_objects(&elements);
    Self(all.into())
  }

  fn if_it_is_one(self) -> Option<Self> {
    // What an app does not have comes back as the error that would say so.
    let is_place = self.kind().is_some_and(|kind| (POINT..=RANGE).contains(&kind));
    let is_nothing = self.0.downcast_ref::<CFNull>().is_some();
    (self.kind().is_none() && !is_nothing || is_place).then_some(self)
  }

  fn kind(&self) -> Option<u32> {
    // SAFETY: its kind is asked for only once it is known to be one of these.
    unsafe { (CFGetTypeID(Some(&self.0)) == AXValueGetTypeID()).then(|| AXValueGetType(as_ref(&self.0))) }
  }

  fn read<T: Default>(&self, kind: u32) -> Option<T> {
    let mut value = T::default();
    // SAFETY: the kind of the value says that it is as large as this.
    let is_read =
      self.kind() == Some(kind) && unsafe { AXValueGetValue(as_ref(&self.0), kind, (&raw mut value).cast()) } != 0;
    is_read.then_some(value)
  }

  pub fn text(&self) -> Option<String> {
    Some(self.0.downcast_ref::<CFString>()?.to_string())
  }

  pub fn number(&self) -> Option<f64> {
    let flag = self.0.downcast_ref::<CFBoolean>().map(|flag| f64::from(flag.as_bool()));
    flag.or_else(|| self.0.downcast_ref::<CFNumber>()?.as_f64())
  }

  pub fn flag(&self) -> Option<bool> {
    self.number().map(|number| number != 0.0)
  }

  pub fn is_a_date(&self) -> bool {
    self.0.downcast_ref::<CFDate>().is_some()
  }

  pub fn range(&self) -> Option<(usize, usize)> {
    let range = self.read::<Range>(RANGE)?;
    Some((usize::try_from(range.0).ok()?, usize::try_from(range.1).ok()?))
  }

  pub fn element(&self) -> Option<Element> {
    // SAFETY: it only asks for a number.
    let is_one = CFGetTypeID(Some(&self.0)) == unsafe { AXUIElementGetTypeID() };
    is_one.then(|| Element(self.0.clone()))
  }

  fn all(&self) -> Vec<Self> {
    let Some(all) = self.0.downcast_ref::<CFArray>() else {
      return Vec::new();
    };
    // SAFETY: whatever another app sends is of this type.
    let all = unsafe { all.cast_unchecked::<CFType>() };
    all.iter().map(Self).collect()
  }

  pub fn elements(&self) -> Vec<Element> {
    self.all().iter().filter_map(Self::element).collect()
  }
}

#[repr(C)]
#[derive(Default)]
struct Range(isize, isize);

/// `None` if it does not say where it is.
pub fn area(corner: Option<&Value>, size: Option<&Value>) -> Option<Area> {
  let corner = corner?.read::<Pair>(POINT)?;
  let size = size?.read::<Pair>(SIZE)?;
  Some(rounded(CGRect::new(
    CGPoint::new(corner.0, corner.1),
    CGSize::new(size.0, size.1),
  )))
}

#[repr(C)]
#[derive(Default)]
struct Pair(f64, f64);

/// In points, as the mouse goes by them. Nothing is lost by it but halves of one.
pub fn rounded(place: CGRect) -> Area {
  let (x, y) = (place.origin.x.round(), place.origin.y.round());
  Area {
    x: x as i32,
    y: y as i32,
    width: ((place.origin.x + place.size.width).round() - x) as i32,
    height: ((place.origin.y + place.size.height).round() - y) as i32,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn look_knows_a_date_that_takes_no_text() {
    let date = CFDate::new(None, 0.0).expect("there is memory for it");
    assert!(Value::from(CFRetained::<CFType>::from(date)).is_a_date());
    assert!(!Value::of_text("2030-08-21").is_a_date() && !Value::of_number(1.0).is_a_date());
  }
}
