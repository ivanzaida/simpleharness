use simpleharness_link::project::Named;

pub const MOST: usize = 8;

#[derive(Debug)]
pub struct Listed {
  path: Box<str>,
  /// In small letters, with `/` between the names and behind that of a folder.
  folded: Box<str>,
  name: usize,
  is_folder: bool,
}

impl Listed {
  pub fn new(path: String, is_folder: bool) -> Self {
    let mut folded = folded(&path);
    let name = folded.rfind('/').map_or(0, |at| at + 1);
    if is_folder {
      folded.push('/');
    }
    Self {
      path: path.into(),
      folded: folded.into(),
      name,
      is_folder,
    }
  }

  fn named(&self) -> Named {
    Named {
      path: self.path.to_string(),
      is_folder: self.is_folder,
    }
  }
}

fn folded(path: &str) -> String {
  path.replace('\\', "/").to_lowercase()
}

struct Best<'a, R>(Vec<(R, &'a Listed)>);

impl<'a, R: Ord> Best<'a, R> {
  fn new() -> Self {
    Self(Vec::with_capacity(MOST + 1))
  }

  fn add(&mut self, rank: R, listed: &'a Listed) {
    let Self(rows) = self;
    if rows.len() == MOST && rows[MOST - 1].0 <= rank {
      return;
    }
    let place = rows.partition_point(|(better, _)| *better < rank);
    // One trusted folder can be in another, and then the same file comes twice.
    if rows.get(place).is_none_or(|(same, _)| *same != rank) {
      rows.insert(place, (rank, listed));
      rows.truncate(MOST);
    }
  }

  fn named(self) -> impl Iterator<Item = Named> {
    self.0.into_iter().map(|(_, listed)| listed.named())
  }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fits {
  NameBegins,
  NameHas,
  PathHas,
  NameHasInOrder,
  PathHasInOrder,
}

/// The project's own list is the first of `lists`. Of what fits alike it comes first, and then the shorter name.
pub fn find(lists: &[&[Listed]], letters: &str) -> Vec<Named> {
  let letters = folded(letters);
  let letters = letters.strip_prefix("./").unwrap_or(&letters);
  let mut best = Best::new();
  for (at, list) in lists.iter().enumerate() {
    for listed in *list {
      if let Some(fits) = fits(listed, letters) {
        let length = listed.folded.len();
        best.add((fits, at > 0, length - listed.name, length, &*listed.path), listed);
      }
    }
  }
  best.named().collect()
}

fn fits(listed: &Listed, letters: &str) -> Option<Fits> {
  let path = &*listed.folded;
  // First, for nothing fits that does not pass this, and most of 50,000 paths do not.
  if !has_in_order(path, letters) {
    return None;
  }
  let name = &path[listed.name..];
  Some(match () {
    () if name.starts_with(letters) => Fits::NameBegins,
    () if name.contains(letters) => Fits::NameHas,
    () if path.contains(letters) => Fits::PathHas,
    () if has_in_order(name, letters) => Fits::NameHasInOrder,
    () => Fits::PathHasInOrder,
  })
}

fn has_in_order(text: &str, letters: &str) -> bool {
  let wanted = letters.as_bytes();
  let mut at = 0;
  for byte in text.as_bytes() {
    if at == wanted.len() {
      break;
    }
    if *byte == wanted[at] {
      at += 1;
    }
  }
  // The bytes of one letter can also come from two others.
  let mut text = text.chars();
  at == wanted.len() && (letters.is_ascii() || letters.chars().all(|letter| text.any(|other| other == letter)))
}

/// While the lists are not `whole`, what they do not have yet is taken from `changed` all the same.
pub fn at_first(lists: &[&[Listed]], changed: &[String], whole: bool) -> Vec<Named> {
  let is_listed = |path: &String| {
    let mut all = lists.iter().flat_map(|list| *list);
    all.any(|listed| *listed.path == **path)
  };
  let changed = changed.iter().take(MOST).filter(|path| !whole || is_listed(path));
  let mut first: Vec<Named> = Vec::new();
  for path in changed {
    first.push(Named {
      path: path.clone(),
      is_folder: false,
    });
  }
  let mut top = Best::new();
  for listed in lists.first().copied().unwrap_or_default() {
    let is_there = || first.iter().any(|named| *named.path == *listed.path);
    if listed.name == 0 && !is_there() {
      let is_hidden = listed.path.starts_with('.');
      top.add((is_hidden, !listed.is_folder, &*listed.folded, &*listed.path), listed);
    }
  }
  first.extend(top.named());
  first.truncate(MOST);
  first
}

#[cfg(test)]
mod tests {
  use super::*;

  /// A folder ends with `/`.
  fn list(paths: &[&str]) -> Vec<Listed> {
    let listed = paths.iter().map(|path| match path.strip_suffix(['/', '\\']) {
      Some(folder) => Listed::new(folder.into(), true),
      None => Listed::new((*path).into(), false),
    });
    listed.collect()
  }

  fn shown(found: Vec<Named>) -> Vec<String> {
    let shown = found.into_iter().map(|Named { path, is_folder }| match is_folder {
      true => path + "/",
      false => path,
    });
    shown.collect()
  }

  fn found(own: &[&str], trusted: &[&str], letters: &str) -> Vec<String> {
    shown(find(&[&list(own), &list(trusted)], letters))
  }

