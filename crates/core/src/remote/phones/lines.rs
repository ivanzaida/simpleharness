use std::collections::{HashMap, HashSet};

use serde_json::Value;
use simpleharness_link::approval::Decision;
use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::chat::{Begun, Entry, Question, Reply, What};
use simpleharness_link::phone::{Agent, Answered, Became, Broke, Did, Does, Goes, Line, Planned, With};
use simpleharness_link::question::{PlanReply, Who};
use simpleharness_link::settings::{AgentKind, Settings};
use simpleharness_link::told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, HelperNews, Step, ToolAnswer, ToolCall, take_back};
use simpleharness_link::visible::{name_written_out, written_out};

const MOST_OF_A_COMMAND: usize = 4_000;

#[derive(Default)]
pub(super) struct Told<'a> {
  pub lines: Vec<Line>,
  /// In the order in which they were asked.
  pub open: Vec<(u64, &'a Who, &'a Question)>,
  /// Of the last turn.
  pub by: Option<With>,
  /// Of the turn that goes on.
  pub plans: Option<String>,
  pub does: Option<Did>,
  calls: HashMap<&'a str, (usize, usize)>,
  asked: HashMap<u64, &'a Question>,
  /// An answer and a change can come before the step of their call.
  denied: HashSet<&'a str>,
  changed: HashMap<&'a str, &'a [Edited]>,
  plan: Option<usize>,
  works: bool,
}

pub(super) fn told<'a>(entries: &'a [Entry], settings: &Settings) -> Told<'a> {
  let mut told = Told::default();
  for entry in entries {
    told.takes(entry, settings);
  }
  told.ends();
  told
}

pub(super) fn agent(name: &str) -> Agent {
  let is = |kind: AgentKind| kind.name() == name;
  if is(AgentKind::ClaudeCode { own_folder: false }) {
    Agent::Claude
  } else if is(AgentKind::Codex { own_folder: false }) {
    Agent::Codex
  } else {
    Agent::Other
  }
}

impl<'a> Told<'a> {
  fn takes(&mut self, entry: &'a Entry, settings: &Settings) {
    match &entry.what {
      What::Said(text) => self.says(entry, text, entry.planned_by.is_some()),
      What::SaidMeanwhile(text) | What::SentBy { text, .. } | What::Runs { called: None, text, .. } => {
        self.says(entry, text, true);
      }
      What::Begun(by) => self.begins(by),
      What::Step(step) => self.steps(entry.number, step),
      What::Helped(helped) => {
        if let HelperNews::Begun { name, call, .. } = &helped.what
          && let Some(did) = self.did(call)
        {
          did.what.clone_from(name);
        }
      }
      What::Changed(changed) => match self.did(&changed.call) {
        Some(did) => counts(did, &changed.files),
        None => {
          self.changed.insert(&changed.call, &changed.files);
        }
      },
      What::Asked { who, question } => {
        self.asked.insert(entry.number, question);
        self.open.push((entry.number, who, question));
      }
      What::Answered { question, reply } => self.answered(*question, reply),
      What::Withdrawn { question } => {
        self.closes(*question);
      }
      What::Ended(ended) => self.is_over(ended, settings),
      _ => {}
    }
  }

  fn says(&mut self, entry: &Entry, text: &str, meanwhile: bool) {
    self.lines.push(Line::You {
      number: entry.number,
      text: text.to_owned(),
      pictures: entry.pictures.clone(),
      meanwhile,
    });
  }

  fn begins(&mut self, by: &Begun) {
    self.works = true;
    self.plan = None;
    self.calls.clear();
    self.lines.push(Line::Agent {
      agent: agent(&by.agent),
      name: by.agent.clone(),
      model: by.model.clone(),
    });
    self.by = Some(With {
      account: by.account.clone(),
      model: by.model.clone(),
      effort: by.effort.clone(),
    });
  }

  fn steps(&mut self, number: u64, step: &'a Step) {
    match step {
      Step::Text(more) => match self.lines.last_mut() {
        Some(Line::Text { text }) => text.push_str(more),
        _ => self.lines.push(Line::Text { text: more.clone() }),
      },
      Step::TakenBack(bytes) => {
        let mut bytes = *bytes;
        let texts = self.lines.iter_mut().rev().map_while(|line| match line {
          Line::Text { text } => Some(text),
          _ => None,
        });
        texts.for_each(|text| take_back(text, &mut bytes));
      }
      Step::ToolCall(call) => self.calls(number, call),
      Step::ToolResult { id, answer } => {
        if let Some(did) = self.did(id) {
          results(did, answer);
        }
      }
      _ => {}
    }
  }

