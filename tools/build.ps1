# Builds or tests the app. The build folder is short on purpose: long paths break the linker.
#   tools\build.ps1          release exe, copied to app\target\ServicesReimagined.exe, and the same file as Services-Reimagined-Setup.exe
#   tools\build.ps1 -Test    all tests
param([switch]$Test, [string]$Target = "$env:TEMP\services-app-build")
$root = Split-Path $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin;$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = $Target
# Keeps the user name out of the exe. This replaces the flags in .cargo\config.toml, so they are repeated here.
# DEPENDENTLOADFLAG: libraries come from System32 only, never from the folder the exe is in. The helper runs as admin.
# DELAYLOAD: netapi32 brings two more libraries, which that flag does not cover. It loads later, when main.rs has set the same rule for everything.
$env:CARGO_ENCODED_RUSTFLAGS = ('-Ctarget-feature=+crt-static', '-Clink-arg=/DEPENDENTLOADFLAG:0x800', '-Clink-arg=/DELAYLOAD:netapi32.dll', '-Clink-arg=delayimp.lib', '-Clink-arg=/IGNORE:4199', "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$root=app") -join [char]0x1f
Push-Location $root
try {
    if ($Test) {
        cargo test --message-format short
        if ($LASTEXITCODE) { throw 'Rust tests failed' }
        $js = @(Get-ChildItem tests -Filter *.test.js -ErrorAction SilentlyContinue | ForEach-Object FullName)
        if ($js) { node --test $js; if ($LASTEXITCODE) { throw 'JavaScript tests failed' } }
        node tests\page.mjs
        if ($LASTEXITCODE) { throw 'page checks failed' }
        'all tests passed'
    } else {
        cargo build --release --message-format short
        if ($LASTEXITCODE) { throw 'build failed' }
        New-Item -ItemType Directory -Force target | Out-Null
        Copy-Item "$Target\release\services-app.exe" target\ServicesReimagined.exe -Force
        # The same program. Its name makes it the setup.
        Copy-Item "$Target\release\services-app.exe" target\Services-Reimagined-Setup.exe -Force
        'built target\ServicesReimagined.exe and target\Services-Reimagined-Setup.exe'
    }
} finally { Pop-Location }
