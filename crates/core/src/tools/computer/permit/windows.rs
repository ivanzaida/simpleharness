use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

pub fn opened(program: &Path) -> Option<File> {
  File::options()
    .read(true)
    .share_mode(FILE_SHARE_READ)
    .open(program)
    .ok()
}
