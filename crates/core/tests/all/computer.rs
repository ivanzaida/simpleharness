use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::hands::look::text::numbered;
use simpleharness_core::hands::script::Scripts;
use simpleharness_core::hands::{App, Call, End, Largest, Run, Trouble, Why, Work};
use simpleharness_core::question::Who;

use crate::support::windows::{Listening, MadeUp, button, field, password};

mod list;
mod script;
mod shown;
mod sight;
pub mod tool;

const WINDOW: &str = "const win = computer.open('Notes').window();";
const LOOK: &str = "const win = computer.open('Notes').window(); show(win.look())";
const NOTES: &str =
  "1 window \"a.txt\"\n  2 field \"Name\" = \"old\" [set]\n  3 button \"Save\" [press]\n  4 field \"Word\" [set]";
const MINUTE: Duration = Duration::from_secs(60);
const LARGEST: Largest = Largest {
  side: 1300,
  pixels: 1300 * 1300,
};

struct Hands {
  scripts: Scripts,
  view_context: u64,
  listening: Rc<Listening>,
  who: Who,
  sees: Option<Largest>,
  limit: Duration,
  memory: Value,
}

impl Hands {
  fn new(world: &MadeUp) -> Self {
    Self {
      scripts: Scripts::new(Box::new(world.clone())),
      view_context: 0,
      listening: Rc::default(),
      who: who("tester"),
      sees: None,
      limit: MINUTE,
      memory: json!({}),
    }
  }

  fn seeing(world: &MadeUp) -> Self {
    Self {
      sees: Some(LARGEST),
      ..Self::new(world)
    }
  }

  fn does(&mut self, work: Work) -> End {
    let call = self.listening.call(self.limit);
    self.does_in(&call, work)
  }

  fn does_in(&mut self, call: &Call, work: Work) -> End {
    let run = Run {
      who: self.who.clone(),
      view_context: self.view_context,
      work,
      limit: self.limit,
      sees: self.sees,
      memory: self.memory.clone(),
      last_number: 0,
    };
    let end = self.scripts.run(run, call);
    if let Some(memory) = &end.memory {
      self.memory = memory.clone();
    }
    end
  }

  fn is_stopped_by_save(&mut self, world: &MadeUp, why: Why, work: Work) -> End {
    let call = self.listening.call(self.limit);
    let stop = call.stop.clone();
    world.when_pressed("Save", move |_| stop.now(why));
    self.does_in(&call, work)
  }

  fn run(&mut self, code: &str) -> End {
    self.does(Work::Script(code.into()))
  }

  #[track_caller]
  fn says(&mut self, code: &str) -> String {
    let end = self.run(code);
    assert!(!end.failed, "{code}: {}", end.text);
    end.text
  }

  #[track_caller]
  fn fails(&mut self, code: &str) -> String {
    let end = self.run(code);
    assert!(end.failed, "{code}: {}", end.text);
    end.text
  }
}

#[track_caller]
fn last_number(said: &str, name: &str) -> u32 {
  let quoted = format!(" {name:?}");
  let mut lines = numbered(said).collect::<Vec<_>>().into_iter().rev();
  let found = lines.find(|(_, line)| line.contains(&quoted));
  found.unwrap_or_else(|| panic!("there is no {name}: {said}")).0
}

fn who(agent: &str) -> Who {
  Who {
    agent: agent.into(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

/// `Name` is 2, `Save` is 3 and `Word` is 4 for the first agent that looks, before it looks at anything else.
fn notes() -> (MadeUp, App) {
  let world = MadeUp::new();
  let app = world.app("Notes");
  world.window(&app, "a.txt", [field("Name", "old"), button("Save"), password("Word")]);
  (world, app)
}
