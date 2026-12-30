use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;

use windows::ApplicationModel::PackageSignatureKind;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Security::Cryptography::Catalog::{
  CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2, CryptCATAdminEnumCatalogFromHash,
  CryptCATAdminReleaseCatalogContext, CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
};
use windows::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
use windows::Win32::Security::WinTrust::{
  WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
  WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
  WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
  WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::hands::look::installed::package;

const SHA256: usize = 32;

/// It asks nothing of the network.
pub fn of_file(file: &Path) -> Option<String> {
  let path = HSTRING::from(file);
  let mut about = WINTRUST_FILE_INFO {
    cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
    pcwszFilePath: PCWSTR(path.as_ptr()),
    ..Default::default()
  };
  let mut trust = WINTRUST_DATA {
    dwUnionChoice: WTD_CHOICE_FILE,
    Anonymous: WINTRUST_DATA_0 { pFile: &mut about },
    ..Default::default()
  };
  // SAFETY: `about` and the path in it outlive the call.
  let signer = unsafe { signer(&mut trust) };
  signer.or_else(|| in_a_catalog(&path, &File::open(file).ok()?))
}

/// Most files of Windows have no signature inside them: their hashes are in a signed list.
fn in_a_catalog(path: &HSTRING, file: &File) -> Option<String> {
  let handle = HANDLE(file.as_raw_handle());
  let mut lists = 0;
  let mut hash = [0; SHA256];
  let mut length = hash.len() as u32;
  // SAFETY: the buffers are as long as is said, and each context is released once, after its last use.
  unsafe {
    CryptCATAdminAcquireContext2(&mut lists, None, w!("SHA256"), None, None).ok()?;
    let hashed = CryptCATAdminCalcHashFromFileHandle2(lists, handle, &mut length, Some(hash.as_mut_ptr()), None);
    let found = match hashed {
      Ok(()) => CryptCATAdminEnumCatalogFromHash(lists, &hash[..length as usize], None, None),
      Err(_) => 0,
    };
    let signer = (found != 0).then(|| in_this_catalog(path, handle, lists, found, &mut hash[..length as usize]));
    if found != 0 {
      let _ = CryptCATAdminReleaseCatalogContext(lists, found, 0);
    }
    let _ = CryptCATAdminReleaseContext(lists, 0);
    signer.flatten()
  }
}

/// # Safety
/// `lists` and `found` are contexts that are not released yet.
unsafe fn in_this_catalog(path: &HSTRING, file: HANDLE, lists: isize, found: isize, hash: &mut [u8]) -> Option<String> {
  let mut catalog = CATALOG_INFO {
    cbStruct: size_of::<CATALOG_INFO>() as u32,
    ..Default::default()
  };
  // SAFETY: that is what the caller has promised.
  unsafe { CryptCATCatalogInfoFromContext(found, &mut catalog, 0) }.ok()?;
  // The name of an entry is the hash in hexadecimal.
  let entry: String = hash.iter().map(|byte| format!("{byte:02X}")).collect();
  let entry = HSTRING::from(entry);
  let mut about = WINTRUST_CATALOG_INFO {
    cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
    pcwszCatalogFilePath: PCWSTR(catalog.wszCatalogFile.as_ptr()),
    pcwszMemberTag: PCWSTR(entry.as_ptr()),
    pcwszMemberFilePath: PCWSTR(path.as_ptr()),
    hMemberFile: file,
    pbCalculatedFileHash: hash.as_mut_ptr(),
    cbCalculatedFileHash: hash.len() as u32,
    hCatAdmin: lists,
    ..Default::default()
  };
  let mut trust = WINTRUST_DATA {
    dwUnionChoice: WTD_CHOICE_CATALOG,
    Anonymous: WINTRUST_DATA_0 { pCatalog: &mut about },
    ..Default::default()
  };
  // SAFETY: `about` and all that it points to outlive the call.
  unsafe { signer(&mut trust) }
}

/// # Safety
/// `trust` says of what kind its union is, and that is there for as long as this runs.
unsafe fn signer(trust: &mut WINTRUST_DATA) -> Option<String> {
  trust.cbStruct = size_of::<WINTRUST_DATA>() as u32;
  trust.dwUIChoice = WTD_UI_NONE;
  trust.fdwRevocationChecks = WTD_REVOKE_NONE;
  trust.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;
  trust.dwStateAction = WTD_STATEACTION_VERIFY;
  let nobody = HWND(ptr::without_provenance_mut(usize::MAX));
  let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
  // SAFETY: the caller has promised that `trust` is whole. What it was found to be is there until it is closed.
  unsafe {
    let trust: *mut WINTRUST_DATA = trust;
    let is_valid = WinVerifyTrust(nobody, &mut action, trust.cast::<c_void>()) == 0;
    let name = is_valid.then(|| {
      let found = WTHelperProvDataFromStateData((*trust).hWVTStateData);
      let signer = (!found.is_null()).then(|| WTHelperGetProvSignerFromChain(found, 0, false, 0));
      let signer = signer.filter(|signer| !signer.is_null())?;
      let certificate = WTHelperGetProvCertFromChain(signer, 0);
      let certificate = (!certificate.is_null()).then(|| (*certificate).pCert)?;
      let mut name = [0; 256];
      let length = CertGetNameStringW(certificate, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name));
      // With the zero at the end, so 1 is an empty name.
      (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
    });
    (*trust).dwStateAction = WTD_STATEACTION_CLOSE;
    WinVerifyTrust(nobody, &mut action, trust.cast::<c_void>());
    name.flatten()
  }
}

/// Windows has looked at the signature of a package when it was installed, and holds that nothing in it is changed.
pub fn of_package(app_id: &str) -> Option<String> {
  let package = package(app_id)?;
  let kind = package.SignatureKind().ok()?;
  if [PackageSignatureKind::None, PackageSignatureKind::Developer].contains(&kind) {
    return None;
  }
  let publisher = package.Id().ok()?.Publisher().ok()?.to_string();
  common_name(&publisher)
}

/// `CN="Contoso, Ltd.", O=...`
fn common_name(publisher: &str) -> Option<String> {
  let name = publisher.split_once("CN=")?.1;
  let name = match name.strip_prefix('"') {
    Some(quoted) => quoted.split('"').next(),
    None => name.split(',').next(),
  };
  name.map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
  use std::env;

  use super::*;
  use crate::hands::look::whose::windows_folder;

  #[test]
  fn look_reads_who_has_signed_a_file() {
    let windows = windows_folder();
    assert_eq!(
      of_file(&windows.join("explorer.exe")).as_deref(),
      Some("Microsoft Windows")
    );
    // This one has its hash in a list.
    assert_eq!(
      of_file(&windows.join(r"System32\cmd.exe")).as_deref(),
      Some("Microsoft Windows")
    );
    assert_eq!(of_file(&env::current_exe().unwrap()), None);
    assert_eq!(of_file(&windows.join("not there.exe")), None);
  }

  #[test]
  fn look_reads_the_name_in_a_certificate() {
    let name = |publisher| common_name(publisher);
    assert_eq!(name("CN=Contoso, O=Contoso, C=US").as_deref(), Some("Contoso"));
    assert_eq!(
      name("O=x, CN=\"Contoso, Ltd.\", C=US").as_deref(),
      Some("Contoso, Ltd.")
    );
    assert_eq!(name("O=x"), None);
  }
}
