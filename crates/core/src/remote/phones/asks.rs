use simpleharness_link::approval::{Approval, Decision, FileChange, Need, Offer, Part, Special, Typed};
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::diff::compare;
use simpleharness_link::phone::{
  Answer, Asks, Changed, ChangedLine, Choice, Kind, Lasts, Now, Offered, Picked as PickedThere,
};
use simpleharness_link::question::{Picked, PlanReply};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;

const AROUND: usize = 3;
const MOST_LINES: usize = 2_000;
/// Comparing larger ones can take seconds, and nobody reads them on a phone.
const MOST_BYTES: usize = 1_000_000;

pub(super) fn now(question: &Question) -> Now {
  match question {
    Question::Approval(approval) if is_a_change(approval) => Now::WantsChange,
    Question::Approval(approval) if matches!(approval.needs[..], [Need::Command { .. }]) => Now::WantsCommand,
    Question::Choices(_) => Now::HasQuestion,
    Question::Plan(_) => Now::HasPlan,
    _ => Now::Wants,
  }
}

/// Can take a while, for it compares files.
pub(super) fn asks(question: &Question) -> Asks {
  match question {
    Question::Approval(approval) => approves(approval),
    Question::Choices(choices) => Asks::Questions {
      all: choices.iter().map(offered).collect(),
    },
    Question::Plan(plan) => Asks::Plan {
      title: plan.title.clone(),
      plan: plan.plan.clone(),
    },
    _ => Asks::Elsewhere,
  }
}

pub(super) fn reply(question: &Question, answer: Answer) -> Option<Reply> {
  Some(match (question, answer) {
    (Question::Approval(approval), Answer::Allow { in_chat }) => {
      let offer = match in_chat {
        true => Some(lasting(approval)?.0),
        false => None,
      };
      Reply::Decision(Decision::Allow { offer })
    }
    (Question::Approval(_), Answer::Deny) => Reply::Decision(Decision::Deny { why: None }),
    (Question::Choices(choices), Answer::Picked { all }) if all.len() == choices.len() => {
      let picked = all
        .into_iter()
        .map(|PickedThere { labels, words }| Picked { labels, words });
      Reply::Picked(picked.collect())
    }
    (Question::Plan(_), Answer::StartPlan { allow_edits }) => Reply::Plan(PlanReply::Start { allow_edits }),
    (Question::Plan(_), Answer::SendPlanBack { different }) => Reply::Plan(PlanReply::SendBack { different }),
    _ => return None,
  })
}

fn offered(choice: &simpleharness_link::question::Choice) -> Choice {
  let options = choice.options.iter().map(|option| Offered {
    label: option.label.clone(),
    note: option.description.clone(),
  });
  Choice {
    question: choice.question.clone(),
    several: choice.several,
    options: options.collect(),
  }
}

/// Never a folder: that one is trusted in later chats as well.
fn lasting(approval: &Approval) -> Option<(usize, Lasts)> {
  let mut offers = approval.offers.iter().enumerate();
  offers.find_map(|(at, offer)| {
    let lasts = match offer {
      Offer::Command(_) => Lasts::Command,
      Offer::File(_) => Lasts::File,
      Offer::Tool(tool) => match tool.as_str() {
        "write_file" | "edit_file" | "apply_patch" => Lasts::Edits,
        _ => Lasts::Tool,
      },
      Offer::ServerTool { .. } => Lasts::Tool,
      Offer::Site(_) => Lasts::Site,
      Offer::Server(_) | Offer::Folder(_) | Offer::Secrets(_) | Offer::WithItsAnswer | Offer::AllBetween => {
        return None;
      }
    };
    Some((at, lasts))
  })
}

fn is_a_change(approval: &Approval) -> bool {
  !approval.changes.is_empty() && approval.needs.iter().all(|need| matches!(need, Need::Change { .. }))
}

