use std::mem;

use super::ServerPlace;

const COVER: &str = "***";

const NAMES: [&str; 13] = [
  "api_key",
  "apikey",
  "auth",
  "bearer",
  "cookie",
  "credential",
  "jwt",
  "key",
  "passphrase",
  "passwd",
  "password",
  "secret",
  "token",
];
const WHOLE_NAMES: [&str; 6] = ["code", "pass", "pat", "pw", "pwd", "sig"];
const HARMLESS: [&str; 3] = ["keyboard", "keyword", "tokenizer"];
const BEGINNINGS: [&str; 15] = [
  "AIza",
  "AKIA",
  "Basic ",
  "Bearer ",
  "eyJ",
  "figd_",
  "gho_",
  "ghp_",
  "github_pat_",
  "glpat-",
  "ntn_",
  "pplx-",
  "sk-",
  "sk_",
  "xox",
];
/// Words that are written as one are rarely this long, and hardly ever have digits between them.
const LONG: usize = 20;

impl ServerPlace {
  /// As a person may see it who does not edit it, for many a key stands in an address or an argument.
  pub fn covered(&self) -> Self {
    let mut covered = self.clone();
    covered.cover();
    covered
  }

  /// What `covered` leaves out. The locked values are not among them.
  pub fn secrets(&self) -> Vec<String> {
    self.clone().cover()
  }

  fn cover(&mut self) -> Vec<String> {
    let mut secrets = Vec::new();
    match self {
      Self::Web { url, .. } => {
        if let Ok(covered) = address(url.as_str(), &mut secrets).parse() {
          *url = covered;
        }
      }
      Self::Program { arguments, .. } => {
        *arguments = cover_arguments(arguments, &mut secrets);
      }
    }
    secrets
  }
}

pub fn may_be_secret(text: &str) -> bool {
  let mut secrets = Vec::new();
  let _ = argument(text, &mut secrets);
  !secrets.is_empty()
}

pub fn names_a_secret(name: &str) -> bool {
  let name = name.trim_start_matches('-').to_lowercase().replace('-', "_");
  let name = name.replace("author_", "").replace("authors", "");
  let is_one = name != "author" && NAMES.iter().any(|part| name.contains(part));
  let is_harmless = || HARMLESS.iter().any(|part| name.contains(part));
  WHOLE_NAMES.contains(&&*name) || is_one && !is_harmless()
}

fn cover_arguments(arguments: &[String], secrets: &mut Vec<String>) -> Vec<String> {
  let mut is_next = false;
  let covered = arguments.iter().map(|text| {
    let is_flag = text.starts_with('-');
    if mem::take(&mut is_next) && !is_flag {
      return cover(text, secrets);
    }
    is_next = is_flag && !text.contains('=') && !text.starts_with("--no-") && names_a_secret(text);
    argument(text, secrets)
  });
  covered.collect()
}

fn argument(text: &str, secrets: &mut Vec<String>) -> String {
  if text.contains("://") {
    // As in `--url=https://…`.
    let begins = text.find("://").and_then(|at| text[..at].rfind(['=', ' ', '"', '\'']));
    let begins = begins.map_or(0, |at| at + 1);
    return format!("{}{}", &text[..begins], address(&text[begins..], secrets));
  }
  if let Some(at) = text.find(['=', ':'])
    && names_a_secret(&text[..at])
    && !text[..at].contains(char::is_whitespace)
  {
    let value = text[at + 1..].trim_start();
    let named = &text[..text.len() - value.len()];
    return format!("{named}{}", cover(value, secrets));
  }
  if is_a_key(text) {
    return cover(text, secrets);
  }
  if text.contains(' ') {
    let words: Vec<String> = text.split(' ').map(str::to_owned).collect();
    return cover_arguments(&words, secrets).join(" ");
  }
  match text.split_once('=') {
    Some((name, value)) if is_a_key(value) => format!("{name}={}", cover(value, secrets)),
    _ => text.to_owned(),
  }
}

fn address(text: &str, secrets: &mut Vec<String>) -> String {
  let Some((scheme, rest)) = text.split_once("://") else {
    return text.to_owned();
  };
  let (rest, fragment) = parted(rest, '#');
  let (rest, query) = parted(rest, '?');
  let (host, path) = parted(rest, '/');
  let host = match host.rsplit_once('@') {
    Some((who, host)) => match who.split_once(':') {
      Some((who, password)) => format!("{who}:{}@{host}", cover(password, secrets)),
      None if is_a_key(who) => format!("{}@{host}", cover(who, secrets)),
      None => format!("{who}@{host}"),
    },
    None => host.to_owned(),
  };
  let path = path.map(|path| {
    let steps = path.split('/').map(|step| match is_a_key(step) {
      true => cover(step, secrets),
      false => step.to_owned(),
    });
    format!("/{}", steps.collect::<Vec<_>>().join("/"))
  });
  let query = query.map(|query| format!("?{}", pairs(query, secrets)));
  let fragment = fragment.map(|fragment| format!("#{}", pairs(fragment, secrets)));
  let ends = [path, query, fragment].into_iter().flatten().collect::<String>();
  format!("{scheme}://{host}{ends}")
}

