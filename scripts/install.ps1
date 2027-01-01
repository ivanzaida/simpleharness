<#
Builds simpleharness as a person uses it and installs it, without an administrator. Run it again to update.

  .\scripts\install.ps1                    into %LOCALAPPDATA%\Programs\simpleharness
  .\scripts\install.ps1 -Folder D:\apps    into D:\apps\simpleharness

Chats, keys and settings stay as they are, also those in `data` beside the programs.
#>
param([string] $Folder = (Join-Path $env:LOCALAPPDATA 'Programs'))

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$to = Join-Path $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Folder) 'simpleharness'
$programs = 'simpleharness', 'simpleharness-runner', 'simpleharness-pdf', 'simpleharness-hands', 'simpleharness-remote'

if (-not (Get-Command cargo -ErrorAction Ignore)) { throw 'Rust is missing. Install it from https://rustup.rs and try again.' }

Write-Host 'Building. The first time takes some minutes.'
$bins = $programs | ForEach-Object { '--bin', $_ }
Push-Location -LiteralPath $root
try {
  cargo build --release --locked --no-default-features --package simpleharness --package simpleharness-core @bins
  if ($LASTEXITCODE) { throw 'It cannot be built; see above. Nothing was installed.' }
} finally { Pop-Location }

$files = [ordered]@{}
foreach ($program in $programs) { $files["$program.exe"] = Join-Path $root "target\release\$program.exe" }
$files['simpleharness.png'] = Join-Path $root 'designs\icon\256.png'
$files['LICENSE'] = Join-Path $root 'LICENSE'
$files['THIRD-PARTY-LICENCES.txt'] = Join-Path $root 'THIRD-PARTY-LICENCES.txt'

foreach ($source in $files.Values) {
  if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
    throw "Missing source file: $source. Nothing was installed."
  }
}

# Whatever ends the runner ends the work of agents, so that is left to the person.
$running = Get-Process -Name $programs -ErrorAction Ignore | Where-Object { $_.Path -and (Split-Path $_.Path) -eq $to }
$others = $running | Where-Object { $_.Name -ne 'simpleharness-remote' }
if ($others) {
  throw "simpleharness is still running: $(($others.Name | Sort-Object -Unique) -join ', '). Close it with everything it does, then run this again. Nothing was changed."
}
# This one has no window that could be closed. The next window starts it again.
if ($running) {
  $running | Stop-Process -Force
  $running | Wait-Process -Timeout 10
}

New-Item -ItemType Directory -Force $to | Out-Null
$done = @()
try {
  foreach ($name in $files.Keys) {
    $place = Join-Path $to $name
    if (Test-Path -LiteralPath $place) { Move-Item -Force -LiteralPath $place -Destination "$place.old" }
    $done += $place
    Copy-Item -LiteralPath $files[$name] -Destination $place
  }
} catch {
  # All of the old version or all of the new one, never some of each.
  foreach ($place in $done) {
    Remove-Item -Force -LiteralPath $place -ErrorAction Ignore
    if (Test-Path -LiteralPath "$place.old") { Move-Item -Force -LiteralPath "$place.old" -Destination $place }
  }
  throw
}
foreach ($place in $done) { Remove-Item -Force -LiteralPath "$place.old" -ErrorAction Ignore }

$program = Join-Path $to 'simpleharness.exe'
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'simpleharness.lnk'))
$shortcut.TargetPath = $program
$shortcut.WorkingDirectory = $to
$shortcut.Save()

Write-Host "Installed: $program"
Write-Host 'It is in the Start menu as simpleharness.'
