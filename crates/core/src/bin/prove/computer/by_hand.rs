use std::path::Path;

use tokio::time::{Instant, timeout};

use super::agent::TO_QUESTIONS;
use super::keyboard::Keyboard;
use super::tasks::{Task, message};
use super::{Worked, limit};

/// `None` if nobody is at the keyboard.
pub async fn work(keyboard: &mut Keyboard, task: &dyn Task, folder: &Path) -> Option<Worked> {
  println!("{}", instructions(task, folder));
  keyboard.ask("Send it, and press Enter in the same moment.").await?;
  let began = Instant::now();
  let is_over = keyboard.ask("The time runs. Press Enter as soon as the app says that it is over.");
  let is_late = match timeout(limit(), is_over).await {
    Ok(line) => line.map(|_| false)?,
    Err(_) => true,
  };
  let took = began.elapsed();
  if is_late {
    println!("The time is over, so it counts as not done. Stop the app.");
  }
  let answer = match task.is_a_question() && !is_late {
    true => keyboard.ask("What did it answer? Write it in one line.").await?,
    false => String::new(),
  };
  Some(Worked {
    took,
    is_late,
    answer,
    ..Worked::default()
  })
}

fn instructions(task: &dyn Task, folder: &Path) -> String {
  format!(
    "\nThis is for the other app, as it stands:\n\n-----\n{}\n-----\n\nIf it asks you something, answer: {TO_QUESTIONS}\n",
    message(task, folder)
  )
}

#[cfg(test)]
mod tests {
  use super::super::tasks::ALL;
  use super::*;

  #[test]
  fn prove_computer_tells_the_app_of_somebody_else_no_more_than_our_agent() {
    let folder = Path::new(r"C:\trial");
    for task in ALL {
      let said = instructions(task, folder);
      let around = said.replace(&message(task, folder), "");
      assert_ne!(said, around);
      let expected = format!(
        "\nThis is for the other app, as it stands:\n\n-----\n\n-----\n\nIf it asks you something, answer: {TO_QUESTIONS}\n"
      );
      assert_eq!(around, expected);
    }
  }
}
