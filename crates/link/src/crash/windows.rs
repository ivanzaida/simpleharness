use std::ffi::c_void;
use std::ptr;

use super::Standing;

const DEEPEST: usize = 128;
const DEBUG: usize = 6;
const CODEVIEW: u32 = 2;
const FIRST_OF_WINDOWS_11: u32 = 22_000;

#[link(name = "kernel32")]
unsafe extern "system" {
  fn RtlCaptureStackBackTrace(skip: u32, count: u32, frames: *mut *mut c_void, hash: *mut u32) -> u16;
}

#[link(name = "ntdll")]
unsafe extern "system" {
  fn RtlGetVersion(version: *mut Version) -> i32;
}

unsafe extern "C" {
  #[link_name = "__ImageBase"]
  static BEGINS: u8;
}

#[repr(C)]
struct Version {
  size: u32,
  major: u32,
  minor: u32,
  build: u32,
  platform: u32,
  pack: [u16; 128],
}

pub fn standing() -> Option<Standing> {
  let own = Own::find()?;
  let mut frames = [ptr::null_mut(); DEEPEST];
  // SAFETY: there is room for as many as are asked for, and the hash may be left out.
  let count = unsafe { RtlCaptureStackBackTrace(1, DEEPEST as u32, frames.as_mut_ptr(), ptr::null_mut()) };
  let begins = own.begins as usize;
  let way = frames[..usize::from(count)]
    .iter()
    .filter_map(|frame| (*frame as usize).checked_sub(begins))
    .filter_map(|place| u32::try_from(place).ok().filter(|place| *place < own.size))
    .collect();
  Some(Standing {
    build: own.build(),
    way,
  })
}

pub fn name() -> String {
  let mut version = Version {
    size: size_of::<Version>() as u32,
    major: 0,
    minor: 0,
    build: 0,
    platform: 0,
    pack: [0; 128],
  };
  // SAFETY: it is as large as its `size` says.
  unsafe { RtlGetVersion(&mut version) };
  match version.build {
    build if build >= FIRST_OF_WINDOWS_11 => format!("Windows 11, {build}"),
    build => format!("Windows {}, {build}", version.major),
  }
}

/// Our own program as Windows has laid it into the memory.
struct Own {
  begins: *const u8,
  size: u32,
  head: usize,
}

impl Own {
  fn find() -> Option<Self> {
    let begins = &raw const BEGINS;
    // SAFETY: every program begins with these headers, which stay there and can be read as long as it runs.
    let (head, size) = unsafe {
      let head = begins.add(0x3C).cast::<u32>().read_unaligned() as usize;
      (head, begins.add(head + 24 + 56).cast::<u32>().read_unaligned())
    };
    (size > 0).then_some(Self { begins, size, head })
  }

  fn number(&self, at: usize) -> Option<u32> {
    // SAFETY: it lies within the program, all of whose parts with data can be read.
    let is_inside = at + 4 <= self.size as usize;
    is_inside.then(|| unsafe { self.begins.add(at).cast::<u32>().read_unaligned() })
  }

  fn build(&self) -> Option<String> {
    let directory = self.head + 24 + 112 + 8 * DEBUG;
    let (table, size) = (self.number(directory)? as usize, self.number(directory + 4)? as usize);
    if table == 0 {
      return None;
    }
    let mut entries = (table..table + size).step_by(28);
    entries.find_map(|entry| {
      let record = self.number(entry + 20)? as usize;
      let is_a_pdb = self.number(entry + 12)? == CODEVIEW && self.number(record)?.to_le_bytes() == *b"RSDS";
      is_a_pdb.then(|| self.id(record + 4)).flatten()
    })
  }

  fn id(&self, at: usize) -> Option<String> {
    let (one, two) = (self.number(at)?, self.number(at + 4)?);
    let (three, four) = (self.number(at + 8)?.to_be(), self.number(at + 12)?.to_be());
    let age = self.number(at + 16)?;
    let (two, after) = (two & 0xFFFF, two >> 16);
    let (begins, ends) = (three >> 16, three & 0xFFFF);
    Some(format!(
      "{one:08x}-{two:04x}-{after:04x}-{begins:04x}-{ends:04x}{four:08x}-{age:x}"
    ))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn way_leads_through_our_own_program_and_names_its_build() {
    let standing = standing().unwrap();
    assert!(standing.way.len() > 2);
    assert!(standing.way.iter().all(|place| *place > 0));
    let build = standing.build.unwrap();
    let parts: Vec<_> = build.split('-').map(str::len).collect();
    assert_eq!(parts[..5], [8, 4, 4, 4, 12], "{build}");
    assert_eq!(parts.len(), 6);
  }

  #[test]
  fn id_is_written_as_a_pdb_is_found_by_it() {
    let mut held = Vec::from([0u8; 4]);
    held.extend(0..16u8);
    held.extend(0x1Au32.to_le_bytes());
    let own = Own {
      begins: held.as_ptr(),
      size: held.len() as u32,
      head: 0,
    };
    assert_eq!(own.id(4).unwrap(), "03020100-0504-0706-0809-0a0b0c0d0e0f-1a");
  }

  #[test]
  fn name_has_the_build_of_windows() {
    let name = name();
    assert!(name.starts_with("Windows 1") && !name.ends_with(", 0"), "{name}");
  }
}
