use std::collections::BTreeMap;

use serde_json::json;
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{Listed, Now};
use simpleharness_link::messages::{Ask, News, Reply, Shown};
use simpleharness_link::settings::Settings;
use simpleharness_link::worktree::{
  Beginning, Busy, Contents, Found, InProject, Kept, Look, MadeWithGit, Names, Obstacle, Stage, Stand, Unfiltered,
  Worktree, Worktrees,
};

const FERRY_TIMES: &str = r"E:\code\ferry-times";

fn main() -> Beginning {
  Beginning {
    branch: Some("main".into()),
    commit: "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567".into(),
  }
}

fn worktree(stage: Stage) -> Worktree {
  Worktree {
    id: 5,
    stage,
    folder: format!(r"{FERRY_TIMES}\.simpleharness\worktrees\last-csv-row"),
    branch: "last-csv-row".into(),
    from: main(),
  }
}

fn contents() -> Contents {
  Contents {
    branch: Some("last-csv-row".into()),
    commit: "f".repeat(40),
    commits: 3,
    unmerged: 2,
    lines: Some(Lines { added: 23, removed: 1 }),
    uncommitted: Names {
      count: 7,
      first: vec![
        "src/import/csv.rs".into(),
        "tests/csv_rows.rs".into(),
        "notes.md".into(),
      ],
    },
    ignored: Names {
      count: 2,
      first: vec![".env".into(), "target/".into()],
    },
    unfiltered: vec![Unfiltered {
      filter: "lfs".into(),
      files: 12,
    }],
    seen: "a1b2".into(),
  }
}

#[test]
fn worktree_is_asked_for_in_whole() {
  for ask in [
    Ask::Worktrees(FERRY_TIMES.into()),
    Ask::BeginInWorktree {
      project: FERRY_TIMES.into(),
      mode: Some(Mode::Write),
      from: None,
      servers: Default::default(),
    },
    Ask::BeginInWorktree {
      project: FERRY_TIMES.into(),
      mode: None,
      from: Some("v1.2".into()),
      servers: Default::default(),
    },
    Ask::LookAtWorktree(5),
    Ask::RemoveWorktree {
      worktree: 5,
      seen: "a1b2".into(),
    },
    Ask::ForgetWorktree(5),
    Ask::RestoreWorktree(5),
    Ask::AllWorktrees,
    Ask::WorktreesInProject(FERRY_TIMES.into()),
    Ask::LookAtMadeWithGit {
      project: FERRY_TIMES.into(),
      folder: r"E:\code\winter".into(),
    },
    Ask::DeleteWithWorktrees {
      chat: 3,
      seen: BTreeMap::from([(5, "a1b2".into()), (6, String::new())]),
    },
  ] {
    let sent = serde_json::to_string(&ask).unwrap();
    let heard: Ask = serde_json::from_str(&sent).unwrap();
    assert_eq!(format!("{heard:?}"), format!("{ask:?}"), "{sent}");
  }
}

