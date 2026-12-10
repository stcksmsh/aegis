# Packs a release build of the app (built with `--features store`) as the Microsoft Store MSIX.
# The package is unsigned: the Store signs it. See docs/STORE.md.
#
# Usage: make-msix.ps1 <tauri release dir> <out.msix>
#        make-msix.ps1 -SelfTest    (checks the version rule; run in CI)
param(
  [string]$ReleaseDir,
  [string]$OutFile,
  [switch]$SelfTest
)
$ErrorActionPreference = 'Stop'

# The Store wants a numeric X.Y.Z.0 (it keeps the last field for itself), so any pre-release
# part is dropped: 1.1.0-beta.1 -> 1.1.0.0.
function Get-MsixVersion([string]$Version) {
  $core = ($Version -split '[-+]', 2)[0]
  if ($core -notmatch '^\d+\.\d+\.\d+$') { throw "Not an X.Y.Z version: $Version" }
  "$core.0"
}

if ($SelfTest) {
  $cases = @{ '1.1.0-beta.1' = '1.1.0.0'; '1.2.3' = '1.2.3.0'; '2.0.10+build.5' = '2.0.10.0' }
  foreach ($in in $cases.Keys) {
    $got = Get-MsixVersion $in
    if ($got -ne $cases[$in]) { throw "Get-MsixVersion $in gave $got, want $($cases[$in])" }
  }
  $rejected = $false
  try { Get-MsixVersion '1.2' | Out-Null } catch { $rejected = $true }
  if (-not $rejected) { throw 'Get-MsixVersion accepted 1.2' }
  'make-msix self-test OK'
  exit 0
}

if (-not $ReleaseDir -or -not $OutFile) { throw 'Usage: make-msix.ps1 <tauri release dir> <out.msix>' }

$root = Split-Path -Parent $PSScriptRoot
$tauri = Join-Path $root 'apps/ui/src-tauri'
$conf = Get-Content (Join-Path $tauri 'tauri.conf.json') -Raw | ConvertFrom-Json
$version = Get-MsixVersion $conf.version

# The layout the app expects: restic next to the program, the restore kit in restore-kit\.
$stage = Join-Path ([IO.Path]::GetTempPath()) "aegis-msix-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path "$stage/Assets" | Out-Null
Copy-Item (Join-Path $ReleaseDir 'aegis-ui.exe') "$stage/Aegis.exe"
# A build without bundling leaves these out of the release dir: take them from where
# fetch-restic.sh and fetch-restore-kit.sh put them.
Copy-Item (Join-Path $tauri 'binaries/aegis-restic-x86_64-pc-windows-msvc.exe') "$stage/aegis-restic.exe"
Copy-Item (Join-Path $tauri 'restore-kit') "$stage/restore-kit" -Recurse
foreach ($logo in 'Square44x44Logo', 'Square150x150Logo', 'StoreLogo') {
  Copy-Item (Join-Path $tauri "icons/$logo.png") "$stage/Assets/$logo.png"
}
(Get-Content (Join-Path $root 'apps/ui/msix/AppxManifest.xml') -Raw).Replace('{{VERSION}}', $version) |
  Set-Content -Encoding utf8 "$stage/AppxManifest.xml"

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $makeappx) { throw 'makeappx.exe not found: install the Windows SDK' }
& $makeappx.FullName pack /o /d $stage /p $OutFile
if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }
Remove-Item $stage -Recurse -Force
"Wrote $OutFile (version $version)"
