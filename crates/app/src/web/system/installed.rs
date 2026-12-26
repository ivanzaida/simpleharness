use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::{PCWSTR, w};

/// Microsoft names these two: installed for everybody, which a program of 32 bits does, and for one person.
const PLACES: [(HKEY, PCWSTR); 2] = [
  (
    HKEY_LOCAL_MACHINE,
    w!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
  ),
  (
    HKEY_CURRENT_USER,
    w!(r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
  ),
];

pub fn is_webview2_there() -> bool {
  // What was removed again can leave an entry without a version.
  PLACES
    .iter()
    .filter_map(|(key, below)| version(*key, *below))
    .any(|version| !matches!(&*version, "" | "0.0.0.0"))
}

fn version(key: HKEY, below: PCWSTR) -> Option<String> {
  let mut said = [0_u16; 64];
  let mut bytes = size_of_val(&said) as u32;
  // SAFETY: both texts end with a zero, and Windows writes no more than this many bytes.
  let done = unsafe {
    RegGetValueW(
      key,
      below,
      w!("pv"),
      RRF_RT_REG_SZ,
      None,
      Some(said.as_mut_ptr().cast()),
      Some(&mut bytes),
    )
  };
  let length = said.iter().position(|unit| *unit == 0)?;
  (done == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&said[..length]))
}
