use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::future::{join_all, pending};
use serde_json::{Value, json};
use simpleharness_core::agent::AgentError;
use simpleharness_core::agent::search::{Found, Hit, SearchError};
use simpleharness_core::tools::web_search::{Patience, WebSearch};
use simpleharness_core::tools::{ToolAnswer, Toolbox};
use simpleharness_link::told::Told;
use tokio::sync::{Notify, Semaphore};
use tokio::time::timeout;

use crate::support::project::{Project, call, refused, succeeds};
use crate::support::searchers::{Stage, found};

const WORK: &str = "Claude Code, Work";
const CODEX: &str = "Codex, Main";
const PAGE: &str = "https://ferries.example/";
const IN_TIME: Duration = Duration::from_secs(30);

fn signed_out() -> AgentError {
  AgentError::SignedOut {
    agent: "Claude Code",
    command: "claude auth login",
  }
}

fn at_limit() -> AgentError {
  AgentError::AtLimit {
    agent: "Claude Code".into(),
    model: None,
    until: None,
  }
}

fn with(stage: &Arc<Stage>) -> Project {
  Project::with_tools(vec![Arc::new(WebSearch::new(stage.clone()))])
}

async fn search(project: &Project, arguments: Value) -> ToolAnswer {
  timeout(IN_TIME, project.call("web_search", arguments))
    .await
    .expect("an answer")
}

#[tokio::test]
async fn web_search_gives_what_was_found() {
  let stage = Stage::new(&[WORK, CODEX], async |_, query| {
    assert_eq!(query.sites, ["docs.rs", "tokio.rs"]);
    let mut found = found(&[
      "https://docs.rs/a",
      "https://lib.rs/",
      "https://docs.rs/b",
      "https://tokio.rs/",
    ]);
    found.hits[0].title = "渡轮\u{202e}".into();
    Ok(found)
  });
  let stage = Arc::new(stage);
  let project = with(&stage);
  let arguments = json!({"query": " named\npipe ", "sites": ["docs.rs", "tokio.rs"], "count": 2});
  let answer = succeeds(search(&project, arguments).await);
  assert_eq!(stage.did(), ["Claude Code, Work: named pipe"]);
  for part in [
    "comes from Claude Code, Work and not from the user",
    "begins -----\n1. 渡轮\n   https://docs.rs/a\n   What it says.\n\n2. A page\n   https://docs.rs/b\n",
    "[1 result from another site was left out.]",
  ] {
    assert!(answer.contains(part), "{part}: {answer}");
  }
  assert!(
    !answer.contains("https://tokio.rs/") && !answer.contains("lib.rs"),
    "{answer}"
  );
}

#[tokio::test]
async fn web_search_that_finds_nothing_says_what_to_do() {
  let stage = Arc::new(Stage::new(&[WORK], async |_, _| Ok(Found::default())));
  let answer = succeeds(search(&with(&stage), json!({"query": "none", "sites": ["docs.rs"]})).await);
  for part in [
    "comes from Claude Code, Work and not from the user",
    "begins -----\nNothing was found for `none site:docs.rs`.\n",
  ] {
    assert!(answer.contains(part), "{part}: {answer}");
  }
  let advice = "\n\n[Try fewer or other words, or leave out `sites`.]";
  assert!(answer.ends_with(advice), "{answer}");
}

#[tokio::test]
async fn web_search_goes_on_to_the_next_who_can() {
  let stage = Stage::new(&["Signed out", WORK, CODEX], async |name, _| match &*name {
    CODEX => Ok(found(&[PAGE])),
    _ => Err(at_limit().into()),
  });
  let stage = Arc::new(stage.not_ready(|name| (name == "Signed out").then(signed_out)));
  let project = with(&stage);
  let answer = succeeds(search(&project, json!({"query": "one"})).await);
  assert!(answer.contains("comes from Codex, Main and"), "{answer}");
  succeeds(search(&project, json!({"query": "two"})).await);
  assert_eq!(
    stage.did(),
    ["Claude Code, Work: one", "Codex, Main: one", "Codex, Main: two"],
    "the one that could not is asked again right away"
  );
  let looked_at = stage.looked_at();
  let looks = looked_at.iter().filter(|name| *name == "Signed out");
  assert_eq!(looks.count(), 1, "{looked_at:?}");
}

