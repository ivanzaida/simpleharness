use std::convert::Infallible;

use crate::hands::act::Went;
use crate::hands::act::keys::Key;
use crate::hands::{App, Button, Handle, Point, Stop, Trouble, Way};

#[derive(Clone, Copy, PartialEq)]
pub enum Takes {
  Click,
  Drag,
  Scroll,
}

/// Nobody ever is one: an app here hears the mouse and the keyboard only from the system.
pub struct Taker(Infallible);

impl Taker {
  pub fn under(_: &App, _: &Stop, _: Handle, _: Point, what: Takes) -> Option<Self> {
    match what {
      Takes::Click | Takes::Drag | Takes::Scroll => None,
    }
  }

  pub fn focused(_: &App, _: &Stop, _: Handle, _: Option<Handle>) -> Option<Self> {
    None
  }

  pub fn of(_: &App, _: &Stop, _: Handle) -> Option<Self> {
    None
  }

  pub fn is_button(&self) -> bool {
    match self.0 {}
  }

  pub fn wants_a_click(&self) -> bool {
    match self.0 {}
  }

  pub fn press(&self) -> Result<(), Trouble> {
    match self.0 {}
  }

  pub fn has(&self, _: Point) -> bool {
    match self.0 {}
  }

  pub fn set_if_it_can(&self, _: &str, _: &mut Option<Way>) -> Result<Option<Went>, Trouble> {
    match self.0 {}
  }

  pub fn is_on(&self) -> bool {
    match self.0 {}
  }

  pub fn is_same(&self, _: &Self) -> bool {
    match self.0 {}
  }

  pub fn has_to_be_seen(&self) -> bool {
    match self.0 {}
  }

  pub fn draws_itself(&self) -> bool {
    match self.0 {}
  }

  pub fn is(&self, _: Handle) -> bool {
    match self.0 {}
  }

  pub fn is_password(&self) -> Result<bool, Trouble> {
    match self.0 {}
  }

  pub fn click(&self, _: Point, _: Button, _: u32) -> Result<(), Trouble> {
    match self.0 {}
  }

  pub fn drag(&self, _: Point, _: &[Point]) -> Result<(), Trouble> {
    match self.0 {}
  }

  pub fn turn_wheel(&self, _: Point, _: i32, _: i32) -> Result<(), Trouble> {
    match self.0 {}
  }

  pub fn key(&self, _: Key) -> Result<(), Trouble> {
    match self.0 {}
  }

  pub fn sign(&self, _: char) -> Result<(), Trouble> {
    match self.0 {}
  }

  pub fn new_line_if_it_has_lines(&self) -> Result<bool, Trouble> {
    match self.0 {}
  }
}
