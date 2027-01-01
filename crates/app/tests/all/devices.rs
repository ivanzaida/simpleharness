use std::slice::from_ref;
use std::time::Duration;

use simpleharness::devices::Another;
use simpleharness::place::{Page, Place};
use simpleharness_link::devices::{Ask, Device, Line, Source, Stands};
use simpleharness_link::messages;
use simpleharness_link::storage::{self, Storage};
use simpleharness_link::told;
use simpleharness_link::update::Update;

use crate::support::keeper::{FOR_PHONE, HERE, LAPTOP, LINE, MINI, RELAY, connected, device};
use crate::support::scene::CSV;
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

fn devices(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::Devices));
  screen.settle();
  screen
}

fn joined(stage: &Stage) -> Screen<'_> {
  stage.keeper.change(|stands| *stands = connected());
  let mut screen = devices(stage);
  screen.awaits_id("disconnect-relay");
  screen
}

fn has_no_dialog(screen: &Screen) -> bool {
  screen.desk.dialogs.all().get_untracked().is_empty()
}

#[test]
fn devices_connect_this_computer_with_one_line() {
  let stage = Stage::drawn();
  let mut screen = devices(&stage);
  screen.awaits("Not connected to a relay");
  screen.settle();
  screen.picture("devices-none");
  screen.click("connect-relay");
  screen.awaits_id("relay-line");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("relay-line"));
  assert_eq!(screen.value("computer-name"), HERE);
  screen.write(&format!("  {LINE}\t"));
  screen.key("Enter");
  screen.awaits("Say where this line is from.");
  assert_eq!(stage.keeper.asked(), []);
  screen.settle();
  screen.click("from-computer");
  screen.until_gone("relay-refused");
  screen.settle();
  screen.click("relay-line");

  let why = told!("device.not_reached", relay = RELAY);
  stage.keeper.refuses(why);
  screen.key("Enter");
  screen.awaits("relay.kim.dev doesn’t answer.");
  screen.settle();
  assert_eq!(screen.text("relay-connect"), "Try again");
  screen.picture("devices-not-reached");
  let asked = Ask::Connect {
    line: LINE.into(),
    name: HERE.into(),
    from: Source::Computer,
  };
  assert_eq!(stage.keeper.asked(), from_ref(&asked));

  stage.keeper.refuses(None);
  screen.click("relay-connect");
  screen.awaits_id("disconnect-relay");
  screen.settle();
  assert_eq!(stage.keeper.asked(), [asked]);
  assert!(has_no_dialog(&screen) && screen.shows("Connected"));
}

#[test]
fn devices_say_below_the_fields_what_is_no_fault_of_the_line() {
  let stage = Stage::drawn();
  let mut screen = devices(&stage);
  screen.awaits_id("connect-relay");
  screen.click("connect-relay");
  screen.awaits_id("relay-line");
  screen.settle();
  screen.click("from-log");
  screen.settle();
  stage.keeper.refuses(told!("device.not_kept", why = "the disk is full"));
  screen.click("relay-connect");
  screen.awaits_id("relay-refused");
  assert!(screen.text("relay-refused").contains("the disk is full"));
  screen.settle();
  screen.click("relay-line");
  screen.write("a");
  screen.until_gone("relay-refused");
}

#[test]
fn devices_show_who_is_there_and_open_another_computer() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  screen.settle();
  screen.picture("devices");
  assert!(screen.text(&format!("device-{MINI}")).contains("Online"));
  let laptop = screen.text(&format!("device-{LAPTOP}"));
  assert!(
    laptop.contains("Offline. In the list since") && laptop.contains("from Mini PC"),
    "{laptop}"
  );
  assert!(!screen.is_there(&format!("open-{LAPTOP}")));
  screen.click(&format!("open-{MINI}"));
  let mini = Another {
    id: MINI.into(),
    name: "Mini PC".into(),
  };
  assert_eq!(stage.opened_computers(), [mini]);

  stage.keeper.change(|stands| {
    stands.relay.as_mut().unwrap().line = Line::NotReached;
    stands.devices.iter_mut().for_each(|device| device.is_here = false);
  });
  screen.awaits("tries again by itself");
  screen.settle();
  assert!(screen.is_dimmed("add-device") && !screen.is_there(&format!("open-{MINI}")));
  screen.picture("devices-away");
  stage
    .keeper
    .change(|stands| stands.relay.as_mut().unwrap().line = Line::NotIn);
  screen.awaits("It doesn’t have this computer in its list any more.");
  assert!(screen.is_there("disconnect-relay"));
}

