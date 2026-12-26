use std::ops::Deref;
use std::rc::Rc;

use simpleharness_link::on_screen;

use super::{App, Did, Runner, Stop, Trouble, Wish};

/// Only [`Call::app`] makes one, once the runner has said yes.
#[derive(Clone, Debug)]
pub struct Allowed(App);

impl Deref for Allowed {
  type Target = App;

  fn deref(&self) -> &App {
    &self.0
  }
}

#[derive(Clone)]
pub struct Call {
  pub stop: Stop,
  runner: Rc<dyn Runner>,
}

impl Call {
  pub fn new(stop: Stop, runner: Rc<dyn Runner>) -> Self {
    Self { stop, runner }
  }

  /// It is the runner that knows what was allowed already, so this may be asked again at any time.
  pub fn app(&self, app: App) -> Result<Allowed, Trouble> {
    self.ask(&Wish::App(app.clone()))?;
    Ok(Allowed(app))
  }

  /// A person can take minutes to answer, so aim again after it.
  pub fn input(&self, app: &App) -> Result<(), Trouble> {
    self.ask(&Wish::MouseAndKeyboard(app.clone()))
  }

  fn ask(&self, wish: &Wish) -> Result<(), Trouble> {
    self.stop.check()?;
    self.stop.untimed(|| self.runner.may(wish))?;
    self.stop.check()
  }

  pub fn did(&self, did: &Did) {
    self.runner.did(did);
  }

  pub fn does(&self, act: &on_screen::Act) {
    self.runner.does(act);
  }

  pub fn is_watched(&self) -> bool {
    self.runner.is_watched()
  }
}
