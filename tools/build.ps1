# Builds or tests the app. The build folder is short on purpose: long paths break the linker.
#   tools\build.ps1          release exe, copied to app\target\ServicesApp.exe
#   tools\build.ps1 -Test    all tests
param([switch]$Test, [string]$Target = "$env:TEMP\services-app-build")
$root = Split-Path $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin;$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = $Target
# Keeps the user name out of the exe. This replaces the flags in .cargo\config.toml, so crt-static is repeated here.
$env:CARGO_ENCODED_RUSTFLAGS = ('-Ctarget-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$root=app") -join [char]0x1f
Push-Location $root
try {
    if ($Test) {
        cargo test --message-format short
        if ($LASTEXITCODE) { throw 'Rust tests failed' }
        $js = @(Get-ChildItem tests -Filter *.test.js -ErrorAction SilentlyContinue | ForEach-Object FullName)
        if ($js) { node --test $js; if ($LASTEXITCODE) { throw 'JavaScript tests failed' } }
        'all tests passed'
    } else {
        cargo build --release --message-format short
        if ($LASTEXITCODE) { throw 'build failed' }
        New-Item -ItemType Directory -Force target | Out-Null
        Copy-Item "$Target\release\services-app.exe" target\ServicesApp.exe -Force
        'built target\ServicesApp.exe'
    }
} finally { Pop-Location }