#[test]
fn devices_show_one_that_only_the_relay_knows_and_open_it_not() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  stage.keeper.change(|stands| {
    stands.devices.push(Device {
      is_known: false,
      is_phone: false,
      ..device("bb", "", true)
    });
  });
  screen.awaits("Unknown device");
  screen.settle();
  screen.picture("devices-unknown");
  assert!(!screen.is_there("open-bb"));
  screen.click(&format!("remove-{MINI}"));
  screen.awaits("These can still use each other: Laptop (since ");
  screen.settle();
  screen.click("remove-device-cancel");
  screen.settle();
  screen.click("remove-bb");
  screen.awaits("Remove Unknown device?");
}

fn phone(id: &str, name: &str) -> Device {
  Device {
    is_phone: true,
    ..device(id, name, true)
  }
}

#[test]
fn devices_show_a_phone_its_code_and_ask_for_its_name_once_it_is_there() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  screen.click("add-device");
  screen.awaits(FOR_PHONE);
  let code = screen.said("code-for-phone", "a11y_description");
  assert_eq!(code.as_deref(), Some(crate::support::keeper::FOR_PHONE));
  stage.keeper.asked();
  stage.keeper.change(|stands| stands.devices.push(phone("aa", "")));
  screen.awaits("A phone is connected");
  screen.settle();
  assert_eq!(screen.value("phone-name"), "iPhone");
  assert_eq!(screen.focus().as_deref(), Some("phone-name"));
  screen.picture("devices-phone-connected");
  stage.keeper.refuses(told!("device.not_kept", why = "the disk is full"));
  screen.click("name-phone-done");
  screen.awaits("the disk is full");
  screen.settle();
  stage.keeper.refuses(None);
  stage.keeper.asked();
  screen.click("name-phone-done");
  screen.until("the dialog is gone", |screen| has_no_dialog(screen));
  let named = Ask::Rename {
    device: "aa".into(),
    name: "iPhone".into(),
  };
  assert_eq!(stage.keeper.asked(), [named]);
}

#[test]
fn devices_name_a_phone_anew_and_open_no_window_for_it() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  stage.keeper.change(|stands| stands.devices.push(phone("aa", "iPhone")));
  screen.awaits_id("rename-aa");
  screen.settle();
  screen.picture("devices-with-phone");
  assert!(!screen.is_there("open-aa") && !screen.is_there(&format!("rename-{MINI}")));
  screen.click("rename-aa");
  screen.awaits("Rename phone");
  screen.settle();
  screen.key("Enter");
  screen.until("the dialog is gone", |screen| has_no_dialog(screen));
  assert_eq!(stage.keeper.asked(), [], "it is still called the same");
  screen.settle();
  screen.click("rename-aa");
  screen.awaits_id("phone-name");
  screen.settle();
  screen.key("End");
  screen.write(" of Kim");
  screen.key("Enter");
  screen.awaits("iPhone of Kim");
  screen.until("the dialog is gone", |screen| has_no_dialog(screen));
  let named = Ask::Rename {
    device: "aa".into(),
    name: "iPhone of Kim".into(),
  };
  assert_eq!(stage.keeper.asked(), [named]);
}

#[test]
fn devices_make_a_code_and_close_the_dialog_once_somebody_has_used_it() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  screen.click("add-device");
  screen.awaits(LINE);
  screen.settle();
  assert_eq!(stage.keeper.asked(), [Ask::Offer]);
  screen.picture("devices-add");
  screen.click("line-for-phone-copy");
  assert_eq!(screen.copied().as_deref(), Some(crate::support::keeper::FOR_PHONE));
  screen.click("add-device-done");
  screen.settle();
  assert!(has_no_dialog(&screen));
  assert_eq!(stage.keeper.asked(), [], "the code stays good");

  screen.click("add-device");
  screen.awaits(LINE);
  stage
    .keeper
    .change(|stands| stands.devices.push(device("aa", "", true)));
  screen.until("the dialog is gone", |screen| has_no_dialog(screen));
  screen.settle();
  assert!(screen.shows("New device"));
}

#[test]
fn devices_are_removed_and_the_focus_goes_to_the_next() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  screen.click(&format!("remove-{MINI}"));
  screen.awaits("Remove Mini PC?");
  screen.settle();
  screen.picture("devices-remove");
  screen.click("remove-device-cancel");
  screen.settle();
  assert_eq!(stage.keeper.asked(), []);
  screen.click(&format!("remove-{MINI}"));
  screen.awaits_id("remove-device-yes");
  screen.settle();
  screen.click("remove-device-yes");
  screen.until_gone(&format!("device-{MINI}"));
  screen.settle();
  assert_eq!(stage.keeper.asked(), [Ask::Remove(MINI.into())]);
  assert_eq!(screen.focus(), Some(format!("remove-{LAPTOP}")));
}

