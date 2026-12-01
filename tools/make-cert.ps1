<#
  One-time: create the SyncTa self-signed package-signing certificate.

  Outputs
    packaging\SyncTa.cer              public certificate (committed; users trust it to enable the menu)
    <OutDir>\SyncTa-signing.pfx       private key + certificate (NEVER commit; keep a backup)
    <OutDir>\SyncTa-signing.txt       its password
  and, with -SetGitHubSecrets, stores the PFX and password as repository secrets for the Release workflow.

  Usage:  powershell -ExecutionPolicy Bypass -File tools\make-cert.ps1 -OutDir E:\dev\SyncTa-signing -SetGitHubSecrets
  Replace with a CA-issued certificate (e.g. SignPath) later; the Publisher in the manifest follows the certificate.
#>
param(
    [Parameter(Mandatory)] [string] $OutDir,
    [string] $Subject = 'CN=SyncTa',
    [switch] $SetGitHubSecrets
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
New-Item -ItemType Directory -Force $OutDir | Out-Null

$cert = New-SelfSignedCertificate -Type Custom -Subject $Subject -FriendlyName 'SyncTa package signing (self-signed)' `
    -KeyUsage DigitalSignature -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 `
    -CertStoreLocation 'Cert:\CurrentUser\My' -NotAfter (Get-Date).AddYears(5) `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')

$bytes = New-Object byte[] 24; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
$password = [Convert]::ToBase64String($bytes)
$secure = ConvertTo-SecureString $password -AsPlainText -Force
$pfx = Join-Path $OutDir 'SyncTa-signing.pfx'
Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $secure | Out-Null
Set-Content -Path (Join-Path $OutDir 'SyncTa-signing.txt') -Value $password -Encoding ascii
Export-Certificate -Cert $cert -FilePath (Join-Path $repo 'packaging\SyncTa.cer') | Out-Null

"Subject:     $($cert.Subject)"
"Thumbprint:  $($cert.Thumbprint)"
"Valid until: $($cert.NotAfter)"
"Private key: $pfx (password in SyncTa-signing.txt) - keep a backup, never commit"

if ($SetGitHubSecrets) {
    [Convert]::ToBase64String([IO.File]::ReadAllBytes($pfx)) | gh secret set SIGNING_PFX_BASE64 -R Vapor-ex/SyncTa
    $password | gh secret set SIGNING_PFX_PASSWORD -R Vapor-ex/SyncTa
    "GitHub secrets SIGNING_PFX_BASE64 and SIGNING_PFX_PASSWORD set."
}
