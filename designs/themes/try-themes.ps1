# Launch a disposable gallery profile, separate from the user's launcher data.
param([string]$Theme = 'astra-fern-gully', [switch]$Light)
$ErrorActionPreference = 'Stop'
$launcher = Resolve-Path (Join-Path $PSScriptRoot '../../apps/launcher')
$exe = Join-Path $launcher 'target/debug/industrialis.exe'
if (!(Test-Path -LiteralPath $exe)) {
    node (Join-Path $launcher '../../scripts/dev-launcher.mjs') --build-only
    if ($LASTEXITCODE -ne 0) { throw 'Could not build the native launcher.' }
}
$presets = @(foreach ($model in 'astra','opus','neon','deepseek') {
    $pack = Get-Content -Raw -Encoding utf8 -LiteralPath (Join-Path $PSScriptRoot "$model.json") | ConvertFrom-Json
    foreach ($preset in $pack) { $preset }
})
if ($Theme -notin $presets.id) { throw "Unknown preset $Theme" }
$profile = Join-Path ([IO.Path]::GetTempPath()) ('industrialis-themes-' + [guid]::NewGuid().ToString('N'))
$utf8 = [Text.UTF8Encoding]::new($false)
$slot = 0
foreach ($title in 'Overworld Foundry','Steam Age Hardcore','Nightly Test Bench','Modernity Sandbox','Sky Factory','Creative Laboratory') {
    $slot++
    $folder = Join-Path $profile "instances/world$slot"
    [IO.Directory]::CreateDirectory((Join-Path $folder '.minecraft/config')) | Out-Null
    [IO.File]::WriteAllText((Join-Path $folder 'mmc-pack.json'), '{}', $utf8)
    $instance = @{ name=$title; pack_version='2.9.0'; show_game_time=$true; total_play_seconds=511200; pack_java_type='java17+' }
    [IO.File]::WriteAllText((Join-Path $folder 'instance.json'), ($instance | ConvertTo-Json), $utf8)
}
$mode = if ($Light) { 'light' } else { 'dark' }
$settings = @{ custom_theme_presets=$presets; theme_preset=$Theme; theme_mode=$mode }
[IO.File]::WriteAllText((Join-Path $profile 'launcher-settings.json'), ($settings | ConvertTo-Json -Depth 12), $utf8)
$old = $env:INDUSTRIALIS_DATA_DIR
$env:INDUSTRIALIS_ASSETS_DIR = Join-Path $launcher 'assets'
try {
    $env:INDUSTRIALIS_DATA_DIR = $profile
    $process = Start-Process -FilePath $exe -WorkingDirectory $launcher -WindowStyle Normal -PassThru
    [pscustomobject]@{ Profile=$profile; ProcessId=$process.Id; Themes=$presets.Count }
} finally { $env:INDUSTRIALIS_DATA_DIR = $old }