#[test]
fn devices_let_this_computer_be_used_or_not() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  screen.settle();
  let is_on = |screen: &mut Screen| screen.said("lets-use", "a11y_checked").as_deref() == Some("true");
  assert!(is_on(&mut screen));
  screen.click("lets-use");
  screen.until("it is off", |screen| !is_on(screen));
  assert_eq!(stage.keeper.asked(), [Ask::LetsUse(false)]);
  screen.settle();
  stage.keeper.refuses(told!("device.not_kept", why = "the disk is full"));
  screen.click("lets-use");
  screen.awaits("the disk is full");
  assert!(!is_on(&mut screen));
}

#[test]
fn devices_disconnect_this_computer_and_say_if_another_one_did() {
  let stage = Stage::drawn();
  let mut screen = joined(&stage);
  screen.click("disconnect-relay");
  screen.awaits("Disconnect this computer?");
  screen.settle();
  assert!(screen.shows(HERE));
  screen.picture("devices-disconnect");
  screen.click("disconnect-yes");
  screen.awaits("Not connected to a relay");
  screen.settle();
  assert_eq!(stage.keeper.asked(), [Ask::Disconnect]);
  assert!(has_no_dialog(&screen) && !screen.is_there("removed-from-relay"));
  stage.keeper.change(|stands| {
    *stands = Stands {
      removed_from: Some(RELAY.into()),
      ..Stands::default()
    };
  });
  screen.awaits("Another device has removed this computer from relay.kim.dev.");
}

#[test]
fn devices_say_why_they_are_not_known_and_look_again() {
  let stage = Stage::drawn();
  stage.keeper.cannot_start(told!("runner.ended_with", code = "2"));
  let mut screen = devices(&stage);
  screen.awaits_id("devices-trouble");
  assert!(screen.text("devices-trouble").contains("it ended at once with code 2"));
  stage.keeper.cannot_start(None);
  stage.keeper.change(|stands| *stands = connected());
  screen.until("it has looked again", |screen| {
    screen.wait(Duration::from_secs(1));
    screen.is_there("disconnect-relay") && !screen.is_there("devices-trouble")
  });
  stage.keeper.ends();
  screen.awaits_id("devices-trouble");
  assert!(screen.is_there("disconnect-relay"), "what was known last stays");
}

#[test]
fn devices_window_of_another_computer_says_so_and_leaves_what_is_there_to_it() {
  let stage = Stage::drawn();
  stage.is_on("Mini PC");
  stage.change(|world| {
    world.storage = Some(Storage {
      folder: r"D:\there".into(),
      size: None,
      stands: storage::Stands::AtRest,
    });
    world.update = Update {
      is_installed: true,
      ..Update::default()
    };
  });
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  assert!(screen.shows("ferry-times · Mini PC"));
  screen.picture("devices-window-of-another");
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  for id in ["settings-devices", "move-data", "look-for-update"] {
    assert!(!screen.is_there(id), "{id}");
  }
  assert!(screen.is_there("new-command") && screen.shows("Mini PC"));
  assert_eq!(screen.label("commands-folder"), "Copy path");
  let remembers = |ask: &messages::Ask| {
    let is_one = matches!(ask, messages::Ask::Remember(_) | messages::Ask::Remembered);
    is_one.then_some(())
  };
  stage.block_on(screen.desk.known.leave());
  assert_eq!(stage.asked(remembers), []);

  // The dialog of this system would show the folders of this computer.
  simpleharness::projects::add(&screen.desk, &simpleharness::errand::Errand::default());
  screen.awaits("Choose a folder on Mini PC");
}

#[test]
fn devices_window_waits_for_another_computer_that_is_away() {
  let stage = Stage::drawn();
  stage.is_on("Mini PC");
  stage.reach(Reach::Fails("The other computer is offline.".into()));
  let mut screen = Screen::on(&stage);
  screen.awaits("The other computer is offline.");
  assert!(!screen.shows("The runner"));
  stage.reach(Reach::Works);
  screen.until("it has come back by itself", |screen| {
    screen.wait(Duration::from_secs(1));
    screen.desk.known.is_there()
  });

  stage.reach(Reach::Waits);
  stage.cut();
  screen.until("it says whom it waits for", |screen| {
    screen.wait(Duration::from_secs(1));
    screen.shows("The connection to Mini PC is gone. ")
  });
  stage.reach(Reach::Older("0.0.1".into()));
  screen.until("it says the versions", |screen| {
    screen.wait(Duration::from_secs(1));
    screen.shows("Mini PC has version 0.0.1 of simpleharness")
  });
}
