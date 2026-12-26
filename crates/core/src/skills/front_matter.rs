//! Not strictly YAML: like Codex it takes `: ` within a value that has no quotes, as people write it all the time.

use simpleharness_link::told;
use simpleharness_link::told::Told;

const FENCE: &str = "---";

#[derive(Default)]
pub(super) struct FrontMatter<'a>(Vec<(&'a str, Vec<&'a str>)>);

impl<'a> FrontMatter<'a> {
  /// The error goes into the log too, so it has no word of the file in it.
  pub(super) fn split(text: &'a str) -> Result<(Self, &'a str), Told> {
    let mut fields: Vec<(_, Vec<_>)> = Vec::new();
    let mut brackets = Brackets::default();
    let mut opened = 0;
    let mut end = 0;
    for (at, line) in text.split_inclusive('\n').enumerate() {
      end += line.len();
      let line = line.trim_end();
      match (at, line) {
        (0, FENCE) => continue,
        (0, _) => return Err(told!("skill.no_front_matter")),
        (_, FENCE) => {
          return match brackets.open {
            0 => Ok((Self(fields), &text[end..])),
            _ => Err(told!("skill.open_brackets", line = opened)),
          };
        }
        _ => {}
      }
      // In brackets a line begins wherever it likes.
      if brackets.open > 0
        && let Some((_, lines)) = fields.last_mut()
      {
        brackets.read(line);
        lines.push(line);
        continue;
      }
      if line.starts_with('#') {
        continue;
      }
      if line.is_empty() || line.starts_with([' ', '\t', ']', '}']) || line == "-" || line.starts_with("- ") {
        if let Some((_, lines)) = fields.last_mut() {
          let begins = line.trim_start();
          if begins.starts_with(['[', '{']) && lines.iter().all(|line| before_comment(line).trim().is_empty()) {
            brackets.read(begins);
            opened = at + 1;
          }
          lines.push(line);
        }
        continue;
      }
      let (name, value) = line
        .split_once(':')
        .filter(|(_, value)| value.is_empty() || value.starts_with([' ', '\t']))
        .ok_or_else(|| told!("skill.no_field", line = at + 1))?;
      let value = value.trim();
      if value.starts_with(['[', '{']) {
        brackets.read(value);
        opened = at + 1;
      }
      fields.push((name.trim_matches(['"', '\'', ' ']), vec![value]));
    }
    Err(told!("skill.no_end"))
  }

  /// A file for a person needs none.
  pub(super) fn split_if_there(text: &'a str) -> Result<(Self, &'a str), Told> {
    match text.lines().next().is_some_and(|line| line.trim_end() == FENCE) {
      true => Self::split(text),
      false => Ok((Self::default(), text)),
    }
  }

  pub(super) fn names(&self) -> impl Iterator<Item = &'a str> {
    self.0.iter().map(|(name, _)| *name)
  }

  /// With commas between them, in brackets, or one in each line. `None` if nothing stands there.
  pub(super) fn list(&self, name: &str) -> Result<Option<Vec<String>>, Told> {
    let Some(whole) = self.get(name)? else {
      return Ok(None);
    };
    let lines = self
      .0
      .iter()
      .find(|(given, _)| *given == name)
      .map(|(_, lines)| &lines[1..]);
    let in_lines = lines.unwrap_or_default().iter().map(|line| before_comment(line).trim());
    let in_lines: Vec<_> = in_lines.filter_map(|line| line.strip_prefix("- ")).collect();
    let items = match in_lines.is_empty() {
      true => {
        let inside = whole.strip_prefix('[').and_then(|whole| whole.strip_suffix(']'));
        between_commas(inside.unwrap_or(&whole))
      }
      false => in_lines,
    };
    let items = items
      .into_iter()
      .map(|item| item.trim().trim_matches(['"', '\'']).trim());
    let items = items.filter(|item| !item.is_empty()).map(ToOwned::to_owned);
    Ok(Some(items.collect()))
  }

  pub(super) fn get(&self, name: &str) -> Result<Option<String>, Told> {
    let Some((_, lines)) = self.0.iter().find(|(given, _)| *given == name) else {
      return Ok(None);
    };
    let value = match lines[0].chars().next() {
      Some('|' | '>') => lines[1..].join(" "),
      Some(quote @ ('"' | '\'')) => {
        unquoted(&lines.join(" "), quote).ok_or_else(|| told!("skill.open_quotes", name))?
      }
      _ => lines
        .iter()
        .map(|line| before_comment(line))
        .collect::<Vec<_>>()
        .join(" "),
    };
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(Some(value).filter(|value| !value.is_empty()))
  }
}

/// But for those in round brackets, as in `Bash(git diff:*, git log:*)`.
fn between_commas(text: &str) -> Vec<&str> {
  let mut open = 0_usize;
  let is_between = |letter: char| {
    match letter {
      '(' => open += 1,
      ')' => open = open.saturating_sub(1),
      _ => {}
    }
    letter == ',' && open == 0
  };
  text.split(is_between).collect()
}

#[derive(Default)]
struct Brackets {
  open: usize,
  quote: Option<char>,
  before: char,
}

