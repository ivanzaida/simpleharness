use std::env;
use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};
use simpleharness_link::on_screen::ARGUMENT;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::conversation::Chats;
use crate::hands::script::words;
use crate::hands::{App, Largest, Program, Run, Wish, Work};
use crate::process::Launch;
use crate::question::Who;
use crate::settings::SettingsStore;
use crate::work::on_screen::{OnScreen, Pace, Stopped};

mod chat;
mod described;
mod mouse;
mod permit;
mod refused;
pub(crate) mod version;

pub use chat::Chat;
use mouse::Mouse;
pub use refused::always_refused;
pub(crate) use refused::is_same as is_same_program;

pub const NAME: &str = "computer";
const SECONDS: usize = 60;
const MOST_SECONDS: usize = 600;

#[derive(Clone, Debug)]
pub struct Start {
  pub program: PathBuf,
  pub arguments: Vec<OsString>,
}

impl Start {
  fn beside_this_one(name: &str) -> Self {
    let own = env::current_exe().unwrap_or_default();
    Self {
      program: own.with_file_name(name),
      arguments: Vec::new(),
    }
  }

  pub(crate) fn launch(&self) -> Launch {
    let folder = self.program.parent().unwrap_or(&self.program);
    Launch::new(self.program.clone(), folder).args(self.arguments.iter().cloned())
  }
}

pub struct Means {
  pub hands: Start,
  pub simulated_apps: bool,
  pub screen: Start,
  pub pace: Pace,
  /// An agent waits so long for the mouse of another one, or for another one of its chat.
  pub patience: Duration,
  pub proof: Option<Proof>,
}

impl Default for Means {
  fn default() -> Self {
    Self {
      simulated_apps: false,
      hands: Start::beside_this_one("simpleharness-hands.exe"),
      screen: Start {
        arguments: vec![ARGUMENT.into()],
        ..Start::beside_this_one("simpleharness.exe")
      },
      pace: Pace::default(),
      patience: Duration::from_secs(30),
      proof: None,
    }
  }
}

/// With it the tool is on whatever the settings say, and nobody is asked. All else is as in a chat of a person.
pub struct Proof {
  pub allow: Arc<dyn Allow>,
  pub form: Form,
  pub sees: Option<Largest>,
}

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

/// What all chats of a runner share: there is one screen, and one mouse.
pub struct Computer {
  hands: Start,
  simulated_apps: bool,
  on_screen: Arc<OnScreen>,
  mouse: Arc<Mouse>,
  patience: Duration,
  settings: Arc<SettingsStore>,
  proof: Option<Proof>,
}

impl Computer {
  /// What comes with it tells of each agent that the person has stopped on the screen, and somebody has to stop its turn.
  pub fn new(
    means: Means,
    chats: Arc<Chats>,
    settings: Arc<SettingsStore>,
  ) -> (Arc<Self>, mpsc::UnboundedReceiver<Stopped>) {
    let Means {
      hands,
      simulated_apps,
      screen,
      pace,
      patience,
      proof,
    } = means;
    let (on_screen, stopped) = OnScreen::new(chats, settings.clone(), screen, pace);
    let computer = Self {
      hands,
      simulated_apps,
      on_screen,
      mouse: Arc::default(),
      patience,
      settings,
      proof,
    };
    (Arc::new(computer), stopped)
  }

  /// It begins what is to go on beside the calls, together with the first of them.
  pub fn at_the_first_call(&self, begins: impl FnOnce() -> JoinHandle<()> + Send + 'static) {
    self.on_screen.at_the_first_call(begins);
  }

  pub fn is_on(&self) -> bool {
    self.proof.is_some() || self.settings.now().general.programs
  }

  pub async fn close(&self) {
    self.on_screen.close().await;
  }
}

pub struct UseComputer {
  switched_off: CancellationToken,
  chat: Arc<Chat>,
  form: Form,
  sees: Option<Largest>,
}

#[derive(Clone)]
pub struct Access(CancellationToken);

impl Chat {
  pub fn access(&self) -> Option<Access> {
    let computer = self.computer();
    Some(Access(match computer.proof {
      Some(_) => CancellationToken::new(),
      None => computer.settings.programs()?,
    }))
  }

  /// For a model that takes pictures of this size, or none. There is no tool while the use of programs is switched off.
  pub fn tool(self: &Arc<Self>, sees: Option<Largest>, access: Option<Access>) -> Option<Arc<dyn Tool>> {
    let Access(switched_off) = access.filter(|access| !access.0.is_cancelled())?;
    let (form, sees) = match &self.computer().proof {
      Some(proof) => (proof.form, proof.sees),
      None => (Form::Script, sees),
    };
    Some(Arc::new(UseComputer {
      chat: self.clone(),
      form,
      sees,
      switched_off,
    }))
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

impl Tool for UseComputer {
  fn definition(&self) -> ToolDefinition {
    let (name, kind) = match self.form {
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
      name: NAME.into(),
      description: described::description(self.form, self.sees.is_some()),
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
    let (work, description, timeout) = match self.form {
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
      sees: self.sees,
      memory: Value::Null,
      last_number: 0,
    };
    let switched_off = self.switched_off.clone();
    let (chat, actions) = (self.chat.clone(), call.actions.clone());
    Ok(Plan {
      // Each app is asked for when the script comes to it.
      needs: Vec::new(),
      act: Act::asking(async move |asks| chat.play(run, actions, asks, switched_off).await),
    })
  }
}
