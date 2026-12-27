# Checks on real Windows that the setup installs a Unikat that starts, also
# when it runs over an installed one like an update does, and that the
# uninstaller takes it away again. The settings lie in the folder of the
# program and have to outlive all of that. Installs and removes Unikat for the
# current user.
param([Parameter(Mandatory)] [string] $Setup)
$ErrorActionPreference = 'Stop'

function Run($file, $arguments) {
    $process = Start-Process $file $arguments -PassThru
    if (-not $process.WaitForExit(120000)) { throw "$file does not end" }
    if ($process.ExitCode -ne 0) { throw "$file ended with $($process.ExitCode)" }
}

$dir = Join-Path $env:LOCALAPPDATA 'Unikat'
$program = "$dir\unikat.exe"
$settings = "$dir\settings.json"
$listed = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Unikat'
$kept = '{"appearance": {"mode": "dark"}}'
if (Test-Path $dir) { throw "$dir is there already" }

foreach ($round in 'first installation', 'installation over it', 'installation that replaces it') {
    # What the setup does when the user lets it uninstall the old version.
    if ($round -eq 'installation that replaces it') { Run "$dir\uninstall.exe" "/S /P _?=$dir" }
    Run $Setup '/S'
    if (-not (Test-Path $program)) { throw "The $round put no unikat.exe into $dir" }
    if (-not (Test-Path $listed)) { throw "Windows does not list Unikat after the $round" }
    if ($round -eq 'first installation') { Set-Content $settings $kept -NoNewline }
    if ((Get-Content $settings -Raw) -ne $kept) { throw "The $round changed the settings" }
    Write-Output "Unikat is there after the $round"
}

# Started from its folder, with data somewhere else.
$env:UNIKAT_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
$env:UNIKAT_NO_UPDATES = '1'
$running = Start-Process $program -PassThru
Start-Sleep 15
if ($running.HasExited) { throw "Unikat ended by itself with $($running.ExitCode)" }
Stop-Process $running
$running.WaitForExit()
Get-Content "$env:UNIKAT_DATA_DIR\logs\unikat*.log"
if (-not (Select-String 'window is open' "$env:UNIKAT_DATA_DIR\logs\unikat*.log")) { throw 'No window opened' }

# With "_?=" the uninstaller runs in place, so that one can wait for it.
Run "$dir\uninstall.exe" "/S _?=$dir"
if (Test-Path $program) { throw 'unikat.exe is still there' }
if (Test-Path $listed) { throw 'Windows still lists Unikat' }
if ((Get-Content $settings -Raw) -ne $kept) { throw 'Uninstalling changed the settings' }
Write-Output 'Only the settings are left after uninstalling'
