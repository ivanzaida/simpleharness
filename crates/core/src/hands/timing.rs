use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

thread_local! {
  static PARTS: RefCell<BTreeMap<&'static str, std::time::Duration>> = const { RefCell::new(BTreeMap::new()) };
}

fn is_on() -> bool {
  static ON: OnceLock<bool> = OnceLock::new();
  *ON.get_or_init(|| std::env::var_os("SIMPLEHARNESS_PARTS").is_some())
}

pub struct Part {
  name: &'static str,
  began: Option<Instant>,
}

pub fn start(name: &'static str) -> Part {
  Part {
    name,
    began: is_on().then(Instant::now),
  }
}

impl Drop for Part {
  fn drop(&mut self) {
    if let Some(began) = self.began {
      let took = began.elapsed();
      PARTS.with_borrow_mut(|parts| *parts.entry(self.name).or_default() += took);
    }
  }
}

pub fn begin() {
  PARTS.with_borrow_mut(BTreeMap::clear);
}

pub fn take() -> BTreeMap<String, u64> {
  if !is_on() {
    return BTreeMap::new();
  }
  PARTS.with_borrow_mut(|parts| {
    std::mem::take(parts)
      .into_iter()
      .map(|(name, took)| (name.to_owned(), took.as_micros() as u64))
      .collect()
  })
}
