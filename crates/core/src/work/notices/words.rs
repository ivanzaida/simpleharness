use jiff::{Timestamp, ZonedDateTime};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use simpleharness_link::approval::{Approval, Need, Part};
use simpleharness_link::chat::{Listed, Question};
use simpleharness_link::commands::Whose;
use simpleharness_link::goal::Why;
use simpleharness_link::scripts::{Script, ScriptAsks};
use simpleharness_link::settings::{Project, Settings};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Failure, FailureKind};
use simpleharness_link::visible::seen;

use super::Notice;
use super::board::{About, Subject};

const MOST: usize = 200;

pub fn notice(chat: &Listed, about: &Subject, settings: &Settings, now: &ZonedDateTime) -> Notice {
  let project = Project {
    folder: chat.project.clone(),
    ..Project::default()
  };
  let project = project.name();
  let of = match chat.title.as_str() {
    "" => told!("notice.chat_without_title", project),
    title => told!("notice.chat", title, project),
  };
  let (what, words) = match about {
    Subject::Done { agent, said } => (told!("notice.done", agent), plain(said)),
    Subject::Stopped { agent, account, why } => (
      told!("notice.stopped", agent),
      self::why(why, account, settings, now).sentence,
    ),
    Subject::NotSummedUp { agent, account, why } => (
      told!("notice.not_summed_up", agent),
      self::why(why, account, settings, now).sentence,
    ),
    Subject::GoalReached { condition, judge } => (
      match judge {
        Some(model) => told!("notice.goal_judged", model),
        None => told!("notice.goal_reached"),
      },
      condition.clone(),
    ),
    Subject::GoalStandsStill { condition, why } => {
      let why = why_of_goal(why, settings, now).sentence;
      (told!("notice.goal_stands_still", goal = condition), why)
    }
    Subject::OfScript { script, title, text } => {
      let command = command(script, project).sentence;
      (told!("notice.from_command", command, title), text.clone())
    }
    Subject::Asks {
      who,
      helper_name,
      question,
    } => {
      let agent = &match (&who.script, helper_name) {
        (Some(script), _) if !who.agent.starts_with('/') => {
          let name = command(script, project).sentence;
          told!("notice.called_by", command = name, agent = &who.agent).sentence
        }
        (Some(script), _) => command(script, project).sentence,
        (None, Some(name)) => format!("{name} \u{b7} {}", who.agent),
        (None, None) => who.agent.clone(),
      };
      match question {
        Question::Approval(approval) => (told!("notice.needs_yes", agent), wants(approval).sentence),
        Question::Choices(choices) => {
          let first = choices.first().map(|choice| choice.question.clone());
          (told!("notice.asks", agent), first.unwrap_or_default())
        }
        Question::Plan(plan) => (told!("notice.plans", agent), plan.title.clone()),
        Question::InPage(asked) => (told!("notice.waits_in_browser", agent), asked.words.clone()),
        Question::ToRun(to_run) => {
          let why = match to_run.since {
            Some(_) => told!("notice.command_changed"),
            None => told!("notice.command_first_run"),
          };
          (told!("notice.needs_yes", agent), why.sentence)
        }
        Question::OfScript(asks) => {
          let question = match asks {
            ScriptAsks::Words { question, .. }
            | ScriptAsks::Choice { question, .. }
            | ScriptAsks::Confirm { question, .. } => question.clone(),
            ScriptAsks::Secret(secret) => told!("notice.command_needs_secret", name = &secret.name).sentence,
          };
          (told!("notice.asks", agent), question)
        }
        Question::GoesOn(asked) => {
          let wrote = told!(
            "notice.chats_wrote",
            title = &asked.title,
            count = u64::from(asked.messages)
          );
          (told!("notice.chats_wait"), wrote.sentence)
        }
        Question::NewChat(suggested) => (told!("notice.new_chat", agent), suggested.name.clone()),
      }
    }
  };
  Notice {
    at: chat.id.into(),
    what: short(&what.sentence),
    of: short(&of.sentence),
    words: Some(short(&words)).filter(|words| !words.is_empty()),
    stays: about.about() == About::Needs,
  }
}

/// None may look like the app itself, whatever it says.
fn command(script: &Script, project: &str) -> Told {
  let name = &script.name;
  match script.whose {
    Whose::Person => told!("notice.command_of_person", name),
    Whose::Project | Whose::Above(_) => told!("notice.command_of_project", name, project),
  }
}

