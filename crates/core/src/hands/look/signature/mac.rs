use std::path::Path;
use std::ptr::{self, NonNull};

use objc2_core_foundation::{CFArray, CFRetained, CFString, CFType, CFURL};
use objc2_security::{
  SecCSFlags, SecCertificate, SecCode, SecRequirement, SecStaticCode, kSecCSDoNotValidateResources,
  kSecCSSigningInformation, kSecCodeInfoCertificates, kSecCodeInfoTeamIdentifier,
};

const BY_ITS_DEVELOPER: &str = "Developer ID Application: ";
const BY_THE_STORE: &str = "Apple Mac OS Application Signing";
const APPLE_ITSELF: &str = "anchor apple";
/// Whoever makes a certificate for themselves can write any name into it.
const KNOWN_TO_APPLE: &str = "anchor apple generic";

/// It asks nothing of the network, and reads the program but not all pictures that lie beside it.
pub fn of_file(file: &Path) -> Option<String> {
  let code = code_of(file)?;
  if !meets(&code, KNOWN_TO_APPLE) {
    return None;
  }
  if meets(&code, APPLE_ITSELF) {
    return Some("Apple".into());
  }
  let mut about = ptr::null();
  // SAFETY: all that is given outlives the calls, what comes back is ours, and the header says of what types it is.
  let (certificate, team) = unsafe {
    let asked =
      SecCode::copy_signing_information(&code, SecCSFlags(kSecCSSigningInformation), NonNull::from(&mut about));
    let about = CFRetained::from_raw(NonNull::new(about.cast_mut()).filter(|_| asked == 0)?);
    let about = about.cast_unchecked::<CFString, CFType>();
    let team = about.get(kSecCodeInfoTeamIdentifier).and_then(text);
    let all = about.get(kSecCodeInfoCertificates)?.downcast::<CFArray>().ok()?;
    (all.cast_unchecked::<SecCertificate>().get(0)?.subject_summary()?, team)
  };
  Some(signer(&certificate.to_string(), team.as_deref()))
}

fn code_of(file: &Path) -> Option<CFRetained<SecStaticCode>> {
  let url = match file.is_dir() {
    true => CFURL::from_directory_path(file)?,
    false => CFURL::from_file_path(file)?,
  };
  let mut code = ptr::null();
  // SAFETY: all that is given outlives the call, and what comes back is ours.
  unsafe {
    let asked = SecStaticCode::create_with_path(&url, SecCSFlags::empty(), NonNull::from(&mut code));
    Some(CFRetained::from_raw(
      NonNull::new(code.cast_mut()).filter(|_| asked == 0)?,
    ))
  }
}

fn meets(code: &SecStaticCode, demand: &str) -> bool {
  let mut wanted = ptr::null_mut();
  // SAFETY: all that is given outlives the calls, and what comes back is ours.
  unsafe {
    let demand = CFString::from_str(demand);
    let asked = SecRequirement::create_with_string(&demand, SecCSFlags::empty(), NonNull::from(&mut wanted));
    let Some(wanted) = NonNull::new(wanted).filter(|_| asked == 0) else {
      return false;
    };
    let wanted = CFRetained::from_raw(wanted);
    code.check_validity(SecCSFlags(kSecCSDoNotValidateResources), Some(&wanted)) == 0
  }
}

fn text(value: CFRetained<CFType>) -> Option<String> {
  Some(value.downcast_ref::<CFString>()?.to_string())
}

fn signer(certificate: &str, team: Option<&str>) -> String {
  if let Some(name) = certificate.strip_prefix(BY_ITS_DEVELOPER) {
    return name.into();
  }
  let name = if certificate == BY_THE_STORE {
    "Mac App Store"
  } else {
    certificate
  };
  match team {
    Some(team) => format!("{name} ({team})"),
    None => name.into(),
  }
}

pub fn of_package(_: &str) -> Option<String> {
  None
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::hands::mac::bundle;

  #[test]
  fn look_knows_who_has_signed_an_app() {
    assert_eq!(of_file(&bundle::finder()).as_deref(), Some("Apple"));
    assert_eq!(of_file(Path::new("/etc/hosts")), None);
    assert_eq!(of_file(Path::new("/not/there.app")), None);
    assert_eq!(
      signer("Developer ID Application: Ada (TEAM)", Some("TEAM")),
      "Ada (TEAM)"
    );
    assert_eq!(
      signer("Apple Mac OS Application Signing", Some("TEAM")),
      "Mac App Store (TEAM)"
    );
  }
}
