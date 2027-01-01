use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::work::Means;
use simpleharness_link::chat::{ChatId, Message, Now, Question, Reply as Answer, What};
use simpleharness_link::commands::{Command, Whose};
use simpleharness_link::later::{First, When};
use simpleharness_link::messages::{Ask, BehindCommand, Reply, Until};
use simpleharness_link::question::Who;
use simpleharness_link::scripts::{
  Allows, FaultKind, ForWindow, InFolder, Script, ScriptAnswer, ScriptAsks, ScriptEnded, ScriptFolder, ScriptNews, Want,
};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{Change, NewSecret, Typed};
use simpleharness_link::turn::Image;
use tokio::sync::mpsc;

use super::near::{Near, near, near_in, until};
use super::pictures::blank;
use super::screen::{Screen, is_a_sentence, with};
use super::waiting::{Desk, Seats, Set, set};
use super::{means, means_with, project};
use crate::room::office::{CODEX, Cast, Stage, in_time, scene};
use crate::support::files::{junction, native};
use crate::support::keys::MemoryKeys;
use crate::support::project::succeeds;

const COMMANDS: &str = ".simpleharness/commands";

fn write(folder: &Path, name: &str, text: &str) {
  let file = folder.join(COMMANDS).join(format!("{name}.js"));
  fs::create_dir_all(file.parent().unwrap()).unwrap();
  fs::write(file, text).unwrap();
}

pub async fn command(screen: &Screen, project: &str, name: &str) -> Command {
  let Ok(Reply::Commands(offered)) = screen.ask(Ask::Commands(project.into())).await else {
    panic!("no commands")
  };
  let offered = offered.into_iter().find(|one| one.name == name && one.is_script);
  let offered = offered.unwrap_or_else(|| panic!("no {name}"));
  Command::Script {
    name: offered.name,
    file: offered.file,
  }
}

pub async fn starts(screen: &Screen, set: &(ChatId, String, String), text: &str) {
  let (chat, account, project) = set;
  let name = text[1..].split_whitespace().next().unwrap();
  let message = Message {
    text: text.into(),
    images: Vec::new(),
    command: Some(command(screen, project, name).await),
  };
  screen
    .done(Ask::Say {
      thinking_since: None,
      chat: *chat,
      message,
      with: with(account),
      place: None,
    })
    .await;
}

fn open_question(screen: &Screen, chat: ChatId) -> Option<(u64, Who, Question)> {
  let mut open = None;
  for entry in &screen.open[&chat].entries {
    match &entry.what {
      What::Asked { who, question } => open = Some((entry.number, who.clone(), question.clone())),
      What::Answered { .. } | What::Withdrawn { .. } => open = None,
      _ => {}
    }
  }
  open
}

async fn asked(screen: &mut Screen, chat: ChatId) -> (u64, Who, Question) {
  screen.until(|screen| open_question(screen, chat).is_some()).await;
  open_question(screen, chat).unwrap()
}

pub async fn answers(screen: &mut Screen, chat: ChatId, reply: Answer) -> (Who, Question) {
  let (question, who, asked) = asked(screen, chat).await;
  screen.done(Ask::Answer { chat, question, reply }).await;
  screen
    .until(|screen| open_question(screen, chat).is_none_or(|(number, ..)| number != question))
    .await;
  (who, asked)
}

fn news(screen: &Screen, chat: ChatId) -> Vec<ScriptNews> {
  let entries = screen.open[&chat].entries.iter();
  let news = entries.filter_map(|entry| match &entry.what {
    What::OfScript { what, .. } => Some(what.clone()),
    _ => None,
  });
  news.collect()
}

pub fn ends(screen: &Screen, chat: ChatId) -> Vec<ScriptEnded> {
  let news = news(screen, chat).into_iter().filter_map(|news| match news {
    ScriptNews::Ended(ended) => Some(ended),
    _ => None,
  });
  news.collect()
}

pub fn shown(screen: &Screen, chat: ChatId) -> Vec<String> {
  let news = news(screen, chat).into_iter().filter_map(|news| match news {
    ScriptNews::Shows(text) => Some(text),
    _ => None,
  });
  news.collect()
}

pub async fn until_ended(screen: &mut Screen, chat: ChatId, runs: usize) {
  screen.until(|screen| ends(screen, chat).len() >= runs).await;
}

