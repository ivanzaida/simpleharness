//! Lets an agent repair a sample project and shows whether it used only our tools.
//!
//! It ends with 0 if that is proven, with 1 if not, and with 2 if it was called wrongly.

use std::error::Error;
use std::process::ExitCode;
use std::sync::Arc;

use simpleharness_core::agent::{Agent, ChatApi, ClaudeCode, Codex, Endpoint};
use simpleharness_core::question::Questions;
use simpleharness_core::secret::Secret;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::{Desk, Door, EditFile, ReadFile, Setup, Toolbox};
use tokio_util::sync::CancellationToken;

mod arguments;
mod fake;
#[path = "../../../tests/all/support/model.rs"]
#[allow(dead_code)]
mod model;
mod sample;
mod trial;
mod verdict;

use arguments::{Arguments, USAGE, Who};
use model::Model;
use trial::Trial;

const DEEPSEEK: &str = "https://api.deepseek.com";
const DEEPSEEK_KEY: &str = "DEEPSEEK_API_KEY";

#[tokio::main]
async fn main() -> ExitCode {
  let wanted = match Arguments::parse(std::env::args().skip(1)) {
    Ok(wanted) => wanted,
    Err(problem) => {
      eprintln!("{problem}\n{USAGE}");
      return ExitCode::from(2);
    }
  };
  let stop = CancellationToken::new();
  let pressed = stop.clone();
  // Nobody waits for this task: if it cannot listen, Ctrl+C ends us, and Windows then ends what we started.
  tokio::spawn(async move {
    // Again and again: once nobody listens, the next Ctrl+C would end us in the middle of clearing up.
    while tokio::signal::ctrl_c().await.is_ok() {
      pressed.cancel();
    }
  });
  let doubts = match prove(&wanted, stop).await {
    Ok(doubts) => doubts,
    Err(problem) => vec![problem.to_string()],
  };
  println!("\n--- verdict");
  if doubts.is_empty() {
    println!(
      "proven: {} repaired the sample, and the tool log explains every change.",
      wanted.who.name()
    );
    if wanted.fake {
      println!("The model was a scripted one: this shows that our side works, not what a real model does.");
    } else {
      println!("Which tools a real model is offered cannot be seen from here; `--fake` shows it.");
    }
    return ExitCode::SUCCESS;
  }
  doubts.iter().for_each(|doubt| println!("not proven: {doubt}"));
  ExitCode::FAILURE
}

/// What speaks against the agent. An error is something that kept it from beginning.
async fn prove(wanted: &Arguments, stop: CancellationToken) -> Result<Vec<String>, Box<dyn Error>> {
  let trial = Trial::begin()?;
  let desk = Desk::open(Setup {
    workspace: trial.workspace(),
    trusted: Vec::new(),
    mode: Mode::Write,
    log: ToolLog::open(&trial.log())?,
    // Nobody is there to answer: a call that asks is refused.
    questions: Questions::new().0,
  })?;
  let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(ReadFile), Arc::new(EditFile)];
  let tools: Arc<dyn Toolbox> = Arc::new(Door::new(desk, vec![Arc::new(tools)]));
  let ours: Vec<String> = tools.definitions().into_iter().map(|tool| tool.name).collect();
  let model = match wanted.fake {
    true => Some(Model::start(fake::script(wanted.who)).await),
    false => None,
  };
  let endpoint = model.as_ref().map(|model| Endpoint {
    url: model.url.clone(),
    key: Secret::new("fake"),
  });
  // A scripted model needs no account, so the person's own is left alone.
  let account = model.is_some().then(|| trial.account());

  let mut name = wanted.model.clone();
  let agent: Arc<dyn Agent> = match wanted.who {
    Who::DeepSeek => {
      let endpoint = match endpoint {
        Some(endpoint) => {
          // Our loop knows a default only for DeepSeek's own address.
          name.get_or_insert("scripted".into());
          endpoint
        }
        None => Endpoint {
          url: DEEPSEEK.into(),
          key: deepseek_key()?,
        },
      };
      Arc::new(ChatApi::new(wanted.who.name(), &endpoint.url, endpoint.key))
    }
    Who::Claude => match endpoint {
      None => Arc::new(ClaudeCode::new(account)),
      Some(endpoint) => Arc::new(ClaudeCode::new(account).with_endpoint(endpoint)),
    },
    Who::Codex => match endpoint {
      None => Arc::new(Codex::new(account)),
      Some(endpoint) => Arc::new(Codex::new(account).with_endpoint(endpoint)),
    },
  };

  println!("--- {}", wanted.who.name());
  // Afterwards nobody can begin a call any more, so the log and the disk no longer move apart.
  let seen = trial.run(agent, tools, name, stop).await;
  let asked = model.map(|model| model.asked());
  let doubts = trial.judge(wanted.who, &seen, &ours, asked.as_deref());
  if let Err(left) = trial.remove().await {
    println!("\n{left}");
  }
  Ok(doubts)
}

fn deepseek_key() -> Result<Secret, String> {
  match std::env::var(DEEPSEEK_KEY) {
    Ok(key) if !key.trim().is_empty() => Ok(Secret::new(key.trim())),
    _ => Err(format!("{DEEPSEEK_KEY} is not set, so there is no key for DeepSeek.")),
  }
}
