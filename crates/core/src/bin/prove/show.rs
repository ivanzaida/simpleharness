use simpleharness_core::tools::log::Record;
use simpleharness_link::approval::{Decision, Need, Special};
use simpleharness_link::chat::{Compacted, Entry, Question, Reply as Answer, What};
use simpleharness_link::question::PlanReply;
use simpleharness_link::scripts::ScriptNews;
use simpleharness_link::tools::OfProgram;
use simpleharness_link::turn::{Ended, HelperNews, Step};
use simpleharness_link::woken::{Became, OfTask};

const HELPER: &str = "  | ";

#[derive(Default)]
pub struct Printer {
  in_text: bool,
  holds: Option<u64>,
  pub quiet: bool,
  pub full_refusals: bool,
}

impl Printer {
  pub fn entry(&mut self, entry: &Entry) {
    if self.quiet {
      return;
    }
    match &entry.what {
      What::Woken(all) | What::WokenMeanwhile(all) => {
        for of in all {
          match of {
            Became::Task(of) => self.of_tasks("", [&**of]),
            Became::Helper(of) => self.line(
              "",
              &format!("> helper {}, `{}`: {}", of.helper, of.name, over(&of.ended)),
            ),
            Became::Mail(of) => self.line("", &format!("> from {:?}: {}", of.from, short(&of.text))),
            Became::File(of) => self.line("", &format!("> `{}`: {:?}", of.file, of.now)),
          }
        }
      }
      What::Said(text) | What::SaidMeanwhile(text) | What::SentBy { text, .. } => {
        self.line("", &format!("\n> {}", short(text)));
      }
      What::Begun(begun) => {
        let model = begun
          .model
          .as_ref()
          .map(|model| format!(" with {model}"))
          .unwrap_or_default();
        self.line("", &format!("--- {}{model}", begun.agent));
      }
      What::Step(Step::Context(holds)) => self.holds = Some(*holds),
      What::Step(step) => self.step("", step, entry.at),
      What::Helped(helped) => match &helped.what {
        HelperNews::Begun { by, name, task, .. } => {
          let who = format!("helper {}, {}, `{name}`", helped.helper, by.agent);
          self.line(HELPER, &format!("{who}: {}", short(task)));
        }
        HelperNews::Step(step) => self.step(HELPER, step, entry.at),
        HelperNews::Woken(all) => self.of_tasks(HELPER, all),
        HelperNews::Read(all) => all
          .iter()
          .for_each(|mail| self.line(HELPER, &format!("(read {:?})", mail.text))),
        HelperNews::Ended(ended) => self.line(HELPER, &over(ended)),
        HelperNews::Stage(stage) => self.line(HELPER, &format!("({stage:?})")),
        HelperNews::StoppedBy(stopper) => self.line(HELPER, &format!("(stopped by {stopper:?})")),
      },
      What::Asked { who, question } => {
        let helping = who
          .helper_of
          .as_ref()
          .map(|agent| format!(", for {agent}"))
          .unwrap_or_default();
        self.line("", &format!("? {}{helping}: {}", who.agent, asked(question)));
      }
      What::Answered { reply, .. } => self.line("", &format!("! {}", answered(reply))),
      What::Withdrawn { .. } => self.line("", "! nobody waits for the answer any more"),
      What::Changed(changed) => {
        let files: Vec<_> = changed.files.iter().map(|file| file.path.as_str()).collect();
        self.line("", &format!("(changed {})", files.join(", ")));
      }
      What::Program(OfProgram { name, became, .. }) => self.line("", &format!("({name}: {became:?})")),
      What::Ended(ended) => {
        let holds = self.holds.take();
        let holds = holds.map(|holds| format!(", and the conversation holds {holds} tokens"));
        self.line("", &format!("{}{}", over(ended), holds.unwrap_or_default()));
      }
      What::GoesOnFrom { title, .. } => self.line("", &format!("(goes on from {title})")),
      What::Compacts { by, .. } => self.line("", &format!("({} writes the memory of the chat)", by.agent)),
      What::Compacted(Compacted::Memory(memory)) => {
        self.line("", &format!("(compacted: {})", short(&memory.written.stands)));
      }
      What::Compacted(_) => self.line("", "(not compacted)"),
      What::Checked(checked) => {
        let holds = if checked.holds { "holds" } else { "does not hold yet" };
        self.line("", &format!("(the goal {holds}: {})", short(&checked.said)));
      }
      What::Runs { text, .. } => self.line("", &format!("\n> {}", short(text))),
      What::OfScript { what, .. } => match what {
        ScriptNews::Step(step) => self.step(HELPER, step, entry.at),
        ScriptNews::Shows(text) | ScriptNews::ShowsFile(text) | ScriptNews::ShowsMarkdown { text, .. } => {
          self.line(HELPER, &short(text))
        }
        other => self.line(HELPER, &format!("({other:?})")),
      },
    }
  }

