use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::process::{Launch, find};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
  #[default]
  PowerShell,
  Bash,
}

impl Shell {
  pub fn name(self) -> &'static str {
    match self {
      Self::PowerShell => "PowerShell",
      Self::Bash => "Git Bash",
    }
  }
}

#[derive(Clone, Debug)]
pub struct Shells {
  pub powershell: PathBuf,
  pub bash: Option<PathBuf>,
}

/// PowerShell 5.1 takes its start folder for a pattern, `[slug]` for `s`. An unset exit code fails in strict mode.
/// A byte order mark would arrive as input. A line of its own, so that PowerShell does not repeat it in its errors.
const BEFORE_POWERSHELL: &str = "[Console]::OutputEncoding=[Console]::InputEncoding=$OutputEncoding=\
                                 New-Object Text.UTF8Encoding $false;$ProgressPreference='SilentlyContinue';\
                                 Set-Location -LiteralPath ([Environment]::CurrentDirectory) -ErrorAction Stop;\
                                 $LASTEXITCODE=0;try{Invoke-Expression $env:SIMPLEHARNESS_EXIT_CODE}catch{};\
                                 $env:SIMPLEHARNESS_EXIT_CODE=$env:SIMPLEHARNESS_EXIT_CODE_CUT=$null\n";
/// Not on the command line: that has little room left, and where PowerShell allows no classes, one before the command would
/// keep it from running.
const EXIT_CODE: &str = "SIMPLEHARNESS_EXIT_CODE";
const CUT_IS_NO_FAILURE: &str = "\
class SimpleharnessExitCode : Management.Automation.ArgumentTransformationAttribute {
  static [string] $wasCut = $env:SIMPLEHARNESS_EXIT_CODE_CUT
  [object] Transform([Management.Automation.EngineIntrinsics] $engine, [object] $code) {
    if ($code -eq -1) {
      try {
        if ([scriptblock]::Create([SimpleharnessExitCode]::wasCut).InvokeReturnAsIs($engine)) { return 0 }
      } catch {}
    }
    return $code
  }
}
[SimpleharnessExitCode()] $global:LASTEXITCODE = 0";
/// Windows writes a script that looks into private fields into the person's event log. So it is apart, and runs only after -1.
const EXIT_CODE_CUT: &str = "SIMPLEHARNESS_EXIT_CODE_CUT";
/// Once `Select-Object -First` has enough, PowerShell 5.1 ends the program before it with -1 and takes that for a failure.
/// It ends one in the same way after an error, and only its own fields tell these two and a program's own -1 apart.
const WAS_CUT: &str = "\
param($engine)
$own = 'Instance, NonPublic, GetField, GetProperty'
$program = $engine
foreach ($name in '_context', 'CurrentCommandProcessor') {
  $program = $program.GetType().InvokeMember($name, $own, $null, $program, $null)
}
if (-not $program.GetType().InvokeMember('stopped', $own, $null, $program, $null)) { return $false }
$pipelines = $program
foreach ($name in 'commandRuntime', 'PipelineProcessor', 'localPipeline', 'Stopper', '_stack') {
  $pipelines = $pipelines.GetType().InvokeMember($name, $own, $null, $pipelines, $null)
}
# From the inner to the outer: in `function f { git log }; f | select -First 1` only the outer one knows why.
foreach ($pipeline in $pipelines) {
  $end = $pipeline.GetType().InvokeMember('firstTerminatingError', $own, $null, $pipeline, $null)
  if (-not $end -or $end.SourceException -is [Management.Automation.PipelineStoppedException]) { continue }
  if ($end.SourceException.GetType().Name -ne 'StopUpstreamCommandsException') { return $false }
  $process = $program.GetType().InvokeMember('nativeProcess', $own, $null, $program, $null)
  # PowerShell looks at it once more for what `$?` says.
  $null = $process.GetType().InvokeMember('exitCode', 'Instance, NonPublic, SetField', $null, $process, 0)
  return $true
}
return $false";
/// `exit` would lose what PowerShell still holds back, such as a table. Where stderr is redirected, 5.1 takes each
/// line in it for a failure, so the exit code counts. Two line ends: the command may end with a comment or with "`".
const AFTER_POWERSHELL: &str = "\n\nif($? -or $LASTEXITCODE -or ($Error.Count -and \
                                $Error[0].FullyQualifiedErrorId -like 'NativeCommandError*'))\
                                {$Host.SetShouldExit($LASTEXITCODE)}else{$Host.SetShouldExit(1)}";