fn why(why: &Failure, account: &str, settings: &Settings, now: &ZonedDateTime) -> Told {
  // Of one model alone, or without a time, the agent says it better.
  let until = match why.kind {
    FailureKind::AtLimit { until } if why.told.key == "agent.at_limit" => until,
    _ => None,
  };
  at_limit(until, account, settings, now).unwrap_or_else(|| why.told.clone().whole())
}

fn at_limit(until: Option<u64>, account: &str, settings: &Settings, now: &ZonedDateTime) -> Option<Told> {
  let until = until.and_then(|until| Timestamp::from_millisecond(until.try_into().ok()?).ok());
  let (Some(until), Some(account)) = (until, settings.account(account)) else {
    return None;
  };
  let (account, until) = (&account.name, until.to_zoned_datetime(now.time_zone().clone()));
  let time = until.strftime("%H:%M").to_string();
  Some(match (until.date() - now.date()).get_days() {
    ..=0 => told!("notice.at_limit", account, time),
    1 => told!("notice.at_limit_until_tomorrow", account, time),
    days => told!(
      "notice.at_limit_for_days",
      account,
      count = u64::from(days.unsigned_abs())
    ),
  })
}

fn why_of_goal(why: &Why, settings: &Settings, now: &ZonedDateTime) -> Told {
  match why {
    Why::NoProgress => told!("goal.no_progress"),
    Why::AtLimit { account, until } => at_limit(*until, account, settings, now).unwrap_or_else(|| {
      let name = settings
        .account(account)
        .map_or(account.as_str(), |account| &account.name);
      told!("goal.at_limit", account = name)
    }),
    Why::WantsPlan => told!("goal.wants_plan"),
    Why::Interrupted => told!("goal.interrupted"),
    Why::CannotCheck(why) | Why::Failed(why) => why.clone().whole(),
  }
}

fn wants(approval: &Approval) -> Told {
  let files = approval.needs.iter();
  let files = files.filter(|need| matches!(need, Need::Change { .. })).count();
  let Some(first) = approval.needs.first() else {
    return told!("notice.use", tool = &approval.call.tool);
  };
  match first {
    Need::Change { .. } if files > 1 => told!("notice.change_files", count = files),
    Need::Change { path, .. } => told!("notice.change", file = path),
    Need::Read { path, .. } => told!("notice.read", file = path),
    Need::Command {
      command,
      background: true,
      ..
    } => told!("notice.start", command),
    Need::Command { command, .. } => told!("notice.run", command),
    Need::Input {
      command,
      text: Part::Whole(text),
      close: true,
    } if text.is_empty() => told!("notice.close_input", command),
    Need::Input { command, .. } => told!("notice.type", command),
    Need::Terminal { .. } => told!("notice.type_in_terminal"),
    Need::Search { query, .. } => told!("notice.search_web", query),
    Need::Page { url } => told!("notice.read", file = url.as_str()),
    Need::Open { url, .. } => told!("notice.open", page = url.as_str()),
    Need::ServerTool { server, tool, .. } => told!("notice.use", tool = format!("{server} {tool}")),
    Need::ServerResource {
      server,
      uri: Some(resource),
    } => told!("notice.read_from", resource, server),
    Need::ServerResource { server, uri: None } => told!("notice.list_resources", server),
    Need::Later { message, .. } => told!("notice.later", message),
    Need::Message { title, .. } => told!("notice.write_to", title),
    Need::App { name, .. } => told!("notice.use", tool = name),
    Need::MouseAndKeyboard { .. } => told!("notice.use_mouse"),
    Need::DeleteWorktree(look) => told!("notice.delete_worktree", branch = &look.worktree.branch),
  }
}

fn short(text: &str) -> String {
  let text: String = seen(text).collect();
  let mut line = text.split_whitespace().collect::<Vec<_>>().join(" ");
  if let Some((end, _)) = line.char_indices().nth(MOST) {
    let before_last = line[..end].char_indices().next_back().map_or(0, |(at, _)| at);
    line.truncate(before_last);
    // The cut can have left a half of what were two characters in one.
    line = seen(&line).collect::<String>().trim_end().to_owned() + "\u{2026}";
  }
  line
}