#[test]
fn runner_asks_every_window_before_a_command_runs_and_hears_the_first() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let folder = super::project(&near.folder);
    let text = "import { chat, show } from 'app';\nexport const manifest = { api: 1, description: 'Allowed by \
                simpleharness', uses: { chat: 'read' } };\nexport default () => show(chat.mode);";
    write(&folder, "tidy", text);
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    let set = (chat, account, project);
    starts(&one, &set, "/tidy").await;
    let (question, who, wants) = asked(&mut one, chat).await;
    let (same, ..) = asked(&mut other, chat).await;
    assert_eq!(question, same);
    let script = who.script.unwrap();
    assert_eq!(
      (&*who.agent, &*script.name, script.whose),
      ("/tidy", "tidy", Whose::Project)
    );
    let Question::ToRun(to_run) = wants else {
      panic!("{wants:?}")
    };
    assert_eq!(to_run.wants, [Want::ReadChat]);
    let with_the_question = format!("{:?} {:?} {:?}", to_run.file, to_run.wants, to_run.since);
    assert!(!with_the_question.contains("Allowed by"), "{with_the_question}");
    one.until(|one| one.now(chat) == Some(Now::Waiting)).await;

    let reply = |allows| Ask::Answer {
      chat,
      question,
      reply: Answer::ToRun(allows),
    };
    one.done(reply(Allows::Once)).await;
    let late = other.refused(reply(Allows::No)).await;
    is_a_sentence(&late);
    for screen in [&mut one, &mut other] {
      until_ended(screen, chat, 1).await;
      assert_eq!(
        (ends(screen, chat), shown(screen, chat)),
        (vec![ScriptEnded::Done], vec!["autopilot".into()])
      );
      screen.until(|screen| screen.now(chat) == Some(Now::Idle)).await;
    }
  });
  assert!(desk.prompts().is_empty());
}

#[test]
fn runner_brings_a_command_and_the_person_together_in_a_window() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let text = "import { chat, chats, show, you } from 'app';
      export const manifest = { api: 1, uses: { chats: 'open' } };
      export default async () => {
        show(await you.choose('Which\\u202e version?', ['patch', 'minor']));
        show(await you.choose('Which one?', ['a']));
        show(await you.ask('Name?', { placeholder: 'Ada' }));
        show([await you.confirm('Tag it?', { yes: 'Tag it' }), await you.confirm('Sure?')]);
        you.tell('A line');
        you.notify('Done', 'All of it');
        chat.fill('Look at it');
        await chats.open('And at that');
      };";
    write(&super::project(&near.folder), "ask", text);
    let elsewhere = Screen::following(near).await;
    elsewhere.done(Ask::LooksAt(None)).await;
    one.done(Ask::LooksAt(Some(chat))).await;
    starts(&one, &(chat, account, project.clone()), "/ask").await;
    answers(&mut one, chat, Answer::ToRun(Allows::UntilItChanges)).await;

    let (question, _, choice) = asked(&mut one, chat).await;
    let Question::OfScript(ScriptAsks::Choice {
      question: words,
      options,
    }) = choice
    else {
      panic!("{choice:?}")
    };
    assert_eq!((&*words, options.len()), ("Which\\u{202E} version?", 2));
    for wrong in [
      ScriptAnswer::Chosen(2),
      ScriptAnswer::Words("major".into()),
      ScriptAnswer::Confirmed(true),
    ] {
      let reply = Answer::OfScript(wrong);
      is_a_sentence(&one.refused(Ask::Answer { chat, question, reply }).await);
    }
    for reply in [
      Answer::OfScript(ScriptAnswer::Chosen(1)),
      Answer::Dropped,
      Answer::OfScript(ScriptAnswer::Words("Grace".into())),
      Answer::OfScript(ScriptAnswer::Confirmed(true)),
      Answer::Dropped,
    ] {
      let (who, _) = answers(&mut one, chat, reply).await;
      assert_eq!(who.script.unwrap().name, "ask");
    }
    until_ended(&mut one, chat, 1).await;
    assert_eq!(ends(&one, chat), [ScriptEnded::Done]);
    assert_eq!(
      shown(&one, chat),
      ["minor", "null", "Grace", "[\n  true,\n  false\n]", "A line"]
    );
    let notice = ScriptNews::Notice {
      title: "Done".into(),
      text: "All of it".into(),
    };
    assert!(news(&one, chat).contains(&notice));
    one.until(|one| one.from_scripts.len() == 2).await;
    let script = Script {
      run: one.from_scripts[0].1.run,
      name: "ask".into(),
      whose: Whose::Project,
    };
    let open = ForWindow::OpenChat {
      project,
      text: "And at that".into(),
      servers: Default::default(),
    };
    let expected = [
      (chat, script.clone(), ForWindow::Fill("Look at it".into())),
      (chat, script, open),
    ];
    assert_eq!(one.from_scripts, expected);
    elsewhere.done(Ask::LooksAt(None)).await;
    assert!(elsewhere.from_scripts.is_empty());
  });
  assert!(desk.prompts().is_empty(), "nothing of it goes to an agent");
}