/// As an argument, Git Bash would cut it after some 8,190 bytes without a word, and make one backslash of two.
const BASH_COMMAND: &str = "SIMPLEHARNESS_COMMAND";
/// Programs of Windows that Bash starts take the code page of the console.
/// It is one line, so that the line numbers in errors are the command's.
const RUN_BASH_COMMAND: &str =
  r#"eval "unset SIMPLEHARNESS_COMMAND; chcp.com 65001 >/dev/null 2>&1; $SIMPLEHARNESS_COMMAND""#;

const ENVIRONMENT: [(&str, &str); 9] = [
  ("NO_COLOR", "1"),
  ("TERM", "dumb"),
  ("GIT_PAGER", "cat"),
  ("GIT_TERMINAL_PROMPT", "0"),
  ("GCM_INTERACTIVE", "false"),
  ("GIT_EDITOR", "true"),
  // `sequence.editor` in the person's settings goes before `GIT_EDITOR`.
  ("GIT_SEQUENCE_EDITOR", "true"),
  // Into a pipe, Python would write in the code page of the country, and only when it has a lot.
  ("PYTHONIOENCODING", "utf-8"),
  ("PYTHONUNBUFFERED", "1"),
];

impl Shells {
  pub fn find() -> Self {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Self {
      powershell: Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
      bash: find_bash(),
    }
  }

  pub fn names(&self) -> Vec<(&'static str, &'static str)> {
    let mut names = vec![("powershell", "Windows PowerShell 5.1")];
    if self.bash.is_some() {
      names.push(("bash", "Git Bash"));
    }
    names
  }

  pub fn launch(&self, shell: Shell, command: &str, folder: &Path, typing: bool) -> Option<Launch> {
    let launch = match shell {
      Shell::PowerShell => {
        let mut launch = Launch::new(self.powershell.clone(), folder)
          .arg("-NoLogo")
          .arg("-NoProfile");
        if !typing {
          launch = launch.arg("-NonInteractive");
        }
        // No `try` around the command: that would end it at errors after which it goes on now.
        launch
          .arg("-Command")
          .arg(format!("{BEFORE_POWERSHELL}{command}{AFTER_POWERSHELL}"))
          .env(EXIT_CODE, CUT_IS_NO_FAILURE)
          .env(EXIT_CODE_CUT, WAS_CUT)
      }
      Shell::Bash => {
        let launch = Launch::new(self.bash.clone()?, folder)
          .args(["-c", RUN_BASH_COMMAND])
          .env(BASH_COMMAND, command);
        // Without a language it would take each byte of an umlaut for a character.
        match ["LANG", "LC_ALL"].iter().any(|name| std::env::var_os(name).is_some()) {
          true => launch,
          false => launch.env("LANG", "C.UTF-8"),
        }
      }
    };
    Some(where_nobody_answers(launch))
  }
}

pub fn where_nobody_answers(mut launch: Launch) -> Launch {
  for (name, value) in ENVIRONMENT {
    launch = launch.env(name, value);
  }
  // `ssh` would ask at the console, which nobody sees. So it asks a program, and there is none called `false`.
  match std::env::var_os("SSH_ASKPASS") {
    Some(_) => launch,
    None => launch.env("SSH_ASKPASS", "false").env("SSH_ASKPASS_REQUIRE", "force"),
  }
}

/// `bash` in the PATH may be only the one that starts Linux.
fn find_bash() -> Option<PathBuf> {
  let git = find("git").ok();
  let around_git = git.iter().flat_map(|git| git.ancestors().skip(1)).map(Path::to_owned);
  let usual = [("ProgramFiles", "Git"), ("LocalAppData", "Programs\\Git")]
    .into_iter()
    .filter_map(|(variable, folder)| Some(PathBuf::from(std::env::var_os(variable)?).join(folder)));
  around_git
    .chain(usual)
    .map(|folder| folder.join("bin\\bash.exe"))
    .find(|bash| bash.is_file())
}
