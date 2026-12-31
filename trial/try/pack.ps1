# Puts together what each of the two computers needs, from what is built. An identity that is there stays.
$trial = Split-Path $PSScriptRoot
$built = Join-Path $trial '..\..\..\..\target\debug'
foreach ($pc in 'pc-a', 'pc-b') {
  $to = Join-Path $trial "target\$pc"
  New-Item -ItemType Directory -Force "$to\bin" | Out-Null
  Copy-Item "$PSScriptRoot\$pc.cmd" $to -Force
  Copy-Item "$trial\target\release\remote.exe", "$built\simpleharness-practice.exe", "$built\simpleharness-pdf.exe" "$to\bin" -Force
}
Copy-Item "$built\simpleharness.exe" "$trial\target\pc-a\bin" -Force
$b = "$trial\target\pc-b"
Compress-Archive -Path "$b\bin", "$b\pc-b.cmd" -DestinationPath "$b.zip" -Force
Get-Item "$b.zip" | ForEach-Object { "$($_.FullName) $([int]($_.Length / 1MB)) MB" }
