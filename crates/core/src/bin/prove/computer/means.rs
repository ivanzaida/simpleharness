use std::io;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_core::hands::Wish;
use simpleharness_core::question::Who as Asker;
use simpleharness_core::tools::computer::{Allow, Form, Means, Named, Proof, Start};

use super::Terms;
use crate::runner::SCREEN;

pub fn means(terms: Terms) -> io::Result<Means> {
  let usual = Means::default();
  let named = Named(terms.apps);
  let allow: Arc<dyn Allow> = match terms.without_input {
    true => Arc::new(WithoutInput(named)),
    false => Arc::new(named),
  };
  let form = if terms.list { Form::List } else { Form::Script };
  let sees = terms.sees;
  Ok(Means {
    // Its windows are where nobody sees them, and nothing is to be drawn on the screen for them.
    screen: match terms.without_input {
      true => Start {
        program: std::env::current_exe()?,
        arguments: vec![SCREEN.into()],
      },
      false => usual.screen,
    },
    proof: Some(Proof { allow, form, sees }),
    ..usual
  })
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
