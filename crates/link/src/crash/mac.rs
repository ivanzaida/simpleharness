use super::Standing;

/// Nothing is kept: nobody has what would turn the numbers into places.
pub fn standing() -> Option<Standing> {
  None
}

pub fn name() -> String {
  if cfg!(target_os = "ios") { "iOS" } else { "macOS" }.to_owned()
}
