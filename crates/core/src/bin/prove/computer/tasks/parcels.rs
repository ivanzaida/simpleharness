use std::path::Path;
use std::{fs, io};

use super::super::apps::{App, Small};
use super::{FIND, Task, text_in};

const LIST: Small = Small {
  name: "Parcel List",
  source: include_str!("../small/parcel_list.cs"),
  libraries: &[
    "WindowsBase.dll",
    "PresentationCore.dll",
    "PresentationFramework.dll",
    "System.Xaml.dll",
  ],
};
const APP: &str = "app";
const HEAD: &str = "Number,For,Harbour,Grams,State";
const FROM: &str = "unpaid";
const TO: &str = "paid";

/// A table keeps only the rows that it shows, so the one that is looked for comes to the top first.
const SORT: &str = r#"
const win = computer.open(APP).window();
named(win, "For", (control) => win.press(control));
const lines = linesOf(win);
const row = lines.findIndex((line) => line.includes(`"${WHOSE}"`));
const cell = row < 0 ? undefined : lines.slice(row).find((line) => line.includes(`"${FROM}"`));
if (!cell) throw new Error(`The parcel for ${WHOSE} is not in sight.`);
const isIt = (line, said) => line.includes(`"${FROM}"`) && said.includes(`"${WHOSE}"`);
followed(Number(cell.match(/\d+/)[0]), isIt, (number) => win.set(number, TO));
named(win, "Grams", (control) => win.press(control));
named(win, "Grams", (control) => win.press(control));
named(win, "Save", (control) => win.press(control));
win.waitFor({ text: "Saved." }, 60);
return "saved";
"#;

#[derive(Clone)]
struct Parcel {
  number: usize,
  whose: &'static str,
  harbour: &'static str,
  grams: usize,
  state: &'static str,
}

const NAMES: [&str; 40] = [
  "Lorentzen",
  "Dahl",
  "Wiebe",
  "Quedens",
  "Rasmussen",
  "Hinrichs",
  "Olufs",
  "Boysen",
  "Nickelsen",
  "Ketels",
  "Martens",
  "Jensen",
  "Petersen",
  "Volquardsen",
  "Tadsen",
  "Ipsen",
  "Früchtnicht",
  "Sönksen",
  "Ewald",
  "Carstens",
  "Brodersen",
  "Zeck",
  "Momsen",
  "Arfsten",
  "Paulsen",
  "Hansen",
  "Knudsen",
  "Roeloffs",
  "Feddersen",
  "Abelsen",
  "Christiansen",
  "Thomsen",
  "Matthiesen",
  "Lützen",
  "Ocke",
  "Riewerts",
  "Bohn",
  "Gerrets",
  "Simons",
  "Andresen",
];
const WHOSE: &str = "Abelsen";
const HARBOURS: [&str; 5] = ["Wyk", "Husum", "Amrum", "Dagebüll", "Hooge"];

fn parcels() -> Vec<Parcel> {
  let parcel = |(place, whose): (usize, &&'static str)| Parcel {
    number: 1101 + place,
    whose,
    harbour: HARBOURS[place * 3 % HARBOURS.len()],
    grams: 180 + (place + 1) * 617 % 1021 * 7,
    state: if *whose == WHOSE || place % 3 == 0 { FROM } else { TO },
  };
  NAMES.iter().enumerate().map(parcel).collect()
}

fn table(parcels: &[Parcel]) -> String {
  let line = |parcel: &Parcel| {
    let Parcel {
      number,
      whose,
      harbour,
      grams,
      state,
    } = parcel;
    format!("{number},{whose},{harbour},{grams},{state}\n")
  };
  format!("{HEAD}\n{}", parcels.iter().map(line).collect::<String>())
}

fn paid() -> Vec<Parcel> {
  let mut parcels = parcels();
  for parcel in parcels.iter_mut().filter(|parcel| parcel.whose == WHOSE) {
    parcel.state = TO;
  }
  parcels
}

fn list(folder: &Path) -> App {
  App::small(&LIST, &folder.join(APP))
}

pub struct Sort;

