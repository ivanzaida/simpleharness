use simpleharness::command_line::{QuoteNotClosed, taken_apart, written};

fn owned(arguments: &[&str]) -> Vec<String> {
  arguments.iter().map(|argument| (*argument).to_owned()).collect()
}

#[test]
fn command_line_is_taken_apart() {
  let lines: &[(&str, &str, &[&str])] = &[
    (
      r#"npx -y @modelcontextprotocol/server-postgres "postgresql://localhost/ferry times""#,
      "npx",
      &[
        "-y",
        "@modelcontextprotocol/server-postgres",
        "postgresql://localhost/ferry times",
      ],
    ),
    (
      r#""C:\Program Files\nodejs\npx.cmd" -y pkg"#,
      r"C:\Program Files\nodejs\npx.cmd",
      &["-y", "pkg"],
    ),
    (
      r"docker run -i --rm -e GITHUB_TOKEN=${TOKEN} ghcr.io/github/github-mcp-server",
      "docker",
      &[
        "run",
        "-i",
        "--rm",
        "-e",
        "GITHUB_TOKEN=${TOKEN}",
        "ghcr.io/github/github-mcp-server",
      ],
    ),
    ("uvx --from='a b' tool", "uvx", &["--from=a b", "tool"]),
    (
      "uvx --from 'git+https://example.com/a b' tool",
      "uvx",
      &["--from", "git+https://example.com/a b", "tool"],
    ),
    (
      r#"node server.js '{"path": "C:\\", "say": "\"hi\""}'"#,
      "node",
      &["server.js", r#"{"path": "C:\\", "say": "\"hi\""}"#],
    ),
    (
      r"C:\Users\O'Brien\server.exe --root=C:\Users\O'Brien\ don't",
      r"C:\Users\O'Brien\server.exe",
      &[r"--root=C:\Users\O'Brien\", "don't"],
    ),
    (
      r#"server --name="two words"more a" "b "it's" "x='y z'""#,
      "server",
      &["--name=two wordsmore", "a b", "it's", "x='y z'"],
    ),
    (
      r#"server \"a\" "C:\a b\\" \\share\x a\\\"b "a\\\"b c" a\\"b c""#,
      "server",
      &[r#""a""#, r"C:\a b\", r"\\share\x", r#"a\"b"#, r#"a\"b c"#, r"a\b c"],
    ),
    (
      r#"server "" '' --empty= --empty="" "{""a"": 1}" """" end"#,
      "server",
      &["", "", "--empty=", "--empty=", r#"{"a": 1}"#, "\"", "end"],
    ),
    ("  npx \t -y\tpkg  ", "npx", &["-y", "pkg"]),
    ("größe 漢字 --ü='é 😀'", "größe", &["漢字", "--ü=é 😀"]),
    (r#""" a"#, "", &["a"]),
    ("", "", &[]),
    (" \t ", "", &[]),
  ];
  for (line, command, arguments) in lines {
    let found = taken_apart(line);
    assert_eq!(found, Ok(((*command).to_owned(), owned(arguments))), "{line}");
  }
}

#[test]
fn command_line_with_an_open_quote_is_refused() {
  for line in [
    r#"npx "a b"#,
    r#"npx a""#,
    r#"npx "a b\""#,
    r#"npx "a"""#,
    "npx 'a b",
    "uvx --from='a b tool",
    r#"npx '"a b""#,
    "\"",
    "'",
  ] {
    assert_eq!(taken_apart(line), Err(QuoteNotClosed), "{line}");
  }
}

#[test]
fn command_line_is_written_as_it_is_typed() {
  let lines: &[(&str, &[&str], &str)] = &[
    (
      "npx",
      &["-y", "server-postgres", "postgresql://localhost/ferry times"],
      r#"npx -y server-postgres "postgresql://localhost/ferry times""#,
    ),
    (
      r"C:\Program Files\nodejs\npx.cmd",
      &["-y", "pkg"],
      r#""C:\Program Files\nodejs\npx.cmd" -y pkg"#,
    ),
    (
      r"C:\Users\O'Brien\server.exe",
      &["--root=C:\\", r"C:\a b\", ""],
      r#"C:\Users\O'Brien\server.exe --root=C:\ "C:\a b\\" """#,
    ),
    (
      "server",
      &["'a'", "b='c'", r#"{"a":1}"#, "a\u{a0}b"],
      "server \"'a'\" \"b='c'\" \"{\\\"a\\\":1}\" \"a\u{a0}b\"",
    ),
    ("", &["a"], r#""" a"#),
    ("", &[], ""),
  ];
  for (command, arguments, line) in lines {
    assert_eq!(written(command, &owned(arguments)), *line);
  }
}

#[test]
fn command_line_is_the_same_there_and_back() {
  const LETTERS: [char; 14] = [
    ' ', '\t', '\n', '"', '"', '\'', '\'', '\\', '\\', '=', 'a', '-', 'ü', '😀',
  ];
  let mut state: u64 = 0x5EED;
  let mut below = |many: usize| {
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    state as usize % many
  };
  for _ in 0..30_000 {
    let count = below(5);
    let mut parts = (0..=count).map(|_| {
      let length = below(9);
      (0..length).map(|_| LETTERS[below(LETTERS.len())]).collect::<String>()
    });
    let command = parts.next().unwrap();
    let arguments: Vec<String> = parts.collect();
    let line = written(&command, &arguments);
    assert_eq!(taken_apart(&line), Ok((command, arguments)), "{line}");
  }
}