#[test]
fn worktree_and_all_that_is_said_of_it_arrive_whole() {
  let possible = Worktrees::Possible {
    from: main(),
    uncommitted: 3,
  };
  let obstacles = [
    Obstacle::GitNotInstalled,
    Obstacle::NoRepository,
    Obstacle::NoCommit {
      branch: Some("main".into()),
    },
    Obstacle::NoCommit { branch: None },
    Obstacle::Bare,
    Obstacle::OfSomebodyElse {
      folder: FERRY_TIMES.into(),
    },
    Obstacle::OnTheNetwork {
      file: r".git\config".into(),
    },
    Obstacle::ImpossibleName {
      name: "caf\u{fffd}/a:b.txt".into(),
    },
    Obstacle::DoesNotAnswer,
    Obstacle::Fault {
      said: "fatal: bad config line 1 in file .git/config".into(),
    },
  ];
  let stands = [
    (Stage::Wanted, Stand::NotMade, None),
    (Stage::Making, Stand::NotMade, Some(Busy::Making)),
    (Stage::Made, Stand::There(contents()), Some(Busy::Working)),
    (
      Stage::Made,
      Stand::There(Contents::default()),
      Some(Busy::WaitsForPerson),
    ),
    (Stage::Made, Stand::Gone, Some(Busy::Commands(2))),
    (Stage::Made, Stand::Replaced, None),
    (Stage::Made, Stand::Forgotten { unseen: None }, None),
    (
      Stage::Made,
      Stand::Forgotten {
        unseen: Some("a1b2".into()),
      },
      None,
    ),
    (
      Stage::Made,
      Stand::Unseen {
        why: Obstacle::ImpossibleName { name: "aux.c".into() },
        unseen: "a1b2".into(),
      },
      None,
    ),
    (Stage::Made, Stand::Unknown(Obstacle::GitNotInstalled), None),
    (Stage::Removed, Stand::Gone, None),
  ];
  let looks = stands.map(|(stage, stand, busy)| Look {
    worktree: worktree(stage),
    stand,
    chats: vec![3, 4],
    busy,
  });
  let all = Reply::AllWorktrees(vec![Kept {
    project: FERRY_TIMES.into(),
    worktree: worktree(Stage::Made),
    chat: 3,
    name_of_helper: Some("tests".into()),
  }]);
  let in_project = Reply::WorktreesInProject(InProject {
    all: vec![
      Found::Kept {
        worktree: 5,
        is_lost: true,
      },
      Found::MadeWithGit(MadeWithGit {
        folder: r"E:\code\winter".into(),
        branch: None,
        commit: "f".repeat(40),
      }),
    ],
    why_not_all: Some(Obstacle::DoesNotAnswer),
  });
  let made_with_git = Reply::MadeWithGit(Box::new(Stand::There(contents())));
  let obstacles = obstacles.map(Worktrees::Impossible).map(Reply::Worktrees);
  let removed = [vec![], vec!["last-csv-row".to_owned()]].map(Reply::WorktreeRemoved);
  for reply in [Reply::Worktrees(possible), all, in_project, made_with_git]
    .into_iter()
    .chain(obstacles)
    .chain(looks.map(Box::new).map(Reply::Worktree))
    .chain(removed)
  {
    let sent = serde_json::to_string(&reply).unwrap();
    assert_eq!(serde_json::from_str::<Reply>(&sent).unwrap(), reply, "{sent}");
  }
}

#[test]
fn worktree_stands_with_its_chat_in_the_list() {
  let chat = Listed {
    id: 3,
    project: FERRY_TIMES.into(),
    title: "Last CSV row missing".into(),
    begun: 1,
    changed: 2,
    written: 2,
    put_away: false,
    mode: Mode::Write,
    now: Now::Idle,
    ended: None,
    agent_at_work: None,
    last_agent: None,
    over_before: 0,
    still_open: Vec::new(),
    next_planned: None,
    missed: None,
    agent_has_planned: false,
    servers: Default::default(),
    worktree: Some(Box::new(worktree(Stage::Made))),
  };
  let news = News::Chat(Shown { chat, commands: 0 });
  let mut sent = serde_json::to_value(&news).unwrap();
  assert_eq!(sent["chat"]["chat"]["worktree"]["stage"], json!("made"));
  assert_eq!(serde_json::from_value::<News>(sent.clone()).unwrap(), news);
  sent["chat"]["chat"].as_object_mut().unwrap().remove("worktree");
  let News::Chat(Shown { chat, .. }) = serde_json::from_value(sent).unwrap() else {
    panic!("it is something else")
  };
  assert_eq!(chat.worktree, None);
}

#[test]
fn worktree_that_was_chosen_last_is_known_of_a_project() {
  let settings = |project| serde_json::from_value::<Settings>(json!({"projects": [project]})).unwrap();
  let chosen = settings(json!({"folder": FERRY_TIMES, "in_worktree": true}));
  assert!(chosen.projects[0].in_worktree);
  assert!(!settings(json!({"folder": FERRY_TIMES})).projects[0].in_worktree);
  let sent = serde_json::to_string(&chosen).unwrap();
  assert_eq!(serde_json::from_str::<Settings>(&sent).unwrap(), chosen);
}
