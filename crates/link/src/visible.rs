use std::borrow::Cow;
use std::fmt::Write;

/// Behind a black flag: England, Scotland, Wales. There are no others that a font knows.
const FLAGS: [&str; 3] = [
  "\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
  "\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
  "\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
];

/// Whatever a person is to decide about goes through this: a hidden character can make `txt.exe` out of `exe.txt`.
/// One that has its place in a language or in an emoji stays where it has it.
pub fn written_out(text: &str) -> Cow<'_, str> {
  let mut shown = String::new();
  let mut taken = 0;
  for (at, char, hides) in looked_at(text) {
    if hides {
      shown.push_str(&text[taken..at]);
      let _ = write!(shown, "\\u{{{:X}}}", u32::from(char));
      taken = at + char.len_utf8();
    }
  }
  if taken == 0 {
    return Cow::Borrowed(text);
  }
  shown.push_str(&text[taken..]);
  Cow::Owned(shown)
}

/// For what has to stay another one than all others, such as a path: what looks like a written out character already is told
/// from one.
pub fn name_written_out(name: &str) -> String {
  written_out(&name.replace(r"\u{", r"\u{5C}u{")).into_owned()
}

/// The name before [`name_written_out`]. Only of that one it can be told where a folder ends, for a backslash also begins what
/// is written out.
pub fn name_read_back(shown: &str) -> String {
  let mut parts = shown.split(r"\u{");
  let mut name = parts.next().unwrap_or_default().to_owned();
  for part in parts {
    let read = part.split_once('}').and_then(|(code, rest)| {
      let code = u32::from_str_radix(code, 16).ok()?;
      Some((char::from_u32(code)?, rest))
    });
    match read {
      Some((char, rest)) => {
        name.push(char);
        name.push_str(rest);
      }
      None => {
        name.push_str(r"\u{");
        name.push_str(part);
      }
    }
  }
  name
}

/// Whoever cuts the text after this has to look at it again: at the end can now stand what joined two characters.
pub fn seen(text: &str) -> impl Iterator<Item = char> {
  looked_at(text).filter_map(|(_, char, hides)| (!hides).then_some(char))
}

fn looked_at(text: &str) -> impl Iterator<Item = (usize, char, bool)> {
  let mut fine = 0;
  text.char_indices().map(move |(at, char)| {
    let next = at + char.len_utf8();
    if char == '\u{1f3f4}' {
      let flag = FLAGS.iter().find(|flag| text[next..].starts_with(**flag));
      fine = next + flag.map_or(0, |flag| flag.len());
    }
    let hides = at >= fine && hides(char) && !belongs(&text[..at], char, &text[next..]);
    (at, char, hides)
  })
}

fn hides(char: char) -> bool {
  match char {
    '\n' | '\t' => false,
    _ if char.is_control() => true,
    // Spaces that are not the one of the keyboard, and what looks like one.
    '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{2800}' => true,
    // The ends of a line and of a paragraph, which most programs show as nothing.
    '\u{2028}' | '\u{2029}' => true,
    // What turns the direction.
    '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => true,
    // No width, or only a meaning.
    '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200d}' | '\u{2060}'..='\u{2065}' | '\u{206a}'..='\u{206f}' => true,
    '\u{180b}'..='\u{180f}' | '\u{17b4}' | '\u{17b5}' | '\u{feff}' | '\u{fff0}'..='\u{fffc}' => true,
    '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d159}' | '\u{1d173}'..='\u{1d17a}' => true,
    // Another look for the character before it.
    '\u{fe00}'..='\u{fe0f}' => true,
    // Letters of Korean without a form.
    '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' => true,
    // A second alphabet that nobody sees, and more looks.
    '\u{e0000}'..='\u{e0fff}' => true,
    _ => false,
  }
}

