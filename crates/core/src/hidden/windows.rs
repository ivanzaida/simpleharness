use windows::Win32::Globalization::{
  CP_ACP, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
};
use windows::core::PCSTR;

/// A console begins with the first. The second is that of files and of programs that write into a pipe.
const CODE_PAGES: [u32; 2] = [CP_OEMCP, CP_ACP];

/// Some programs take a letter that looks alike for one that is missing, and others `?`.
pub fn in_code_pages(text: &str) -> Vec<Vec<u8>> {
  let wide: Vec<_> = text.encode_utf16().collect();
  let ways = CODE_PAGES
    .into_iter()
    .flat_map(|page| [(page, 0), (page, WC_NO_BEST_FIT_CHARS)]);
  ways.map(|(page, flags)| to_page(&wide, page, flags)).collect()
}

/// As a program shows it that takes UTF-8 for text in a code page.
pub fn misread(text: &str) -> Vec<String> {
  CODE_PAGES
    .iter()
    .map(|page| from_page(text.as_bytes(), *page))
    .collect()
}

fn to_page(wide: &[u16], page: u32, flags: u32) -> Vec<u8> {
  // No letter takes more than four bytes in any code page.
  let mut bytes = vec![0; 4 * wide.len()];
  // SAFETY: both slices carry their own lengths.
  let length = unsafe { WideCharToMultiByte(page, flags, wide, Some(&mut bytes), PCSTR::null(), None) };
  bytes.truncate(usize::try_from(length).unwrap_or_default());
  bytes
}

fn from_page(bytes: &[u8], page: u32) -> String {
  let mut wide = vec![0; 2 * bytes.len()];
  // SAFETY: both slices carry their own lengths.
  let length = unsafe { MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide)) };
  wide.truncate(usize::try_from(length).unwrap_or_default());
  String::from_utf16_lossy(&wide)
}
