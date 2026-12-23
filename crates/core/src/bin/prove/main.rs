//! Lets agents work in a project that is made for them, through the real runner, and shows whether it went as it should.
//!
//! This is a window without a picture. The runner that it asks is this program as well, started with another argument, so
//! that the one we ship has no way in for a proof.
//!
//! It ends with 0 if everything is proven, with 1 if not, and with 2 if it was called wrongly.

use std::env;
use std::ffi::OsString;
use std::process::ExitCode;
use std::time::Duration;

use simpleharness_link::settings::Typed;
use tokio::runtime::Builder;
use tokio::time::sleep;

mod arguments;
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
/// How long a proof may take. An agent that hangs would otherwise keep its runner for ever.
const LIMIT: Duration = Duration::from_secs(20 * 60);

/// What has come of a proof.
pub struct Proof {
  /// What it shows if nothing speaks against it, in one sentence.
  pub claim: String,
  /// In whole sentences.
  pub doubts: Vec<String>,
}

fn main() -> ExitCode {
  let key = env::var(DEEPSEEK_KEY).ok();
  // What we start has our environment: the runner, and through it every agent and every command.
  // SAFETY: there is no other thread yet.
  unsafe { env::remove_var(DEEPSEEK_KEY) };
  let mut given: Vec<OsString> = env::args_os().skip(1).collect();
  match given.first().and_then(|first| first.to_str()) {
    Some(runner::RUNNER) => return runner::run(given.split_off(1)),
    Some(delegate::WINDOW) => return delegate::window(),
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
  let proof = match Builder::new_multi_thread().enable_all().build() {
    Ok(runtime) => runtime.block_on(prove(&wanted, key)),
    Err(error) => Err(error.into()),
  };
  if !wanted.fake {
    for (who, folder) in wanted
      .what
      .actors()
      .iter()
      .filter_map(|actor| Some((actor.who, kept(actor.who)?)))
    {
      println!(
        "\n{} keeps its conversations in `{folder}`. Whatever it kept of this run stays there.",
        who.name()
      );
    }
  }
  println!("\n--- verdict");
  // What did not come to its end has perhaps not searched.
  let is_over = proof.is_ok();
  let engine = || match wanted.what {
    What::Tools { google: false, .. } if is_over => {
      println!("The search engine was a page of this proof. `--google` asks Google itself.");
    }
    What::Tools { google: true, .. } if is_over => println!("The search engine was Google itself."),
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
      engine();
      return ExitCode::SUCCESS;
    }
    Ok(proof) => proof.doubts,
    Err(problem) => vec![problem.to_string()],
  };
  doubts.iter().for_each(|doubt| println!("not proven: {doubt}"));
  engine();
  ExitCode::FAILURE
}

/// Where a real program keeps its conversations. That folder is the person's own, so nothing is removed from it.
fn kept(who: Who) -> Option<String> {
  let (set, usual, inside) = match who {
    Who::Claude => ("CLAUDE_CONFIG_DIR", "~/.claude", "projects"),
    Who::Codex => ("CODEX_HOME", "~/.codex", "sessions"),
    Who::DeepSeek => return None,
  };
  let folder = env::var(set).ok().filter(|folder| !folder.is_empty());
  Some(format!("{}/{inside}", folder.as_deref().unwrap_or(usual)))
}

/// An error is something that kept it from coming to its end.
async fn prove(wanted: &Arguments, key: Option<String>) -> Result<Proof, Trouble> {
  let key = key.filter(|key| !key.trim().is_empty()).map(Typed::new);
  if !wanted.fake && key.is_none() && wanted.what.actors().iter().any(|actor| actor.who == Who::DeepSeek) {
    return Err(format!("{DEEPSEEK_KEY} is not set, so there is no key for DeepSeek.").into());
  }
  let source = match wanted.fake {
    true => Source::Scripted,
    false => Source::Real { key },
  };
  let trial = Trial::begin()?;
  let work = async {
    match &wanted.what {
      What::Tools { agent, google } => tools::prove(&trial, agent, *google, &source).await,
      What::Delegate { agent, helper, late } => delegate::prove(&trial, agent, helper, *late, &source).await,
      What::Switch { first, second } => switch::prove(&trial, first, second, &source).await,
    }
  };
  let proof = tokio::select! {
    proof = work => proof,
    Ok(()) = tokio::signal::ctrl_c() => Err("It was stopped.".into()),
    () = sleep(LIMIT) => Err(format!("It was not over after {} minutes.", LIMIT.as_secs() / 60).into()),
  };
  // Nobody else ends the runner: it would go on without a window, as it should.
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
