# Proves the MSIX installs and starts on a Windows runner: signs a copy with a
# throwaway certificate (the Store signs the real one), installs it, opens the
# app through its Start menu entry and checks that Hutch's background service
# starts from inside the package. Then removes the app and the certificate.
param(
  [Parameter(Mandatory = $true)][string]$Package,
  [string]$Name = "Hutch.Preview",
  [string]$Publisher = "CN=Hutch Preview"
)
$ErrorActionPreference = "Stop"

$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" |
  Sort-Object FullName | Select-Object -Last 1
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $Publisher `
  -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddDays(1)
$password = ConvertTo-SecureString -String "hutch-ci-only" -Force -AsPlainText
$pfx = Join-Path $env:RUNNER_TEMP "hutch-ci.pfx"
Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $password | Out-Null
Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\LocalMachine\TrustedPeople -Password $password | Out-Null

$signed = Join-Path $env:RUNNER_TEMP "hutch-test.msix"
Copy-Item $Package $signed
& $signtool.FullName sign /fd SHA256 /f $pfx /p "hutch-ci-only" $signed
if ($LASTEXITCODE -ne 0) { throw "signtool failed with exit code $LASTEXITCODE" }

try {
  Add-AppxPackage -Path $signed
  $installed = Get-AppxPackage -Name $Name
  if (-not $installed) { throw "the package did not install" }
  Write-Output "Installed $($installed.PackageFullName)"

  Start-Process "shell:AppsFolder\$($installed.PackageFamilyName)!Hutch"
  $deadline = (Get-Date).AddSeconds(60)
  $daemon = $null
  while ((Get-Date) -lt $deadline -and -not $daemon) {
    Start-Sleep -Seconds 2
    $daemon = Get-Process -Name "hutch-daemon" -ErrorAction SilentlyContinue
  }
  if (-not $daemon) { throw "Hutch opened but its background service did not start within 60 seconds" }
  Write-Output "Hutch's background service started from the package (pid $($daemon[0].Id))"
} finally {
  Get-Process -Name "Hutch", "hutch-daemon", "zeroclaw*" -ErrorAction SilentlyContinue | Stop-Process -Force
  Get-AppxPackage -Name $Name | Remove-AppxPackage -ErrorAction SilentlyContinue
  Get-ChildItem Cert:\LocalMachine\TrustedPeople, Cert:\CurrentUser\My |
    Where-Object { $_.Thumbprint -eq $cert.Thumbprint } | Remove-Item
}
