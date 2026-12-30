use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use serde_json::{Value, json};
use simpleharness_core::question::{Asked, Choice, ChoiceOption, Picked, Question, Questions};
use simpleharness_core::tools::Toolbox;
use simpleharness_core::tools::ask_user::AskUser;
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::update_plan::UpdatePlan;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::support::project::{Project, call, refused, succeeds};

const LONG_ENOUGH: Duration = Duration::from_secs(20);

#[test]
fn ask_user_tells_the_model_where_to_put_context() {
  let tool = AskUser::new(Questions::new().0).definition();
  assert!(tool.description.contains("one short sentence"));
  assert!(tool.description.contains("preceding message"));
  assert!(tool.description.contains("option's description"));
  let question = &tool.parameters["properties"]["questions"]["items"]["properties"]["question"];
  assert!(question["description"].as_str().unwrap().contains("2000"));
}

fn project() -> (Project, mpsc::Receiver<Question>) {
  let (questions, asked) = Questions::new();
  (Project::with_tools(vec![Arc::new(AskUser::new(questions))]), asked)
}

async fn next(asked: &mut mpsc::Receiver<Question>) -> Asked<Vec<Choice>, Vec<Picked>> {
  match timeout(LONG_ENOUGH, asked.recv()).await.unwrap() {
    Some(Question::Choices(choices)) => choices,
    other => panic!("{other:?}"),
  }
}

fn picked(labels: &[&str], words: Option<&str>) -> Picked {
  Picked {
    labels: labels.iter().map(|&label| label.into()).collect(),
    words: words.map(Into::into),
  }
}

fn one(question: Value) -> Value {
  json!({"questions": [question]})
}

#[tokio::test]
async fn ask_user_gives_the_model_every_answer() {
  let (project, mut asked) = project();
  let arguments = json!({"questions": [
    {
      "question": "Which database? ",
      "options": [
        {"label": " SQLite", "description": "One file, no server."},
        {"label": "Postgres"},
      ],
    },
    {
      "question": "Which systems?",
      "options": [{"label": "Windows"}, {"label": "Linux"}, {"label": "macOS"}],
      "multi_select": true,
    },
    {"question": "What is it called?"},
    {"question": "And the license?", "options": []},
  ]});
  let person = async {
    let asked = next(&mut asked).await;
    assert_eq!((asked.who.agent.as_str(), &asked.who.helper_of), ("tester", &None));
    let option = |label: &str, description: &str| ChoiceOption {
      label: label.into(),
      description: description.into(),
    };
    let choice = |question: &str, options: Vec<ChoiceOption>, several: bool| Choice {
      question: question.into(),
      options,
      several,
    };
    let database = vec![option("SQLite", "One file, no server."), option("Postgres", "")];
    let systems = vec![option("Windows", ""), option("Linux", ""), option("macOS", "")];
    assert_eq!(
      asked.what,
      [
        choice("Which database?", database, false),
        choice("Which systems?", systems, true),
        choice("What is it called?", Vec::new(), false),
        choice("And the license?", Vec::new(), false),
      ]
    );
    asked.answer(vec![
      picked(&["SQLite"], Some("  ")),
      picked(&["Windows", "macOS"], Some("Linux later.\n")),
      picked(&[], Some("Harbour")),
      picked(&[], None),
    ]);
  };
  let (answer, ()) = tokio::join!(project.call("ask_user", arguments.clone()), person);
  assert_eq!(
    succeeds(answer),
    "1. Which database?\n\
     Chosen: \"SQLite\"\n\
     2. Which systems?\n\
     Chosen: \"Windows\", \"macOS\"\n\
     Written by the user: Linux later.\n\
     3. What is it called?\n\
     Written by the user: Harbour\n\
     4. And the license?\n\
     Not answered. Take your best guess and say what you assumed.\n"
  );

  let person = async { next(&mut asked).await.answer(vec![picked(&["Postgres"], None)]) };
  let (answer, ()) = tokio::join!(project.call("ask_user", arguments), person);
  let answer = succeeds(answer);
  assert!(answer.contains("Chosen: \"Postgres\"\n2. "), "{answer}");
  assert_eq!(answer.matches("Not answered").count(), 3, "{answer}");
}

#[tokio::test]
async fn ask_user_asks_what_is_just_short_enough() {
  let (project, mut asked) = project();
  let long = json!({
    "question": format!(" {} ", "ä".repeat(2000)),
    "options": [{"label": "ä".repeat(200), "description": "ä".repeat(1000)}, {"label": "Right"}],
  });
  let person = async { next(&mut asked).await.answer(vec![picked(&["Right"], None)]) };
  let (answer, ()) = tokio::join!(project.call("ask_user", one(long)), person);
  assert!(succeeds(answer).ends_with("Chosen: \"Right\"\n"));
}