fn approves(approval: &Approval) -> Asks {
  let why = approval.call.arguments.get("description");
  let why = why.and_then(|why| why.as_str()).filter(|why| !why.trim().is_empty());
  let why = why.map(|why| written_out(why).into_owned());
  let in_chat = lasting(approval).map(|(_, lasts)| lasts);
  if is_a_change(approval) {
    return Asks::Change {
      files: approval.changes.iter().map(changed).collect(),
      why,
      notes: approval.needs.iter().flat_map(notes).collect(),
      in_chat,
    };
  }
  if let [need @ Need::Command { command, folder, .. }] = &approval.needs[..] {
    return Asks::Command {
      command: command.clone(),
      folder: Some(folder.clone()),
      why,
      notes: notes(need),
      in_chat,
    };
  }
  let needs = approval.needs.iter().flat_map(|need| {
    let mut said = vec![needs(need).sentence];
    said.extend(notes(need));
    said
  });
  Asks::Other {
    needs: needs.collect(),
    why,
    in_chat,
  }
}

fn notes(need: &Need) -> Vec<String> {
  let of_path = |path: &str, outside: bool, special: &Option<Special>| {
    let special = special.as_ref().map(|special| match special {
      Special::Keys => told!("phone.keys", path),
      Special::Runs(_) => told!("phone.runs", path),
      Special::Repository(_) => told!("phone.repository", path),
    });
    let outside = outside.then(|| told!("phone.outside", path));
    outside.into_iter().chain(special).collect()
  };
  let notes: Vec<Told> = match need {
    Need::Read { path, outside, special } | Need::Change { path, outside, special } => of_path(path, *outside, special),
    Need::Command {
      background, secrets, ..
    } => {
      let background = background.then(|| told!("phone.background"));
      let secrets = (!secrets.is_empty()).then(|| told!("phone.secrets", names = secrets.join(", ")));
      background.into_iter().chain(secrets).collect()
    }
    Need::Input {
      command, close: true, ..
    } => vec![told!("phone.close_input", command)],
    Need::Message {
      may_do_more: Some(_), ..
    } => vec![told!("phone.may_do_more")],
    Need::App {
      far_reaching: Some(_), ..
    } => vec![told!("phone.app_reaches_far")],
    _ => Vec::new(),
  };
  notes.into_iter().map(|note| note.sentence).collect()
}

fn needs(need: &Need) -> Told {
  match need {
    Need::Read { path, .. } => told!("phone.read", path),
    Need::Change { path, .. } => told!("phone.change", path),
    Need::Command { command, .. } => told!("phone.run", command),
    Need::Input { command, text, .. } => told!("phone.type", command, text = whole(text, String::clone)),
    Need::Terminal { typed } => told!(
      "phone.type_in_terminal",
      text = whole(typed, |typed| in_one_text(typed))
    ),
    Need::Search { query, .. } => told!("phone.search_web", query),
    Need::Page { url } => told!("phone.open", page = url.as_str()),
    Need::Open { url, script } => told!(
      "phone.in_page",
      page = url.as_str(),
      script = whole(script, String::clone)
    ),
    Need::ServerTool {
      server,
      tool,
      arguments,
    } => told!(
      "phone.server_tool",
      tool,
      server,
      arguments = whole(arguments, |arguments| format!("{arguments:#}"))
    ),
    Need::ServerResource {
      server,
      uri: Some(resource),
    } => told!("phone.resource", resource, server),
    Need::ServerResource { server, uri: None } => told!("phone.resources", server),
    Need::Later { message, times } => told!("phone.later", clock = times.clock.as_str(), message),
    Need::Message { title, text, .. } => told!("phone.message", title, text),
    Need::App {
      name,
      maker,
      file,
      script,
      ..
    } => {
      let script = whole(script, String::clone);
      match maker {
        Some(maker) => told!("phone.app", name, maker, file, script),
        None => told!("phone.app_unsigned", name, file, script),
      }
    }
    Need::MouseAndKeyboard { script } => told!("phone.mouse_and_keyboard", script = whole(script, String::clone)),
    Need::DeleteWorktree(look) => told!(
      "phone.delete_worktree",
      branch = written_out(&look.worktree.branch).into_owned()
    ),
  }
}

