#![allow(clippy::unwrap_used)]

use simpleharness_sealed::keys::{Keys, PUBLIC, Public};
use simpleharness_sealed::session::{Opening, Session};
use simpleharness_sealed::{Refused, code, notice};

const ID: [u8; 16] = [7; 16];

fn with_codes(new: &str, there: &str) -> Result<(code::Key, code::Key), Refused> {
  let (asks, first) = code::Asks::new(new, ID)?;
  let (there, second, their_tag) = code::answers(there, ID, &first)?;
  let (new, our_tag) = asks.hears(&second)?;
  Ok((new.accepts(&their_tag)?, there.accepts(&our_tag)?))
}

fn both(mut a: Opening, mut b: Opening) -> Result<(Session, Session), Refused> {
  let mut a_says = true;
  while !(a.is_done() && b.is_done()) {
    let (says, hears) = if a_says { (&mut a, &mut b) } else { (&mut b, &mut a) };
    let message = says.says()?;
    println!("message of the handshake: {} bytes", message.len());
    hears.hears(&message)?;
    a_says = !a_says;
  }
  Ok((a.done()?, b.done()?))
}

fn sessions() -> (Session, Session) {
  let (a, b) = (Keys::new().unwrap(), Keys::new().unwrap());
  let (a_opens, b_opens) = (
    Opening::again(&a, &b.public(), true).unwrap(),
    Opening::again(&b, &a.public(), false).unwrap(),
  );
  both(a_opens, b_opens).unwrap()
}

fn one(session: &mut Session, text: &[u8]) -> Vec<u8> {
  let mut sealed = session.seal(text).unwrap();
  assert_eq!(sealed.len(), 1);
  sealed.remove(0)
}

#[test]
fn a_code_leads_to_lasting_keys_and_these_to_new_sessions() {
  let (phone, computer) = (Keys::new().unwrap(), Keys::new().unwrap());
  let (key, same) = with_codes("418206", "418206").unwrap();
  assert_eq!(key, same);

  let mut a = Opening::first(&phone, &key, true).unwrap();
  let mut b = Opening::first(&computer, &same, false).unwrap();
  b.hears(&a.says().unwrap()).unwrap();
  a.hears(&b.says().unwrap()).unwrap();
  b.hears(&a.says().unwrap()).unwrap();
  a.hears(&b.says().unwrap()).unwrap();
  assert_eq!(a.other().unwrap(), computer.public());
  assert_eq!(b.other().unwrap(), phone.public());
  let (mut a, mut b) = (a.done().unwrap(), b.done().unwrap());
  assert_eq!(a.open(&one(&mut b, b"welcome")).unwrap().unwrap(), b"welcome");

  let kept = Keys::from_bytes(&phone.to_bytes()).unwrap();
  assert_eq!(kept.public(), phone.public());
  let known = Public::from_bytes(&computer.public().to_bytes()).unwrap();
  let (mut a, mut b) = both(
    Opening::again(&kept, &known, true).unwrap(),
    Opening::again(&computer, &kept.public(), false).unwrap(),
  )
  .unwrap();
  assert_eq!(b.open(&one(&mut a, b"again")).unwrap().unwrap(), b"again");
}

#[test]
fn codes_look_as_they_are_meant_and_differ() {
  let (one, other) = (code::to_paste().unwrap(), code::to_paste().unwrap());
  assert_eq!((one.len(), one == other), (20, false));
  assert!(
    one
      .bytes()
      .all(|letter| letter.is_ascii_alphanumeric() && !b"lo01".contains(&letter))
  );
  let typed = code::to_type().unwrap();
  assert!(typed.len() == 6 && typed.bytes().all(|digit| digit.is_ascii_digit()));
}

#[test]
fn a_wrong_code_gives_neither_side_a_key() {
  let (asks, first) = code::Asks::new("418206", ID).unwrap();
  let (there, second, their_tag) = code::answers("418207", ID, &first).unwrap();
  let (new, our_tag) = asks.hears(&second).unwrap();
  assert_eq!(new.accepts(&their_tag).unwrap_err(), Refused::Code);
  assert_eq!(there.accepts(&our_tag).unwrap_err(), Refused::Code);
}

#[test]
fn a_code_of_another_attempt_is_refused() {
  let (_, first) = code::Asks::new("418206", [8; 16]).unwrap();
  assert!(matches!(code::answers("418206", ID, &first), Err(Refused::Code)));
}

/// What a relay does that puts itself in the middle and has no code.
#[test]
fn without_the_key_of_the_code_nobody_gets_in() {
  let (phone, relay) = (Keys::new().unwrap(), Keys::new().unwrap());
  let (key, _) = with_codes("418206", "418206").unwrap();
  let (guess, _) = with_codes("000000", "000000").unwrap();
  let mut there = Opening::first(&phone, &key, false).unwrap();
  let mut between = Opening::first(&relay, &guess, true).unwrap();
  there.hears(&between.says().unwrap()).unwrap();
  between.hears(&there.says().unwrap()).unwrap();
  assert_eq!(there.hears(&between.says().unwrap()).unwrap_err(), Refused::Message);
}

#[test]
fn a_device_with_other_keys_is_refused() {
  let (phone, computer, stranger) = (Keys::new().unwrap(), Keys::new().unwrap(), Keys::new().unwrap());
  let mut there = Opening::again(&computer, &phone.public(), false).unwrap();
  let mut strange = Opening::again(&stranger, &computer.public(), true).unwrap();
  assert_eq!(there.hears(&strange.says().unwrap()).unwrap_err(), Refused::Message);
}