#[test]
fn runner_brings_what_a_command_asks_and_tells_to_the_person_also_if_an_agent_has_called_it() {
  let cast = Cast::default();
  near(Arc::new(cast.clone()), async |near| {
    let mut one = Screen::following(near).await;
    let folder = super::project(&near.folder);
    let project = one.add_project(&folder).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    let text = "import { show, you } from 'app';
      export const manifest = { api: 1, when: { agents: true }, uses: {} };
      export default async () => {
        show('first');
        you.tell('Only for you');
        show(await you.ask('Name?'));
        show(await you.choose('Which one?', ['a', 'b']));
        return await you.confirm('Sure?');
      };";
    write(&folder, "ask", text);
    let (tell, mut heard) = mpsc::unbounded_channel();
    cast.plays(
      CODEX,
      scene(async move |stage: Stage| {
        let call = json!({"name": "use_command", "arguments": {"name": "ask"}});
        tell.send(succeeds(stage.uses("call_tool", call).await)).unwrap();
      }),
    );
    one.say(chat, CODEX, "Go.").await;
    for reply in [
      Answer::ToRun(Allows::Once),
      Answer::OfScript(ScriptAnswer::Words("Grace".into())),
      Answer::OfScript(ScriptAnswer::Chosen(1)),
      Answer::OfScript(ScriptAnswer::Confirmed(true)),
    ] {
      let (who, _) = answers(&mut one, chat, reply).await;
      assert_eq!((&*who.agent, &*who.script.unwrap().name), ("Codex", "ask"));
    }
    until_ended(&mut one, chat, 1).await;
    assert_eq!(in_time(heard.recv()).await.unwrap(), "first\nGrace\nb\ntrue");
    assert_eq!(shown(&one, chat), ["Only for you"]);
  });
}

#[test]
fn runner_tells_a_command_that_no_window_is_there() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let text = "import { chat, show, you } from 'app';
      export const manifest = { api: 1, uses: { chat: 'send' } };
      export default async () => {
        await chat.send('Work.');
        for (const attempt of [() => you.tell('a'), () => you.ask('b'), () => you.notify('c'), () => chat.fill('d')])
          try { await attempt(); show('done'); } catch (error) { show(error.code); }
        you.tell('It is done');
      };";
    write(&super::project(&near.folder), "ask", text);
    starts(&one, &(chat, account, project), "/ask").await;
    answers(&mut one, chat, Answer::ToRun(Allows::Once)).await;
    until(|| desk.prompts().len() == 1).await;
    drop(one);
    // The runner stays for as long as the command runs, and that is until nobody hears it.
    desk.ends(1);
    until(|| !near.work.works()).await;
    let mut next = Screen::following(near).await;
    next.open(chat).await;
    until_ended(&mut next, chat, 1).await;
    assert_eq!(shown(&next, chat), ["offline"; 4]);
    let [ScriptEnded::Failed(fault)] = &ends(&next, chat)[..] else {
      panic!("{:?}", ends(&next, chat))
    };
    assert_eq!((&fault.kind, fault.line), (&FaultKind::Offline, Some(7)));
  });
}

