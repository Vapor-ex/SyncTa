<#
  Build and sign the SyncTa sparse package (SyncTa.msix) for the Windows 11 context menu.

  Usage:  powershell -ExecutionPolicy Bypass -File tools\make-package.ps1 -Version 0.2.0 -Pfx <file> -Password <pw> [-OutDir dist]
  The package only contains the manifest and logos; SyncTa.exe and syncta_shell.dll are registered from
  the portable folder at install time (Add-AppxPackage -ExternalLocation).
#>
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $Pfx,
    [Parameter(Mandatory)] [string] $Password,
    [string] $OutDir = 'dist'
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent

# Windows SDK tools (newest SDK that has both).
$sdk = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Directory |
    Where-Object { (Test-Path "$($_.FullName)\x64\makeappx.exe") -and (Test-Path "$($_.FullName)\x64\signtool.exe") } |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $sdk) { throw 'Windows SDK (makeappx.exe, signtool.exe) not found' }
$makeappx = "$($sdk.FullName)\x64\makeappx.exe"; $signtool = "$($sdk.FullName)\x64\signtool.exe"

# The manifest Publisher must equal the signing certificate's subject.
$cert = New-Object Security.Cryptography.X509Certificates.X509Certificate2($Pfx, $Password)
$publisher = $cert.Subject
$v = [version]$Version; $pkgVersion = "{0}.{1}.{2}.0" -f $v.Major, $v.Minor, [math]::Max($v.Build, 0)

$stage = Join-Path ([IO.Path]::GetTempPath()) "syncta-package-$PID"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$stage\Assets" | Out-Null
Copy-Item "$repo\packaging\Assets\*.png" "$stage\Assets\"
(Get-Content "$repo\packaging\AppxManifest.xml" -Raw).Replace('{{VERSION}}', $pkgVersion).Replace('{{PUBLISHER}}', $publisher) |
    Set-Content "$stage\AppxManifest.xml" -Encoding utf8

New-Item -ItemType Directory -Force $OutDir | Out-Null
$msix = Join-Path (Resolve-Path $OutDir) 'SyncTa.msix'
& $makeappx pack /d $stage /p $msix /nv /o | Out-Host
if ($LASTEXITCODE) { throw "makeappx failed ($LASTEXITCODE)" }
& $signtool sign /fd SHA256 /f $Pfx /p $Password $msix | Out-Host
if ($LASTEXITCODE) { throw "signtool failed ($LASTEXITCODE)" }
Copy-Item "$repo\packaging\SyncTa.cer" (Join-Path $OutDir 'SyncTa.cer') -Force
Remove-Item $stage -Recurse -Force
"Built $msix (version $pkgVersion, publisher $publisher)"
