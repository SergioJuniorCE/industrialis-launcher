param(
  [Parameter(Mandatory)][string]$Artifact,
  [switch]$VerifyOnly
)

$ErrorActionPreference = 'Stop'
$artifactPath = (Resolve-Path -LiteralPath $Artifact).Path
$signingPath = $artifactPath
if ([System.IO.Path]::GetExtension($artifactPath) -ine '.exe') {
  # NSIS can give its generated PE a temporary extension.
  $signingPath = "$artifactPath.exe"
  [System.IO.File]::Copy($artifactPath, $signingPath)
}
try {
  if (-not $VerifyOnly) {
    $signer = (Resolve-Path -LiteralPath $env:INDUSTRIALIS_WINDOWS_SIGNER).Path
    $global:LASTEXITCODE = 0
    & $signer $signingPath
    if ($LASTEXITCODE -ne 0) { throw "Windows signer exited with code $LASTEXITCODE" }
  }
  $signature = Get-AuthenticodeSignature -LiteralPath $signingPath
  if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode' -or -not $signature.TimeStamperCertificate) {
    throw "Expected a valid, timestamped Authenticode signature on $artifactPath (status: $($signature.Status))"
  }
  if (-not $VerifyOnly -and $signingPath -ne $artifactPath) { [System.IO.File]::Copy($signingPath, $artifactPath, $true) }
} finally {
  if ($signingPath -ne $artifactPath) { Remove-Item -LiteralPath $signingPath }
}
