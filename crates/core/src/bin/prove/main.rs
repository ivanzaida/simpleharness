use std::env;
use std::ffi::OsString;
use std::process::ExitCode;
use std::time::Duration;

use simpleharness_core::work::on_screen::stand_in;
use simpleharness_link::settings::Typed;
use tokio::runtime::Builder;
use tokio::time::sleep;

mod arguments;
#[cfg_attr(not(windows), path = "computer/none.rs")]
mod computer;
mod delegate;
mod fake;
#[path = "../../../tests/all/support/keys.rs"]
#[allow(clippy::unwrap_used, dead_code)]
mod keys;
#[path = "../../../tests/all/support/model.rs"]
#[allow(dead_code)]
mod model;
mod runner;
mod sample;
mod show;
mod switch;
mod tools;
mod trial;
mod verdict;
mod window;

use arguments::{Arguments, USAGE, What, Who};
use trial::Trial;
use window::{Source, Trouble};

const DEEPSEEK_KEY: &str = "DEEPSEEK_API_KEY";
const LIMIT: Duration = Duration::from_secs(20 * 60);

pub struct Proof {
  pub claim: String,
  pub doubts: Vec<String>,
}

fn main() -> ExitCode {
  let key = env::var(DEEPSEEK_KEY).ok();
  // The runner gets our environment, and through it every agent and every command, so the key must not be in there.
  // SAFETY: there is no other thread yet.
  unsafe { env::remove_var(DEEPSEEK_KEY) };
  let mut given: Vec<OsString> = env::args_os().skip(1).collect();
  match given.first().and_then(|first| first.to_str()) {
    Some(runner::RUNNER) => return runner::run(given.split_off(1)),
    Some(delegate::WINDOW) => return delegate::window(),
    Some(runner::SCREEN) => stand_in(None),
    _ => {}
  }
  let given = given.into_iter().map(|word| word.to_string_lossy().into_owned());
  let wanted = match Arguments::parse(given) {
    Ok(wanted) => wanted,
    Err(problem) => {
      eprintln!("{problem}\n{USAGE}");
      return ExitCode::from(2);
    }
  };
  if matches!(&wanted.what, What::Computer(_)) {
    // SAFETY: there is no other thread yet, and the hands of a proof are told to time each part.
    unsafe { env::set_var("SIMPLEHARNESS_PARTS", "1") };
  }
  let source = source(&wanted, key);
  let runtime = Builder::new_multi_thread().enable_all().build().map_err(Trouble::from);
  if let What::Computer(trials) = &wanted.what {
    let done = runtime.and_then(|runtime| runtime.block_on(computer::prove(trials, &source?)));
    tell_what_is_kept(&wanted);
    return match done {
      Ok(true) => ExitCode::SUCCESS,
      Ok(false) => ExitCode::FAILURE,
      Err(problem) => {
        eprintln!("{problem}");
        ExitCode::FAILURE
      }
    };
  }
  let proof = runtime.and_then(|runtime| runtime.block_on(prove(&wanted, &source?)));
  tell_what_is_kept(&wanted);
  println!("\n--- verdict");
  let is_over = proof.is_ok();
  let search = || match wanted.what {
    What::Tools { searches: false, .. } if is_over => {
      println!("What the search found was made up. With `--search` the agent's own account searches the web.");
    }
    What::Tools { searches: true, .. } if is_over => println!("The agent's own account searched the web."),
    _ => {}
  };
  let doubts = match proof {
    Ok(Proof { claim, doubts }) if doubts.is_empty() => {
      println!("proven: {claim}");
      println!(
        "{}",
        match wanted.fake {
          true => "The model was a scripted one: this shows that our side works, not what a real model does.",
          false => "Which tools a real model is offered cannot be seen from here; `--fake` shows it.",
        }
      );
      search();
      return ExitCode::SUCCESS;
    }
    Ok(proof) => proof.doubts,
    Err(problem) => vec![problem.to_string()],
  };
  doubts.iter().for_each(|doubt| println!("not proven: {doubt}"));
  search();
  ExitCode::FAILURE
}

fn tell_what_is_kept(wanted: &Arguments) {
  if wanted.fake {
    return;
  }
  for actor in wanted.what.actors() {
    if let Some(folder) = kept(actor.who) {
      println!(
        "\n{} keeps its conversations in `{folder}`. Whatever it kept of this run stays there.",
        actor.who.name()
      );
    }
  }
}

fn kept(who: Who) -> Option<String> {
  let (set, usual, inside) = match who {
    Who::Claude => ("CLAUDE_CONFIG_DIR", "~/.claude", "projects"),
    Who::Codex => ("CODEX_HOME", "~/.codex", "sessions"),
    Who::DeepSeek => return None,
  };
  let folder = env::var(set).ok().filter(|folder| !folder.is_empty());
  Some(format!("{}/{inside}", folder.as_deref().unwrap_or(usual)))
}

fn source(wanted: &Arguments, key: Option<String>) -> Result<Source, Trouble> {
  let key = key.filter(|key| !key.trim().is_empty()).map(Typed::new);
  if !wanted.fake && key.is_none() && wanted.what.actors().iter().any(|actor| actor.who == Who::DeepSeek) {
    return Err(format!("{DEEPSEEK_KEY} is not set, so there is no key for DeepSeek.").into());
  }
  Ok(match wanted.fake {
    true => Source::Scripted,
    false => Source::Real { key },
  })
}

async fn prove(wanted: &Arguments, source: &Source) -> Result<Proof, Trouble> {
  let trial = Trial::begin()?;
  let work = async {
    match &wanted.what {
      What::Tools { agent, searches } => tools::prove(&trial, agent, *searches, source).await,
      What::Delegate { agent, helper, late } => delegate::prove(&trial, agent, helper, *late, source).await,
      What::Switch { first, second } => switch::prove(&trial, first, second, source).await,
      What::Computer(_) => unreachable!("it has a table and no verdict, so `main` goes another way"),
    }
  };
  let proof = tokio::select! {
    proof = work => proof,
    Ok(()) = tokio::signal::ctrl_c() => Err("It was stopped.".into()),
    () = sleep(LIMIT) => Err(format!("It was not over after {} minutes.", LIMIT.as_secs() / 60).into()),
  };
  let end = async {
    if let Err(left) = trial.end().await {
      println!("\n{left}");
    }
  };
  // Windows ends us with the next Ctrl+C if nobody listens, and then nothing would be cleared away.
  let again = async { while tokio::signal::ctrl_c().await.is_ok() {} };
  tokio::select! {
    () = end => {}
    () = again => {}
  }
  proof
}
