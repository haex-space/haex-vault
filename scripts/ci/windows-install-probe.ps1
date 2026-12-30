<#
.SYNOPSIS
  Installs a HaexVault Windows installer the way a user does, starts the program and uninstalls it
  again (spec 124, contracts/install-probes.md).

.DESCRIPTION
  windows-install-probe.ps1 <haexvault-<version>-windows-x86_64.exe|.msi>

  .exe: the NSIS setup program, silently (/S), per user as Tauri builds it by default.
  .msi: msiexec /i /qn, per machine.
  The installed program is found through its uninstall entry (HKCU and HKLM), not through an
  assumed path, so a changed install location is seen as what it is. The start check runs
  `<program> --mcp-agent` without a slug: `main` prints "missing the agent's slug" and ends
  (src-tauri/src/mcp_server/helper.rs); a missing DLL or runtime stops the process before that.
  Afterwards the program is uninstalled; its file and its uninstall entry must be gone.
  Everything it saw is printed, the install log in full when something fails.
#>
param(
  [Parameter(Mandatory = $true)][string]$File
)

$ErrorActionPreference = 'Stop'
$work = Join-Path ([System.IO.Path]::GetTempPath()) ("haex-install-probe-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
$installLog = Join-Path $work 'install.log'
$name = Split-Path -Leaf $File

function Fail([string]$Message) {
  Write-Output "::error::$Message"
  exit 1
}

function Show-Log([string]$Path) {
  if (Test-Path $Path) {
    Write-Output "--- $Path"
    # msiexec writes its log with a byte order mark; PowerShell reads the encoding from it.
    Get-Content -Path $Path -ErrorAction SilentlyContinue | Write-Output
  }
}

# Every uninstall entry whose display name is HaexVault, in the user's and the machine's hive.
function Get-UninstallEntries {
  $roots = @(
    'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'
  )
  foreach ($root in $roots) {
    if (-not (Test-Path $root)) { continue }
    Get-ChildItem $root | ForEach-Object { Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue } |
      Where-Object { $_.DisplayName -like 'HaexVault*' }
  }
}

$os = Get-CimInstance Win32_OperatingSystem
Write-Output "system: $($os.Caption) $($os.Version)"
Write-Output "file: $name"

$before = @(Get-UninstallEntries)
if ($before.Count -gt 0) {
  Fail "HaexVault is already installed before the test: $($before.DisplayName -join ', ')"
}

# --- install -------------------------------------------------------------------------------------
$isMsi = $File.EndsWith('.msi', [System.StringComparison]::OrdinalIgnoreCase)
if ($isMsi) {
  $process = Start-Process -FilePath 'msiexec.exe' -ArgumentList @('/i', "`"$File`"", '/qn', '/l*v', "`"$installLog`"") -Wait -PassThru
} else {
  $process = Start-Process -FilePath $File -ArgumentList '/S' -Wait -PassThru
}
Write-Output "install: exit $($process.ExitCode)"
if ($process.ExitCode -ne 0) {
  Show-Log $installLog
  Fail "installing $name ended with $($process.ExitCode)"
}

# The NSIS setup program may hand the work to a child and end first; wait for its entry.
$entry = $null
for ($i = 0; $i -lt 60 -and -not $entry; $i++) {
  $entry = Get-UninstallEntries | Select-Object -First 1
  if (-not $entry) { Start-Sleep -Seconds 1 }
}
if (-not $entry) {
  Show-Log $installLog
  Fail "$name finished, but no uninstall entry for HaexVault appeared"
}
Write-Output "uninstall entry: $($entry.PSChildName), $($entry.DisplayName) $($entry.DisplayVersion)"
Write-Output "  InstallLocation: $($entry.InstallLocation)"
Write-Output "  UninstallString: $($entry.UninstallString)"

# NSIS writes the folder in quotes, msiexec without.
$location = "$($entry.InstallLocation)".Trim('"')
if (-not $location -and $entry.DisplayIcon) {
  $location = Split-Path -Parent (($entry.DisplayIcon -split ',')[0].Trim('"'))
}
if (-not $location -or -not (Test-Path $location)) {
  Fail "the uninstall entry names no install folder that exists ($location)"
}
$programs = @(Get-ChildItem -Path $location -Filter '*.exe' | Where-Object { $_.Name -notlike 'uninstall*' })
Write-Output "programs in ${location}: $($programs.Name -join ', ')"
if ($programs.Count -ne 1) {
  Get-ChildItem -Path $location -Recurse | Select-Object -ExpandProperty FullName | Write-Output
  Fail "expected one program in $location, found $($programs.Count)"
}
$program = $programs[0].FullName

# --- start ---------------------------------------------------------------------------------------
$stdout = Join-Path $work 'stdout.txt'
$stderr = Join-Path $work 'stderr.txt'
$run = Start-Process -FilePath $program -ArgumentList '--mcp-agent' -NoNewWindow -PassThru `
  -RedirectStandardOutput $stdout -RedirectStandardError $stderr
if (-not $run.WaitForExit(60000)) {
  $run.Kill()
  Fail "$program did not end within 60 s"
}
$output = ((Get-Content $stdout -Raw -ErrorAction SilentlyContinue) + (Get-Content $stderr -Raw -ErrorAction SilentlyContinue))
Write-Output "start: exit $($run.ExitCode)"
Write-Output $output
if ($output -notmatch "missing the agent's slug") {
  # 0xC0000135: a DLL is missing; 0xC000007B: a DLL of the wrong architecture.
  Fail ("$name did not start (exit {0} / 0x{1:X8})" -f $run.ExitCode, $run.ExitCode)
}

# That start ends before any window exists, so the app is also started as a user does. It must still
# run after 30 s, with the WebView2 process that draws its window.
$app = Start-Process -FilePath $program -PassThru
Start-Sleep -Seconds 30
if ($app.HasExited) {
  Fail ("$name ended within 30 s (exit {0} / 0x{1:X8})" -f $app.ExitCode, $app.ExitCode)
}
$webviews = @(Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" |
  Where-Object { $_.ParentProcessId -eq $app.Id })
& taskkill.exe /T /F /PID $app.Id | Write-Output
$app.WaitForExit()
Start-Sleep -Seconds 2
if ($webviews.Count -eq 0) {
  Fail "$name runs, but it started no WebView2 process"
}
Write-Output "window: WebView2 runs"

# --- uninstall -----------------------------------------------------------------------------------
if ($isMsi) {
  $removal = Start-Process -FilePath 'msiexec.exe' -ArgumentList @('/x', "`"$File`"", '/qn', '/l*v', "`"$installLog.remove`"") -Wait -PassThru
} else {
  $uninstaller = ($entry.UninstallString -replace '^"([^"]+)".*$', '$1')
  $removal = Start-Process -FilePath $uninstaller -ArgumentList '/S' -Wait -PassThru
}
Write-Output "uninstall: exit $($removal.ExitCode)"
# The NSIS uninstaller copies itself away and returns at once; give it time to finish.
for ($i = 0; $i -lt 60 -and ((Test-Path $program) -or @(Get-UninstallEntries).Count -gt 0); $i++) {
  Start-Sleep -Seconds 1
}
if (Test-Path $program) {
  Show-Log "$installLog.remove"
  Fail "uninstalling left $program behind"
}
$left = @(Get-UninstallEntries)
if ($left.Count -gt 0) {
  Show-Log "$installLog.remove"
  Fail "uninstalling left the entry $($left.PSChildName -join ', ') behind"
}

Write-Output "OK: $name installs, starts, opens its window and uninstalls on $($os.Caption)"