#[tokio::test]
async fn ask_user_writes_out_what_nobody_can_see() {
  let (project, mut asked) = project();
  let question = json!({
    "question": "Delete invoice\u{202e}txt.exe?",
    "options": [
      {"label": "Yes", "description": "Only\u{2060} this one."},
      {"label": "Yes\u{200b}", "description": "All\u{a0}of them."},
    ],
  });
  let person = async {
    let asked = next(&mut asked).await;
    let option = |label: &str, description: &str| ChoiceOption {
      label: label.into(),
      description: description.into(),
    };
    let shown = Choice {
      question: r"Delete invoice\u{202E}txt.exe?".into(),
      options: vec![
        option("Yes", r"Only\u{2060} this one."),
        option(r"Yes\u{200B}", r"All\u{A0}of them."),
      ],
      several: false,
    };
    assert_eq!(asked.what, [shown]);
    asked.answer(vec![picked(&[r"Yes\u{200B}"], None)]);
  };
  let (answer, ()) = tokio::join!(project.call("ask_user", one(question)), person);
  assert_eq!(
    succeeds(answer),
    "1. Delete invoice\\u{202E}txt.exe?\nChosen: \"Yes\\u{200B}\"\n"
  );
}

#[tokio::test]
async fn ask_user_says_when_the_person_closed_the_question() {
  let (project, mut asked) = project();
  let question = one(json!({"question": "Which way?"}));
  let person = async { drop(next(&mut asked).await) };
  let (answer, ()) = tokio::join!(project.call("ask_user", question.clone()), person);
  refused(answer.clone(), "closed this without an answer");
  refused(answer, "Go on with your best guess");

  drop(asked);
  refused(project.call("ask_user", question).await, "without an answer");
}

#[tokio::test]
async fn ask_user_is_withdrawn_when_the_turn_is_stopped() {
  let (project, mut asked) = project();
  let mut work = project
    .tools
    .call("tester", call("ask_user", one(json!({"question": "Which way?"}))));
  let mut open = tokio::select! {
    answer = &mut work => panic!("{answer:?}"),
    open = next(&mut asked) => open,
  };
  assert!(open.withdrawn().now_or_never().is_none());
  assert!((&mut work).now_or_never().is_none());
  drop(work);
  timeout(LONG_ENOUGH, open.withdrawn()).await.unwrap();
  open.answer(vec![picked(&[], Some("left"))]);

  let deadline = Instant::now() + LONG_ENOUGH;
  while project.log().len() < 2 {
    assert!(Instant::now() < deadline, "its end is not in the log");
    tokio::task::yield_now().await;
  }
  assert!(project.log()[1].answer.contains("stopped"));
}

#[tokio::test]
async fn ask_user_refuses_what_cannot_be_asked() {
  let (project, mut asked) = project();
  let question = |options: Value| one(json!({"question": "Which way?", "options": options}));
  for (arguments, because) in [
    (json!({}), "missing field `questions`"),
    (json!({"questions": []}), "There is no question"),
    (
      json!({"questions": vec![json!({"question": "Why?"}); 5]}),
      "These are 5 questions, and 4 is the most",
    ),
    (one(json!({"question": " \n"})), "Question 1 is empty."),
    (
      one(json!({"question": "Why?", "header": "Why"})),
      "unknown field `header` in `questions[0]`, expected one of `question`, `options`, `multi_select`.",
    ),
    (question(json!([{"label": "Left"}])), "Question 1 has only one option"),
    (
      question(json!([{"label": "1"}, {"label": "2"}, {"label": "3"}, {"label": "4"}, {"label": "5"}])),
      "Question 1 has 5 options, and 4 is the most",
    ),
    (
      one(json!({"question": format!("{}?", "ä".repeat(2000))})),
      "Question 1 has 2001 characters, and 2000 is the most. Ask only what has to be decided. Nothing was asked.",
    ),
    (
      question(json!([{"label": "Left"}, {"label": "ä".repeat(201)}])),
      "Question 1 has 201 characters in the `label` of option 2, and 200 is the most. Nothing was asked.",
    ),
    (
      question(json!([{"label": "Left", "description": "ä".repeat(1001)}, {"label": "Right"}])),
      "Question 1 has 1001 characters in the `description` of option 1, and 1000 is the most. Nothing was asked.",
    ),
    (
      question(json!([{"label": "Left"}, {"label": " "}])),
      "an option without a label",
    ),
    (
      question(json!([{"label": "Left"}, {"label": "Left "}])),
      "two options with the same label",
    ),
    (
      question(json!([{"label": "Left\u{200b}"}, {"label": r"Left\u{200B}"}])),
      "two options with the same label",
    ),
    (
      question(json!([{"label": "Left"}, {"label": format!("{}\u{200b}", "ä".repeat(199))}])),
      "Question 1 has 207 characters in the `label` of option 2, and 200 is the most. Nothing was asked.",
    ),
    (
      question(json!(["Left", "Right"])),
      "`questions[0].options[0]` has to be an object, not a string.",
    ),
    (
      json!({"questions": [{"question": "Why?"}, {"question": ""}]}),
      "Question 2 is empty. Nothing was asked.",
    ),
  ] {
    let answer = timeout(LONG_ENOUGH, project.call("ask_user", arguments)).await;
    refused(answer.expect(because), because);
  }
  assert!(asked.try_recv().is_err());
}

