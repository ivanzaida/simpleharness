use std::mem;

use url::ParseError;

use super::{ServerPlace, has_mark};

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
const SHELLS: [&str; 10] = [
  "bash",
  "cmd",
  "dash",
  "fish",
  "ksh",
  "nu",
  "powershell",
  "pwsh",
  "sh",
  "zsh",
];
/// Words that are written as one are rarely this long, and hardly ever have digits between them.
const LONG: usize = 20;

impl ServerPlace {
  pub fn covered(&self) -> Self {
    let mut covered = self.clone();
    covered.replace(&mut |_| COVER.to_owned());
    covered.each_mark_covered();
    covered
  }

  /// Those that stand there as they are, and no locked ones.
  pub fn secrets(&self) -> Vec<String> {
    let mut secrets = Vec::new();
    self.clone().replace(&mut |secret| {
      secrets.extend(secrets_among_words(secret));
      secrets.push(secret.to_owned());
      secret.to_owned()
    });
    secrets.retain(|secret| !has_mark(secret));
    secrets
  }

  /// `with` gets each secret in the address or in the arguments, which can hold a [`mark`](super::mark) already.
  pub fn replace_secrets(&mut self, mut with: impl FnMut(&str) -> String) {
    self.replace(&mut with);
  }

  fn replace(&mut self, with: &mut With) {
    match self {
      Self::Web { url, .. } => {
        if let Ok(replaced) = address(url.as_str(), with).parse() {
          *url = replaced;
        }
      }
      Self::Program { command, arguments, .. } => *arguments = all_arguments(arguments, is_shell(command), with),
    }
  }

  fn each_mark_covered(&mut self) {
    let covered = |_: &str| Ok::<_, ParseError>(COVER.to_owned());
    let _ = self.exchange_marks(covered);
  }
}

