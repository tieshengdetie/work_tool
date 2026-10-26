param([ValidateSet('dev','pack','check','test','dist')][string]$Action = 'dev')
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $projectRoot
# 首次编译桌面依赖较多，本机启动脚本限制并发，避免占满内存。
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '1' }
if (-not $env:CARGO_PROFILE_DEV_DEBUG) { $env:CARGO_PROFILE_DEV_DEBUG = '0' }
if (Test-Path -LiteralPath "$projectRoot\.tools\cargo\bin\cargo.exe") {
  $env:CARGO_HOME = "$projectRoot\.tools\cargo"
  $env:RUSTUP_HOME = "$projectRoot\.tools\rustup"
  $env:Path = "$env:CARGO_HOME\bin;" + $env:Path
}
switch ($Action) {
  'dev' { & npm run dev }
  'pack' { & npm run pack }
  'dist' { & npm run dist:win }
  'check' { & cargo check --manifest-path src-tauri/Cargo.toml }
  'test' { & cargo test --manifest-path src-tauri/Cargo.toml }
}
exit $LASTEXITCODE