fn belongs(before: &str, char: char, after: &str) -> bool {
  let (Some(one), other) = (before.chars().next_back(), after.chars().next()) else {
    return false;
  };
  match char {
    '\r' => other == Some('\n'),
    // The space of Japanese and Chinese, but only one alone: with many, the rest is out of sight.
    '\u{3000}' => other.is_some_and(|other| {
      let is_seen = |char: char| !char.is_whitespace() && !hides(char);
      is_seen(one) && is_seen(other) && (is_wide(one) || is_wide(other))
    }),
    // It says whether the one before it is an emoji or a letter. A digit becomes one with a frame around it.
    '\u{fe0e}' | '\u{fe0f}' if is_emoji(one) => true,
    '\u{fe0f}' if one.is_ascii_digit() || matches!(one, '#' | '*') => other == Some('\u{20e3}'),
    // In names of people and places the same letter is written in more than one way.
    '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' => is_ideograph(one),
    '\u{200c}' | '\u{200d}' if other.is_some_and(|other| is_joined(one) && is_joined(other)) => true,
    // Several emoji that are one: a family, a rainbow flag.
    '\u{200d}' => {
      let one = before.strip_suffix('\u{fe0f}').unwrap_or(before).chars().next_back();
      one.is_some_and(is_emoji) && other.is_some_and(is_emoji)
    }
    _ => false,
  }
}

fn is_emoji(char: char) -> bool {
  matches!(char,
    '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}' | '\u{2190}'..='\u{21ff}'
    | '\u{2300}'..='\u{23ff}' | '\u{24c2}' | '\u{25a0}'..='\u{27bf}' | '\u{2900}'..='\u{297f}'
    | '\u{2b00}'..='\u{2bff}' | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}' | '\u{1f000}'..='\u{1faff}')
}

