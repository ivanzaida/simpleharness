//! JSON has an emoji as two halves, `\ud83d\udea2`, and whoever counts letters in UTF-16, as JavaScript does, can cut
//! between them. With one half alone serde reads nothing of the whole line.

use std::fmt;

use serde::de::{DeserializeOwned, Error, Visitor};
use serde::{Deserialize, Deserializer};

const ESCAPED: usize = 6;
const REPLACEMENT: &str = "\\ufffd";

pub fn read<T: DeserializeOwned>(json: impl AsRef<[u8]>) -> serde_json::Result<T> {
  let json = json.as_ref();
  serde_json::from_slice(json).or_else(|error| match str::from_utf8(json).ok().and_then(mended) {
    Some(mended) => serde_json::from_str(&mended).map_err(|_| error),
    None => Err(error),
  })
}

/// `None` if there is nothing to mend.
pub fn mended(json: &str) -> Option<String> {
  let (mut mended, mut copied, mut at) = (String::new(), 0, 0);
  while let Some(found) = json[at..].find('\\') {
    at += found;
    at += match unit(&json[at..]) {
      Some(0xD800..0xDC00) if matches!(unit(&json[at + ESCAPED..]), Some(0xDC00..0xE000)) => 2 * ESCAPED,
      Some(0xD800..0xE000) => {
        mended.push_str(&json[copied..at]);
        mended.push_str(REPLACEMENT);
        copied = at + ESCAPED;
        ESCAPED
      }
      // With the letter behind it, which can be a `\` as well.
      _ => 1 + json[at + 1..].chars().next().map_or(0, char::len_utf8),
    };
  }
  (copied > 0).then(|| mended + &json[copied..])
}

fn unit(text: &str) -> Option<u16> {
  let digits = text.strip_prefix("\\u")?.get(..4)?;
  let is_hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
  is_hex.then(|| u16::from_str_radix(digits, 16).ok()).flatten()
}

#[derive(Debug, Default)]
pub struct Piece(Vec<u16>);

impl Piece {
  /// `half` is what the piece before gave as its half, and what this one gives is for the next one.
  pub fn after(self, half: Option<u16>) -> (String, Option<u16>) {
    let mut units: Vec<_> = half.into_iter().chain(self.0).collect();
    let half = units.pop_if(|last| matches!(last, 0xD800..0xDC00));
    (String::from_utf16_lossy(&units), half)
  }
}

impl<'de> Deserialize<'de> for Piece {
  fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
    struct Text;

    impl Visitor<'_> for Text {
      type Value = Piece;

      fn expecting(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str("a string")
      }

      /// serde_json gives half an emoji only as bytes: the three that it would have if it were a letter (WTF-8).
      fn visit_bytes<E: Error>(self, mut bytes: &[u8]) -> Result<Piece, E> {
        let mut units = Vec::new();
        loop {
          let whole = bytes.utf8_chunks().next().map_or("", |chunk| chunk.valid());
          units.extend(whole.encode_utf16());
          bytes = match bytes[whole.len()..] {
            [] => return Ok(Piece(units)),
            [0xED, high @ 0xA0..=0xBF, low @ 0x80..=0xBF, ref rest @ ..] => {
              units.push(0xD000 | u16::from(high & 0x3F) << 6 | u16::from(low & 0x3F));
              rest
            }
            _ => return Err(E::custom("a string that is not UTF-8")),
          };
        }
      }
    }

    from.deserialize_bytes(Text)
  }
}

#[cfg(test)]
mod tests {
  use serde_json::{Value, json};

  use super::*;

  #[test]
  fn agent_reads_half_an_emoji_as_a_letter_that_is_missing() {
    for (json, text) in [
      (r#""a \ud83d b""#, "a \u{fffd} b"),
      (r#""a \uDEA2""#, "a \u{fffd}"),
      (r#""\ud83d""#, "\u{fffd}"),
      (r#""\udea2\ud83d""#, "\u{fffd}\u{fffd}"),
      (r#""\ud83d\ud83d\udea2""#, "\u{fffd}\u{1f6a2}"),
      (r#""\ud83d\n""#, "\u{fffd}\n"),
      (r#""\ud83dü\u00fc""#, "\u{fffd}üü"),
      (r#""\\ud83d \ud83d""#, "\\ud83d \u{fffd}"),
      (r#""\\\ud83d""#, "\\\u{fffd}"),
    ] {
      assert_eq!(read::<String>(json).unwrap(), text, "{json}");
      let deep = format!(r#"{{"type":"x","message":{{"content":[{json}]}}}}"#);
      let expected = json!({"type": "x", "message": {"content": [text]}});
      assert_eq!(read::<Value>(&deep).unwrap(), expected);
    }
    for whole in [r#""\ud83d\udea2 \\ud83d""#, r#""🚢""#, "{}", ""] {
      assert_eq!(mended(whole), None, "{whole}");
    }
  }

  #[test]
  fn agent_does_not_read_what_is_wrong_for_another_reason() {
    for json in [
      "",
      "not JSON",
      r#"{"text":"a"#,
      r#"{"text":"\ud83d"#,
      r#""\ud83"#,
      r#""\ud8zz""#,
      r#""\x \ud83d""#,
      "\\",
      "\\ü",
    ] {
      let as_it_is = serde_json::from_str::<Value>(json).unwrap_err();
      let error = read::<Value>(json).unwrap_err();
      assert_eq!(error.to_string(), as_it_is.to_string(), "{json}");
    }
    assert!(serde_json::from_slice::<Piece>(b"\"a \xff b\"").is_err());
    assert!(serde_json::from_str::<Piece>("[104, 105]").is_err());
  }

  #[test]
  fn agent_puts_an_emoji_together_that_was_cut_in_a_stream() {
    let joined = |pieces: &[&str]| {
      let (mut whole, mut half) = (String::new(), None);
      for piece in pieces {
        let piece: Piece = serde_json::from_str(&format!("\"{piece}\"")).unwrap();
        let (text, next) = piece.after(half);
        whole += &text;
        half = next;
      }
      (whole, half.is_some())
    };
    let ship = |text: &str| (text.to_owned(), false);
    assert_eq!(joined(&["A \\ud83d", "\\udea2 comes"]), ship("A \u{1f6a2} comes"));
    assert_eq!(joined(&["A \\ud83d", "", "\\udea2"]), ship("A \u{1f6a2}"));
    assert_eq!(joined(&["\\ud83d\\udea2", "🚢 ü"]), ship("\u{1f6a2}\u{1f6a2} ü"));
    assert_eq!(joined(&["A \\ud83d", "b"]), ship("A \u{fffd}b"));
    assert_eq!(
      joined(&["A \\ud83d x \\udea2", "\\udea2"]),
      ship("A \u{fffd} x \u{fffd}\u{fffd}")
    );
    assert_eq!(joined(&["A \\ud83d", "\\ud83d"]), ("A \u{fffd}".into(), true));
  }
}
