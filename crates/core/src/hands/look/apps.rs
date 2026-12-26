use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::super::{App, Program, Trouble};
use super::installed::{Listed, description, listed, package, package_words, packaged_file};
use super::signature;
use super::whose::{Running, explorer, is_part_of_windows, is_same, real_path, running_front_first};

const FRESH: Duration = Duration::from_secs(60);
const MOST_NAMED: usize = 12;
const SHORTEST_BEGINNING: usize = 3;

#[derive(Default)]
pub struct Apps {
  listed: Vec<Listed>,
  since: Option<Instant>,
  signers: HashMap<Program, (Option<SystemTime>, Option<String>)>,
  others: HashMap<Program, Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Candidate {
  name: String,
  /// Without folder and ending. That of a packaged app that does not run costs a look into its manifest.
  file: Option<String>,
  program: Program,
  runs: bool,
}

impl Apps {
  pub fn running(&mut self) -> Vec<App> {
    self.refresh();
    let found: Vec<_> = running_front_first()
      .iter()
      .map(|found| self.candidate(found))
      .collect();
    self.sign(found.iter().map(|found| &found.program));
    found.into_iter().map(|found| self.app(found)).collect()
  }

  pub fn find(&mut self, name: &str) -> Result<App, Trouble> {
    let found = match self.choose(name) {
      Err(_) if self.since.is_some_and(|since| since.elapsed() > FRESH / 10) => {
        // It may have been installed a moment ago.
        self.since = None;
        self.choose(name)?
      }
      found => found?,
    };
    self.sign([&found.program]);
    Ok(self.app(found))
  }

  fn choose(&mut self, name: &str) -> Result<Candidate, Trouble> {
    self.refresh();
    let candidates = self.candidates();
    if name.contains('!') || Path::new(name).is_absolute() {
      return by_program(name, &candidates);
    }
    let found = fit(name, &candidates, |candidate| {
      let others = self.others.entry(candidate.program.clone());
      others.or_insert_with(|| other_names(&candidate.program)).clone()
    });
    match &*found {
      [] => {
        let mut listed = self.listed.iter();
        Err(Trouble::Refused(match listed.find(|app| has_words(&app.name, name)) {
          Some(app) => format!(
            "`{}` is opened through another program, and that cannot be done here. Ask the user to open it.",
            app.name
          ),
          None => format!("There is no app `{name}` on this PC. `computer.apps()` has the names of those that run."),
        }))
      }
      [one] => Ok(one.clone()),
      several => Err(unclear(name, several)),
    }
  }

  fn refresh(&mut self) {
    if self.since.is_none_or(|since| since.elapsed() > FRESH) {
      self.listed = listed();
      self.since = Some(Instant::now());
    }
  }

  fn candidates(&self) -> Vec<Candidate> {
    let mut found: Vec<_> = running_front_first()
      .iter()
      .map(|found| self.candidate(found))
      .collect();
    for app in &self.listed {
      let Some(program) = &app.program else { continue };
      if found.iter().any(|found| is_same(&found.program, program)) || !is_the_program(app, program) {
        continue;
      }
      let file = match program {
        Program::File(path) => stem(path),
        Program::AppId(_) => None,
      };
      found.push(Candidate {
        name: app.name.clone(),
        file,
        program: program.clone(),
        runs: false,
      });
    }
    found
  }

  fn candidate(&self, found: &Running) -> Candidate {
    Candidate {
      name: self.name(found),
      file: stem(&found.file),
      program: found.program.clone(),
      runs: true,
    }
  }

  fn name(&self, found: &Running) -> String {
    let listed = self.listed.iter().filter(|app| {
      let program = app.program.as_ref();
      program.is_some_and(|program| is_same(program, &found.program))
    });
    let (alone, with_arguments): (Vec<_>, Vec<_>) = listed.partition(|app| !app.has_arguments);
    let mut with_arguments = with_arguments.into_iter();
    let app = alone.first().copied();
    let app = app.or_else(|| with_arguments.find(|app| is_the_program(app, &found.program)));
    if let Some(app) = app {
      return app.name.clone();
    }
    let own = match &found.program {
      Program::File(file) => description(file),
      Program::AppId(id) => {
        let package = package(id);
        package.and_then(|package| Some(package.DisplayName().ok()?.to_string()))
      }
    };
    let own = own.filter(|name| !name.trim().is_empty());
    own
      .or_else(|| stem(&found.file))
      .unwrap_or_else(|| program_text(&found.program).into())
  }