fn parted(text: &str, at: char) -> (&str, Option<&str>) {
  text
    .split_once(at)
    .map_or((text, None), |(before, after)| (before, Some(after)))
}

fn pairs(query: &str, secrets: &mut Vec<String>) -> String {
  let pairs = query.split('&').map(|pair| match pair.split_once('=') {
    Some((name, value)) if names_a_secret(name) || is_a_key(value) => format!("{name}={}", cover(value, secrets)),
    None if is_a_key(pair) => cover(pair, secrets),
    _ => pair.to_owned(),
  });
  pairs.collect::<Vec<_>>().join("&")
}

fn cover(value: &str, secrets: &mut Vec<String>) -> String {
  // The name of a variable is none.
  if value.is_empty() || value.starts_with("${") && value.ends_with('}') {
    return value.to_owned();
  }
  secrets.push(value.to_owned());
  COVER.to_owned()
}

fn is_a_key(text: &str) -> bool {
  let begins_as_one = BEGINNINGS
    .iter()
    .any(|begins| text.len() > begins.len() + 8 && text.starts_with(begins));
  let is_random = |word: &str| {
    let has = |is: fn(&u8) -> bool| word.as_bytes().iter().any(is);
    word.len() >= LONG && has(u8::is_ascii_digit) && has(u8::is_ascii_alphabetic)
  };
  // An id like 0b9f3c52-6f0e-4c0f-9a57-3f1b5a0d7c11 is one word here.
  let joined = text.replace('-', "");
  let is_an_id = joined.len() == 32 && joined.bytes().all(|byte| byte.is_ascii_hexdigit());
  let mut words = text.split(|letter: char| !letter.is_ascii_alphanumeric());
  begins_as_one || is_an_id || words.any(is_random)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn program(arguments: &[&str]) -> ServerPlace {
    ServerPlace::Program {
      command: "npx".into(),
      arguments: arguments.iter().map(|argument| (*argument).to_owned()).collect(),
      folder: None,
      environment: Vec::new(),
    }
  }

  fn web(url: &str) -> ServerPlace {
    ServerPlace::Web {
      url: url.parse().unwrap(),
      headers: Vec::new(),
      client: None,
    }
  }

  #[test]
  fn secrets_in_arguments_are_covered() {
    for (arguments, expected, secrets) in [
      (&["--api-key", "abc"][..], &["--api-key", "***"][..], &["abc"][..]),
      (&["--token=abc", "x"], &["--token=***", "x"], &["abc"]),
      (&["-e", "GITHUB_TOKEN=abc"], &["-e", "GITHUB_TOKEN=***"], &["abc"]),
      (
        &["--header", "Authorization: Bearer abc"],
        &["--header", "Authorization: ***"],
        &["Bearer abc"],
      ),
      (
        &["postgresql://me:pass@localhost/ferries"],
        &["postgresql://me:***@localhost/ferries"],
        &["pass"],
      ),
      (&["ghp_0123456789"], &["***"], &["ghp_0123456789"]),
      (
        &["--url=https://a.example/?key=abc&page=2"],
        &["--url=https://a.example/?key=***&page=2"],
        &["abc"],
      ),
      (&["/c", "npx x --token abc"], &["/c", "npx x --token ***"], &["abc"]),
    ] {
      let place = program(arguments);
      assert_eq!(place.covered(), program(expected));
      assert_eq!(place.secrets(), secrets, "{arguments:?}");
    }
  }

  #[test]
  fn secrets_in_addresses_are_covered() {
    for (url, expected) in [
      ("https://a.example/mcp?api_key=abc", "https://a.example/mcp?api_key=***"),
      (
        "https://a.example/s/Zm9vYmFyMTIzNDU2Nzg5MA/mcp",
        "https://a.example/s/***/mcp",
      ),
      (
        "https://a.example/0b9f3c52-6f0e-4c0f-9a57-3f1b5a0d7c11",
        "https://a.example/***",
      ),
    ] {
      assert_eq!(web(url).covered(), web(expected));
    }
  }

  #[test]
  fn names_of_secrets_are_known() {
    for name in [
      "Authorization",
      "X-Api-Key",
      "--github-token",
      "PGPASSWORD",
      "sig",
      "SESSION_COOKIE",
    ] {
      assert!(names_a_secret(name), "{name}");
    }
    for name in [
      "Accept",
      "--author",
      "author_name",
      "--port",
      "signal",
      "passive",
      "encoder",
    ] {
      assert!(!names_a_secret(name), "{name}");
    }
  }

  #[test]
  fn what_is_no_secret_stays_as_it_is() {
    for place in [
      web("https://mcp.example.com/mcp?read_only=true&project=ferries"),
      web("http://127.0.0.1:3845/mcp"),
      program(&[
        "-y",
        "@modelcontextprotocol/server-filesystem@2025.8.21",
        r"D:\apps\a b",
      ]),
      program(&["--no-auth", "server.js", "--author=me", "--token", "${TOKEN}"]),
      program(&["chrome-devtools-mcp@latest", "--isolated=true", "--port", "9222"]),
    ] {
      assert_eq!(place.covered(), place);
      assert!(place.secrets().is_empty());
    }
  }
}
