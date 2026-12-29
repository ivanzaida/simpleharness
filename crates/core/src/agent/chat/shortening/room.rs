use std::iter::Sum;
use std::ops::Add;

const TOKENS_OF_A_PICTURE: u64 = 1_500;
const TOKENS_OF_THE_QUESTION: u64 = 600;
/// Below this it cannot be what the model is told of tools and project that is too much for it.
const LEAST_TAKEN: u64 = 2_000;
const FEWEST_WORDS: u64 = 100;
const MOST_WORDS: u64 = 3_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Weight {
  pub bytes: u64,
  pub pictures: u64,
}

impl Weight {
  pub fn of(texts: &[&str]) -> Self {
    Self {
      bytes: texts.iter().map(|text| text.len() as u64).sum(),
      pictures: 0,
    }
  }
}

impl Add for Weight {
  type Output = Self;

  fn add(self, other: Self) -> Self {
    Self {
      bytes: self.bytes + other.bytes,
      pictures: self.pictures + other.pictures,
    }
  }
}

impl Sum for Weight {
  fn sum<I: Iterator<Item = Self>>(weights: I) -> Self {
    weights.fold(Self::default(), Add::add)
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TokensPerByte(f64);

impl TokensPerByte {
  /// Rather too many than too few.
  pub const GUESS: Self = Self(1.0 / 3.0);
  const FEWEST: f64 = 1.0 / 16.0;
  /// What a server counts besides the bytes, such as words of its own, must not make each new byte dearer.
  const MOST: f64 = 1.0;
  const MOST_WITH_WORDS_OF_ITS_OWN: f64 = 4.0;

  /// `None` if that cannot be the count of what was sent: some servers say zero, and some leave out what they still had
  /// from the request before.
  pub fn counted(tokens: u64, weight: Weight) -> Option<Self> {
    let bytes = weight.bytes.max(1) as f64;
    let pictures = (weight.pictures * TOKENS_OF_A_PICTURE) as f64;
    let tokens = tokens as f64;
    let can_be = bytes * Self::FEWEST..=(bytes + pictures) * Self::MOST_WITH_WORDS_OF_ITS_OWN;
    let of_a_byte = ((tokens - pictures) / bytes).clamp(Self::FEWEST, Self::MOST);
    can_be.contains(&tokens).then_some(Self(of_a_byte))
  }

  pub fn tokens(self, weight: Weight) -> u64 {
    (weight.bytes as f64 * self.0).ceil() as u64 + weight.pictures * TOKENS_OF_A_PICTURE
  }

  pub fn bytes(self, tokens: u64) -> usize {
    (tokens as f64 / self.0) as usize
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
  pub window: u64,
  pub instructions_and_tools: u64,
}

impl Room {
  pub fn is_short(self, holds: u64) -> bool {
    holds > self.window - self.a_fifth()
  }

  pub fn is_nearly_gone(self, holds: u64) -> bool {
    holds > self.window - self.window / 20
  }

  pub fn is_taken(self) -> bool {
    self.instructions_and_tools >= LEAST_TAKEN && self.is_short(self.instructions_and_tools)
  }

  /// A small model needs most of its room for the instructions and the tools.
  pub fn stays(self) -> u64 {
    self.a_fifth().min(self.free() / 3)
  }

  /// The summary takes room as well, so without this it would be written anew after every step of a small model.
  pub fn is_worth_it(self, older: u64) -> bool {
    older >= (self.free() / 10).max(1)
  }

  pub fn last_said(self) -> u64 {
    self.free() / 10
  }

  pub fn told_at_once(self) -> u64 {
    (self.window - self.a_fifth()).saturating_sub(TOKENS_OF_THE_QUESTION)
  }

  pub fn words(self) -> u64 {
    (self.free() / 20).clamp(FEWEST_WORDS, MOST_WORDS)
  }

  fn a_fifth(self) -> u64 {
    self.window / 5
  }

  fn free(self) -> u64 {
    self.window.saturating_sub(self.instructions_and_tools)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn room(window: u64, instructions_and_tools: u64) -> Room {
    Room {
      window,
      instructions_and_tools,
    }
  }

  fn text(bytes: u64) -> Weight {
    Weight { bytes, pictures: 0 }
  }

  #[test]
  fn shortening_leaves_a_fifth_of_the_context_free() {
    for (window, last) in [(8_000, 6_400), (1 << 20, 838_861), (131_072, 104_858)] {
      let room = room(window, 0);
      assert!(!room.is_short(last), "{window}");
      assert!(room.is_short(last + 1), "{window}");
      assert_eq!(room.stays(), window / 5);
      let last = window - window / 20;
      assert!(!room.is_nearly_gone(last) && room.is_nearly_gone(last + 1), "{window}");
    }
    let nothing = room(0, 0);
    assert!(!nothing.is_short(0) && nothing.is_short(1));
  }

  #[test]
  fn shortening_helps_a_small_model_that_has_many_tools() {
    let small = room(8_000, 5_000);
    assert!(!small.is_taken());
    // With the summary, which has about a token and a half for each word, there is room for more than one step.
    let after = 5_000 + small.stays() + small.words() * 3 / 2;
    assert!(!small.is_short(after), "{after}");
    assert!(!small.is_worth_it(299) && small.is_worth_it(300));

    let too_small = room(8_000, 6_401);
    assert!(too_small.is_taken());
    let far_too_small = room(8_000, 20_000);
    assert!(far_too_small.is_taken());
    assert_eq!((far_too_small.stays(), far_too_small.words()), (0, FEWEST_WORDS));
    assert!(!far_too_small.is_worth_it(0));
    // The person has said too much at once. The tools are not to blame for that.
    let few_tools = room(1_500, 1_400);
    assert!(!few_tools.is_taken());
  }

  #[test]
  fn shortening_leaves_room_for_the_summary_itself() {
    for window in [4_000, 8_000, 1 << 20] {
      let room = room(window, window / 2);
      assert!(room.told_at_once() + TOKENS_OF_THE_QUESTION + window / 5 <= window);
      assert!(room.told_at_once() >= window / 2);
    }
    assert_eq!(room(500, 0).told_at_once(), 0);
  }

  #[test]
  fn shortening_learns_from_the_server_how_much_a_token_is() {
    let scale = TokensPerByte::counted(1_000, text(4_000)).unwrap();
    assert_eq!(scale.tokens(text(400)), 100);
    assert_eq!(scale.bytes(100), 400);
    // A server that counts less for a picture than we do.
    let with_picture = Weight {
      bytes: 4_000,
      pictures: 1,
    };
    assert_eq!(TokensPerByte::counted(2_500, with_picture), Some(scale));
    assert_eq!(
      TokensPerByte::counted(1_100, with_picture),
      Some(TokensPerByte(TokensPerByte::FEWEST))
    );
    assert_eq!(
      TokensPerByte::counted(16_000, text(4_000)),
      Some(TokensPerByte(TokensPerByte::MOST))
    );
    assert_eq!(scale.tokens(with_picture), 2_500);
  }

  #[test]
  fn shortening_does_not_believe_every_count() {
    for nonsense in [0, 15, 249, 16_001, u64::MAX] {
      assert_eq!(TokensPerByte::counted(nonsense, text(4_000)), None, "{nonsense}");
    }
    assert_eq!(TokensPerByte::counted(0, Weight::default()), None);
    assert_eq!(TokensPerByte::GUESS.tokens(text(10)), 4);
  }

  #[test]
  fn shortening_adds_weights() {
    let picture = Weight { bytes: 1, pictures: 1 };
    let all = [Weight::of(&["ü", "ab"]), picture, picture].into_iter().sum::<Weight>();
    assert_eq!(all, Weight { bytes: 6, pictures: 2 });
  }
}
