//! The repository can be one of a stranger, so git is only given the text of its settings and never comes near it. That text
//! and the address in it can hold a password: neither goes into an error or a log.

use std::path::{Path, PathBuf};

use simpleharness_link::messages::without_percents;
use simpleharness_link::project::Origin;
use url::Host;

use super::Worktrees;
use super::git::GitError;
use super::repository::{Looked, blocking, top_around};
use crate::tools::path::plain;

const LARGEST_SETTINGS: usize = 1024 * 1024;
const LONGEST_ADDRESS: usize = 2000;
const URL: &str = "remote.origin.url";

/// What an [`Origin`] is made of, as it lies on the disk. It has no `Debug`, for the settings can hold a password.
#[derive(PartialEq, Eq)]
pub struct Written {
  settings: String,
  path: String,
}

impl Worktrees {
  /// Starts no program. `None` without a repository, and where one leads to a share or cannot be read.
  pub async fn written(&self, project: &str) -> Option<Written> {
    let project = PathBuf::from(project);
    blocking(move || Ok(written(&project))).await.ok().flatten()
  }

  pub async fn origin(&self, written: &Written) -> Result<Option<Origin>, GitError> {
    let settings = self.git.settings_written(&written.settings).await?;
    let urls = settings.into_iter().filter(|(name, _)| name == URL);
    // Git fetches from the first.
    let url = urls.filter_map(|(_, url)| url).find(|url| !url.is_empty());
    let address = url.as_deref().and_then(address);
    Ok(address.map(|address| Origin {
      address,
      path: written.path.clone(),
    }))
  }
}

fn written(project: &Path) -> Option<Written> {
  let project = project.canonicalize().ok()?;
  let top = top_around(&project)?;
  let names = project.strip_prefix(top).ok()?.iter().map(|name| name.to_str());
  let path = names.collect::<Option<Vec<_>>>()?.join("/");
  let top = PathBuf::from(plain(top));
  let looked = Looked::open(&top).ok()?;
  let own = looked.git_of(&top).ok()??;
  let common = looked.common_of(&own).ok()?;
  let settings = looked.text(&common.join("config"), LARGEST_SETTINGS)?;
  Some(Written { settings, path })
}

/// `None` for what means something else on another computer, and for what cannot be told apart from a password.
fn address(written: &str) -> Option<String> {
  let written = written.trim();
  let (authority, path, usual_port) = match written.split_once("://") {
    Some((scheme, rest)) => {
      let usual_port = match &*scheme.to_ascii_lowercase() {
        "https" => 443,
        "http" => 80,
        "ssh" | "git+ssh" | "ssh+git" => 22,
        "git" => 9418,
        _ => return None,
      };
      let (authority, path) = rest.split_at(rest.find(['/', '?', '#'])?);
      (authority, path, usual_port)
    }
    None => {
      let (authority, path) = like_scp(written)?;
      (authority, path, 22)
    }
  };
  // Behind the host it belongs to a password with a slash in it.
  if path.contains('@') {
    return None;
  }
  let place = authority.rsplit('@').next()?;
  let (host, port) = match place.rsplit_once(':') {
    Some((host, port)) if !port.ends_with(']') => (host, port),
    _ => (place, ""),
  };
  let port = match port {
    "" => usual_port,
    port => port.parse::<u16>().ok()?,
  };
  let host = Host::parse(host).ok().filter(|host| !is_this_computer(host))?;
  let path = match written.contains("://") {
    true => without_percents(path.split(['?', '#']).next()?).filter(|path| !path.contains('@'))?,
    false => path.to_owned(),
  };
  let names: Vec<_> = path
    .split('/')
    .filter(|name| !name.is_empty() && *name != ".")
    .collect();
  let path = names.join("/");
  let path = path.strip_suffix(".git").unwrap_or(&path).trim_end_matches('/');
  let address = match port == usual_port {
    true => format!("{host}/{path}"),
    false => format!("{host}:{port}/{path}"),
  };
  (!path.is_empty() && address.len() <= LONGEST_ADDRESS).then_some(address)
}

/// `git@github.com:kim/app`, and no path of a disk, such as `C:\code\app` or `./a:b`.
fn like_scp(written: &str) -> Option<(&str, &str)> {
  let before_a_slash = written.split('/').next()?;
  let begins = before_a_slash.rfind('@').map_or(0, |at| at + 1);
  // `[git@github.com:22]:kim/app`, which nobody writes.
  if begins > 0 && written.starts_with('[') {
    return None;
  }
  let place = &written[begins..];
  let ends = match place.starts_with('[') {
    true => place.find("]:")? + 1,
    false => place.find(':')?,
  };
  let (host, path) = (&place[..ends], &place[ends + 1..]);
  let is_a_host = host.len() > 1 && !host.contains(['/', '\\']);
  // `ext::` and its like name a program that git would start.
  (is_a_host && !path.starts_with(':')).then_some((host, path))
}