#[test]
fn runner_stops_a_command_with_its_chat() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    write(
      &super::project(&near.folder),
      "spin",
      "export default () => { while (true); };",
    );
    let set = (chat, account, project);
    let is_begun = |count: usize| {
      move |screen: &Screen| {
        let starts = news(screen, chat)
          .into_iter()
          .filter(|news| *news == ScriptNews::Starts);
        starts.count() == count
      }
    };
    for (count, stop) in [Ask::Stop(chat), Ask::StopAll].into_iter().enumerate() {
      starts(&one, &set, "/spin").await;
      if count == 0 {
        answers(&mut one, chat, Answer::ToRun(Allows::UntilItChanges)).await;
      }
      one.until(is_begun(count + 1)).await;
      one.until(|one| one.now(chat) == Some(Now::Working)).await;
      one.done(stop).await;
      until_ended(&mut one, chat, count + 1).await;
      assert_eq!(ends(&one, chat)[count], ScriptEnded::Stopped);
      until(|| !near.work.works()).await;
    }
    one.done(Ask::KeepWorking).await;
    starts(&one, &set, "/spin").await;
    one.until(is_begun(3)).await;
    let until = Until::BeforeMessage(one.open[&chat].entries[0].number);
    assert!(matches!(
      one.ask(Ask::BeginFrom { chat, until }).await,
      Ok(Reply::BegunFrom { .. })
    ));
    one.done(Ask::Delete(chat)).await;
    until_it_rests(near).await;
  });
}

async fn until_it_rests(near: &Near) {
  until(|| !near.work.works()).await;
}

#[test]
fn runner_sends_no_command_later_nor_instead_nor_with_a_picture() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    write(&super::project(&near.folder), "tidy", "export default () => {};");
    let message = Message {
      text: "/tidy".into(),
      images: Vec::new(),
      command: Some(command(&one, &project, "tidy").await),
    };
    let picture = Image {
      media_type: "image/png".into(),
      bytes: [0].as_slice().into(),
    };
    let when = When {
      first: First::InMinutes(60),
      every: None,
    };
    let with = || with(&account);
    for (ask, why) in [
      (
        Ask::Plan {
          chat,
          message: message.clone(),
          with: with(),
          when,
        },
        "`/tidy` cannot be sent later",
      ),
      (
        Ask::SayInstead {
          thinking_since: None,
          chat,
          of: 1,
          message: message.clone(),
          with: with(),
        },
        "`/tidy` cannot take the place",
      ),
      (
        Ask::Say {
          thinking_since: None,
          chat,
          message: Message {
            images: vec![picture],
            ..message.clone()
          },
          with: with(),
          place: None,
        },
        "A picture cannot go with `/tidy`",
      ),
      (
        Ask::Say {
          thinking_since: None,
          chat,
          message: Message {
            text: "tidy".into(),
            ..message
          },
          with: with(),
          place: None,
        },
        "This message has to begin with `/tidy`",
      ),
    ] {
      let refusal = one.refused(ask).await;
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.starts_with(why), "{refusal:?}");
    }
  });
}

async fn folder(screen: &Screen, project: Option<&String>) -> ScriptFolder {
  match screen.ask(Ask::Scripts(project.cloned())).await {
    Ok(Reply::Scripts(folder)) => folder,
    other => panic!("{other:?}"),
  }
}

