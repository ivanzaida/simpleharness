use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use simpleharness_link::approval::FarReaching;
use simpleharness_link::tools::{Became, OfProgram, Refusal as ProgramRefusal};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{
  CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

use super::*;

fn of_programs(chatting: &Chatting) -> Vec<(String, Became)> {
  let programs = chatting.since().into_iter().filter_map(|what| match what {
    What::Program(OfProgram { name, became, .. }) => Some((name, became)),
    _ => None,
  });
  programs.collect()
}

#[tokio::test]
async fn practice_uses_programs_that_are_only_made_up() {
  let practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Write)).await;
  assert_eq!(chatting.say_and_allow("computer").await, []);
  assert!(chatting.text().contains("Switch it on under General"));

  chatting.screen.change(Change::Programs(true)).await;
  let needs = chatting.say_and_allow("computer").await;
  let [
    Need::App {
      name,
      maker,
      far_reaching: None,
      ..
    },
    Need::MouseAndKeyboard { .. },
  ] = &needs[..]
  else {
    panic!("{needs:?}")
  };
  assert_eq!(
    (&**name, maker.as_deref()),
    ("Parcel List", Some("North Harbours Software"))
  );
  let parcels = ("Parcel List".to_owned(), Became::Used);
  assert_eq!(of_programs(&chatting), [parcels.clone(), parcels]);
  let calls = chatting.calls();
  let [(_, looked), (_, marked)] = &calls[..] else {
    panic!("{calls:?}")
  };
  assert!(looked.text.contains("4714 open"), "{}", looked.text);
  assert!(!marked.failed && marked.text.contains("4714 paid"), "{}", marked.text);
  let pictures = chatting.open().entries.iter().flat_map(|entry| &entry.pictures);
  let mut pictures: Vec<_> = pictures.map(|picture| picture.name.clone()).collect();
  pictures.dedup();
  for name in &pictures {
    let chat = chatting.chat;
    let picture = chatting
      .screen
      .ask(Ask::Picture {
        chat,
        name: name.clone(),
      })
      .await;
    let Ok(Reply::Picture(Some(Image { bytes, .. }))) = picture else {
      panic!("{picture:?}")
    };
    assert!(bytes.starts_with(b"\x89PNG"));
  }
  assert!(pictures.len() > 1, "before it is paid and after");
  let shown = fs::read_to_string(practice.own("on-screen.txt")).unwrap();
  assert!(shown.contains("Parcel List"), "{shown}");

  let needs = chatting.say_and_allow("programs").await;
  let kinds: Vec<_> = needs
    .iter()
    .map(|need| match need {
      Need::App {
        name,
        maker,
        far_reaching,
        ..
      } => (&**name, maker.is_some(), *far_reaching),
      other => panic!("{other:?}"),
    })
    .collect();
  assert_eq!(
    kinds,
    [
      ("Explorer", true, Some(FarReaching::Explorer)),
      ("Parcel Label Printer", false, None)
    ]
  );
  let last = of_programs(&chatting).pop();
  assert_eq!(
    last,
    Some(("Command Prompt".into(), Became::EndedBy(ProgramRefusal::Rule)))
  );
}

/// Of those that this one has started and that still run.
fn started_by(process: u32) -> Vec<OwnedHandle> {
  let mut entry = PROCESSENTRY32W {
    dwSize: size_of::<PROCESSENTRY32W>() as u32,
    ..Default::default()
  };
  let mut started = Vec::new();
  // SAFETY: `entry` says how large it is, and each handle is closed once.
  unsafe {
    let all = OwnedHandle::from_raw_handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap().0);
    let list = HANDLE(all.as_raw_handle());
    let mut next = Process32FirstW(list, &mut entry);
    while next.is_ok() {
      if entry.th32ParentProcessID == process
        && let Ok(own) = OpenProcess(PROCESS_SYNCHRONIZE, false, entry.th32ProcessID)
      {
        started.push(OwnedHandle::from_raw_handle(own.0));
      }
      next = Process32NextW(list, &mut entry);
    }
  }
  started
}

#[tokio::test]
async fn practice_leaves_neither_hands_nor_a_screen_when_it_is_killed() {
  let mut practice = Practice::new().await;
  let mut chatting = practice.chat(Some(Mode::Autopilot)).await;
  chatting.screen.change(Change::Programs(true)).await;
  chatting.say("computer").await;
  let chat = chatting.chat;
  let uses = |screen: &Screen| {
    let entries = &screen.open[&chat].entries;
    entries.iter().any(|entry| matches!(entry.what, What::Program(_)))
  };
  chatting.screen.until(uses).await;
  let started = started_by(practice.runner.as_ref().unwrap().id());
  assert!(started.len() >= 2, "{}", started.len());
  practice.kill();
  for program in started {
    // SAFETY: the handle is open until the end of this.
    let ended = unsafe { WaitForSingleObject(HANDLE(program.as_raw_handle()), 10_000) };
    assert_eq!(ended, WAIT_OBJECT_0);
  }
}
