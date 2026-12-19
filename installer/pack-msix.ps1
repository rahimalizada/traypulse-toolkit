# Packs the x64 and ARM64 traypulse-toolkit.exe into one unsigned MSIX bundle for the
# Microsoft Store, which signs it on upload and gives each PC its own package.
# Needs makeappx.exe from the Windows SDK; without it the package folders are
# still staged in target\msix.
# Usage, after cargo build --release and
# cargo build --release --target aarch64-pc-windows-msvc:
#   .\installer\pack-msix.ps1 -Version 0.5.0
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$work = Join-Path $root 'target\msix'
$packages = Join-Path $work 'packages'
$exes = @{
  x64   = "$root\target\release\traypulse-toolkit.exe"
  arm64 = "$root\target\aarch64-pc-windows-msvc\release\traypulse-toolkit.exe"
}
$manifest = Get-Content -Raw "$PSScriptRoot\msix\AppxManifest.xml"

Remove-Item -Recurse -Force $packages -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $packages | Out-Null
foreach ($arch in $exes.Keys) {
  $stage = Join-Path $work "stage-$arch"
  Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force $stage | Out-Null
  $processes = Join-Path (Split-Path $exes[$arch]) 'traypulse-processes.exe'
  Copy-Item $exes[$arch], $processes, "$PSScriptRoot\msix\*.png" $stage
  # The Store wants four version parts, the last one 0.
  $text = $manifest.Replace('Version="0.0.0.0"', "Version=`"$Version.0`"")
  $text.Replace('ProcessorArchitecture="x64"', "ProcessorArchitecture=`"$arch`"") |
    Set-Content -NoNewline -Encoding utf8 "$stage\AppxManifest.xml"
}

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
  Sort-Object { [version]$_.Directory.Parent.Name } |
  Select-Object -Last 1
if (-not $makeappx) { throw "makeappx.exe not found: install the Windows SDK. Staged folders: $work" }

foreach ($arch in $exes.Keys) {
  & $makeappx.FullName pack /o /d (Join-Path $work "stage-$arch") /p "$packages\traypulse-toolkit-$arch.msix"
  if ($LASTEXITCODE -ne 0) { throw "makeappx pack ($arch) failed with exit code $LASTEXITCODE" }
}
$out = Join-Path $work "traypulse-toolkit-v$Version.msixbundle"
& $makeappx.FullName bundle /o /d $packages /bv "$Version.0" /p $out
if ($LASTEXITCODE -ne 0) { throw "makeappx bundle failed with exit code $LASTEXITCODE" }
$out