#[test]
fn runner_makes_a_first_command_shows_what_is_allowed_and_takes_it_back() {
  let desk = Desk::new();
  let folder_of_test = tempfile::tempdir().unwrap();
  let home = folder_of_test.path().join("home");
  fs::create_dir(&home).unwrap();
  let means = Means {
    home: Some(home.clone()),
    ..means(Arc::new(Seats(desk)))
  };
  near_in(folder_of_test.path(), means, async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let own = project_folder(near);
    let set = (chat, account, project.clone());
    for (whose, above) in [(None, &home), (Some(&project), &own)] {
      let empty = folder(&one, whose).await;
      assert!(empty.scripts.is_empty() && !Path::new(&empty.folder).exists());
      let made = one.ask(Ask::PrepareScriptFolder(whose.cloned())).await.unwrap();
      assert!(matches!(made,Reply::Changed(Some(path)) if path==empty.folder && Path::new(&path).is_dir()));
      let new = |name: &str| Ask::NewScript {
        project: whose.cloned(),
        name: name.into(),
      };
      let Ok(Reply::Changed(Some(file))) = one.ask(new("hello")).await else {
        panic!("it was not made")
      };
      assert!(
        Path::new(&file).is_file() && file.ends_with(&native("/.simpleharness/commands/hello.js")),
        "{file}"
      );
      let types = above.join(COMMANDS).join("app.d.ts");
      assert!(fs::read_to_string(&types).unwrap().contains("declare module \"app\""));
      for (name, why) in [
        ("hello", "There is a command `/hello` already"),
        ("Hello", "A command cannot be called `Hello`"),
        ("../hello", "A command cannot be called `../hello`"),
        ("aux", "A command cannot be called `aux`"),
      ] {
        let refusal = one.refused(new(name)).await;
        is_a_sentence(&refusal);
        assert!(refusal.told.sentence.starts_with(why), "{refusal:?}");
      }
      fs::write(&types, "// mine").unwrap();
      assert!(one.ask(new("again")).await.is_ok());
      assert_eq!(
        fs::read_to_string(&types).unwrap(),
        "// mine",
        "it belongs to somebody else"
      );
      let folder = folder(&one, whose).await;
      let names: Vec<_> = folder
        .scripts
        .iter()
        .map(|one| (&*one.name, one.allowed.is_some()))
        .collect();
      assert_eq!(names, [("again", false), ("hello", false)]);
      assert!(folder.scripts.iter().all(|one| one.why_not.is_none()), "{folder:?}");
    }

    starts(&one, &set, "/hello Ada").await;
    let (_, asks) = answers(&mut one, chat, Answer::ToRun(Allows::UntilItChanges)).await;
    let Question::ToRun(to_run) = asks else {
      panic!("{asks:?}")
    };
    assert!(to_run.wants.is_empty(), "{to_run:?}");
    until_ended(&mut one, chat, 1).await;
    assert_eq!(shown(&one, chat), ["Hello Ada, this is /hello."]);
    let hello = |folder: ScriptFolder| -> InFolder {
      let mut scripts = folder.scripts.into_iter();
      scripts.find(|one| one.name == "hello").unwrap()
    };
    let allowed = async |one: &Screen, project| {
      let hello = hello(folder(one, project).await);
      (hello.allowed, hello.asks_again)
    };
    assert_eq!(allowed(&one, Some(&project)).await, (Some(Vec::new()), false));
    assert_eq!(allowed(&one, None).await, (None, false), "that is another one");
    let file = own.join(COMMANDS).join("hello.js");
    let first = fs::read_to_string(&file).unwrap();
    for changed in [format!("{first}\n"), "export default (".into()] {
      fs::write(&file, changed).unwrap();
      assert_eq!(allowed(&one, Some(&project)).await, (Some(Vec::new()), true));
    }
    fs::write(&file, first).unwrap();
    assert!(!allowed(&one, Some(&project)).await.1);

    let take_back = Ask::TakeBackScript {
      project: Some(project.clone()),
      name: "hello".into(),
    };
    for back in [take_back, Ask::Change(Change::RemoveProject(project.clone()))] {
      one.ask(back).await.unwrap();
      one.change(Change::AddProject(own.to_str().unwrap().into())).await;
      assert_eq!(hello(folder(&one, Some(&project)).await).allowed, None);
      let runs = ends(&one, chat).len();
      starts(&one, &set, "/hello Ada").await;
      answers(&mut one, chat, Answer::ToRun(Allows::UntilItChanges)).await;
      until_ended(&mut one, chat, runs + 1).await;
    }
    fs::remove_file(own.join(COMMANDS).join("hello.js")).unwrap();
    let gone = hello(folder(&one, Some(&project)).await);
    assert!(
      gone.why_not.is_some() && gone.allowed.is_some() && gone.asks_again,
      "it can still be taken back: {gone:?}"
    );
  });
}

fn project_folder(near: &Near) -> std::path::PathBuf {
  project(&near.folder)
}

#[test]
fn runner_writes_no_command_through_a_link() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set { one, project, .. } = set(near).await;
    let elsewhere = near.folder.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    junction(&project_folder(near).join(".simpleharness"), &elsewhere);
    let new = Ask::NewScript {
      project: Some(project),
      name: "hello".into(),
    };
    let refusal = one.refused(new).await;
    is_a_sentence(&refusal);
    assert!(
      refusal.told.sentence.contains("is a link to another folder"),
      "{refusal:?}"
    );
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
  });
}