/// Each half alone has to stop a stranger, or the two were not used together.
#[test]
fn half_of_the_right_keys_is_not_enough() {
  let (phone, computer, stranger) = (Keys::new().unwrap(), Keys::new().unwrap(), Keys::new().unwrap());
  let (own, strange) = (phone.to_bytes(), stranger.to_bytes());
  for half in [
    [&own[..32], &strange[32..]].concat(),
    [&strange[..32], &own[32..]].concat(),
  ] {
    let mixed = Keys::from_bytes(&half).unwrap();
    let there = Opening::again(&computer, &phone.public(), false).unwrap();
    let comes = Opening::again(&mixed, &computer.public(), true).unwrap();
    assert_eq!(both(comes, there).err(), Some(Refused::Message));
  }
}

#[test]
fn every_changed_byte_of_a_handshake_is_noticed() {
  let (phone, computer) = (Keys::new().unwrap(), Keys::new().unwrap());
  let mut opens = Opening::again(&phone, &computer.public(), true).unwrap();
  let first = opens.says().unwrap();
  for at in 0..first.len() {
    let mut changed = first.clone();
    changed[at] ^= 1;
    let mut there = Opening::again(&computer, &phone.public(), false).unwrap();
    assert!(there.hears(&changed).is_err(), "byte {at} of {}", first.len());
  }
  for length in [0, 1, first.len() - 1] {
    let mut there = Opening::again(&computer, &phone.public(), false).unwrap();
    assert!(there.hears(&first[..length]).is_err());
  }
}

#[test]
fn a_handshake_that_is_sent_again_opens_nothing() {
  let (phone, computer) = (Keys::new().unwrap(), Keys::new().unwrap());
  let mut opens = Opening::again(&phone, &computer.public(), true).unwrap();
  let first = opens.says().unwrap();
  let mut there = Opening::again(&computer, &phone.public(), false).unwrap();
  there.hears(&first).unwrap();
  opens.hears(&there.says().unwrap()).unwrap();
  let recorded = one(&mut opens.done().unwrap(), b"stop the agent");

  let mut later = Opening::again(&computer, &phone.public(), false).unwrap();
  later.hears(&first).unwrap();
  later.says().unwrap();
  assert_eq!(later.done().unwrap().open(&recorded).unwrap_err(), Refused::Message);
}

#[test]
fn changed_repeated_left_out_and_swapped_messages_end_a_session() {
  type Does = fn(Vec<Vec<u8>>) -> Vec<Vec<u8>>;
  let does: [(&str, Does, usize); 5] = [
    (
      "changed",
      |mut all| {
        all[1][20] ^= 1;
        all
      },
      1,
    ),
    (
      "cut",
      |mut all| {
        all[1].pop();
        all
      },
      1,
    ),
    (
      "repeated",
      |mut all| {
        all[1] = all[0].clone();
        all
      },
      1,
    ),
    (
      "left out",
      |mut all| {
        all.remove(1);
        all
      },
      1,
    ),
    (
      "swapped",
      |mut all| {
        all.swap(0, 1);
        all
      },
      0,
    ),
  ];
  for (what, does, good) in does {
    let (mut a, mut b) = sessions();
    let all = does(
      (0..3)
        .map(|n| one(&mut a, format!("message number {n}").as_bytes()))
        .collect(),
    );
    for (at, message) in all.iter().enumerate() {
      assert_eq!(b.open(message).is_ok(), at < good, "{what}, {at}");
    }
  }
}

#[test]
fn a_message_does_not_go_back_to_who_sent_it() {
  let (mut a, _b) = sessions();
  let sealed = one(&mut a, b"hello");
  assert!(a.open(&sealed).is_err());
}

#[test]
fn a_long_text_arrives_whole_and_a_too_long_one_does_not_leave() {
  let (mut a, mut b) = sessions();
  for length in [0, 1, 65_518, 65_519, 1_000_000] {
    let text: Vec<u8> = (0..length).map(|n| n as u8).collect();
    let mut got = None;
    for piece in a.seal(&text).unwrap() {
      assert!(got.is_none());
      got = b.open(&piece).unwrap();
    }
    assert!(got.unwrap() == text, "{length}");
  }
  assert_eq!(a.seal(&vec![0; 9 * 1024 * 1024]).unwrap_err(), Refused::TooLong);
}

#[test]
fn a_key_that_fips_203_forbids_is_refused() {
  let mut bytes = Keys::new().unwrap().public().to_bytes();
  assert_eq!(bytes.len(), PUBLIC);
  bytes[32] = 0xff;
  bytes[33] |= 0x0f;
  assert_eq!(Public::from_bytes(&bytes).unwrap_err(), Refused::Key);
  assert_eq!(Public::from_bytes(&bytes[1..]).unwrap_err(), Refused::Key);
}

#[test]
fn rubbish_never_panics() {
  let (phone, computer) = (Keys::new().unwrap(), Keys::new().unwrap());
  for length in [0, 1, 15, 16, 17, 1_000, 2_400, 5_000, 65_535, 65_536, 100_000] {
    let rubbish = vec![0xa5; length];
    let mut there = Opening::again(&computer, &phone.public(), false).unwrap();
    assert!(there.hears(&rubbish).is_err());
    let (mut a, _) = sessions();
    assert!(a.open(&rubbish).is_err());
    assert!(code::answers("418206", ID, &rubbish).is_err());
    assert!(notice::open(&[1; 32], &rubbish).is_err());
  }
}

#[test]
fn a_notice_opens_only_with_its_key_and_unchanged() {
  let (key, other) = (notice::key(), notice::key());
  let mut sealed = notice::seal(&key, b"Codex needs you").unwrap();
  assert_eq!(notice::open(&key, &sealed).unwrap(), b"Codex needs you");
  assert!(notice::open(&other, &sealed).is_err());
  *sealed.last_mut().unwrap() ^= 1;
  assert!(notice::open(&key, &sealed).is_err());
}
