use std::ptr;
use std::sync::LazyLock;

use lurq::code::CodeLanguage;

/// lurq's own table of them gives the colours of a whole text only, not of its next line.
static KNOWN: LazyLock<[CodeLanguage; 13]> = LazyLock::new(|| {
  [
    CodeLanguage::rust(),
    CodeLanguage::toml(),
    CodeLanguage::json(),
    CodeLanguage::javascript(),
    CodeLanguage::typescript(),
    CodeLanguage::shell(),
    CodeLanguage::python(),
    CodeLanguage::css(),
    CodeLanguage::html(),
    CodeLanguage::xml(),
    CodeLanguage::yaml(),
    CodeLanguage::sql(),
    CodeLanguage::markdown(),
  ]
});

/// Whole names and ends of names that say more about a file than lurq has names for.
const FILES: [(&str, &str); 27] = [
  ("cargo.lock", "toml"),
  ("poetry.lock", "toml"),
  ("uv.lock", "toml"),
  ("pipfile", "toml"),
  ("composer.lock", "json"),
  ("flake.lock", "json"),
  ("pipfile.lock", "json"),
  ("jsonl", "json"),
  ("ndjson", "json"),
  ("geojson", "json"),
  ("webmanifest", "json"),
  ("ipynb", "json"),
  ("map", "json"),
  ("pyw", "python"),
  ("markdown", "markdown"),
  ("bashrc", "shell"),
  ("bash_profile", "shell"),
  ("profile", "shell"),
  ("zshrc", "shell"),
  ("zprofile", "shell"),
  ("zshenv", "shell"),
  ("csproj", "xml"),
  ("vcxproj", "xml"),
  ("props", "xml"),
  ("targets", "xml"),
  ("xaml", "xml"),
  ("resx", "xml"),
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Language(pub(super) &'static CodeLanguage);

impl PartialEq for Language {
  fn eq(&self, other: &Self) -> bool {
    ptr::eq(self.0, other.0)
  }
}

impl Language {
  /// As lurq reads it: `rust,ignore` and `{.rust}` are Rust.
  pub(crate) fn named(name: &str) -> Option<Self> {
    let name = name.trim_start_matches(['{', '.']);
    let ends = name.find(|char: char| char.is_whitespace() || matches!(char, ',' | '{' | '}'));
    let name = name[..ends.unwrap_or(name.len())].to_lowercase();
    let is_it = |language: &&CodeLanguage| {
      let mut names = language.aliases_of().iter();
      *language.name() == *name || names.any(|other| **other == *name)
    };
    KNOWN.iter().find(is_it).map(Self)
  }

  pub(crate) fn of_file(path: &str) -> Option<Self> {
    let name = path.rsplit(['/', '\\']).next()?.to_lowercase();
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    let known = |of: &str| {
      FILES
        .iter()
        .find(|(file, _)| *file == of)
        .map(|(_, language)| *language)
    };
    let language = known(&name).or_else(|| known(ending?)).or(ending)?;
    Self::named(language)
  }

  pub(crate) fn name(self) -> String {
    self.0.name().to_string()
  }
}

#[cfg(test)]
mod tests {
  use lurq::code::{knows, languages};

  use super::{FILES, KNOWN, Language};

  fn name(language: Option<Language>) -> Option<String> {
    language.map(Language::name)
  }

  #[test]
  fn coloured_are_all_languages_that_lurq_has() {
    let known = KNOWN.iter().map(|language| language.name().to_string());
    let (mut known, mut all): (Vec<_>, Vec<_>) = (
      known.collect(),
      languages().iter().map(|(name, _)| name.to_string()).collect(),
    );
    known.sort();
    all.sort();
    assert_eq!(known, all);
    for (file, language) in FILES {
      assert_eq!(name(Language::of_file(file)).as_deref(), Some(language), "{file}");
    }
  }

  #[test]
  fn coloured_blocks_have_the_language_that_lurq_would_give_them() {
    for said in [
      "rust",
      "Rust",
      "rs",
      "rust,ignore",
      "{.rust}",
      "ts",
      "tsx",
      "py",
      "bash",
      "console",
      "jsonc",
      "yml",
      "text",
      "",
      "c++",
      "mermaid",
      "diff",
      ",",
      "{",
      "ru",
    ] {
      assert_eq!(Language::named(said).is_some(), knows(said), "{said:?}");
    }
    assert_eq!(name(Language::named("rust,ignore")).as_deref(), Some("rust"));
  }

  #[test]
  fn coloured_files_have_the_language_of_their_name() {
    for (path, language) in [
      ("csv.rs", Some("rust")),
      ("src/import/CSV.RS", Some("rust")),
      (r"C:\ferries\src\main.py", Some("python")),
      ("web/types.d.ts", Some("typescript")),
      ("Cargo.toml", Some("toml")),
      ("Cargo.lock", Some("toml")),
      ("package-lock.json", Some("json")),
      ("/home/a.b/.bashrc", Some("shell")),
      ("Makefile", None),
      ("yarn.lock", None),
      ("src.rs/notes", None),
      ("rust", None),
      ("a.", None),
      ("", None),
    ] {
      assert_eq!(name(Language::of_file(path)).as_deref(), language, "{path}");
    }
  }
}