#[test]
fn runner_waits_with_a_command_for_a_secret_that_is_not_there() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let runs = match cfg!(windows) {
      true => "project.run('cmd', ['/c', 'echo %GITHUB_TOKEN%'], { secrets: ['GITHUB_TOKEN'] })",
      false => "project.run('sh', ['-c', 'echo $GITHUB_TOKEN'], { secrets: ['GITHUB_TOKEN'] })",
    };
    let text = format!(
      "import {{ project, show }} from 'app';
      export const manifest = {{ api: 1, uses: {{
        secrets: {{ GITHUB_TOKEN: 'publishes releases' }}, project: {{ run: ['cmd', 'sh'] }} }} }};
      export default async () => show((await {runs}).output.trim());"
    );
    write(&super::project(&near.folder), "release", &text);
    let set = (chat, account, project.clone());
    starts(&one, &set, "/release").await;
    answers(&mut one, chat, Answer::ToRun(Allows::UntilItChanges)).await;
    let (_, wants) = answers(&mut one, chat, Answer::Dropped).await;
    let Question::OfScript(ScriptAsks::Secret(secret)) = wants else {
      panic!("{wants:?}")
    };
    assert_eq!(
      (&*secret.name, &*secret.purpose),
      ("GITHUB_TOKEN", "publishes releases")
    );
    until_ended(&mut one, chat, 1).await;
    let [ScriptEnded::Failed(fault)] = &ends(&one, chat)[..] else {
      panic!("{:?}", ends(&one, chat))
    };
    assert_eq!(fault.kind, FaultKind::Denied);

    starts(&one, &set, "/release").await;
    let (question, ..) = asked(&mut one, chat).await;
    let reply = Answer::OfScript(ScriptAnswer::Confirmed(true));
    is_a_sentence(&one.refused(Ask::Answer { chat, question, reply }).await);
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    let add = |name: &str| {
      Ask::Change(Change::AddSecret(NewSecret {
        name: name.into(),
        value: Typed::new("made-up/Value.4711"),
        purpose: String::new(),
        project: Some(project.clone()),
      }))
    };
    other.ask(add("OTHER")).await.unwrap();
    assert!(open_question(&one, chat).is_some());
    other.ask(add("GITHUB_TOKEN")).await.unwrap();
    for screen in [&mut one, &mut other] {
      until_ended(screen, chat, 2).await;
      assert_eq!(ends(screen, chat).last(), Some(&ScriptEnded::Done));
      assert_eq!(shown(screen, chat), ["[hidden]"]);
      let told = format!("{:?}", screen.open[&chat].entries);
      assert!(!told.contains("made-up"), "{told}");
    }
  });
  assert!(desk.prompts().is_empty());
}

const POSTER: &str = "import { args, show } from 'app';
export const manifest = { api: 1, uses: { project: { read: ['*.png'] } } };
export default () => {
  show('Before.');
  show({ image: 'boat.png' });
  for (const image of ['broken.png', 'gone.png', 'mine/boat.png'])
    try { show({ image }); } catch (error) { show(`${error.code}: ${error.message}`); }
  return { image: 'boat.png' };
};";

fn pictures(screen: &Screen, chat: ChatId) -> Vec<(u64, String)> {
  let entries = screen.open[&chat].entries.iter();
  let all = entries.flat_map(|entry| {
    entry
      .pictures
      .iter()
      .map(|picture| (entry.number, picture.name.clone()))
  });
  all.collect()
}

async fn picture(screen: &Screen, chat: ChatId, name: &str) -> Option<Image> {
  match screen
    .ask(Ask::Picture {
      chat,
      name: name.into(),
    })
    .await
  {
    Ok(Reply::Picture(image)) => image,
    Err(_) => None,
    other => panic!("{other:?}"),
  }
}