#[tokio::test]
async fn web_search_does_not_wait_long_for_an_account_that_does_not_say_whether_it_can() {
  let ended = Arc::<AtomicUsize>::default();
  let stage = Stage::new(&[WORK, CODEX], async |_, _| Ok(found(&[PAGE])));
  let stage = Arc::new(stage.when_looked_at({
    let ended = ended.clone();
    move |name| {
      let guard = Guard(ended.clone());
      async move {
        let _guard = guard;
        if name == WORK { pending().await } else { Ok(()) }
      }
    }
  }));
  let patience = Patience {
    look: Duration::from_millis(50),
    ..Patience::default()
  };
  let project = Project::with_tools(vec![Arc::new(WebSearch::with_patience(stage.clone(), patience))]);
  let answer = succeeds(search(&project, json!({"query": "one"})).await);
  assert!(answer.contains("comes from Codex, Main and"), "{answer}");
  assert_eq!(stage.looked_at(), [WORK, CODEX, CODEX], "it is looked at once");
  assert_eq!(ended.load(Ordering::SeqCst), 3, "a look goes on");
}

#[tokio::test]
async fn web_search_that_nobody_can_do_says_what_helps() {
  let expected = "Nobody can search the web now.\n- Claude Code, Work: Claude Code is signed out. Sign in with `claude auth \
                  login`.\n- Codex, Main: `codex` is not installed.\nA search needs an account of Claude Code or Codex";
  let codex = || AgentError::Failed(Told::said("`codex` is not installed"));
  let before = Stage::new(&[WORK, CODEX], async |_, _| panic!("nobody was ready"));
  let before = Arc::new(before.not_ready(move |name| Some(if name == WORK { signed_out() } else { codex() })));
  let meanwhile = Stage::new(&[WORK, CODEX], move |name, _| async move {
    Err(SearchError::Unable(if name == WORK { signed_out() } else { codex() }))
  });
  for stage in [before, Arc::new(meanwhile)] {
    let answer = search(&with(&stage), json!({"query": "one"})).await;
    assert!(answer.failed && answer.text.starts_with(expected), "{}", answer.text);
    assert!(
      answer.text.ends_with("can still be read with `web_fetch`."),
      "{}",
      answer.text
    );
  }
  let nobody = Arc::new(Stage::new(&[], async |_, _| Ok(Found::default())));
  refused(
    search(&with(&nobody), json!({"query": "one"})).await,
    "Nobody can search the web now.\nA search needs an account of Claude Code or Codex",
  );
}

#[tokio::test]
async fn empty_pc_web_search_reports_offline_and_does_not_hold_it_against_the_account() {
  let stage = Arc::new(Stage::new(&[CODEX, WORK], async |_, query| {
    if query.words == "one" {
      return Err(AgentError::Failed(simpleharness_link::told!("connection.offline")).into());
    }
    Ok(found(&[PAGE]))
  }));
  let project = with(&stage);
  let answer = search(&project, json!({"query": "one"})).await;
  assert!(answer.failed);
  assert_eq!(answer.text, "No connection to the internet.");
  succeeds(search(&project, json!({"query": "two"})).await);
  assert_eq!(stage.did(), ["Codex, Main: one", "Codex, Main: two"]);
}

#[tokio::test]
async fn web_search_ends_when_the_model_does_something_else() {
  let stage = Stage::new(&[WORK, CODEX], async |_, _| {
    Err(SearchError::Failed(Told::said(
      "Claude Code answered without searching.",
    )))
  });
  let stage = Arc::new(stage);
  refused(
    search(&with(&stage), json!({"query": "one"})).await,
    "There are no results from Claude Code, Work: Claude Code answered without searching. Try it once more",
  );
  assert_eq!(stage.did().len(), 1);
}

#[tokio::test]
async fn web_searches_wait_for_each_other_if_there_are_more_than_two() {
  let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
  let (begun, go) = (Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0)));
  let stage = {
    let (now, most, begun, go) = (now.clone(), most.clone(), begun.clone(), go.clone());
    Stage::new(&[WORK], move |_, _| {
      let (now, most, begun, go) = (now.clone(), most.clone(), begun.clone(), go.clone());
      async move {
        most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        begun.add_permits(1);
        go.acquire().await.unwrap().forget();
        now.fetch_sub(1, Ordering::SeqCst);
        Ok(found(&[PAGE]))
      }
    })
  };
  let stage = Arc::new(stage);
  let tool = Arc::new(WebSearch::new(stage.clone()));
  let projects = [0, 1].map(|_| Project::with_tools(vec![tool.clone()]));
  let searches = projects
    .iter()
    .cycle()
    .take(5)
    .map(|project| search(project, json!({"query": "one"})));
  let lets = async {
    begun.acquire_many(2).await.unwrap().forget();
    for _ in 0..3 {
      go.add_permits(1);
      begun.acquire().await.unwrap().forget();
    }
    go.add_permits(2);
  };
  let (answers, ()) = tokio::join!(join_all(searches), lets);
  assert_eq!(answers.into_iter().map(succeeds).count(), 5);
  assert_eq!((stage.did().len(), most.load(Ordering::SeqCst)), (5, 2));
}

