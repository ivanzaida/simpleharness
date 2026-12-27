use std::cell::RefCell;
use std::rc::Rc;

use simpleharness_link::on_screen;

use crate::hands::{Call, Did, Runner, Trouble, Wish};

/// Only [`Act`](crate::hands::Act) knows what went out before it failed, and it says so to nobody but its [`Call`].
pub struct Heard {
  call: Call,
  did: RefCell<Vec<Did>>,
}

impl Heard {
  pub fn through(call: Call) -> (Call, Rc<Self>) {
    let stop = call.stop.clone();
    let heard = Rc::new(Self {
      call,
      did: RefCell::default(),
    });
    (Call::new(stop, heard.clone()), heard)
  }

  pub fn take(&self) -> Vec<Did> {
    self.did.take()
  }
}

impl Runner for Heard {
  fn may(&self, wish: &Wish) -> Result<(), Trouble> {
    match wish {
      Wish::App(app) => self.call.app(app.clone()).map(drop),
      Wish::MouseAndKeyboard(app) => self.call.input(app),
    }
  }

  fn parts_us(&self, parts: &std::collections::BTreeMap<String, u64>) {
    self.call.parts_us(parts);
  }

  fn did(&self, did: &Did) {
    self.call.did(did);
    self.did.borrow_mut().push(did.clone());
  }

  fn does(&self, act: &on_screen::Act) {
    self.call.does(act);
  }

  fn is_watched(&self) -> bool {
    self.call.is_watched()
  }

  fn has_lost_sight(&self) -> bool {
    self.call.has_lost_sight()
  }
}