  fn of_tasks<'a>(&mut self, whose: &str, all: impl IntoIterator<Item = &'a OfTask>) {
    for of in all {
      let what = if of.ended.is_some() {
        "has ended"
      } else {
        "has printed what was waited for"
      };
      self.line(whose, &format!("> `{}` {what}", short(&of.command)));
    }
  }

  pub fn note(&mut self, text: &str) {
    if !self.quiet {
      self.line("", &format!("({text})"));
    }
  }

  /// `now` is in milliseconds since 1970.
  fn step(&mut self, whose: &str, step: &Step, now: u64) {
    match step {
      Step::Text(text) => {
        if !self.in_text {
          print!("{whose}");
        }
        print!("{}", text.replace('\n', &format!("\n{whose}")));
        self.in_text = true;
      }
      Step::TakenBack(_) => self.line(whose, "(the last text broke off and is said anew)"),
      Step::ToolCall(call) => self.line(
        whose,
        &format!("-> {} {}", call.tool, short(&call.arguments.to_string())),
      ),
      Step::ToolResult { answer, .. } if answer.failed && self.full_refusals => {
        self.line(whose, &format!("<- refused: {}", answer.text));
      }
      Step::ToolResult { answer, .. } => {
        let refused = if answer.failed { "refused: " } else { "" };
        self.line(whose, &format!("<- {refused}{}", short(&answer.text)));
      }
      Step::Usage(usage) => self.line(
        whose,
        &format!(
          "{} tokens in, {} of them cached, {} out",
          usage.input, usage.cached_input, usage.output
        ),
      ),
      Step::Retry { attempt, of, at } => {
        let of = of.map(|of| format!(" of {of}")).unwrap_or_default();
        let seconds = at.saturating_sub(now) as f64 / 1000.0;
        self.line(whose, &format!("no answer: try {attempt}{of} in {seconds:.1} s"));
      }
      Step::SumsUp(how) => self.line(whose, &format!("the older part is summed up: {how:?}")),
      Step::Thought(_) | Step::Context(_) | Step::Session(_) => {}
    }
  }

  fn line(&mut self, whose: &str, line: &str) {
    if self.in_text {
      println!();
      self.in_text = false;
    }
    println!("{whose}{line}");
  }
}

fn over(ended: &Ended) -> String {
  match ended {
    Ended::Done => "--- done".into(),
    Ended::Failed(failure) => format!("--- failed: {}", failure.told.sentence),
    Ended::Stopped => "--- stopped".into(),
    Ended::Interrupted => "--- interrupted".into(),
  }
}

fn asked(question: &Question) -> String {
  match question {
    Question::Approval(approval) => {
      let needs: Vec<_> = approval.needs.iter().map(need).collect();
      format!("may `{}` run? {}", approval.call.tool, needs.join(", "))
    }
    Question::Choices(choices) => {
      let questions: Vec<_> = choices.iter().map(|choice| short(&choice.question)).collect();
      questions.join(" ")
    }
    Question::Plan(plan) => format!("shows a plan: {}", plan.title),
    Question::InPage(asked) => format!("at {}: {}", asked.site, short(&asked.words)),
    Question::ToRun(asks) => format!("may it run? {:?}", asks.wants),
    Question::OfScript(asks) => format!("{asks:?}"),
    Question::GoesOn(asked) => format!("may it go on with {}?", asked.title),
    Question::NewChat(suggested) => format!("suggests the chat {}", suggested.name),
  }
}