  fn calls(&mut self, number: u64, call: &'a ToolCall) {
    match call.tool.as_str() {
      // Each of these is a card of its own once it is answered.
      "ask_user" | "present_plan" => return,
      "update_plan" => {
        let steps = planned(&call.arguments);
        match self.plan {
          _ if steps.is_empty() => {}
          Some(at) => self.lines[at] = Line::Plan { steps },
          None => {
            self.plan = Some(self.lines.len());
            self.lines.push(Line::Plan { steps });
          }
        }
        return;
      }
      _ => {}
    }
    let mut did = does(number, call);
    if self.denied.remove(call.id.as_str()) {
      did.became = Became::Denied;
    }
    if let Some(files) = self.changed.remove(call.id.as_str()) {
      counts(&mut did, files);
    }
    if !matches!(self.lines.last(), Some(Line::Steps { .. })) {
      self.lines.push(Line::Steps {
        all: Vec::new(),
        works: false,
      });
    }
    let line = self.lines.len() - 1;
    if let Some(Line::Steps { all, .. }) = self.lines.last_mut() {
      self.calls.insert(&call.id, (line, all.len()));
      all.push(did);
    }
  }

  fn did(&mut self, call: &str) -> Option<&mut Did> {
    let (line, at) = self.calls.get(call)?;
    match &mut self.lines[*line] {
      Line::Steps { all, .. } => all.get_mut(*at),
      _ => None,
    }
  }

  fn closes(&mut self, question: u64) -> Option<&'a Question> {
    self.open.retain(|(number, ..)| *number != question);
    self.asked.remove(&question)
  }

  fn answered(&mut self, question: u64, reply: &Reply) {
    let Some(asked) = self.closes(question) else {
      return;
    };
    match (asked, reply) {
      (_, Reply::Decision(Decision::Allow { .. })) => {}
      (Question::Approval(approval), _) => match self.did(&approval.call.id) {
        Some(did) => did.became = Became::Denied,
        None => {
          self.denied.insert(&approval.call.id);
        }
      },
      (Question::Choices(choices), reply) => {
        let picked = match reply {
          Reply::Picked(picked) => picked.as_slice(),
          _ => &[],
        };
        let all = choices.iter().enumerate().map(|(at, choice)| {
          let picked = picked.get(at);
          let words = picked.and_then(|picked| picked.words.as_ref());
          let labels = picked.into_iter().flat_map(|picked| &picked.labels);
          let said: Vec<&str> = labels.chain(words).map(String::as_str).collect();
          Answered {
            asked: choice.question.clone(),
            said: (!said.is_empty()).then(|| said.join(", ")),
          }
        });
        self.lines.push(Line::Answers { all: all.collect() });
      }
      (Question::Plan(plan), Reply::Plan(reply)) => {
        self.lines.push(Line::Text {
          text: plan.plan.clone(),
        });
        self.lines.push(Line::Answers {
          all: vec![Answered {
            asked: plan.title.clone(),
            said: match reply {
              PlanReply::Start { .. } => Some(told!("phone.plan_starts").sentence),
              PlanReply::SendBack { different } => Some(different.clone()),
            },
          }],
        });
      }
      _ => {}
    }
  }

  fn is_over(&mut self, ended: &Ended, settings: &Settings) {
    self.works = false;
    for line in &mut self.lines {
      match line {
        Line::Steps { all, .. } => {
          for did in all.iter_mut().filter(|did| did.became == Became::Runs) {
            did.became = match ended {
              Ended::Done => Became::Done,
              _ => Became::Stopped,
            };
          }
        }
        Line::Plan { steps } => {
          for step in steps.iter_mut().filter(|step| step.goes == Goes::AtWork) {
            step.goes = Goes::Open;
          }
        }
        _ => {}
      }
    }
    let broke = match ended {
      Ended::Done => return,
      Ended::Stopped => Broke::Stopped,
      Ended::Interrupted => Broke::Interrupted,
      Ended::Failed(Failure {
        kind: FailureKind::AtLimit { until },
        ..
      }) => {
        let account = self.by.as_ref().and_then(|by| settings.account(&by.account));
        Broke::Limit {
          account: account.map(|account| account.name.clone()).unwrap_or_default(),
          until: *until,
        }
      }
      Ended::Failed(failure) => Broke::Failed {
        why: failure.told.sentence.clone(),
      },
    };
    self.lines.push(Line::Broke { broke });
  }

  fn ends(&mut self) {
    if self.works {
      if let Some(Line::Steps { all, works }) = self.lines.last_mut() {
        *works = all.last().is_some_and(|did| did.became == Became::Runs);
      }
      let of_the_turn = self.lines.iter().rev();
      let mut of_the_turn = of_the_turn.take_while(|line| !matches!(line, Line::Agent { .. }));
      self.does = of_the_turn.find_map(|line| match line {
        Line::Steps { all, .. } => all.last().cloned(),
        _ => None,
      });
    }
    if self.works
      && let Some(Line::Plan { steps }) = self.plan.map(|at| &self.lines[at])
    {
      let now = steps.iter().find(|step| step.goes == Goes::AtWork);
      self.plans = now.map(|step| step.says.clone());
    }
    self
      .lines
      .retain(|line| !matches!(line, Line::Text { text } if text.trim().is_empty()));
  }
}