impl Task for Sort {
  fn name(&self) -> &'static str {
    "Table: sort it and change a cell"
  }

  fn apps(&self, folder: &Path) -> Vec<App> {
    vec![list(folder)]
  }

  fn prepare(&self, folder: &Path) -> io::Result<()> {
    fs::create_dir(folder.join(APP))?;
    fs::write(folder.join(APP).join("parcels.csv"), table(&parcels()))
  }

  fn wants(&self, _: &Path) -> String {
    format!(
      "It is a list of parcels. The one for {WHOSE} has been paid now, so change its `State` from `{FROM}` to `{TO}`. Sort the \
       list by weight in `Grams`, the heaviest first, and then save it, for it is saved in the order that it shows."
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    let saved = text_in(&folder.join(APP).join("saved.csv")).ok_or("The list was not saved.")?;
    let mut expected = paid();
    expected.sort_by_key(|parcel| std::cmp::Reverse(parcel.grams));
    let expected = table(&expected);
    if saved == expected.trim_end() {
      return Ok(());
    }
    let sorted = |text: &str| {
      let mut lines: Vec<String> = text.trim_end().lines().map(str::to_owned).collect();
      lines.sort();
      lines
    };
    Err(match sorted(&saved) {
      lines if lines == sorted(&expected) => "It was not saved with the heaviest first.".into(),
      lines if lines == sorted(&table(&parcels())) => format!("The parcel for {WHOSE} is as it was."),
      _ => "Not the right cell was changed, or not to the right word.".into(),
    })
  }

  fn script(&self, folder: &Path) -> Option<String> {
    let constants = [("WHOSE", WHOSE), ("FROM", FROM), ("TO", TO)];
    let constants = constants.map(|(name, value)| format!("const {name} = \"{value}\";\n"));
    let app = list(folder).in_a_script();
    Some(format!("{FIND}const APP = {app};\n{}{SORT}", constants.concat()))
  }
}

#[cfg(test)]
mod tests {
  use std::collections::BTreeSet;

  use super::*;

  fn judge(saved: Option<Vec<Parcel>>) -> Result<(), String> {
    let folder = tempfile::tempdir().unwrap();
    Sort.prepare(folder.path()).unwrap();
    if let Some(saved) = saved {
      let saved = table(&saved).replace('\n', "\r\n");
      fs::write(folder.path().join(APP).join("saved.csv"), saved).unwrap();
    }
    Sort.judge(folder.path(), "Done.")
  }

  fn by_weight(mut parcels: Vec<Parcel>) -> Vec<Parcel> {
    parcels.sort_by_key(|parcel| std::cmp::Reverse(parcel.grams));
    parcels
  }

  #[test]
  fn prove_computer_wants_the_list_sorted_and_the_right_cell_changed() {
    assert_eq!(judge(Some(by_weight(paid()))), Ok(()));
    assert!(judge(None).unwrap_err().contains("not saved"));
    assert!(judge(Some(paid())).unwrap_err().contains("heaviest first"));
    let mut lightest_first = by_weight(paid());
    lightest_first.reverse();
    assert!(judge(Some(lightest_first)).unwrap_err().contains("heaviest first"));
    assert!(judge(Some(by_weight(parcels()))).unwrap_err().contains("as it was"));
    // The row above it, once the list has been sorted anew under the pointer.
    let mut another = by_weight(parcels());
    let place = another
      .iter()
      .position(|parcel| parcel.whose != WHOSE && parcel.state == FROM);
    another[place.unwrap()].state = TO;
    assert!(judge(Some(another)).unwrap_err().contains("right cell"));
  }

  #[test]
  fn prove_computer_has_a_list_in_which_the_parcel_is_out_of_sight_and_the_order_is_clear() {
    let parcels = parcels();
    let place = parcels.iter().position(|parcel| parcel.whose == WHOSE).unwrap();
    // The window shows about 18 of them.
    assert!(place > 25, "{place}");
    assert_eq!(parcels.iter().map(|parcel| parcel.whose).min(), Some(WHOSE));
    let weights: BTreeSet<_> = parcels.iter().map(|parcel| parcel.grams).collect();
    let names: BTreeSet<_> = parcels.iter().map(|parcel| parcel.whose).collect();
    assert_eq!((weights.len(), names.len()), (parcels.len(), parcels.len()));
  }
}