fn whole<T>(part: &Part<T>, text: impl Fn(&T) -> String) -> String {
  match part {
    Part::Whole(whole) => text(whole),
    Part::LeftOut { bytes } => told!("phone.left_out", bytes = *bytes).sentence,
  }
}

/// What comes after an Enter begins a line. The text is in quotes, so that one with `[Enter]` in it is told from the key.
fn in_one_text(typed: &[Typed]) -> String {
  let mut text = String::new();
  for typed in typed {
    if text.ends_with("[Enter]") {
      text.push('\n');
    }
    if !text.is_empty() && !text.ends_with('\n') {
      text.push(' ');
    }
    match typed {
      Typed::Text(typed) => {
        let typed = typed.replace('\\', r"\\").replace('"', "\\\"");
        text.push_str(&format!("\"{typed}\""));
      }
      Typed::Key(name) => text.push_str(&format!("[{name}]")),
    }
  }
  text
}

pub(super) fn changed(change: &FileChange) -> Changed {
  let path = change.path.clone();
  let text = |part: &Option<Part<String>>| match part {
    None => Some(String::new()),
    Some(Part::Whole(text)) => Some(text.clone()),
    Some(Part::LeftOut { .. }) => None,
  };
  let texts = text(&change.before).zip(text(&change.after));
  let Some((before, after)) = texts.filter(|(before, after)| before.len() + after.len() <= MOST_BYTES) else {
    return Changed {
      path,
      lines: Default::default(),
      shows: Vec::new(),
      left_out: true,
    };
  };
  let found = compare(&before, &after);
  let (old, new): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
  let line = |lines: &[&str], at: usize, kind: Kind| ChangedLine {
    number: at + 1,
    kind,
    text: written_out(lines.get(at).copied().unwrap_or_default()).into_owned(),
  };
  let mut shows = Vec::new();
  let mut shown_to = 0;
  for (at, change) in found.changes.iter().enumerate() {
    let from = change.after.start.saturating_sub(AROUND).max(shown_to);
    shows.extend((from..change.after.start).map(|at| line(&new, at, Kind::Same)));
    shows.extend(change.before.clone().map(|at| line(&old, at, Kind::Removed)));
    shows.extend(change.after.clone().map(|at| line(&new, at, Kind::Added)));
    let next = found.changes.get(at + 1).map_or(new.len(), |next| next.after.start);
    let to = (change.after.end + AROUND).min(next);
    shows.extend((change.after.end..to).map(|at| line(&new, at, Kind::Same)));
    shown_to = to;
  }
  let left_out = shows.len() > MOST_LINES;
  shows.truncate(MOST_LINES);
  Changed {
    path,
    lines: found.lines,
    shows,
    left_out,
  }
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use simpleharness_link::turn::ToolCall;

  use super::*;

  fn approval(needs: Vec<Need>, offers: Vec<Offer>) -> Question {
    Question::Approval(Approval {
      call: ToolCall {
        id: "a".into(),
        tool: "run_command".into(),
        arguments: json!({ "description": "Runs the tests" }),
      },
      needs,
      changes: Vec::new(),
      offers,
    })
  }

  fn command(secrets: &[&str]) -> Need {
    Need::Command {
      command: "cargo test".into(),
      shell: "zsh".into(),
      folder: "/code/ferry".into(),
      is_own_folder: true,
      background: false,
      secrets: secrets.iter().map(ToString::to_string).collect(),
    }
  }

  #[test]
  fn phone_shows_each_key_that_is_typed_in_the_terminal() {
    let (text, key) = (
      |text: &str| Typed::Text(text.into()),
      |name: &str| Typed::Key(name.into()),
    );
    for (typed, shown) in [
      (
        vec![key("Ctrl+C"), text("dir"), key("Enter"), text("y"), key("Enter")],
        r#"[Ctrl+C] "dir" [Enter]
"y" [Enter]"#,
      ),
      (vec![text("dir [Enter]")], r#""dir [Enter]""#),
      (vec![text(r#"dir" [Enter] "C:\"#)], r#""dir\" [Enter] \"C:\\""#),
    ] {
      let typed = Part::Whole(typed);
      let Asks::Other { needs, .. } = asks(&approval(vec![Need::Terminal { typed }], Vec::new())) else {
        panic!("it is no command");
      };
      assert_eq!(needs, [format!("Type in the terminal:\n{shown}")]);
    }
  }

  #[test]
  fn yes_for_the_chat_is_never_one_for_a_folder_or_a_secret() {
    let offers = vec![Offer::Secrets(vec!["TOKEN".into()]), Offer::Folder("/code".into())];
    let question = approval(vec![command(&["TOKEN"])], offers);
    let Asks::Command {
      notes, in_chat, why, ..
    } = asks(&question)
    else {
      panic!("it is a command");
    };
    assert_eq!(
      (notes.len(), in_chat, why.as_deref()),
      (1, None, Some("Runs the tests"))
    );
    assert_eq!(reply(&question, Answer::Allow { in_chat: true }), None);
    assert_eq!(
      reply(&question, Answer::Allow { in_chat: false }),
      Some(Reply::Decision(Decision::Allow { offer: None }))
    );
  }

  #[test]
  fn yes_for_the_chat_names_the_offer_that_the_person_saw() {
    let offers = vec![Offer::Folder("/code".into()), Offer::Command("cargo test".into())];
    let question = approval(vec![command(&[])], offers);
    assert!(matches!(
      asks(&question),
      Asks::Command {
        in_chat: Some(Lasts::Command),
        ..
      }
    ));
    assert_eq!(
      reply(&question, Answer::Allow { in_chat: true }),
      Some(Reply::Decision(Decision::Allow { offer: Some(1) }))
    );
    assert_eq!(reply(&question, Answer::StartPlan { allow_edits: true }), None);
  }

  #[test]
  fn second_thing_that_a_command_needs_is_told_as_well() {
    let read = Need::Read {
      path: "/etc/hosts".into(),
      outside: true,
      special: None,
    };
    let Asks::Other { needs, .. } = asks(&approval(vec![command(&[]), read], Vec::new())) else {
      panic!("it needs two things");
    };
    assert_eq!(needs.len(), 3);
  }

  #[test]
  fn change_comes_with_a_little_around_it() {
    let before: String = (1..=20).map(|number| format!("line {number}\n")).collect();
    let after = before.replace("line 10\n", "ten\n").replace("line 12\n", "");
    let change = FileChange {
      path: "a.txt".into(),
      before: Some(Part::Whole(before)),
      after: Some(Part::Whole(after)),
    };
    let Changed { lines, shows, .. } = changed(&change);
    assert_eq!((lines.added, lines.removed), (1, 2));
    let shows: Vec<_> = shows
      .iter()
      .map(|line| (line.number, line.kind, line.text.as_str()))
      .collect();
    let same = Kind::Same;
    assert_eq!(
      shows,
      [
        (7, same, "line 7"),
        (8, same, "line 8"),
        (9, same, "line 9"),
        (10, Kind::Removed, "line 10"),
        (10, Kind::Added, "ten"),
        (11, same, "line 11"),
        (12, Kind::Removed, "line 12"),
        (12, same, "line 13"),
        (13, same, "line 14"),
        (14, same, "line 15"),
      ]
    );
    let too_large = FileChange {
      path: "b.txt".into(),
      before: None,
      after: Some(Part::LeftOut { bytes: 9 }),
    };
    assert!(changed(&too_large).left_out);
  }
}