fn is_this_computer(host: &Host) -> bool {
  match host {
    Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
    Host::Ipv4(ip) => ip.is_loopback() || ip.is_unspecified(),
    Host::Ipv6(ip) => ip.is_loopback() || ip.is_unspecified(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn origin_is_one_however_it_is_written() {
    for written in [
      "git@github.com:kim/app.git",
      "github.com:kim/app",
      "git@github.com:/kim/app",
      "ssh://git@github.com/kim/app",
      "ssh://git@github.com:22/kim/app.git",
      "git+ssh://git@github.com/kim/app",
      "git://github.com/kim/app",
      "http://github.com:80/kim/app",
      "https://github.com/kim/app",
      "https://github.com/kim/app.git/",
      "https://github.com:443//kim/./app/.git",
      "https://github.com:/kim/%61pp",
      "HTTPS://GitHub.COM/kim/app",
      " git@GITHUB.com:kim/app.git\n",
    ] {
      assert_eq!(address(written).as_deref(), Some("github.com/kim/app"), "{written}");
    }
    assert_eq!(address("git@[2001:DB8::1]:app"), address("https://[2001:db8::1]/app"));
  }

  #[test]
  fn origin_of_another_port_host_or_fork_is_another() {
    let all = [
      "https://github.com/kim/app",
      "https://github.com/lee/app",
      "https://github.com/kim/App",
      "https://github.com/kim/app/more",
      "https://gitlab.com/kim/app",
      "https://github.com:8443/kim/app",
      "ssh://git@github.com:2222/kim/app",
      "ssh://git@github.com:443/kim/app",
    ];
    let mut addresses: Vec<_> = all.iter().map(|written| address(written).unwrap()).collect();
    addresses.sort();
    addresses.dedup();
    assert_eq!(addresses.len(), all.len(), "{addresses:?}");
  }

  #[test]
  fn origin_has_no_name_password_or_token() {
    for (written, expected) in [
      ("https://kim:secret@github.com/kim/app.git", Some("github.com/kim/app")),
      ("https://secret@github.com/kim/app", Some("github.com/kim/app")),
      (
        "https://kim@work.com:secret@github.com/kim/app",
        Some("github.com/kim/app"),
      ),
      (
        "https://github.com/kim/app.git?token=secret",
        Some("github.com/kim/app"),
      ),
      ("https://github.com/kim/app#secret", Some("github.com/kim/app")),
      (
        "ssh://kim:secret@github.com:2222/kim/app",
        Some("github.com:2222/kim/app"),
      ),
      ("secret@github.com:kim/app", Some("github.com/kim/app")),
      ("kim:secret@github.com:kim/app", Some("github.com/kim/app")),
      // Written wrong, so that a part of the password stands where the path does.
      ("https://kim:1/secret@github.com/kim/app", None),
      ("https://kim:1/secret%40github.com/kim/app", None),
      ("https://kim:1?secret@github.com/kim/app", None),
      ("https://kim:1#secret@github.com/kim/app", None),
      ("https://kim:secret/1@github.com/kim/app", None),
      ("kim:1/secret@github.com:kim/app", None),
      ("kim:secret@github.com/kim/app", None),
      ("[kim:secret@github.com:22]:kim/app", None),
      ("https://github.com:secret/kim/app", None),
    ] {
      assert_eq!(address(written).as_deref(), expected, "{written}");
    }
  }

  #[test]
  fn origin_on_the_computer_itself_is_none() {
    let long = format!("https://github.com/{}", "a".repeat(LONGEST_ADDRESS));
    for written in [
      "",
      "/srv/git/app.git",
      "../app",
      "./a:b",
      "~/app",
      r"C:\code\app",
      "C:/code/app",
      r"\\server\share\app",
      "//server/share/app",
      "file:///srv/git/app.git",
      "file://server/app",
      "http://localhost:3000/kim/app",
      "http://git.localhost/kim/app",
      "git@localhost:kim/app",
      "ssh://127.0.0.1/kim/app",
      "ssh://[::1]/kim/app",
      "ext::sh -c evil",
      "ext::ssh://github.com/kim/app",
      "https://github.com",
      "https://github.com/.git",
      "https:///kim/app",
      "https://git hub.com/kim/app",
      "https://github.com/%ff",
      &long,
    ] {
      assert_eq!(address(written), None, "{written}");
    }
  }
}