  fn app(&self, found: Candidate) -> App {
    let signer = self.signers.get(&found.program);
    App {
      name: found.name,
      signer: signer.and_then(|(_, signer)| signer.clone()),
      program: found.program,
    }
  }

  /// Windows reads the whole file for it, and some have hundreds of megabytes. So it is done once, and side by side.
  fn sign<'a>(&mut self, programs: impl IntoIterator<Item = &'a Program>) {
    let changed = |program: &Program| match program {
      Program::File(file) => fs::metadata(file).and_then(|file| file.modified()).ok(),
      Program::AppId(_) => None,
    };
    let programs = programs.into_iter().map(|program| (program, changed(program)));
    let is_new = |(program, changed): &(&Program, Option<SystemTime>)| {
      self.signers.get(*program).is_none_or(|(then, _)| then != changed)
    };
    let new: Vec<_> = programs.filter(is_new).collect();
    let signed: Vec<_> = thread::scope(|scope| {
      let ask = |program: &'a Program| {
        scope.spawn(move || match program {
          Program::File(file) => signature::of_file(Path::new(file)),
          Program::AppId(id) => signature::of_package(id),
        })
      };
      let asked: Vec<_> = new.iter().map(|(program, _)| ask(program)).collect();
      asked.into_iter().map(|asked| asked.join().ok().flatten()).collect()
    });
    for ((program, changed), signer) in new.into_iter().zip(signed) {
      self.signers.insert(program.clone(), (changed, signer));
    }
  }
}

/// An entry with arguments can be a way to use some other program, such as one more command prompt.
fn is_the_program(app: &Listed, program: &Program) -> bool {
  let Program::File(file) = program else {
    return true;
  };
  !app.has_arguments
    || description(file).is_some_and(|own| {
      let (own, name) = (words(&own), words(&app.name));
      own == name || own.len() > 1 && own.iter().all(|word| name.contains(word))
    })
}

fn other_names(program: &Program) -> Vec<String> {
  match program {
    // The names that everybody knows, whatever the language of Windows is.
    Program::File(file) if *file == explorer() => vec!["File Explorer".into(), "Windows Explorer".into()],
    Program::File(file) => description(file).into_iter().collect(),
    Program::AppId(id) => {
      let file = packaged_file(id).and_then(|file| stem(&file));
      file.into_iter().chain([package_words(id)]).collect()
    }
  }
}

fn stem(file: &str) -> Option<String> {
  let stem = Path::new(file).file_stem()?.to_string_lossy();
  (!stem.is_empty()).then(|| stem.into_owned())
}

pub fn program_text(program: &Program) -> &str {
  match program {
    Program::File(text) | Program::AppId(text) => text,
  }
}

fn by_program(name: &str, candidates: &[Candidate]) -> Result<Candidate, Trouble> {
  let is_path = Path::new(name).is_absolute();
  let program = match is_path {
    true => Program::File(real_path(Path::new(name))),
    false => Program::AppId(name.into()),
  };
  let mut known = candidates.iter();
  if let Some(known) = known.find(|known| is_same(&known.program, &program)) {
    return Ok(known.clone());
  }
  let Program::File(file) = &program else {
    return Err(Trouble::Refused(format!(
      "There is no app with the ID `{name}` on this PC."
    )));
  };
  let path = Path::new(file);
  if !path.is_file()
    || path
      .extension()
      .is_none_or(|ending| !ending.eq_ignore_ascii_case("exe"))
  {
    return Err(Trouble::Refused(format!("`{name}` is no program on this PC.")));
  }
  if is_part_of_windows(path) {
    return Err(Trouble::Refused(format!("`{name}` is a part of Windows and no app.")));
  }
  Ok(Candidate {
    name: description(file).or_else(|| stem(file)).unwrap_or_else(|| file.clone()),
    file: stem(file),
    program,
    runs: false,
  })
}

