# Runs the tests of a folder with packages on GitHub's Windows as a new person, who is no administrator.
param([Parameter(Mandatory)] [string] $Packages, [Parameter(Mandatory)] [string] $Tests)

$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This adds an account and changes a policy of Windows, so it runs only on GitHub.' }

$name = 'simpleperson'
$folder = Join-Path $env:PUBLIC 'simpleharness-tests'
Remove-Item -Recurse -Force -LiteralPath $folder -ErrorAction Ignore
New-Item -ItemType Directory $folder | Out-Null
Copy-Item -Recurse -LiteralPath $Packages (Join-Path $folder 'packages')
foreach ($part in 'installer', 'scripts') { Copy-Item -Recurse -LiteralPath (Join-Path $PSScriptRoot "..\$part") (Join-Path $folder $part) }
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\Cargo.toml') (Join-Path $folder 'packages')

# On a server Windows Installer refuses whoever is no administrator, unless this says what holds on Windows 11 anyway.
$policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Installer'
New-Item -Force $policy | Out-Null
New-ItemProperty -Force -Path $policy -Name DisableMSI -PropertyType DWord -Value 0 | Out-Null

$python = (Get-Command python).Source
@"
@echo off
set "GITHUB_ACTIONS=true"
set "PYTHONUTF8=1"
set "SMALL_DISK=$env:SMALL_DISK"
set "USERPROFILE=C:\Users\$name"
set "LOCALAPPDATA=C:\Users\$name\AppData\Local"
set "APPDATA=C:\Users\$name\AppData\Roaming"
set "TEMP=C:\Users\$name\AppData\Local\Temp"
set "TMP=%TEMP%"
cd /d "$folder"
"$python" installer\test_package.py run packages $Tests > said.txt 2>&1
echo %errorlevel%> code.txt
"@ | Set-Content -Encoding ascii (Join-Path $folder 'run.cmd')

$password = ConvertTo-SecureString "Aa1!$([guid]::NewGuid())" -AsPlainText -Force
New-LocalUser -Name $name -Password $password | Out-Null
try {
  icacls $folder /grant "${name}:(OI)(CI)M" /T /Q | Out-Null
  $who = [pscredential]::new($name, $password)
  Start-Process -Wait -Credential $who -LoadUserProfile -WorkingDirectory $folder $env:ComSpec "/c `"$folder\run.cmd`""
  if (Test-Path "$folder\said.txt") { Get-Content -Encoding utf8 "$folder\said.txt" }
  if (-not (Test-Path "$folder\code.txt")) { throw 'The tests did not come to their end.' }
  exit [int](Get-Content "$folder\code.txt")
} finally {
  Remove-LocalUser -Name $name
}