fn plan(steps: &[(&str, &str)]) -> Value {
  let steps = steps
    .iter()
    .map(|(step, status)| json!({"step": step, "status": status}));
  json!({"plan": steps.collect::<Vec<_>>()})
}

fn with_headline(headline: &str, steps: &[(&str, &str)]) -> Value {
  let mut plan = plan(steps);
  plan["headline"] = headline.into();
  plan
}

#[tokio::test]
async fn update_plan_takes_the_whole_list() {
  let project = Project::with_tools(vec![Arc::new(UpdatePlan)]);
  for steps in [
    plan(&[
      ("Read the code", "in_progress"),
      ("Fix it", "pending"),
      ("Test it", "pending"),
    ]),
    plan(&[
      ("Read the code", "completed"),
      ("Fix it", "completed"),
      ("Test it", "in_progress"),
    ]),
    plan(&[("Read the code", "completed"), ("Fix it", "completed")]),
    with_headline("Skip blank lines and say so", &[("Read the code", "pending")]),
    with_headline(" ", &[("Read the code", "pending")]),
    with_headline(&"ä".repeat(120), &[("Read the code", "pending")]),
    plan(&[(&"ä".repeat(300), "pending")]),
    plan(&[(&format!("\u{202e}{}", "a".repeat(300 - r"\u{202E}".len())), "pending")]),
  ] {
    let answer = succeeds(project.call("update_plan", steps.clone()).await);
    assert_eq!(answer, "The user sees the plan.");
    assert_eq!(project.log().last().unwrap().arguments, steps);
  }
}

#[tokio::test]
async fn update_plan_refuses_a_list_that_makes_no_sense() {
  let project = Project::with_tools(vec![Arc::new(UpdatePlan)]);
  let numbers: Vec<_> = (1..=51).map(|number| number.to_string()).collect();
  let steps: Vec<_> = numbers.iter().map(|number| (number.as_str(), "pending")).collect();
  succeeds(project.call("update_plan", plan(&steps[..50])).await);
  for (arguments, because) in [
    (plan(&steps), "it has 51 steps, and 50 is the most"),
    (plan(&[]), "The plan was not changed: it has no steps"),
    (
      with_headline(&"ä".repeat(121), &[("Fix it", "pending")]),
      "The plan was not changed: its headline has 121 characters, and 120 is the most",
    ),
    (plan(&[("Fix it", "pending"), (" ", "pending")]), "step 2 is empty"),
    (
      plan(&[(&"ä".repeat(301), "pending")]),
      "step 1 has 301 characters, and 300 is the most",
    ),
    (
      plan(&[(&"\u{200b}".repeat(300), "pending")]),
      "step 1 has 2400 characters, and 300 is the most",
    ),
    (
      plan(&[(&format!("{}Fix", "\u{a0}".repeat(300)), "pending")]),
      "step 1 has 1803 characters, and 300 is the most",
    ),
    (
      plan(&[("Read", "in_progress"), ("Fix", "completed"), ("Test", "in_progress")]),
      "step 1 and step 3 are both `in_progress`",
    ),
    (
      plan(&[("Fix", "completed"), ("Test", "pending"), ("Fix ", "pending")]),
      "step 1 and step 3 are the same",
    ),
    (
      plan(&[("Fix", "done")]),
      "`plan[0].status` has to be one of `pending`, `in_progress`, `completed`.",
    ),
    (
      json!({"plan": [{"step": "Fix"}]}),
      "missing field `status` in `plan[0]`.",
    ),
  ] {
    refused(project.call("update_plan", arguments).await, because);
  }
}