/// The first way in which any of them fits decides. `others` costs a look into files, so it is asked last.
fn fit(name: &str, candidates: &[Candidate], mut others: impl FnMut(&Candidate) -> Vec<String>) -> Vec<Candidate> {
  let wanted = folded(name);
  if wanted.is_empty() {
    return Vec::new();
  }
  let which = |fits: &mut dyn FnMut(&Candidate) -> bool| -> Vec<Candidate> {
    candidates.iter().filter(|candidate| fits(candidate)).cloned().collect()
  };
  for is_file in [false, true] {
    let mut same = which(&mut |candidate| match is_file {
      false => folded(&candidate.name) == wanted,
      true => candidate.file.as_deref().is_some_and(|file| folded(file) == wanted),
    });
    if same.iter().filter(|candidate| candidate.runs).count() == 1 {
      same.retain(|candidate| candidate.runs);
    }
    if !same.is_empty() {
      return same;
    }
  }
  let by_name = which(&mut |candidate| has_words(&candidate.name, name));
  if !by_name.is_empty() {
    return by_name;
  }
  let is_other = which(&mut |candidate| others(candidate).iter().any(|other| folded(other) == wanted));
  if !is_other.is_empty() {
    return is_other;
  }
  let by_other = which(&mut |candidate| others(candidate).iter().any(|other| has_words(other, name)));
  if !by_other.is_empty() {
    return by_other;
  }
  which(&mut |candidate| {
    let words = words(&candidate.name);
    wanted.chars().count() >= SHORTEST_BEGINNING && words.iter().any(|word| word.starts_with(&wanted))
  })
}

