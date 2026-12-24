use std::thread;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hands {
  Mouse,
  Keys,
}

/// At the same time, for both wait for their runner more than they do.
pub fn with_both_hands(does: fn(Hands)) {
  let both = [Hands::Mouse, Hands::Keys].map(|hands| {
    let own = thread::Builder::new().name(format!("{hands:?}"));
    (hands, own.spawn(move || does(hands)).unwrap())
  });
  let failed = both.map(|(hands, own)| own.join().is_err().then_some(hands));
  assert_eq!(failed, [None; 2]);
}
