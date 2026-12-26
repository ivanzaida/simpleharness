use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};

use super::ToolDefinition;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::hands::script::words;
use crate::hands::{App, Largest, Program, Run, Wish, Work};
use crate::question::Who;

mod chat;
mod described;
mod refused;
pub(crate) mod version;

use chat::Chat;
pub use refused::always_refused;

const SECONDS: usize = 60;
const MOST_SECONDS: usize = 600;

/// It is asked by the script for each app and each time, so it has to know what was allowed already. The refusal is for the
/// model. Those that are [always refused](always_refused) never come here.
pub trait Allow: Send + Sync + 'static {
  fn may<'a>(&'a self, who: &'a Who, wish: &'a Wish) -> BoxFuture<'a, Result<(), String>>;
}

pub struct Named(pub Vec<Program>);

impl Allow for Named {
  fn may<'a>(&'a self, _who: &'a Who, wish: &'a Wish) -> BoxFuture<'a, Result<(), String>> {
    let (named, app) = (self.0.clone(), app(wish).clone());
    Box::pin(async move {
      let is_named = move || {
        if named.iter().any(|program| refused::is_same(program, &app.program)) {
          return Ok(());
        }
        let names: Vec<_> = named.iter().map(refused::name).collect();
        Err(format!(
          "{} is not one of the apps that may be used here. These are: {}.",
          app.name,
          names.join(", ")
        ))
      };
      // The disk is asked for the files, and one can be on a server that is off.
      let is_named = tokio::task::spawn_blocking(is_named).await;
      is_named.unwrap_or_else(|_| Err("Whether this app may be used could not be found out.".into()))
    })
  }
}

fn app(wish: &Wish) -> &App {
  match wish {
    Wish::App(app) | Wish::MouseAndKeyboard(app) => app,
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
  Script,
  List,
}

pub struct Setup {
  pub program: PathBuf,
  pub arguments: Vec<OsString>,
  pub allow: Arc<dyn Allow>,
  pub form: Form,
  pub sees: Option<Largest>,
}

/// One for each chat: its helpers use the same one, and with it the same program.
pub struct Computer(Arc<Chat>);

impl Computer {
  pub fn new(setup: Setup) -> Self {
    Self(Arc::new(Chat::new(setup)))
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
  code: String,
  description: String,
  timeout: Option<NonZeroUsize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
  actions: Vec<Value>,
  description: String,
  timeout: Option<NonZeroUsize>,
}

impl Tool for Computer {
  fn definition(&self) -> ToolDefinition {
    let setup = self.0.setup();
    let (name, kind) = match setup.form {
      Form::Script => (
        "code",
        json!({"type": "string", "description": "The script, in JavaScript."}),
      ),
      Form::List => (
        "actions",
        json!({
          "type": "array",
          "items": {
            "type": "object",
            "properties": {"do": {"type": "string", "enum": words().collect::<Vec<_>>()}},
            "required": ["do"],
          },
        }),
      ),
    };
    ToolDefinition {
      name: "computer".into(),
      description: described::description(setup.form, setup.sees.is_some()),
      parameters: json!({
        "type": "object",
        "properties": {
          name: kind,
          "description": {
            "type": "string",
            "description": "What it does, in five to ten words, for the user.",
          },
          "timeout": {
            "type": "integer",
            "minimum": 1,
            "maximum": MOST_SECONDS,
            "description": format!("How many seconds it may take. {SECONDS} if left out."),
          },
        },
        "required": [name, "description"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let (work, description, timeout) = match self.0.setup().form {
      Form::Script => {
        let given: Script = arguments(call.arguments)?;
        if given.code.trim().is_empty() {
          return Err("`code` is empty. Give the script to run.".into());
        }
        (Work::Script(given.code), given.description, given.timeout)
      }
      Form::List => {
        let given: List = arguments(call.arguments)?;
        if given.actions.is_empty() {
          return Err("`actions` is empty. Give what is to be done, one after the other.".into());
        }
        (Work::List(given.actions), given.description, given.timeout)
      }
    };
    if description.trim().is_empty() {
      return Err("`description` is empty. Say in a few words what it does: the user reads that.".into());
    }
    let seconds = timeout.map_or(SECONDS, NonZeroUsize::get).min(MOST_SECONDS);
    let run = Run {
      who: call.who.clone(),
      work,
      limit: Duration::from_secs(seconds as u64),
      sees: self.0.setup().sees,
      memory: Value::Null,
      last_number: 0,
    };
    let (chat, actions) = (self.0.clone(), call.actions.clone());
    Ok(Plan {
      // Each app is asked for when the script comes to it.
      needs: Vec::new(),
      act: Act::run(chat.play(run, actions)),
    })
  }
}