/// For people and models `Word`, `word.exe` and `Microsoft® Word` are written alike.
fn folded(name: &str) -> String {
  let name = name.trim().to_lowercase();
  let name = name.strip_suffix(".exe").unwrap_or(&name);
  let name = name.replace(['®', '™', '©'], " ");
  name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words(name: &str) -> Vec<String> {
  let name = folded(name);
  let words = name.split(|letter: char| !letter.is_alphanumeric() && !"+#&".contains(letter));
  words.filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

/// `Word` in `Microsoft Word`, and `VS Code` in `Visual Studio Code`.
fn has_words(name: &str, wanted: &str) -> bool {
  let (name, wanted) = (words(name), words(wanted));
  if wanted.is_empty() {
    return false;
  }
  wanted.iter().all(|word| name.contains(word))
    || (0..name.len()).any(|start| is_shortened(&name[start..], &wanted.concat(), false))
}

fn is_shortened(name: &[String], wanted: &str, has_a_whole_word: bool) -> bool {
  if wanted.is_empty() {
    return has_a_whole_word;
  }
  let Some((word, rest)) = name.split_first() else {
    return false;
  };
  let whole = wanted.strip_prefix(word.as_str());
  let first = word.chars().next().and_then(|first| wanted.strip_prefix(first));
  whole.is_some_and(|left| is_shortened(rest, left, true))
    || first.is_some_and(|left| is_shortened(rest, left, has_a_whole_word))
}

fn unclear(name: &str, several: &[Candidate]) -> Trouble {
  let has_twin = |one: &Candidate| {
    several
      .iter()
      .filter(|other| folded(&other.name) == folded(&one.name))
      .count()
      > 1
  };
  let named = several.iter().take(MOST_NAMED).map(|one| match has_twin(one) {
    true => format!("`{}` ({})", program_text(&one.program), one.name),
    false => format!("`{}`", one.name),
  });
  let mut named = named.collect::<Vec<_>>().join(", ");
  if several.len() > MOST_NAMED {
    named += &format!(" and {} more", several.len() - MOST_NAMED);
  }
  Trouble::Refused(format!(
    "Several apps fit `{name}`: {named}. Open one of them by what stands in the quotes."
  ))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn app(name: &str, file: &str) -> Candidate {
    Candidate {
      name: name.into(),
      file: Some(file.into()),
      program: Program::File(format!(r"C:\{name}\{file}.exe")),
      runs: false,
    }
  }

  fn packaged(name: &str, id: &str) -> Candidate {
    Candidate {
      name: name.into(),
      file: None,
      program: Program::AppId(id.into()),
      runs: false,
    }
  }

  fn found(name: &str, all: &[Candidate]) -> Vec<String> {
    let others = |candidate: &Candidate| match &candidate.program {
      Program::File(_) => Vec::new(),
      Program::AppId(id) => vec!["mspaint".into(), package_words(id)],
    };
    fit(name, all, others).into_iter().map(|found| found.name).collect()
  }

  #[test]
  fn look_finds_an_app_by_the_names_that_people_use() {
    let all = [
      app("File Explorer", "explorer"),
      app("Microsoft Word", "WINWORD"),
      app("Visual Studio Code", "Code"),
      app("Visual Studio 2022", "devenv"),
      app("Notepad++", "notepad++"),
      packaged("Editor", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
      packaged("Rechner", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
    ];
    for (name, is) in [
      ("Explorer", "File Explorer"),
      ("file explorer", "File Explorer"),
      ("explorer", "File Explorer"),
      ("Explorer.exe", "File Explorer"),
      ("Word", "Microsoft Word"),
      ("winword", "Microsoft Word"),
      ("VS Code", "Visual Studio Code"),
      ("vscode", "Visual Studio Code"),
      ("notepad++", "Notepad++"),
      // The names that everybody knows, on a Windows that speaks German.
      ("Notepad", "Editor"),
      ("Calculator", "Rechner"),
      ("rech", "Rechner"),
    ] {
      assert_eq!(found(name, &all), [is], "{name}");
    }
    assert_eq!(
      found("Visual Studio", &all),
      ["Visual Studio Code", "Visual Studio 2022"]
    );
    assert!(found("Excel", &all).is_empty() && found(" ", &all).is_empty() && found("vs", &all).is_empty());
  }

  #[test]
  fn look_finds_explorer_on_a_windows_that_speaks_another_language() {
    let german = Candidate {
      program: Program::File(explorer()),
      ..app("Explorer", "explorer")
    };
    let all = [german, app("Dateien", "files")];
    for name in ["Explorer", "File Explorer", "explorer.exe", "windows explorer"] {
      let found = fit(name, &all, |candidate| other_names(&candidate.program));
      assert_eq!(found, all[..1], "{name}");
    }
  }

  #[test]
  fn look_finds_a_packaged_app_by_its_file() {
    let all = [
      app("Paint 3D", "paint3d"),
      packaged("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App"),
    ];
    assert_eq!(found("mspaint.exe", &all), ["Paint"]);
    assert_eq!(found("paint", &all), ["Paint"]);
  }

  #[test]
  fn look_tells_two_apps_of_one_name_apart() {
    let one = app("Notes", "notes");
    let two = Candidate {
      program: Program::File(r"D:\notes.exe".into()),
      ..one.clone()
    };
    let several = fit("notes", &[one.clone(), two.clone()], |_| Vec::new());
    assert_eq!(
      unclear("notes", &several).to_string(),
      r"Several apps fit `notes`: `C:\Notes\notes.exe` (Notes), `D:\notes.exe` (Notes). Open one of them by what stands in the quotes."
    );
    assert_eq!(by_program(r"D:\Notes.exe", &several), Ok(two.clone()));
    let runs = Candidate { runs: true, ..two };
    assert_eq!(fit("notes", &[one, runs.clone()], |_| Vec::new()), [runs]);
  }

  #[test]
  fn look_takes_no_other_way_to_use_a_program_for_that_program() {
    let system = super::super::whose::windows_folder().join("System32");
    let prompt = Program::File(system.join("cmd.exe").to_string_lossy().into_owned());
    let listed = |name: &str, has_arguments| Listed {
      name: name.into(),
      program: Some(prompt.clone()),
      has_arguments,
    };
    assert!(is_the_program(&listed("Command Prompt", false), &prompt));
    assert!(!is_the_program(&listed("Prompt for Developers", true), &prompt));
    let own = description(program_text(&prompt)).unwrap();
    assert!(is_the_program(&listed(&own, true), &prompt));
  }
}
