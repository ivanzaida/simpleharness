use std::io;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_core::hands::Wish;
use simpleharness_core::question::Who as Asker;
use simpleharness_core::tools::computer::{Allow, Computer, Form, Named, Setup};
use simpleharness_core::work::room::NewTool;

use super::Terms;

pub fn tool(terms: Terms) -> io::Result<NewTool> {
  let program = std::env::current_exe()?.with_file_name("simpleharness-hands.exe");
  Ok(Box::new(move || {
    let named = Named(terms.apps.clone());
    Arc::new(Computer::new(Setup {
      program: program.clone(),
      arguments: Vec::new(),
      allow: if terms.without_input {
        Arc::new(WithoutInput(named))
      } else {
        Arc::new(named)
      },
      form: if terms.list { Form::List } else { Form::Script },
      sees: terms.sees,
    }))
  }))
}

struct WithoutInput(Named);

impl Allow for WithoutInput {
  fn may<'a>(&'a self, who: &'a Asker, wish: &'a Wish) -> BoxFuture<'a, Result<(), String>> {
    match wish {
      Wish::App(_) => self.0.may(who, wish),
      Wish::MouseAndKeyboard(_) => {
        Box::pin(async { Err("In this proof nobody gets the mouse and the keyboard.".into()) })
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use simpleharness_core::hands::{App, Program};

  use super::*;

  #[tokio::test]
  async fn prove_gives_nobody_the_mouse_when_it_works_without_input() {
    let app = App {
      name: "A form".into(),
      program: Program::File(r"C:\Windows\a form.exe".into()),
      signer: None,
    };
    let who = Asker {
      agent: "tester".into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    let allow = WithoutInput(Named(vec![app.program.clone()]));
    let answer = allow.may(&who, &Wish::MouseAndKeyboard(app)).await;
    assert!(answer.unwrap_err().contains("nobody gets the mouse"));
  }
}
