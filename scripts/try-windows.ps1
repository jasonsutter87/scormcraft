# scripts/try-windows.ps1 FOLDER: installs, opens, updates and removes the setup .exe in FOLDER, and opens the zip's copy.
$ErrorActionPreference = 'Stop'
$out = Resolve-Path $args[0]
$setup = "$out\SCORMCraft-windows-x64-setup.exe"
$dir = "$env:LOCALAPPDATA\Programs\SCORMCraft"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SCORMCraft-setup'
$env:SCORMCRAFT_DATA_DIR = "$env:RUNNER_TEMP\scormcraft-data"

function Check($what, $ok) { if ($ok) { "ok    $what" } else { throw "FAILED: $what" } }
function Run($file, $with) {
  $p = Start-Process $file -ArgumentList $with -PassThru
  if (-not $p.WaitForExit(120000)) { throw "$file $with didn't finish" }
  $p.ExitCode
}
function Open($exe) {
  $p = Start-Process $exe -PassThru
  Start-Sleep 12
  if ($p.HasExited) { throw "$exe closed by itself with $($p.ExitCode)" }
  $p
}
function Running { @(Get-Process SCORMCraft -ErrorAction SilentlyContinue) }

Check 'it installs without questions' ((Run $setup '/S') -eq 0)
Check 'the program is there' (Test-Path "$dir\SCORMCraft.exe")
Check 'Windows lists it' ((Get-ItemProperty $key).DisplayName -eq 'SCORMCraft')
Check 'it is not opened by itself' ((Running).Count -eq 0)

$app = Open "$dir\SCORMCraft.exe"
Check 'it opens, and keeps its data apart' (Test-Path "$env:SCORMCRAFT_DATA_DIR\*")

# As the updater does: the installer starts, then the app closes.
$old = (Get-Item "$dir\uninstall.exe").LastWriteTime
$update = Start-Process $setup -ArgumentList '/S', '/UPDATE' -PassThru
Start-Sleep 4
Check 'the update waits while it is open' (-not $update.HasExited)
Stop-Process $app
Check 'then finishes' ($update.WaitForExit(120000) -and $update.ExitCode -eq 0)
Start-Sleep 8
Check 'the program was put there again' ((Get-Item "$dir\uninstall.exe").LastWriteTime -gt $old)
Check 'and it is open again' ((Running).Count -eq 1)
Running | Stop-Process
Start-Sleep 2

# The uninstaller from another folder must leave that folder alone.
$other = "$env:RUNNER_TEMP\other"
New-Item -ItemType Directory $other | Out-Null
Set-Content "$other\keep.txt" 'mine'
Copy-Item "$dir\uninstall.exe" $other
Run "$other\uninstall.exe" '/S' | Out-Null
for ($i = 0; $i -lt 30 -and (Test-Path $dir); $i++) { Start-Sleep 1 }
Check 'it is removed' (-not (Test-Path $dir))
Check 'and from the list' (-not (Test-Path $key))
Check 'nothing else is' (Test-Path "$other\keep.txt")
Check 'courses stay' (Test-Path "$env:SCORMCRAFT_DATA_DIR\*")

Expand-Archive "$out\SCORMCraft-windows-x64-portable.zip" "$env:RUNNER_TEMP\portable"
Check 'the zip has its note' (Test-Path "$env:RUNNER_TEMP\portable\SCORMCraft\PORTABLE.txt")
$app = Open "$env:RUNNER_TEMP\portable\SCORMCraft\SCORMCraft.exe"
Check 'the portable copy opens' $true
Stop-Process $app
Check 'and installs nothing' (-not (Test-Path $dir) -and -not (Test-Path $key))
