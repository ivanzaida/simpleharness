use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct AddAccountProps {
  pub opened: Opened,
  pub agent: Option<String>,
}

pub struct AddAccount;

impl Component for AddAccount {
  type Props = AddAccountProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("add-account")
  }
}

#[derive(Clone, PartialEq)]
pub struct KeyOfProps {
  pub opened: Opened,
  /// `None` for the first key of DeepSeek, which has no account yet.
  pub account: Option<String>,
}

pub struct KeyOf;

impl Component for KeyOf {
  type Props = KeyOfProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("key-of")
  }
}

#[derive(Clone, PartialEq)]
pub struct AddApiProps {
  pub opened: Opened,
}

pub struct AddApi;

impl Component for AddApi {
  type Props = AddApiProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("add-api")
  }
}

#[derive(Clone, PartialEq)]
pub struct EditApiProps {
  pub opened: Opened,
  pub name: String,
}

pub struct EditApi;

impl Component for EditApi {
  type Props = EditApiProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("edit-api")
  }
}
