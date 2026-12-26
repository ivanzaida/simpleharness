use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

pub fn fields(of: &Path, names: &[&str]) -> Vec<String> {
  let Some(block) = block(of) else {
    return Vec::new();
  };
  let languages = query(&block, r"\VarFileInfo\Translation").unwrap_or_default();
  let languages = languages.as_chunks::<2>().0;
  let all = languages
    .iter()
    .flat_map(|language| names.iter().map(move |name| (language, name)));
  let texts = all
    .filter_map(|([language, page], name)| query(&block, &format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}")));
  let texts = texts.map(|text| String::from_utf16_lossy(&text).trim_end_matches('\0').trim().to_owned());
  texts.filter(|text| !text.is_empty()).collect()
}

fn block(program: &Path) -> Option<Vec<u16>> {
  let path: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
  // SAFETY: the path ends with a zero, and the block is as large as Windows was told.
  unsafe {
    let size = GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut());
    let mut block = vec![0_u16; size.div_ceil(2) as usize];
    let done = size > 0 && GetFileVersionInfoW(path.as_ptr(), 0, size, block.as_mut_ptr().cast()) != 0;
    done.then_some(block)
  }
}

fn query(block: &[u16], what: &str) -> Option<Vec<u16>> {
  let is_text = what.starts_with(r"\StringFileInfo");
  let what: Vec<u16> = what.encode_utf16().chain([0]).collect();
  let (mut found, mut length): (*mut c_void, u32) = (ptr::null_mut(), 0);
  // SAFETY: `block` is what `GetFileVersionInfoW` has filled, and `what` ends with a zero.
  let done = unsafe { VerQueryValueW(block.as_ptr().cast(), what.as_ptr(), &mut found, &mut length) };
  let begin = (found as usize).checked_sub(block.as_ptr() as usize)? / 2;
  // Of a text it counts the characters, else the bytes.
  let length = if is_text { length } else { length / 2 } as usize;
  // What a file says of itself can be wrong, so nothing is read by the pointer.
  (done != 0).then(|| block.get(begin..begin + length).map(<[u16]>::to_vec))?
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn computer_reads_what_a_file_says_of_itself() {
    let explorer = Path::new(r"C:\Windows\explorer.exe");
    let names = fields(explorer, &["OriginalFilename"]);
    assert!(names[0].to_lowercase().starts_with("explorer.exe"), "{names:?}");
    assert!(!fields(explorer, &["FileDescription"]).is_empty());
    assert!(fields(explorer, &["NoSuchField"]).is_empty());
    assert!(fields(Path::new(r"C:\not there.exe"), &["FileDescription"]).is_empty());
  }
}