fn plain(answer: &str) -> String {
  let words = |with_code: bool| {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let (mut words, mut is_code) = (String::new(), false);
    for event in Parser::new_ext(answer, options) {
      match event {
        Event::Start(Tag::CodeBlock(_)) => is_code = !with_code,
        Event::End(TagEnd::CodeBlock) => is_code = false,
        Event::Text(text) | Event::Code(text) if !is_code => words.push_str(&text),
        Event::SoftBreak | Event::HardBreak => words.push(' '),
        // Those stand within a word.
        Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image) => {}
        Event::End(_) => words.push(' '),
        _ => {}
      }
      if words.len() > 8 * MOST {
        break;
      }
    }
    words
  };
  let in_words = words(false);
  match in_words.trim() {
    "" => words(true),
    _ => in_words,
  }
}

#[cfg(test)]
mod tests {
  use jiff::civil::date;
  use jiff::tz::TimeZone;
  use serde_json::Value;
  use simpleharness_link::approval::{Mode, Typed};
  use simpleharness_link::chat::Now;
  use simpleharness_link::later::Times;
  use simpleharness_link::question::{AskedInPage, Choice, ProposedPlan, Who};
  use simpleharness_link::settings::{Account, AgentKind};
  use simpleharness_link::turn::ToolCall;
  use url::Url;

  use super::*;

  fn listed(title: &str) -> Listed {
    Listed {
      id: 12,
      project: r"E:\code\ferry-times".into(),
      title: title.into(),
      begun: 0,
      changed: 0,
      written: 0,
      put_away: false,
      mode: Mode::Write,
      now: Now::Idle,
      ended: None,
      agent_at_work: None,
      last_agent: None,
      over_before: 0,
      still_open: Vec::new(),
      next_planned: None,
      agent_has_planned: false,
      servers: Default::default(),
      missed: None,
      worktree: None,
    }
  }

  fn settings() -> Settings {
    Settings {
      accounts: vec![Account {
        id: "a".into(),
        name: "Personal".into(),
        agent: AgentKind::ClaudeCode { own_folder: true },
        key: None,
        model: None,
        effort: None,
      }],
      ..Settings::default()
    }
  }

  fn at(hour: i8) -> ZonedDateTime {
    date(2026, 12, 24)
      .at(hour, 0, 0, 0)
      .to_zoned_datetime(TimeZone::UTC)
      .unwrap()
  }

  fn of(title: &str, about: &Subject) -> [String; 3] {
    let notice = notice(&listed(title), about, &settings(), &at(13));
    assert_eq!(notice.at, 12.into());
    let Notice { what, of, words, .. } = notice;
    [what, of, words.unwrap_or_default()]
  }

  fn done(said: &str) -> String {
    let (agent, said) = ("Claude Code".into(), said.into());
    let [what, _, words] = of("", &Subject::Done { agent, said });
    assert_eq!(what, "Claude Code is done");
    words
  }