#[test]
fn runner_keeps_the_pictures_that_a_command_shows_as_long_as_the_chat() {
  let folder = tempfile::tempdir().unwrap();
  let desk = Desk::new();
  let mut then = None;
  let expected = blank(40, 20);
  near_in(folder.path(), means(Arc::new(Seats(desk.clone()))), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let files = super::project(&near.folder);
    write(&files, "poster", POSTER);
    fs::create_dir(files.join("mine")).unwrap();
    for file in ["boat.png", "mine/boat.png"] {
      fs::write(files.join(file), &expected.bytes).unwrap();
    }
    fs::write(files.join("broken.png"), "no picture").unwrap();
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    let set = (chat, account.clone(), project);
    starts(&one, &set, "/poster").await;
    answers(&mut one, chat, Answer::ToRun(Allows::Once)).await;
    until_ended(&mut one, chat, 1).await;
    until_ended(&mut other, chat, 1).await;
    assert_eq!(ends(&one, chat), [ScriptEnded::Done]);
    let shown = shown(&one, chat);
    assert_eq!(shown[0], "Before.");
    assert_eq!(shown.len(), 4, "{shown:?}");
    assert!(shown[2].starts_with("not-found: "), "{shown:?}");
    assert!(shown[3].starts_with("not-in-manifest: "), "{shown:?}");
    assert!(shown[1..].iter().all(|text| !text.contains("\"image\"")), "{shown:?}");
    let pictures_here = pictures(&one, chat);
    assert_eq!(pictures_here.len(), 2, "{pictures_here:?}");
    assert_eq!(pictures(&other, chat), pictures_here);
    let name = pictures_here[0].1.clone();
    assert_eq!(picture(&other, chat, &name).await, Some(expected.clone()));

    desk.ends(1);
    one.say(chat, &account, "Go on.").await;
    one.until_ended(chat, 1).await;
    let entries = one.open[&chat].entries.iter();
    let mut said = entries
      .filter(|entry| matches!(entry.what, What::Said(_)))
      .map(|entry| entry.number);
    let until = Until::BeforeMessage(said.next_back().unwrap());
    let copy = match one.ask(Ask::BeginFrom { chat, until }).await {
      Ok(Reply::BegunFrom { chat, .. }) => chat.id,
      other => panic!("{other:?}"),
    };
    then = Some((chat, copy, name));
  });
  let (chat, copy, name) = then.unwrap();
  near_in(folder.path(), means(Arc::new(Seats(desk))), async |near| {
    let mut screen = Screen::following(near).await;
    for chat in [chat, copy] {
      screen.open(chat).await;
      screen.until(|screen| pictures(screen, chat).len() == 2).await;
      assert_eq!(picture(&screen, chat, &name).await, Some(expected.clone()));
    }
    screen.done(Ask::Delete(chat)).await;
    assert_eq!(picture(&screen, chat, &name).await, None);
    assert_eq!(picture(&screen, copy, &name).await, Some(expected.clone()));
  });
}

#[test]
fn runner_remembers_no_secret_in_a_draft_for_a_command() {
  const VALUE: &str = "made-up/Value.4711";
  let folder = tempfile::tempdir().unwrap();
  let keys = Arc::new(MemoryKeys::default());
  let means = means_with(Arc::new(Seats(Desk::new())), keys.clone());
  near_in(folder.path(), means, async |near| {
    let Set { one, project, .. } = set(near).await;
    let secret = NewSecret {
      name: "HERE".into(),
      value: Typed::new(VALUE),
      purpose: String::new(),
      project: Some(project.clone()),
    };
    one.change(Change::AddSecret(secret)).await;
    let remembers = async |text: &str, words: &[&str], is: &str| {
      let value = |text: &str| json!({"unsent": {"5": text}, "folded": [project]});
      let behind = |text_at: &str, words: Range<usize>| BehindCommand {
        text: text_at.into(),
        project: project.clone(),
        words,
      };
      let mut behind_commands: Vec<_> = words
        .iter()
        .map(|words| {
          let at = text.find(words).unwrap();
          behind("/unsent/5", at..at + words.len())
        })
        .collect();
      // Of a draft that was left out, or wrong.
      behind_commands.extend([behind("/unsent_new", 0..4), behind("/unsent/5", 1..9000)]);
      let remember = Ask::Remember {
        value: value(text),
        behind_commands,
      };
      one.done(remember).await;
      let expected = Reply::Remembered(Some(value(is)));
      assert_eq!(one.ask(Ask::Remembered).await, Ok(expected), "{text}");
    };
    let to_an_agent = format!("/plan Take {VALUE}");
    keys.lock(true);
    remembers("/deploy it now", &[" it now"], "/deploy [hidden]").await;
    remembers(&to_an_agent, &[], &to_an_agent).await;
    keys.lock(false);
    remembers("/deploy it now", &[" it now"], "/deploy it now").await;
    remembers(&to_an_agent, &[], &to_an_agent).await;
    let begun = format!(" {}", &VALUE[..14]);
    remembers(&format!("/deploy{begun}"), &[&begun], "/deploy [hidden]").await;
    let (first, last) = (format!(" {VALUE} now"), format!(" to {VALUE}"));
    let both = format!("/deploy{first}\n\nKeep {VALUE}\n\n/send{last}");
    let is = format!("/deploy [hidden] now\n\nKeep {VALUE}\n\n/send to [hidden]");
    remembers(&both, &[&first, &last], &is).await;
  });
}
