mod parse;

use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use std::path::{Component, MAIN_SEPARATOR_STR, Path};

use serde::Deserialize;
use serde_json::json;

use self::parse::{Kind, Piece, Section, What, parse, short};
use super::ToolDefinition;
use super::change::FileChange;
use super::path::{Place, shortened};
use super::text::{Text, arguments};
use super::tool::{Act, Call, Plan, Tool};
use super::write_file::written;

const DESCRIPTION: &str = "\
Use this to add, change, rename or move (`*** Move to`) and delete (`*** Delete File`) text files instead of commands \
like Remove-Item, del, rm or mv. All or nothing. Read existing files first.

*** Begin Patch
*** Update File: src/a.rs
@@ fn main() {
   let x = 1;
-  let y = 2;
+  let y = 3;
   print(x, y);
*** Update File: src/old_name.rs
*** Move to: src/new_name.rs
*** Add File: src/new.rs
+first line
+second line
*** Delete File: src/gone.rs
*** End Patch

An update has one or more pieces, in the order of the file, and each begins with `@@`. In a piece, a line that stays \
begins with a space, one that goes with `-`, a new one with `+`, each followed by the whole line. Give about three lines \
that stay above and below a change. If the same lines are in the file more than once, put a whole line from further up \
behind the `@@`, such as the head of the function, and if need be one more `@@` line for the next step down. \
`*** End of File` behind a piece says that the file ends there. New lines alone go right below the line behind `@@`, or \
to the end of the file without one. Give no line numbers, and name each file once.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  patch: String,
}

pub struct ApplyPatch;

impl Tool for ApplyPatch {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "apply_patch".into(),
      description: DESCRIPTION.into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "patch": {
            "type": "string",
            "description": "The patch, from `*** Begin Patch` to `*** End Patch`. Its paths are relative to the workspace \
                            or absolute.",
          },
        },
        "required": ["patch"],
        "additionalProperties": false,
      }),
    }
  }

  fn changes_files(&self) -> bool {
    true
  }

  fn named_keys(&self, call: &Call) -> Vec<String> {
    let Ok(Arguments { patch }) = arguments(call.arguments) else {
      return Vec::new();
    };
    let Ok(sections) = parse(&patch) else { return Vec::new() };
    let mut found = BTreeSet::new();
    for section in &sections {
      let to = match &section.what {
        What::Update { to, .. } => *to,
        _ => None,
      };
      for path in std::iter::once(section.path).chain(to) {
        if let Ok(place) = call.workspace.find(path)
          && place.holds_keys()
        {
          found.insert(place.shown);
        }
      }
    }
    found.into_iter().collect()
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { patch } = arguments(call.arguments)?;
    let mut named = Named::default();
    let mut found = Vec::new();
    for section in parse(&patch)? {
      let place = named.find(call, section.path)?;
      let to = match section.what {
        What::Update { to: Some(to), .. } => Some(named.find(call, to)?),
        _ => None,
      };
      found.push((section, place, to));
    }
    let mut changes = Vec::new();
    let mut answer = Vec::new();
    for (section, place, to) in found {
      answer.push(change(call, section, place, to, &mut changes)?);
    }
    Ok(Plan {
      needs: Vec::new(),
      act: Act::Change {
        changes,
        answer: answer.join("\n").into(),
      },
    })
  }
}

#[derive(Default)]
struct Named(HashSet<String>);

impl Named {
  fn find(&mut self, call: &Call, path: &str) -> Result<Place, String> {
    let place = call.workspace.find(path)?;
    if !self.0.insert(place.full.to_string_lossy().to_lowercase()) {
      return Err(format!(
        "The patch names `{}` twice. Put all that you do with a file into one part of the patch. To change nothing but \
         the letter case of its name takes a command. Nothing was changed.",
        shortened(&place.shown)
      ));
    }
    Ok(place)
  }
}