fn need(need: &Need) -> String {
  match need {
    Need::Read { path, special, .. } => format!("reads {path}{}", because(special.as_ref())),
    Need::Change { path, special, .. } => format!("changes {path}{}", because(special.as_ref())),
    Need::Command { command, shell, .. } => format!("{shell}: {}", short(command)),
    Need::Input { command, .. } => format!("types into {}", short(command)),
    Need::Terminal { .. } => "types in the terminal".into(),
    Need::Search { query, .. } => format!("searches the web for {}", short(query)),
    Need::Page { url } | Need::Open { url, .. } => format!("opens {url}"),
    Need::ServerTool { server, tool, .. } => format!("{tool} of {server}"),
    Need::ServerResource { server, uri } => format!("{} of {server}", uri.as_deref().unwrap_or("the list")),
    Need::Later { message, .. } => format!("goes on later with {}", short(message)),
    Need::Message { title, text, .. } => format!("writes to {title}: {}", short(text)),
    Need::App { name, file, .. } => format!("uses {} ({})", short(name), short(file)),
    Need::MouseAndKeyboard { .. } => "uses the mouse and the keyboard".into(),
    Need::DeleteWorktree(look) => format!("deletes the worktree {}", look.worktree.branch),
  }
}

fn because(special: Option<&Special>) -> String {
  match special {
    None => String::new(),
    Some(Special::Keys) => ", which is likely to hold keys".into(),
    Some(Special::Runs(name)) => format!(", which other programs run or obey by themselves because of `{name}`"),
    Some(Special::Repository(folder)) => format!(", which is in `{folder}`, a repository for git"),
  }
}

fn answered(reply: &Answer) -> String {
  match reply {
    Answer::Decision(Decision::Allow { .. }) => "allowed".into(),
    Answer::Decision(Decision::Deny { why }) => format!("denied: {}", why.as_deref().unwrap_or("without a word")),
    Answer::Picked(picked) => {
      let picked = picked.iter().map(|picked| {
        let words = picked.words.iter().map(|words| short(words));
        picked
          .labels
          .iter()
          .cloned()
          .chain(words)
          .collect::<Vec<_>>()
          .join(", ")
      });
      picked.collect::<Vec<_>>().join("; ")
    }
    Answer::Plan(PlanReply::Start { .. }) => "approved".into(),
    Answer::Plan(PlanReply::SendBack { different }) => format!("sent back: {}", short(different)),
    Answer::InPage { done: true } => "done".into(),
    Answer::InPage { done: false } => "not now".into(),
    Answer::ToRun(allows) => format!("{allows:?}"),
    Answer::OfScript(answer) => format!("{answer:?}"),
    Answer::GoesOn(yes) => format!("goes on: {yes}"),
    Answer::NewChat(chat) => format!("begun: {chat:?}"),
    Answer::Dropped => "closed without an answer".into(),
  }
}

pub fn log(records: &[Record]) {
  println!("\n--- tool log");
  for record in records.iter().filter(|record| !record.begun) {
    let result = if record.failed { "refused" } else { "ok" };
    let helping = record
      .helper_of
      .as_ref()
      .map(|agent| format!(", for {agent}"))
      .unwrap_or_default();
    let arguments = short(&record.arguments.to_string());
    println!("{}{helping}: {} {arguments} {result}", record.agent, record.tool);
    for change in &record.changes {
      let name = |hash: &Option<String>| match hash {
        Some(hash) => hash.get(..12).unwrap_or(hash).to_owned(),
        None => "nothing".into(),
      };
      println!(
        "  {} from {} to {}",
        change.path,
        name(&change.before),
        name(&change.after)
      );
    }
  }
}

fn short(text: &str) -> String {
  const MOST: usize = 160;
  let line: String = text.chars().take(MOST).collect();
  let more = if text.chars().nth(MOST).is_some() { " ..." } else { "" };
  line.replace(['\r', '\n'], " ") + more
}