struct Guard(Arc<AtomicUsize>);

impl Drop for Guard {
  fn drop(&mut self) {
    self.0.fetch_add(1, Ordering::SeqCst);
  }
}

fn that_hangs(dropped: &Arc<AtomicUsize>, begun: &Arc<Notify>) -> Arc<Stage> {
  let (dropped, begun) = (dropped.clone(), begun.clone());
  Arc::new(Stage::new(&[WORK, CODEX], move |name, _| {
    let (guard, begun) = (Guard(dropped.clone()), begun.clone());
    async move {
      if name == CODEX {
        return Ok(found(&[PAGE]));
      }
      begun.notify_one();
      let _guard = guard;
      pending().await
    }
  }))
}

#[tokio::test]
async fn web_search_ends_when_it_takes_too_long() {
  let (dropped, begun) = (Arc::default(), Arc::default());
  let stage = that_hangs(&dropped, &begun);
  let patience = Patience {
    search: Duration::from_millis(1500),
    ..Patience::default()
  };
  let tool = WebSearch::with_patience(stage.clone(), patience);
  let project = Project::with_tools(vec![Arc::new(tool)]);
  refused(
    search(&project, json!({"query": "one"})).await,
    "Claude Code, Work did not find anything within 1 seconds, so the search was ended.",
  );
  assert_eq!(dropped.load(Ordering::SeqCst), 1);
  succeeds(search(&project, json!({"query": "two"})).await);
  assert_eq!(stage.did(), ["Claude Code, Work: one", "Codex, Main: two"]);
}

#[tokio::test]
async fn web_search_ends_with_the_call() {
  let (dropped, begun) = (Arc::default(), Arc::default());
  let stage = that_hangs(&dropped, &begun);
  let project = with(&stage);
  // More than there are places, so that each has to give its own back.
  for given_up in 1..=3 {
    tokio::select! {
      answer = project.tools.call("tester", call("web_search", json!({"query": "one"}))) => panic!("{answer:?}"),
      () = begun.notified() => {}
    }
    assert_eq!(dropped.load(Ordering::SeqCst), given_up);
  }
}

#[tokio::test]
async fn web_search_does_not_wait_for_who_is_ready_when_it_is_given_up() {
  let (dropped, looks) = (Arc::<AtomicUsize>::default(), Arc::<Notify>::default());
  let stage = Stage::new(&[WORK], async |_, _| panic!("nobody was ready"));
  let stage = stage.when_looked_at({
    let (dropped, looks) = (dropped.clone(), looks.clone());
    move |_| {
      let guard = Guard(dropped.clone());
      looks.notify_one();
      async move {
        let _guard = guard;
        pending().await
      }
    }
  });
  let patience = Patience {
    look: Duration::from_secs(3600),
    ..Patience::default()
  };
  let tool = WebSearch::with_patience(Arc::new(stage), patience);
  let project = Project::with_tools(vec![Arc::new(tool)]);
  tokio::select! {
    answer = project.tools.call("tester", call("web_search", json!({"query": "one"}))) => panic!("{answer:?}"),
    () = looks.notified() => {}
  }
  let is_over = async {
    while dropped.load(Ordering::SeqCst) == 0 {
      tokio::task::yield_now().await;
    }
  };
  timeout(IN_TIME, is_over).await.expect("a thread still waits");
}

#[tokio::test]
async fn web_search_takes_a_megabyte_and_gives_little_of_it() {
  let stage = Stage::new(&[WORK], async |_, _| {
    let hit = |at: usize| Hit {
      title: "渡轮".repeat(50_000),
      address: format!("{PAGE}{at}"),
      piece: "x".repeat(100_000),
    };
    Ok(Found {
      hits: (0..20).map(hit).collect(),
      said: "\u{200b}ж ".repeat(300_000),
    })
  });
  let answer = succeeds(search(&with(&Arc::new(stage)), json!({"query": "one"})).await);
  assert!(answer.len() < 40_000, "{}", answer.len());
}