fn is_no_link(call: &Call, path: &str, place: &Place) -> Result<(), String> {
  // To look would tell what is outside the workspace, and a file that was not read is refused later anyway.
  if place.outside && call.known(place).is_none() {
    return Ok(());
  }
  // By the spelling alone, as `Workspace::find` does it before it follows any link.
  let spelled = path.replace('/', MAIN_SEPARATOR_STR);
  let mut names = Vec::new();
  for part in Path::new(&spelled).components() {
    match part {
      Component::Normal(name) => names.push(name),
      Component::ParentDir => drop(names.pop()),
      _ => {}
    }
  }
  let Some(name) = names.last() else { return Ok(()) };
  let folder = call.workspace.find(&format!("{path}/.."))?;
  match folder.full.join(name).symlink_metadata() {
    Ok(found) if found.is_symlink() => Err(format!(
      "`{}` is a link to `{}`, which would be gone while the link stays. Name that file itself, or remove the link \
       with a command. Nothing was changed.",
      shortened(path),
      shortened(&place.shown)
    )),
    _ => Ok(()),
  }
}

fn change(
  call: &Call,
  section: Section,
  place: Place,
  to: Option<Place>,
  changes: &mut Vec<FileChange>,
) -> Result<String, String> {
  let shown = shortened(&place.shown);
  let deleted = |place, before| FileChange {
    place,
    before: Some(before),
    after: None,
    moved_from: None,
    has_secret: false,
  };
  match section.what {
    What::Add { content } => {
      let change = written(call, place, content)?;
      if change.changes_nothing() {
        return Ok(unchanged(&shown));
      }
      let done = if change.before.is_none() { "Added" } else { "Replaced" };
      changes.push(change);
      Ok(format!("{done} `{shown}`."))
    }
    What::Delete => {
      is_no_link(call, section.path, &place)?;
      let before = Text::open_known(call, &place)?;
      changes.push(deleted(place, before));
      Ok(format!("Deleted `{shown}`."))
    }
    What::Update { pieces, .. } => {
      if to.is_some() {
        is_no_link(call, section.path, &place)?;
      }
      let before = Text::open_known(call, &place)?;
      let patched = patch(&before, &pieces).map_err(|(number, why)| {
        let mut lines = pieces[number].lines.iter().map(|(_, text)| text.trim());
        let first = match lines.find(|text| !text.is_empty()) {
          Some(first) => format!("`{}`", short(first)),
          None => "a blank line".into(),
        };
        format!(
          "Piece {} for `{shown}`, which begins with {first}, {why} Nothing was changed.",
          number + 1
        )
      })?;
      let after = Text::to_write(&shown, before.with_body(&patched.body))?;
      let done = match (patched.places, patched.line) {
        (0, _) => None,
        (1, line) => Some(format!("on line {line}")),
        (places, line) => Some(format!("in {places} places, first on line {line}")),
      };
      let Some(to) = to else {
        if before == after {
          return Ok(unchanged(&shown));
        }
        changes.push(FileChange {
          place,
          before: Some(before),
          after: Some(after),
          moved_from: None,
          has_secret: false,
        });
        return Ok(format!("Changed `{shown}` {}.", done.unwrap_or_default()));
      };
      let answer = format!("Moved `{shown}` to `{}`", to.shown);
      let moved = FileChange {
        before: Text::open_if_there(call, &to)?,
        after: Some(after),
        has_secret: false,
        moved_from: Some(place.full.clone()),
        place: to,
      };
      // In this order nothing is lost if simpleharness ends between the two.
      changes.push(moved);
      changes.push(deleted(place, before));
      Ok(match done {
        Some(done) => format!("{answer} and changed it {done}."),
        None => format!("{answer}."),
      })
    }
  }
}

fn unchanged(shown: &str) -> String {
  format!("`{shown}` already is as the patch wants it, and stays as it was.")
}

struct Patched {
  body: String,
  places: usize,
  /// Counted from 1.
  line: usize,
}

struct Edit<'a> {
  gone: Range<usize>,
  new: Vec<&'a str>,
}

