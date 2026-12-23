//! Adding accounts and APIs, and changing their keys and addresses.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct AddAccountProps {
  pub opened: Opened,
  /// By its name, if it was asked for there.
  pub agent: Option<String>,
}

/// With a sign-in or with a key, as its agent wants it.
pub struct AddAccount;

impl Component for AddAccount {
  type Props = AddAccountProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct KeyOfProps {
  pub opened: Opened,
  /// By its id. Without one it is the first of DeepSeek.
  pub account: Option<String>,
}

/// Another key for an account that is there, or its first one.
pub struct KeyOf;

impl Component for KeyOf {
  type Props = KeyOfProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct AddApiProps {
  pub opened: Opened,
}

/// An API that works like OpenAI's chat completions.
pub struct AddApi;

impl Component for AddApi {
  type Props = AddApiProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct EditApiProps {
  pub opened: Opened,
  pub name: String,
}

/// The address of an API, and whether its models see pictures.
pub struct EditApi;

impl Component for EditApi {
  type Props = EditApiProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