  fn asks(agent: &str, question: Question) -> [String; 3] {
    let who = Who {
      agent: agent.into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    let helper_name = None;
    of(
      "Last CSV row missing",
      &Subject::Asks {
        who,
        helper_name,
        question,
      },
    )
  }

  #[test]
  fn notice_names_the_helper_that_asks() {
    let about = Subject::Asks {
      who: Who {
        agent: "DeepSeek".into(),
        helper_of: Some("Claude Code".into()),
        helper: Some(2),
        script: None,
      },
      helper_name: Some("routes".into()),
      question: Question::Choices(Vec::new()),
    };
    let [what, ..] = of("Last CSV row missing", &about);
    assert!(what.starts_with("routes \u{b7} DeepSeek "), "{what}");
  }

  fn stopped(kind: FailureKind, told: Told) -> [String; 3] {
    let (agent, account) = ("Claude Code".into(), "a".into());
    let why = Failure { kind, told };
    of("Speed up route search", &Subject::Stopped { agent, account, why })
  }

  #[test]
  fn notice_says_that_a_chat_is_not_summed_up() {
    let (agent, account) = ("Claude Code".into(), "a".into());
    let why = Failure {
      kind: FailureKind::Other,
      told: Told::said("It broke."),
    };
    let not_summed_up = Subject::NotSummedUp { agent, account, why };
    let [what, _, words] = of("Speed up route search", &not_summed_up);
    assert_eq!(
      (&*what, &*words),
      ("Claude Code could not compact the chat", "It broke.")
    );
  }

  #[test]
  fn notice_reads_as_it_is_drawn() {
    let said = "Fixed. A last line without a newline is now kept, and three tests cover it.";
    let (agent, text) = ("Claude Code".into(), said.into());
    assert_eq!(
      of("Last CSV row missing", &Subject::Done { agent, said: text }),
      ["Claude Code is done", "Last CSV row missing \u{b7} ferry-times", said]
    );
    let choice = Choice {
      question: "Where should photos without a date go?".into(),
      options: Vec::new(),
      several: false,
    };
    assert_eq!(
      asks("Codex", Question::Choices(vec![choice.clone(), choice])),
      [
        "Codex has a question",
        "Last CSV row missing \u{b7} ferry-times",
        "Where should photos without a date go?",
      ]
    );
    let plan = ProposedPlan {
      title: "Skip blank lines in the nightly import".into(),
      plan: "1. Skip them.".into(),
    };
    assert_eq!(
      asks("Codex", Question::Plan(plan)),
      [
        "Codex has a plan",
        "Last CSV row missing \u{b7} ferry-times",
        "Skip blank lines in the nightly import",
      ]
    );
    let in_page = AskedInPage {
      call: 1,
      site: "https://harbour-office.example".into(),
      words: "Please sign in to the harbour office. Then I can look up your berths.".into(),
    };
    assert_eq!(
      asks("Codex", Question::InPage(in_page)),
      [
        "Codex waits for you in the browser",
        "Last CSV row missing \u{b7} ferry-times",
        "Please sign in to the harbour office. Then I can look up your berths.",
      ]
    );
    let until = at(16).timestamp().as_millisecond().unsigned_abs();
    let kind = FailureKind::AtLimit { until: Some(until) };
    assert_eq!(
      stopped(kind, told!("agent.at_limit", agent = "Claude Code")),
      [
        "Claude Code stopped",
        "Speed up route search \u{b7} ferry-times",
        "Personal is at its limit, back at 16:00.",
      ]
    );
  }

  #[test]
  fn notice_says_why_an_agent_stopped() {
    let agent = "Claude Code";
    let until = |day: i8| {
      let back = date(2026, 12, day)
        .at(9, 5, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap();
      let until = Some(back.timestamp().as_millisecond().unsigned_abs());
      let [.., words] = stopped(FailureKind::AtLimit { until }, told!("agent.at_limit", agent));
      words
    };
    assert_eq!(until(25), "Personal is at its limit, back tomorrow at 09:05.");
    assert_eq!(until(30), "Personal is at its limit, back in 6 days.");
    let of_a_model = told!("agent.model_at_limit", agent, model = "Opus");
    let kind = FailureKind::AtLimit { until: Some(1) };
    for (kind, told, words) in [
      (kind, of_a_model, "Claude Code (Opus) is at its limit."),
      (
        FailureKind::AtLimit { until: None },
        told!("agent.at_limit", agent),
        "Claude Code is at its limit.",
      ),
      (FailureKind::Other, Told::said("it broke\n  off"), "It broke off."),
    ] {
      assert_eq!(stopped(kind, told)[2], words);
    }
  }

  #[test]
  fn notice_says_what_is_asked_for() {
    let wants = |needs: Vec<Need>| {
      let call = ToolCall {
        id: "1".into(),
        tool: "a_tool".into(),
        arguments: Value::Null,
      };
      let approval = Approval {
        call,
        needs,
        changes: Vec::new(),
        offers: Vec::new(),
      };
      let [what, _, words] = asks("DeepSeek", Question::Approval(approval));
      assert_eq!(what, "DeepSeek needs your yes");
      words
    };
    let command = |command: &str, background| Need::Command {
      secrets: Vec::new(),
      command: command.into(),
      shell: "PowerShell".into(),
      folder: r"E:\code\ferry-times".into(),
      is_own_folder: true,
      background,
    };
    let input = |text: Part<String>, close| Need::Input {
      command: "python".into(),
      text,
      close,
    };
    let change = |path: &str| Need::Change {
      path: path.into(),
      outside: false,
      special: None,
    };
    let read = Need::Read {
      path: r"C:\a.txt".into(),
      outside: true,
      special: None,
    };
    let search = Need::Search {
      query: "ferries".into(),
      with: None,
    };
    let url: Url = "https://ferries.example/".parse().unwrap();
    let open = Need::Open {
      url: url.clone(),
      script: Part::Whole("show(1);".into()),
    };
    let tool = Need::ServerTool {
      server: "Notes".into(),
      tool: "add".into(),
      arguments: Part::Whole(Value::Null),
    };
    let resource = |uri: Option<&str>| Need::ServerResource {
      server: "Notes".into(),
      uri: uri.map(Into::into),
    };
    let later = Need::Later {
      message: "Look at\nthe log.".into(),
      times: Times {
        next: 0,
        every: None,
        clock: "09:00".into(),
        end: None,
      },
    };
    for (needs, words) in [
      (vec![command("npm run deploy", false)], "Wants to run npm run deploy"),
      (
        vec![command("npm\n  start", true)],
        "Wants to start npm start in the background",
      ),
      (
        vec![input(Part::Whole("1\n".into()), true)],
        "Wants to type into python",
      ),
      (
        vec![Need::Terminal {
          typed: Part::Whole(vec![Typed::Text("dir".into()), Typed::Key("Enter".into())]),
        }],
        "Wants to type in the terminal",
      ),
      (
        vec![input(Part::LeftOut { bytes: 9 }, false)],
        "Wants to type into python",
      ),
      (
        vec![input(Part::Whole(String::new()), true)],
        "Wants to close the input of python",
      ),
      (vec![change("a.rs")], "Wants to change a.rs"),
      (vec![change("a.rs"), change("b.rs")], "Wants to change 2 files"),
      (vec![read], r"Wants to read C:\a.txt"),
      (vec![search], "Wants to search the web for ferries"),
      (vec![Need::Page { url }], "Wants to read https://ferries.example/"),
      (vec![open], "Wants to open https://ferries.example/"),
      (vec![tool], "Wants to use Notes add"),
      (vec![resource(Some("note:1"))], "Wants to read note:1 from Notes"),
      (vec![resource(None)], "Wants to list the resources of Notes"),
      (vec![later], "Wants to go on later: Look at the log."),
      (Vec::new(), "Wants to use a_tool"),
    ] {
      assert_eq!(wants(needs), words);
    }
  }

  #[test]
  fn notice_has_the_words_of_an_answer_without_markdown() {
    for (answer, words) in [
      ("", ""),
      ("  \n\n", ""),
      ("**Fixed**. It _works_ again.", "Fixed. It works again."),
      ("un**believ**able", "unbelievable"),
      (
        "# Done\n\nTwo things:\n\n- `a.rs`\n- [b](https://b.example)\n",
        "Done Two things: a.rs b",
      ),
      ("1. One\n2. Two  \nthree", "One Two three"),
      ("So:\n\n```rust\nfn main() {}\n```\n\nThat is all.", "So: That is all."),
      ("```\nonly code\n```", "only code"),
      ("| a | b |\n|---|---|\n| 1 | 2 |", "a b 1 2"),
      ("- [x] ~~old~~ new", "old new"),
      ("a <b>c</b> & \"d\" &amp; \u{1f600}", "a c & \"d\" & \u{1f600}"),
      ("a\u{200b}b\u{202e}c\u{7}", "abc"),
    ] {
      assert_eq!(done(answer), words, "{answer:?}");
    }
  }

  #[test]
  fn notice_is_short() {
    let exact = "a".repeat(MOST);
    assert_eq!(done(&exact), exact);
    let long = done(&"\u{e4}".repeat(MOST + 1));
    assert_eq!(long, "\u{e4}".repeat(MOST - 1) + "\u{2026}");
    // A family is four emoji that are joined, and none of them alone is left with what joined it to the next.
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}";
    let cut = done(&("a".repeat(MOST - 3) + family));
    assert_eq!(cut, "a".repeat(MOST - 3) + "\u{1f468}\u{2026}");
    assert!(done(&"word ".repeat(100_000)).chars().count() <= MOST);
    assert_eq!(
      done(&("```\n".to_owned() + &"x\n".repeat(100_000) + "```\n\nEnd.")),
      "End."
    );
  }

  #[test]
  fn notice_names_a_chat_without_a_title_by_its_project() {
    let about = Subject::Done {
      agent: "Codex".into(),
      said: String::new(),
    };
    let Notice { of, words, .. } = notice(&listed(""), &about, &settings(), &at(13));
    assert_eq!((&*of, words), ("New chat \u{b7} ferry-times", None));
  }
}