  const OWN: [&str; 14] = [
    "src/",
    "src/import/",
    "src/import/csv.rs",
    "src/import/mod.rs",
    "src/export/ics.rs",
    "src/main.rs",
    "tests/",
    "tests/csv_rows.rs",
    "tests/csv-samples/",
    "tests/csv-samples/harbours.csv",
    "tests/csv-samples/north-harbours.csv",
    "tests/csv-samples/two words.txt",
    "Cargo.toml",
    "README.md",
  ];
  const TRUSTED: [&str; 2] = [
    r"E:\shared\harbours\",
    r"E:\shared\harbours\2026\checked-by-hand\winter-2026.csv",
  ];

  #[test]
  fn naming_finds_the_best_match_first() {
    let expected = [
      "src/import/csv.rs",
      "tests/csv_rows.rs",
      "tests/csv-samples/",
      "tests/csv-samples/harbours.csv",
      "tests/csv-samples/north-harbours.csv",
      r"E:\shared\harbours\2026\checked-by-hand\winter-2026.csv",
      "tests/csv-samples/two words.txt",
    ];
    assert_eq!(found(&OWN, &TRUSTED, "csv"), expected);
    assert_eq!(found(&OWN, &TRUSTED, "CSV"), expected);
    for (letters, first) in [
      ("import/cs", "src/import/csv.rs"),
      (r"import\cs", "src/import/csv.rs"),
      ("./readme", "README.md"),
      ("CARGO", "Cargo.toml"),
      ("src/", "src/"),
      ("sicsv", "src/import/csv.rs"),
      ("crows", "tests/csv_rows.rs"),
      ("two w", "tests/csv-samples/two words.txt"),
      ("harbours", "tests/csv-samples/harbours.csv"),
      (r"harbours\", r"E:\shared\harbours\"),
      ("harbours.", "tests/csv-samples/harbours.csv"),
      (r"shared\harb", r"E:\shared\harbours\"),
      ("e:/shared/harbours/2026", TRUSTED[1]),
    ] {
      assert_eq!(found(&OWN, &TRUSTED, letters)[0], first, "{letters}");
    }
    for letters in ["anna", "csv.rs.bak", "vsc/tropmi", "import csv", "\u{fc}"] {
      assert_eq!(found(&OWN, &TRUSTED, letters), [""; 0], "{letters}");
    }
  }

  #[test]
  fn naming_finds_no_more_than_eight() {
    let many: Vec<String> = (10..40).map(|number| format!("deep/{number}/mod.rs")).collect();
    let mut paths: Vec<&str> = many.iter().map(String::as_str).collect();
    paths.push("mod.rs");
    let found = found(&paths, &paths, "mod");
    assert_eq!(
      (found.len(), &*found[0], &*found[1]),
      (MOST, "mod.rs", "deep/10/mod.rs")
    );
  }

  #[test]
  fn naming_finds_names_with_every_sign() {
    let names = [
      "\u{dc}bersicht.md",
      "app/[slug]/page.tsx",
      "app/(group)/it's {one}.ts",
      "@types/node.d.ts",
      "\u{1f6a2} ferry.txt",
      "\u{65b0}\u{3057}\u{3044}.txt",
      "\u{130}zmir.txt",
      "a b  c.txt",
    ];
    for (letters, path) in [
      ("\u{fc}ber", names[0]),
      ("\u{dc}BER", names[0]),
      ("[slug]/p", names[1]),
      ("]page", names[1]),
      ("(gr", names[2]),
      ("it's {", names[2]),
      ("@types", names[3]),
      ("\u{1f6a2}", names[4]),
      ("\u{3057}", names[5]),
      ("\u{130}z", names[6]),
      ("b  c", names[7]),
    ] {
      assert_eq!(found(&names, &[], letters), [path], "{letters}");
    }
    // Both begin with the same byte as the letter, and one of them ends with its other one.
    assert_eq!(found(&["\u{f6}\u{77c}"], &[], "\u{fc}"), [""; 0]);
  }

  #[test]
  fn naming_begins_with_what_was_changed_and_what_lies_at_the_top() {
    let own = list(&[&OWN[..], &[".gitignore", ".github/", "docs/", "a.txt"]].concat());
    let trusted = list(&TRUSTED);
    let lists: [&[Listed]; 2] = [&own, &trusted];
    let first = |changed: &[&str], whole| {
      let changed: Vec<String> = changed.iter().map(|path| (*path).to_owned()).collect();
      shown(at_first(&lists, &changed, whole))
    };
    let top = ["docs/", "src/", "tests/", "a.txt", "Cargo.toml", "README.md"];
    assert_eq!(first(&[], true), [&top[..], &[".github/", ".gitignore"]].concat());
    let changed = ["src/import/csv.rs", "README.md", TRUSTED[1], "gone.rs"];
    let expected = [&changed[..3], &top[..5]].concat();
    assert_eq!(first(&changed, true), expected);
    assert_eq!(first(&changed, false), [&changed[..], &top[..4]].concat());
    let many: Vec<String> = (0..20).map(|number| format!("{number}.rs")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(first(&many, false), many[..MOST]);
    assert_eq!(at_first(&[], &[], true), []);
  }
}