/// Arabic, Syriac and the scripts of India: between two of their letters it is written whether they are joined.
fn is_joined(char: char) -> bool {
  matches!(char, '\u{620}'..='\u{8ff}' | '\u{900}'..='\u{dff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

fn is_ideograph(char: char) -> bool {
  matches!(char,
    '\u{3005}'..='\u{3007}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
    | '\u{20000}'..='\u{3fffd}')
}

/// Chinese, Japanese and Korean.
fn is_wide(char: char) -> bool {
  let is_wide = matches!(char,
    '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{a4cf}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}'
    | '\u{fe30}'..='\u{fe4f}' | '\u{ff01}'..='\u{ffe6}' | '\u{1b000}'..='\u{1b2ff}');
  is_wide || is_ideograph(char)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn visible_is_what_deceives() {
    for (text, shown) in [
      ("invoice\u{202e}txt.exe", r"invoice\u{202E}txt.exe"),
      ("a\u{2066}b\u{2069}", r"a\u{2066}b\u{2069}"),
      ("\u{200e}a\u{200f}\u{61c}", r"\u{200E}a\u{200F}\u{61C}"),
      ("rm\u{200b} -rf", r"rm\u{200B} -rf"),
      ("a\u{ad}b\u{2060}c\u{feff}", r"a\u{AD}b\u{2060}c\u{FEFF}"),
      ("a\u{a0}b\u{2003}c\u{202f}d", r"a\u{A0}b\u{2003}c\u{202F}d"),
      ("a\u{3164}b\u{2800}\u{ffa0}", r"a\u{3164}b\u{2800}\u{FFA0}"),
      ("a\u{fe0f}\u{fe00}", r"a\u{FE0F}\u{FE00}"),
      ("1\u{fe0f}", r"1\u{FE0F}"),
      (
        "a\u{1b}[2Kb\u{7}\u{0}\u{7f}\u{9b}",
        r"a\u{1B}[2Kb\u{7}\u{0}\u{7F}\u{9B}",
      ),
      ("safe\rrm", r"safe\u{D}rm"),
      ("a\u{2028}b\u{2029}\u{85}", r"a\u{2028}b\u{2029}\u{85}"),
      // Letters that nobody sees, alone and behind a flag that no font knows.
      ("ok\u{e0072}\u{e006d}", r"ok\u{E0072}\u{E006D}"),
      (
        "\u{1f3f4}\u{e0072}\u{e006d}\u{e007f}",
        "\u{1f3f4}\\u{E0072}\\u{E006D}\\u{E007F}",
      ),
      ("a\u{200d}b\u{200c}", r"a\u{200D}b\u{200C}"),
      ("\u{645}\u{200c}\u{200c}\u{62e}", "\u{645}\\u{200C}\\u{200C}\u{62e}"),
      ("rm\u{3000}-rf", r"rm\u{3000}-rf"),
      ("\u{66f8}\u{3000}\u{3000}\u{985e}", "\u{66f8}\\u{3000}\\u{3000}\u{985e}"),
      ("\u{66f8}\u{3000}", "\u{66f8}\\u{3000}"),
      ("\u{66f8}\u{3000}\n", "\u{66f8}\\u{3000}\n"),
      ("\u{845b}\u{e0100}\u{e0101}", "\u{845b}\u{e0100}\\u{E0101}"),
      ("\u{2764}\u{200d}a", "\u{2764}\\u{200D}a"),
    ] {
      assert_eq!(written_out(text), shown);
      let mut rest = shown.split(r"\u{");
      let first = rest.next().unwrap().to_owned();
      let left = rest.fold(first, |left, part| left + part.split_once('}').unwrap().1);
      assert_eq!(seen(text).collect::<String>(), left);
    }
  }

  #[test]
  fn visible_names_of_all_the_world_stay_as_they_are() {
    for name in [
      "",
      r"C:\Users\me\a b (1).txt",
      "echo 'a'\r\n\tdir\n",
      // In one part and in two, as a Mac writes them.
      "\u{fc}ber.txt",
      "u\u{308}ber cafe\u{301} Vie\u{302}\u{323}t.txt",
      // Japanese, with its own space, also beside a letter of ours.
      "\u{65b0}\u{3057}\u{3044}\u{3000}\u{30d5}\u{30a9}\u{30eb}\u{30c0}.txt",
      "\u{7b2c}1\u{7ae0}\u{3000}Intro.md",
      "\u{845b}\u{e0100}\u{57ce}.txt",
      "\u{d55c}\u{ad6d}\u{c5b4} \u{1112}\u{1161}\u{11ab}.txt",
      // Persian and Hindi, with what parts or joins their letters.
      "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}.txt",
      "\u{915}\u{94d}\u{200d}\u{937}.txt",
      "\u{5e9}\u{5dc}\u{5d5}\u{5dd}.txt",
      // A heart, a family, a rainbow flag, a hand with a colour, a key of a telephone, two flags.
      "\u{2764}\u{fe0f}",
      "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
      "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308} \u{1f44d}\u{1f3fd} 1\u{fe0f}\u{20e3}.png",
      "\u{1f1fa}\u{1f1e6} \u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    ] {
      let shown = written_out(name);
      assert!(matches!(shown, Cow::Borrowed(_)), "{shown}");
      assert_eq!(shown, name);
      assert!(seen(name).eq(name.chars()), "{name}");
    }
  }

  #[test]
  fn visible_names_stay_apart_and_can_be_read_back() {
    let names = [
      "src/csv\u{202e}sr.rs",
      "E:\\shared\\a\u{200b}.rs",
      r"E:\shared\a\u{200B}.rs",
      r"E:\shared\a\u{5C}u{200B}.rs",
      "E:\\shared\\\u{200b}\\\u{202e}\\u{5C}",
      r"\\server\u{\u{}\u{110000}\u",
      "\u{65b0}\u{3057}\u{3044}\u{3000}\u{30d5}.txt",
      "",
    ];
    let shown = names.map(name_written_out);
    for (at, (name, own)) in names.iter().zip(&shown).enumerate() {
      assert_eq!(name_read_back(own), *name);
      assert_eq!(written_out(own), *own, "nothing hides in it");
      assert!(!shown[..at].contains(own), "{own}");
    }
    assert_eq!(shown[1], r"E:\shared\a\u{200B}.rs");
    assert_eq!(shown[2], r"E:\shared\a\u{5C}u{200B}.rs");
    assert_eq!(name_read_back(r"C:\users\u{me}\u{"), r"C:\users\u{me}\u{");
  }

  #[test]
  fn visible_text_is_written_out_once() {
    let once = written_out("a\u{202e}\u{66f8}\u{3000}b\u{0}").into_owned();
    assert_eq!(written_out(&once), once);
  }
}
