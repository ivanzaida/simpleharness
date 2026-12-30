//! Where memory is refused or the stack overflows, no panic hook runs. Windows ends the program and keeps a record of it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{env, fs, io};

use simpleharness_link::crash;
use simpleharness_link::fault::{Program, write};

const LOOKED: &str = "faults.looked";
/// Windows cuts the name of the program off.
const BEGIN: &str = "AppCrash_simpleharness.ex";

pub fn report_in(folder: &Path) {
  let archive = env::var_os("ProgramData").map(|data| PathBuf::from(data).join(r"Microsoft\Windows\WER\ReportArchive"));
  let reported = archive.map(|archive| report(folder, &archive, &env::current_exe()?));
  if let Some(Err(error)) = reported {
    tracing::warn!("nobody knows whether Windows has ended the window: {error}");
  }
}

/// The first time there is nothing to begin from, and what is there may be of long ago.
pub fn report(folder: &Path, archive: &Path, program: &Path) -> io::Result<()> {
  let looked = folder.join(LOOKED);
  let since = fs::metadata(&looked).and_then(|looked| looked.modified()).ok();
  fs::create_dir_all(folder)?;
  // Nothing written over nothing would leave the time of the file as it was.
  fs::write(looked, "looked")?;
  let Some(since) = since else { return Ok(()) };
  for record in fs::read_dir(archive)?.flatten() {
    let name = record.file_name().to_string_lossy().into_owned();
    if name.starts_with(BEGIN)
      && let Some(made) = made(&record.path())
      && made > since
      && let Some(code) = code(&record.path(), program)
    {
      let what = format!("ended by Windows with {code}, see {name}");
      // The next start does not look at these again, so what fails for one may not keep the others back.
      if let Err(error) = write(folder, made, Program::Window, &what) {
        tracing::warn!("faults.txt lacks that Windows has ended the window: {error}");
      }
      if let Err(error) = crash::was_ended(folder, Program::Window, made, &code) {
        tracing::warn!("there is no report of a window that Windows has ended: {error}");
      }
    }
  }
  Ok(())
}

fn made(record: &Path) -> Option<SystemTime> {
  fs::metadata(record).and_then(|record| record.modified()).ok()
}

/// `None` for a program of the same name that lies elsewhere.
fn code(record: &Path, program: &Path) -> Option<String> {
  let bytes = fs::read(record.join("Report.wer")).ok()?;
  let units: Vec<u16> = bytes
    .chunks_exact(2)
    .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
    .collect();
  let text = String::from_utf16_lossy(&units);
  let value = |name: &str| {
    let mut lines = text.lines();
    lines.find_map(|line| {
      line
        .trim_start_matches('\u{feff}')
        .strip_prefix(name)?
        .strip_prefix('=')
    })
  };
  if !value("AppPath")?.eq_ignore_ascii_case(program.to_str()?) {
    return None;
  }
  // The names of these are in the language of the person.
  let place = if value("EventType")?.starts_with("BEX") { 7 } else { 6 };
  let is_a_code = |code: &&str| (1..=16).contains(&code.len()) && code.bytes().all(|digit| digit.is_ascii_hexdigit());
  let code = value(&format!("Sig[{place}].Value")).filter(is_a_code);
  Some(code.map_or_else(|| crash::UNKNOWN_CODE.into(), |code| format!("0x{code}")))
}
