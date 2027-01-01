# Installs five harmless services to test against real Windows, and removes them again. Each run asks for admin once.
#   tools\dummy.ps1 -InstallAndTest   installs them and runs the tests that need admin
#   tools\dummy.ps1 -Cycle            remove, 10 s, install, 10 s, remove
#   tools\dummy.ps1 -Remove
# For the tests it also makes a local user, SvcAppTestAcct, with a random password, and removes it right after them.
# It touches only the names below, that user with its profile, and C:\Program Files\SvcAppTest.
param([switch]$InstallAndTest, [switch]$Cycle, [switch]$Remove, [string]$Built, [string]$Tests, [string]$Log)
$ErrorActionPreference = 'Stop'
$names = 'SvcAppTest', 'SvcAppTestUser', 'SvcAppTestSlow', 'SvcAppTestEnds', 'SvcAppTestShared'
$folder = "$env:ProgramFiles\SvcAppTest"; $exe = "$folder\SvcAppTest.exe"
$mode = if ($InstallAndTest) { 'InstallAndTest' } elseif ($Cycle) { 'Cycle' } elseif ($Remove) { 'Remove' } else { throw 'Choose -InstallAndTest, -Cycle or -Remove.' }

if (-not $Log) {
    # Without admin: build, then start this script again as admin and show what it wrote.
    $root = Split-Path $PSScriptRoot
    $env:PATH = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin;$env:USERPROFILE\.cargo\bin;$env:PATH"
    $env:CARGO_TARGET_DIR = "$env:TEMP\services-app-build"
    $Built = "$env:CARGO_TARGET_DIR\release\svcapptest.exe"
    if ($mode -ne 'Remove') {
        $env:CARGO_ENCODED_RUSTFLAGS = '-Ctarget-feature=+crt-static'
        cmd /c "cargo build --release --message-format short --manifest-path `"$PSScriptRoot\dummy\Cargo.toml`" 2>&1" | Select-String 'error|warning'
        if (-not (Test-Path $Built)) { throw 'the test service was not built' }
        $env:CARGO_ENCODED_RUSTFLAGS = $null
    }
    $Tests = 'none' # not '-': PowerShell refuses that as a value and ends before the script starts
    if ($mode -eq 'InstallAndTest') {
        Push-Location $root
        try { $made = cmd /c 'cargo test --no-run --message-format json 2>nul' | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.executable -and $_.profile.test } | Select-Object -Last 1 } finally { Pop-Location }
        $Tests = $made.executable
        if (-not $Tests) { throw 'the tests were not built' }
    }
    $Log = "$env:TEMP\svcapptest-$PID.log"
    try { Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -$mode -Built `"$Built`" -Tests `"$Tests`" -Log `"$Log`"" }
    catch { throw "Nothing was done: $($_.Exception.Message)" }
    if (Test-Path $Log) { Get-Content $Log; Remove-Item $Log } else { throw 'The part with admin rights wrote nothing.' }
    return
}

$user = 'SvcAppTestAcct'; $about = 'For testing the Services app. Safe to delete.'
function Get-TestUser {
    $u = Get-LocalUser $user -ErrorAction SilentlyContinue
    if ($u -and $u.Description -ne $about) { throw "a user named $user exists that this script did not make" }
    $u
}
# Windows makes a profile for the test user, and one for the service's own account, when the service runs as them.
function Get-Profiles { @(Get-CimInstance Win32_UserProfile | Where-Object { $_.LocalPath -match "^C:\\Users\\$user(\..+)?$" -or $_.LocalPath -eq "$env:SystemRoot\ServiceProfiles\SvcAppTest" }) }
function Remove-TestUser {
    $u = Get-TestUser
    if ($u) { Remove-LocalUser -SID $u.SID }
    # Windows may keep a profile loaded after the service has ended.
    for ($i = 0; $i -lt 10; $i++) {
        $its = Get-Profiles
        if (-not $its) { return }
        foreach ($p in $its) {
            if ($p.Loaded) { foreach ($hive in "$($p.SID)_Classes", $p.SID) { $said = cmd /c "reg unload HKU\$hive 2>&1"; if ($i -eq 9) { "unloading ${hive}: $said" } } }
            try { $p | Remove-CimInstance -ErrorAction Stop } catch { if ($i -eq 9) { "the profile $($p.LocalPath) stays: $($_.Exception.Message)" } }
        }
        Start-Sleep 1
    }
}
function Add-TestUser {
    $bytes = New-Object byte[] 24; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    $password = [Convert]::ToBase64String($bytes) + 'aA1!'
    $null = New-LocalUser $user -Password (ConvertTo-SecureString $password -AsPlainText -Force) -Description $about -PasswordNeverExpires -UserMayNotChangePassword
    $password
}
function Get-Ours { Get-CimInstance Win32_Service | Where-Object { $names -contains $_.Name } }
function Assert-Ours { foreach ($s in Get-Ours) { if ($s.PathName -ne "`"$exe`"") { throw "$($s.Name) belongs to something else: $($s.PathName)" } } }
function Remove-Ours {
    Assert-Ours
    foreach ($n in 'SvcAppTestUser', 'SvcAppTest', 'SvcAppTestSlow', 'SvcAppTestEnds', 'SvcAppTestShared') { if (Get-Service $n -ErrorAction SilentlyContinue) { $null = sc.exe stop $n } }
    Start-Sleep 1
    # The slow one would take 40 seconds. Only programs started from our own folder are ended.
    Get-Process SvcAppTest -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force
    foreach ($s in Get-Ours) { $null = sc.exe delete $s.Name }
    Start-Sleep 1
    if (Test-Path $exe) { Remove-Item $exe -Force }
    if (Test-Path $folder) { if (Get-ChildItem $folder -Force) { "$folder holds other files, so it stays" } else { Remove-Item $folder } }
}
function Install-Ours {
    if (Get-Ours) { Remove-Ours }
    if ((Test-Path $folder) -and (Get-ChildItem $folder -Force | Where-Object Name -ne 'SvcAppTest.exe')) { throw "$folder holds other files" }
    $null = New-Item -ItemType Directory -Force $folder
    Copy-Item $Built $exe -Force
    foreach ($n in $names) {
        # An empty list of dependencies makes the call itself fail, so it is only added when needed.
        $needs = if ($n -eq 'SvcAppTestUser') { @{ ServiceDependencies = [string[]]@('SvcAppTest') } } else { @{} }
        $made = Invoke-CimMethod Win32_Service -MethodName Create -Arguments ($needs + @{
            Name = $n; DisplayName = "Services app test: $n"; PathName = "`"$exe`""; ServiceType = [byte]$(if ($n -eq 'SvcAppTestShared') { 32 } else { 16 }) # the shared one is never started
            ErrorControl = [byte]1; StartMode = 'Manual'
            DesktopInteract = $false; StartName = 'NT AUTHORITY\LocalService'; StartPassword = ''
        })
        if ($made.ReturnValue) { throw "$n could not be made: error $($made.ReturnValue)" }
    }
}
function Show-Left { "left: $(@(Get-Ours).Count) services, folder $(if (Test-Path $folder) { 'still there' } else { 'gone' }), $(@(Get-Process SvcAppTest -ErrorAction SilentlyContinue).Count) processes, $(@(Get-LocalUser $user -ErrorAction SilentlyContinue).Count) users, $((Get-Profiles).Count) profiles" }

try {
    & {
        switch ($mode) {
            'InstallAndTest' {
                Install-Ours; "installed: $(@(Get-Ours).Name -join ', ')"
                Remove-TestUser
                try {
                    $env:SVCAPPTEST_PASSWORD = Add-TestUser # only this process and the tests see it
                    # The slow service has nothing to do with the others, so its tests run at the same time.
                    $slow = Start-Job { param($t) cmd /c "`"$t`" --ignored --test-threads=1 --nocapture control::real::a_slow control::real::a_service 2>&1"; "slow tests ended with $LASTEXITCODE" } -ArgumentList $Tests
                    cmd /c "`"$Tests`" --ignored --test-threads=1 --nocapture control::real:: --skip a_slow --skip a_service 2>&1"; "tests ended with $LASTEXITCODE"
                    Receive-Job $slow -Wait
                    cmd /c "`"$Tests`" --ignored --nocapture control::after:: 2>&1"; "taking the right back ended with $LASTEXITCODE"
                } finally { $env:SVCAPPTEST_PASSWORD = $null; Remove-TestUser }
                Show-Left
            }
            'Cycle' { Remove-Ours; "removed $(Get-Date -Format HH:mm:ss)"; Start-Sleep 10; Install-Ours; "installed $(Get-Date -Format HH:mm:ss)"; Start-Sleep 10; Remove-Ours; "removed $(Get-Date -Format HH:mm:ss)"; Show-Left }
            'Remove' { Remove-Ours; Remove-TestUser; Show-Left }
        }
    } | Out-File $Log -Encoding utf8
} catch { "FAILED: $($_.Exception.Message)" | Out-File $Log -Append -Encoding utf8; Show-Left | Out-File $Log -Append -Encoding utf8 }