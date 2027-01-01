param(
  [string]$AppDirectory = (Join-Path $PSScriptRoot '../apps/launcher'),
  [ValidateSet('preview', 'nightly', 'stable')][string]$Channel = 'preview',
  [string]$ArtifactDirectory,
  [switch]$Signed
)
$ErrorActionPreference = 'Stop'
$appRoot = (Resolve-Path -LiteralPath $AppDirectory).Path
$expectedVersion = (Get-Content -LiteralPath (Join-Path $appRoot 'package.json') -Raw | ConvertFrom-Json).version
$binary = Join-Path $appRoot 'target/release/industrialis.exe'
$runtimeJson = & node (Join-Path $PSScriptRoot 'windows-runtime.mjs') $binary
if ($LASTEXITCODE -ne 0) { throw 'Windows executable runtime verification failed' }
$runtime = $runtimeJson | ConvertFrom-Json
$artifactRoot = if ($ArtifactDirectory) { (Resolve-Path -LiteralPath $ArtifactDirectory).Path } else { Join-Path $appRoot 'dist' }
$installerName = switch ($Channel) {
  'stable' { 'IndustrialisLauncherSetup.exe' }
  'nightly' { 'IndustrialisLauncherNightlySetup-x64.exe' }
  default { 'IndustrialisLauncherPreviewSetup-x64.exe' }
}
$installer = Join-Path $artifactRoot $installerName
$portable = Join-Path $artifactRoot 'IndustrialisLauncher-windows-x64.zip'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$executableHash = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
$archive = [System.IO.Compression.ZipFile]::OpenRead($portable)
try {
  $assetRoot = Join-Path $appRoot 'assets'
  $assetNames = @(Get-ChildItem -LiteralPath $assetRoot -Recurse -File | Where-Object { $_.Extension -ne '.icns' } | ForEach-Object { 'industrialis-assets/' + $_.FullName.Substring($assetRoot.Length + 1).Replace('\', '/') })
  $expectedNames = @('industrialis.exe', 'LICENSE', 'README.txt', 'THIRD_PARTY_NOTICES.txt') + $assetNames
  # Windows PowerShell writes backslashes and may add entries for folders.
  $actualNames = @($archive.Entries | ForEach-Object { $_.FullName.Replace('\', '/') } | Where-Object { -not $_.EndsWith('/') })
  if ($actualNames.Count -ne $expectedNames.Count -or (Compare-Object $expectedNames $actualNames)) {
    throw 'Portable archive has missing, duplicate or unexpected entries'
  }
  foreach ($name in @('industrialis.exe', 'LICENSE')) {
    if ($Signed -and $name -eq 'industrialis.exe') {
      $signedLauncher = Join-Path ([System.IO.Path]::GetTempPath()) "$([Guid]::NewGuid()).exe"
      try {
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry($name), $signedLauncher)
        & (Join-Path $PSScriptRoot 'sign-windows-artifact.ps1') $signedLauncher -VerifyOnly
        $null = & node (Join-Path $PSScriptRoot 'windows-runtime.mjs') $binary $signedLauncher
        if ($LASTEXITCODE -ne 0) { throw 'Signed portable launcher does not match its build input' }
        $executableHash = (Get-FileHash -LiteralPath $signedLauncher -Algorithm SHA256).Hash
      } finally {
        if (Test-Path -LiteralPath $signedLauncher) { Remove-Item -LiteralPath $signedLauncher }
      }
      continue
    }
    $stream = $archive.GetEntry($name).Open()
    $hasher = [System.Security.Cryptography.SHA256]::Create()
    try { $actualHash = ([BitConverter]::ToString($hasher.ComputeHash($stream))).Replace('-', '') }
    finally { $stream.Dispose(); $hasher.Dispose() }
    $referenceHash = if ($name -eq 'industrialis.exe') {
      $executableHash
    } else {
      (Get-FileHash -LiteralPath (Join-Path $appRoot 'LICENSE') -Algorithm SHA256).Hash
    }
    if ($actualHash -ne $referenceHash) {
      throw "Portable $name does not match its build input"
    }
  }
  $reader = [System.IO.StreamReader]::new($archive.GetEntry('THIRD_PARTY_NOTICES.txt').Open())
  try { $notices = $reader.ReadToEnd() } finally { $reader.Dispose() }
  $artworkLicense = [System.IO.File]::ReadAllText((Join-Path $appRoot 'assets/LICENSE-LUCIDE'))
  if (-not $notices.Contains($artworkLicense) -or -not $notices.Contains('Blood runtime and standard library')) {
    throw 'Dependency or complete artwork notices are missing from the portable artifact'
  }
} finally { $archive.Dispose() }
$metadata = (Get-Item -LiteralPath $binary).VersionInfo
if ($metadata.ProductVersion -ne $expectedVersion -or $metadata.FileVersion -ne $expectedVersion) {
  throw 'Launcher executable version differs from the package version'
}
$installerMetadata = (Get-Item -LiteralPath $installer).VersionInfo
if ($installerMetadata.FileVersion -ne $expectedVersion) { throw 'Installer version differs from the package version' }
if ($Signed) { & (Join-Path $PSScriptRoot 'sign-windows-artifact.ps1') $installer -VerifyOnly }
$report = [ordered]@{
  version = $expectedVersion
  channel = $Channel
  portableEntries = $actualNames
  executableSha256 = $executableHash
  installerSha256 = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash
  portableSha256 = (Get-FileHash -LiteralPath $portable -Algorithm SHA256).Hash
  completeArtworkNotice = $true
  externalMsvcRuntime = $runtime.externalMsvcRuntime
  importedLibraries = $runtime.imports
} | ConvertTo-Json -Depth 3

[IO.File]::WriteAllText((Join-Path $artifactRoot "verification.json"), $report)
$report