/// The number in the error is that of a piece, counted from 0.
fn patch(before: &Text, pieces: &[Piece]) -> Result<Patched, (usize, String)> {
  let old: Vec<(&str, &str)> = before.body().split_inclusive('\n').map(split_end).collect();
  let texts: Vec<&str> = old.iter().map(|(text, _)| *text).collect();
  let mut edits: Vec<Edit> = Vec::new();
  let mut from = 0;
  for (number, piece) in pieces.iter().enumerate() {
    let (at, lines) = place_of(&texts, piece, from).map_err(|why| (number, why))?;
    let mut line = at;
    let mut open = false;
    for (kind, text) in lines {
      if kind == Kind::Stays {
        line += 1;
        open = false;
        continue;
      }
      if !open {
        edits.push(Edit {
          gone: line..line,
          new: Vec::new(),
        });
        open = true;
      }
      let Some(edit) = edits.last_mut() else { continue };
      if kind == Kind::New {
        edit.new.push(text);
      } else {
        line += 1;
        edit.gone.end = line;
      }
    }
    // New lines for the end of the file say nothing about where the next piece is.
    if line > at || !piece.below.is_empty() && !piece.at_end {
      from = line;
    }
  }
  // They are in the order of the file already, but for those new lines at its end.
  edits.sort_by_key(|edit| edit.gone.start);

  let most = before.line_end().unwrap_or("\n");
  let mut new: Vec<(&str, &str)> = Vec::with_capacity(old.len());
  let mut copied = 0;
  for edit in &edits {
    new.extend(&old[copied..edit.gone.start]);
    let ends = old[edit.gone.clone()].iter().map(|(_, end)| *end);
    let ends = ends.chain(std::iter::repeat(most));
    new.extend(edit.new.iter().copied().zip(ends));
    copied = edit.gone.end;
  }
  let last_is_new = copied == old.len();
  new.extend(&old[copied..]);

  let had_no_end = old.last().is_some_and(|(_, end)| end.is_empty());
  let mut body = String::with_capacity(before.whole.len());
  for (number, (text, end)) in new.iter().enumerate() {
    body.push_str(text);
    body.push_str(match number + 1 == new.len() {
      false if end.is_empty() => most,
      true if last_is_new && had_no_end && edits.last().is_some_and(|edit| !edit.new.is_empty()) => "",
      _ => end,
    });
  }
  Ok(Patched {
    body,
    places: edits.len(),
    line: edits.first().map_or(0, |edit| edit.gone.start + 1),
  })
}

fn split_end(line: &str) -> (&str, &str) {
  let text = line.strip_suffix('\n').unwrap_or(line);
  let text = text
    .strip_suffix('\r')
    .filter(|_| text.len() < line.len())
    .unwrap_or(text);
  line.split_at(text.len())
}

type Lines<'a> = Vec<(Kind, &'a str)>;