fn planned(arguments: &Value) -> Vec<Planned> {
  let steps = arguments.get("plan").and_then(Value::as_array);
  let steps = steps.into_iter().flatten().map(|step| {
    let text = |name: &str| step.get(name).and_then(Value::as_str).unwrap_or_default();
    Planned {
      says: written_out(text("step")).into_owned(),
      goes: match text("status") {
        "completed" => Goes::Done,
        "in_progress" => Goes::AtWork,
        _ => Goes::Open,
      },
    }
  });
  steps.collect()
}

fn does(number: u64, call: &ToolCall) -> Did {
  let given = |name: &str| call.arguments.get(name).and_then(Value::as_str);
  let path = || name_written_out(given("path").unwrap_or("."));
  let text = |name: &str| written_out(given(name).unwrap_or_default()).into_owned();
  let (does, what) = match call.tool.as_str() {
    "read_file" => (Does::Read, path()),
    "list_files" => (Does::List, given("pattern").map_or_else(path, |_| text("pattern"))),
    "search" => (Does::Search, text("pattern")),
    "write_file" => (Does::Write, path()),
    "edit_file" => (Does::Edit, path()),
    "apply_patch" => (Does::Edit, patched(given("patch").unwrap_or_default()).join(", ")),
    "run_command" => (Does::Run, text("command")),
    "web_search" => (Does::SearchWeb, text("query")),
    "web_fetch" => (Does::OpenPage, text("url")),
    "browser" => (Does::Browse, String::new()),
    "computer" => (Does::UseComputer, String::new()),
    "delegate" => (Does::Delegate, text("name")),
    tool => (Does::Use, written_out(&tool.replace("__", " ")).into_owned()),
  };
  let described = given("description").filter(|says| does == Does::Run && !says.trim().is_empty());
  Did {
    id: number.to_string(),
    does,
    described: described.map(|says| written_out(says).chars().take(MOST_OF_A_COMMAND).collect()),
    what: what.chars().take(MOST_OF_A_COMMAND).collect(),
    became: Became::Runs,
    exit: None,
    lines: None,
    opens: does == Does::Run,
  }
}

fn patched(patch: &str) -> Vec<String> {
  let begins = ["*** Update File: ", "*** Add File: ", "*** Delete File: "];
  let files = patch
    .lines()
    .filter_map(|line| begins.iter().find_map(|begin| line.strip_prefix(begin)));
  files.map(|file| name_written_out(file.trim())).collect()
}

fn counts(did: &mut Did, files: &[Edited]) {
  let counted: Option<Vec<Lines>> = files.iter().map(|file| file.lines).collect();
  did.lines = counted.map(|all| Lines {
    added: all.iter().map(|lines| lines.added).sum(),
    removed: all.iter().map(|lines| lines.removed).sum(),
  });
  let names: Vec<String> = files.iter().map(|file| name_written_out(&file.path)).collect();
  did.what = names.join(", ");
  did.opens = !files.is_empty();
}

fn results(did: &mut Did, answer: &ToolAnswer) {
  if did.does == Does::Run {
    let said = answer.text.strip_prefix("Exit code ");
    did.exit = said.and_then(|said| said.split([' ', '\n', '.']).next()?.parse().ok());
  }
  did.became = match did.became {
    Became::Denied => Became::Denied,
    _ if did.does == Does::Run && answer.text.starts_with("The user stopped it") => Became::Stopped,
    _ if answer.failed || did.exit.is_some_and(|code| code != 0) => Became::Failed,
    _ => Became::Done,
  };
}

/// What a command has printed, and the files that were changed.
pub(super) fn inside(entries: &[Entry], step: u64) -> (Option<&str>, Vec<&str>) {
  let mut after = entries.iter().skip_while(|entry| entry.number != step);
  let Some(What::Step(Step::ToolCall(call))) = after.next().map(|entry| &entry.what) else {
    return (None, Vec::new());
  };
  let of_the_turn = after.take_while(|entry| !matches!(entry.what, What::Begun(_)));
  let (mut printed, mut files) = (None, Vec::new());
  for entry in of_the_turn {
    match &entry.what {
      What::Step(Step::ToolResult { id, answer }) if *id == call.id => {
        printed = Some(answer.text.split_once("\n\n").map_or("", |(_, printed)| printed));
      }
      What::Changed(changed) if changed.call == call.id => {
        files.extend(changed.files.iter().map(|file| file.path.as_str()));
      }
      _ => {}
    }
  }
  (printed.filter(|_| call.tool == "run_command"), files)
}
