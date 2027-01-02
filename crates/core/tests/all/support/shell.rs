use std::io::{Write, stdin, stdout};
use std::process::{Child, exit};
use std::thread::sleep;
use std::time::Duration;

pub const PROMPT: &str = "ferries>";

/// `others` takes the words that are not known here, and says whether it knows one.
pub fn plays_shell(starts: impl Fn(&str) -> Child, others: impl Fn(&str, &str) -> bool) -> ! {
  loop {
    let line = next_line();
    let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
    match word {
      "say" => println!("{rest}"),
      "lines" => (1..=rest.parse().unwrap()).for_each(|number: u32| println!("line {number}")),
      "start" => drop(starts(rest)),
      "run" => {
        let code = starts(rest).wait().unwrap().code();
        println!("{rest} ended {}", if code == Some(0) { "well" } else { "badly" });
      }
      "exit" => exit(rest.parse().unwrap()),
      _ if others(word, rest) => {}
      _ => println!("what is {word}?"),
    }
  }
}

pub fn plays(role: &str) -> ! {
  match role {
    "counts" => counts(),
    "hears" => hears(),
    _ => println!("{role} is here"),
  }
  sleep(Duration::from_secs(600));
  exit(0)
}

fn next_line() -> String {
  print!("{PROMPT} ");
  stdout().flush().unwrap();
  let mut line = String::new();
  stdin().read_line(&mut line).unwrap();
  line.trim_end().to_owned()
}

fn counts() {
  for number in 1.. {
    println!("number {number}.");
    sleep(Duration::from_millis(5));
  }
}

fn hears() {
  println!("hears is here");
  for line in stdin().lines() {
    match &*line.unwrap() {
      "end" => exit(3),
      line => println!("heard {line}."),
    }
  }
  exit(0)
}