fn place_of<'a>(file: &[&str], piece: &Piece<'a>, from: usize) -> Result<(usize, Lines<'a>), String> {
  // The places of the last line behind `@@` so far, each below a match of the lines before it.
  let mut heads: Option<Vec<usize>> = None;
  for head in &piece.below {
    let from = heads.as_ref().map_or(from, |heads| heads[0] + 1);
    let (_, all) = matches(file, &[*head], from, false);
    let next = match &heads {
      None => all,
      Some(heads) => next_of_each(heads.iter().map(|head| head + 1), &all),
    };
    if next.is_empty() {
      return Err(format!(
        "is to be below `{}`, and that line is not in the file{}. Behind `@@ ` goes a whole line of the file, or \
         nothing.",
        short(head),
        behind(from)
      ));
    }
    heads = Some(next);
  }

  let search = |old: &[&str]| match &heads {
    None => matches(file, old, from, piece.at_end),
    // From the head itself on, because some models repeat it as the first line that stays.
    Some(heads) => {
      let (way, all) = matches(file, old, heads[0], piece.at_end);
      (way, next_of_each(heads.iter().copied(), &all))
    }
  };
  let mut lines = piece.lines.clone();
  loop {
    let old: Vec<&str> = lines
      .iter()
      .filter(|(kind, _)| *kind != Kind::New)
      .map(|(_, text)| *text)
      .collect();
    let places = match &heads {
      Some(heads) if old.is_empty() && !piece.at_end => heads.iter().map(|head| head + 1).collect(),
      _ if old.is_empty() => vec![file.len()],
      _ => {
        let (way, mut places) = search(&old);
        // A blank line at the end may be the model's own. If the others fit better without it, and somewhere else, the
        // place is not clear.
        if let Some(last) = old.iter().rposition(|text| !text.is_empty())
          && !places.is_empty()
        {
          let (better, others) = search(&old[..=last]);
          if better < way && places.iter().any(|place| !others.contains(place)) {
            places.extend(others);
            places.sort_unstable();
            places.dedup();
          }
        }
        places
      }
    };
    match places[..] {
      [place] => return Ok((place, lines)),
      [one, other, ..] => {
        return Err(format!(
          "fits in more than one place, on line {} and on line {}. Add lines from around the one you mean, or a line from \
           further up behind `@@ `.",
          one + 1,
          other + 1
        ));
      }
      [] => {}
    }
    // Some models take the end of the last line for a blank line after it. That line alone is no place.
    if old.last() == Some(&"") && (old.len() > 1 || piece.at_end) {
      drop_last_blank(&mut lines);
      continue;
    }
    return Err(if piece.at_end {
      "is not at the end of the file. Read the end of it again, or leave `*** End of File` out.".into()
    } else if from > 0 && heads.is_none() && !matches(file, &old, 0, false).1.is_empty() {
      "is in the file only above the piece before it. Put the pieces in the order of the file.".into()
    } else {
      format!(
        "is not in the file{}. Read the place again and copy the lines exactly, without the line numbers.",
        match &heads {
          Some(_) => " below the line behind `@@`",
          None => behind(from),
        }
      )
    });
  }
}

fn behind(from: usize) -> &'static str {
  if from > 0 { " after the piece before it" } else { "" }
}

fn drop_last_blank(lines: &mut Lines) {
  let Some(last) = lines.iter().rposition(|(kind, _)| *kind != Kind::New) else {
    return;
  };
  if lines[last].0 == Kind::Stays && last + 1 < lines.len() {
    // The model wants it between the old lines and the new ones.
    lines[last].0 = Kind::New;
  } else if lines.remove(last).0 == Kind::Goes {
    // A new blank line in its place would be the same line end again.
    lines.pop_if(|line| *line == (Kind::New, ""));
  }
}

fn next_of_each(lines: impl Iterator<Item = usize>, matches: &[usize]) -> Vec<usize> {
  let next = lines.filter_map(|line| matches.get(matches.partition_point(|at| *at < line)));
  let mut next: Vec<usize> = next.copied().collect();
  next.dedup();
  next
}

/// Like Codex it forgives what models get wrong in copying. The first number is how much was forgiven, 0 for nothing.
fn matches(file: &[&str], wanted: &[&str], from: usize, at_end: bool) -> (usize, Vec<usize>) {
  let nowhere = (usize::MAX, Vec::new());
  let Some(last) = file.len().checked_sub(wanted.len()) else {
    return nowhere;
  };
  let first = if at_end { from.max(last) } else { from };
  let ways: [fn(&str, &str) -> bool; 4] = [
    |one, other| one == other,
    |one, other| one.trim_end() == other.trim_end(),
    |one, other| one.trim() == other.trim(),
    |one, other| one.trim().chars().map(plain).eq(other.trim().chars().map(plain)),
  ];
  let found = ways.iter().enumerate().map(|(way, same)| {
    let here = |at: &usize| file[*at..].iter().zip(wanted).all(|(one, other)| same(one, other));
    (way, (first..=last).filter(here).collect::<Vec<_>>())
  });
  found
    .into_iter()
    .find(|(_, places)| !places.is_empty())
    .unwrap_or(nowhere)
}

fn plain(char: char) -> char {
  match char {
    '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
    '\u{2018}'..='\u{201b}' => '\'',
    '\u{201c}'..='\u{201f}' => '"',
    '\u{a0}' | '\u{2002}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => ' ',
    other => other,
  }
}