pub fn is_shell(command: &str) -> bool {
  let name = command.rsplit(['/', '\\']).next().unwrap_or(command).to_lowercase();
  SHELLS.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

type With<'a> = dyn FnMut(&str) -> String + 'a;

pub fn may_be_secret(text: &str) -> bool {
  let mut is_one = has_mark(text);
  argument(text, &mut |secret| {
    is_one = true;
    secret.to_owned()
  });
  is_one
}

pub fn names_a_secret(name: &str) -> bool {
  let name = name.trim_start_matches('-').to_lowercase().replace('-', "_");
  let name = name.replace("author_", "").replace("authors", "");
  let has_whole = || {
    name
      .split(['_', '.'])
      .any(|word| WHOLE_NAMES.contains(&word) && word != "code")
  };
  let is_one = name != "author" && NAMES.iter().any(|part| name.contains(part));
  let is_harmless = || HARMLESS.iter().any(|part| name.contains(part));
  WHOLE_NAMES.contains(&&*name) || has_whole() || is_one && !is_harmless()
}

fn all_arguments(arguments: &[String], is_of_shell: bool, with: &mut With) -> Vec<String> {
  let (mut is_next, mut is_of_shell) = (false, is_of_shell);
  let covered = arguments.iter().map(|text| {
    // A line for a shell, where a password can stand in any place.
    if is_of_shell && has_words(text) {
      is_next = false;
      return with(text);
    }
    is_of_shell |= is_shell(text);
    let is_flag = text.starts_with('-');
    if mem::take(&mut is_next) && !is_flag {
      return cover(text, with);
    }
    is_next = is_flag && !text.contains('=') && !text.starts_with("--no-") && names_a_secret(text);
    argument(text, with)
  });
  covered.collect()
}

fn has_words(text: &str) -> bool {
  text.trim().contains(char::is_whitespace)
}

fn secrets_among_words(text: &str) -> Vec<String> {
  let mut secrets = Vec::new();
  if has_words(text) {
    let plain = text
      .split_whitespace()
      .map(|word| word.trim_matches(['"', '\'']).to_owned());
    // A quote can stand alone as well, as in `don't`, and then only the plain words are right.
    for words in [plain.collect(), quoted_words(text)] {
      all_arguments(&words, false, &mut |secret| {
        secrets.extend(secrets_among_words(secret));
        secrets.push(secret.to_owned());
        secret.to_owned()
      });
    }
  }
  secrets
}

fn quoted_words(text: &str) -> Vec<String> {
  let (mut words, mut word, mut quote) = (Vec::new(), String::new(), None);
  for letter in text.chars() {
    match quote {
      Some(open) if open == letter => quote = None,
      None if matches!(letter, '"' | '\'') => quote = Some(letter),
      None if letter.is_whitespace() => words.push(mem::take(&mut word)),
      _ => word.push(letter),
    }
  }
  words.push(word);
  words.retain(|word| !word.is_empty());
  words
}

fn argument(text: &str, with: &mut With) -> String {
  if text.contains("://") && !has_words(text) {
    // As in `--url=https://…`.
    let begins = text.find("://").and_then(|at| text[..at].rfind(['=', '"', '\'']));
    let begins = begins.map_or(0, |at| at + 1);
    return format!("{}{}", &text[..begins], address(&text[begins..], with));
  }
  if let Some(at) = text.find(['=', ':'])
    && names_a_secret(&text[..at])
    && !text[..at].contains(char::is_whitespace)
  {
    let value = text[at + 1..].trim_start();
    let named = &text[..text.len() - value.len()];
    return format!("{named}{}", cover(value, with));
  }
  if is_a_key(text) || !secrets_among_words(text).is_empty() {
    return with(text);
  }
  match text.split_once('=') {
    Some((name, value)) if is_a_key(value) => format!("{name}={}", cover(value, with)),
    _ => text.to_owned(),
  }
}

fn address(text: &str, with: &mut With) -> String {
  let Some((scheme, rest)) = text.split_once("://") else {
    return text.to_owned();
  };
  let (rest, fragment) = parted(rest, '#');
  let (rest, query) = parted(rest, '?');
  let (host, path) = parted(rest, '/');
  let host = match host.rsplit_once('@') {
    Some((who, host)) => match who.split_once(':') {
      Some((who, password)) => format!("{who}:{}@{host}", cover(password, with)),
      None if is_a_key(who) => format!("{}@{host}", cover(who, with)),
      None => format!("{who}@{host}"),
    },
    None => host.to_owned(),
  };
  let path = path.map(|path| {
    let steps = path.split('/').map(|step| match is_a_key(step) {
      true => cover(step, with),
      false => step.to_owned(),
    });
    format!("/{}", steps.collect::<Vec<_>>().join("/"))
  });
  let query = query.map(|query| format!("?{}", pairs(query, with)));
  let fragment = fragment.map(|fragment| format!("#{}", pairs(fragment, with)));
  let ends = [path, query, fragment].into_iter().flatten().collect::<String>();
  format!("{scheme}://{host}{ends}")
}

fn parted(text: &str, at: char) -> (&str, Option<&str>) {
  text
    .split_once(at)
    .map_or((text, None), |(before, after)| (before, Some(after)))
}

fn pairs(query: &str, with: &mut With) -> String {
  let pairs = query.split('&').map(|pair| match pair.split_once('=') {
    Some((name, value)) if names_a_secret(name) || is_a_key(value) => format!("{name}={}", cover(value, with)),
    None if is_a_key(pair) => cover(pair, with),
    _ => pair.to_owned(),
  });
  pairs.collect::<Vec<_>>().join("&")
}

fn cover(value: &str, with: &mut With) -> String {
  let name = value.strip_prefix("${").and_then(|value| value.strip_suffix('}'));
  // The name of a variable is none.
  if value.is_empty() || name.is_some_and(|name| !name.contains('}')) {
    return value.to_owned();
  }
  with(value)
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
      (&["npx x --token abc"], &["***"], &["abc", "abc", "npx x --token abc"]),
      (&["sh", "-c", "x hunter"], &["sh", "-c", "***"], &["x hunter"]),
    ] {
      let place = program(arguments);
      assert_eq!(place.covered(), program(expected));
      assert_eq!(place.secrets(), secrets, "{arguments:?}");
    }
  }

  #[test]
  fn line_for_a_shell_is_covered_as_a_whole() {
    for line in [
      "npx x https://a.example/mcp --token hunter",
      "npx x --url https://a.example/mcp?a=b --password 'hunter' --port 7",
      "npx x https://me:hunter@a.example/mcp",
      "don't --token hunter",
    ] {
      let mut place = program(&["/c", line]);
      assert!(place.secrets().iter().any(|secret| secret == "hunter"), "{line}");
      assert_eq!(place.covered(), program(&["/c", "***"]));
      let ServerPlace::Program { command, .. } = &mut place else {
        unreachable!()
      };
      *command = r"C:\Windows\System32\CMD.EXE".into();
      let ServerPlace::Program { arguments, .. } = place.covered() else {
        unreachable!()
      };
      assert_eq!(arguments, ["/c", "***"]);
    }
    assert!(
      program(&["--password", "two words"])
        .secrets()
        .contains(&"two words".to_owned())
    );
    let quoted = program(&["x --password \"two words\""]);
    assert!(quoted.secrets().contains(&"two words".to_owned()));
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
  fn locked_values_are_covered_and_are_no_secrets_any_more() {
    let place = program(&["--token", "(locked:0a)", "--x=(locked:1b)", "y"]);
    assert_eq!(place.covered(), program(&["--token", "***", "--x=***", "y"]));
    assert!(place.secrets().is_empty());
    let place = web("https://a.example/(locked:0a)/mcp?key=(locked:1b)");
    assert_eq!(place.covered(), web("https://a.example/***/mcp?key=***"));
    assert!(place.secrets().is_empty());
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
      "--db-pass",
      "GH_PAT",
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
      "--status-code",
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
