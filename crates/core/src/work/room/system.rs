//! Which Windows this is.

/// `Windows 11`. That calls itself 10 as well, and only its build tells the two apart.
pub fn name() -> &'static str {
  match build() {
    Some(22_000..) => "Windows 11",
    Some(_) => "Windows 10",
    None => "Windows",
  }
}

fn build() -> Option<u32> {
  /// `OSVERSIONINFOW`. In windows-sys it is behind a feature that nothing else here needs.
  #[repr(C)]
  struct Version {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    service_pack: [u16; 128],
  }

  #[link(name = "ntdll")]
  unsafe extern "system" {
    fn RtlGetVersion(version: *mut Version) -> i32;
  }

  let mut version = Version {
    size: size_of::<Version>() as u32,
    major: 0,
    minor: 0,
    build: 0,
    platform: 0,
    service_pack: [0; 128],
  };
  // SAFETY: it is laid out as Windows wants it, and says how large it is.
  let status = unsafe { RtlGetVersion(&raw mut version) };
  (status == 0).then_some(version.build)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn room_knows_its_windows() {
    assert!(build().is_some_and(|build| build >= 10_240), "{:?}", build());
    assert!(name().starts_with("Windows 1"));
  }
}