impl Brackets {
  /// The first line has to begin with a bracket.
  fn read(&mut self, line: &str) {
    let mut rest = line.chars().peekable();
    let mut after_space = true;
    while let Some(next) = rest.next() {
      match (self.quote, next) {
        (Some('"'), '\\') => {
          rest.next();
        }
        (Some('\''), '\'') if rest.peek() == Some(&'\'') => {
          rest.next();
        }
        (Some(quote), _) if next == quote => self.quote = None,
        (Some(_), _) => {}
        (None, '#') if after_space => return,
        // In the middle of a word it is an apostrophe.
        (None, '"' | '\'') if ['[', '{', ',', ':'].contains(&self.before) => self.quote = Some(next),
        (None, '[' | '{') => self.open += 1,
        (None, ']' | '}') => {
          self.open -= 1;
          if self.open == 0 {
            return;
          }
        }
        _ => {}
      }
      after_space = next.is_whitespace();
      if !after_space {
        self.before = next;
      }
    }
  }
}

fn before_comment(line: &str) -> &str {
  if line.trim_start().starts_with('#') {
    return "";
  }
  line.split_once(" #").map_or(line, |(value, _)| value)
}

fn unquoted(text: &str, quote: char) -> Option<String> {
  let mut value = String::new();
  let mut rest = text.strip_prefix(quote)?.chars();
  while let Some(next) = rest.next() {
    match next {
      '\'' if quote == '\'' && rest.as_str().starts_with('\'') => {
        rest.next();
        value.push('\'');
      }
      _ if next == quote => return before_comment(rest.as_str()).trim().is_empty().then_some(value),
      '\\' if quote == '"' => {
        let escaped = rest.next()?;
        let digits = match escaped {
          'x' => 2,
          'u' => 4,
          'U' => 8,
          'n' | 'r' | 't' => {
            value.push(' ');
            continue;
          }
          _ => {
            value.push(escaped);
            continue;
          }
        };
        let digits: String = rest.by_ref().take(digits).collect();
        let code = u32::from_str_radix(&digits, 16).ok()?;
        value.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
      }
      _ => value.push(next),
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;

  fn description(front: &str) -> Result<Option<String>, String> {
    let text = format!("---\nname: a\n{front}\n---\nbody");
    let (front, body) = FrontMatter::split(&text).map_err(|why| why.sentence)?;
    assert_eq!(body, "body");
    assert_eq!(front.get("name"), Ok(Some("a".into())));
    front.get("description").map_err(|why| why.sentence)
  }

  #[test]
  fn front_matter_is_read_in_every_form() {
    for (front, value) in [
      ("description: Reads PDFs. # not this", "Reads PDFs."),
      (
        "description: Take it when: a PDF comes, C# or #1",
        "Take it when: a PDF comes, C# or",
      ),
      ("description: Reads\n  PDFs\n\n  and more", "Reads PDFs and more"),
      ("description:\n  Reads PDFs", "Reads PDFs"),
      (
        "description: >-\n  Reads: PDFs\n\n  # and \"more\"\nlicense: MIT",
        "Reads: PDFs # and \"more\"",
      ),
      ("description: |\r\n  Reads\r\n  PDFs\r\nlicense: MIT\r", "Reads PDFs"),
      (
        r#"description: "Say \"hi\": \u00fc \\ # and\n go" # not this"#,
        "Say \"hi\": ü \\ # and go",
      ),
      ("description: 'It''s\n  here'", "It's here"),
      ("description: [draft] Reads `a`", "[draft] Reads `a`"),
      (
        "allowed-tools:\n- Read\n- Bash\nmetadata:\n  description: not this\n\"description\": this",
        "this",
      ),
      ("allowed-tools: [\n  Read,\n  Bash\n]\ndescription: this", "this"),
      (
        "metadata: {\n  \"a]\": 'it''s }',\nb: [1], # not }\n  c: don't\n}\ndescription: this",
        "this",
      ),
      ("argument-hint: [it's] [a\ndescription: this", "this"),
      ("metadata:\n  {\nname: b\n}\ndescription: this", "this"),
      ("metadata:\n  tags: [\n    b\n]\ndescription: this", "this"),
    ] {
      assert_eq!(description(front), Ok(Some(value.into())), "{front}");
    }
    for front in ["", "description:", "description: ''", "description: # none"] {
      assert_eq!(description(front), Ok(None), "{front}");
    }
  }

  #[test]
  fn front_matter_that_is_broken_says_why() {
    for (front, problem) in [
      (
        "description: \"Reads PDFs",
        "the quotes of `description` do not close at its end",
      ),
      (
        "description: 'Reads' PDFs",
        "the quotes of `description` do not close at its end",
      ),
      ("description: a\nReads PDFs", "line 4 is no `name: value`"),
      ("description:a", "line 3 is no `name: value`"),
      (
        "allowed-tools: [Read\ndescription: a",
        "the brackets that open in line 3 do not close",
      ),
      (
        "a: [b]\nmetadata:\n  {\ndescription: a",
        "the brackets that open in line 5 do not close",
      ),
    ] {
      assert_eq!(description(front), Err(problem.into()), "{front}");
    }
    for (text, problem) in [
      ("# Title", "it does not begin with `---`"),
      ("", "its front matter does not end with `---`"),
      ("---\nname: a\n", "its front matter does not end with `---`"),
    ] {
      let why = FrontMatter::split(text).err().map(|why| why.sentence);
      assert_eq!(why.as_deref(), Some(problem), "{text}");
    }
  }
}
