use std::process::Command;
use std::thread;

/// Whatever a program of the runner starts ends with the runner. What `open` has the system start does not.
pub fn opens(address: String) {
  // The system can take its time.
  thread::spawn(move || match Command::new("/usr/bin/open").arg(&address).status() {
    Ok(status) if status.success() => {}
    Ok(status) => tracing::warn!("macOS does not open the chat: {status}"),
    Err(error) => tracing::warn!("macOS does not open the chat: {error}"),
  });
}
