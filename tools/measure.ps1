# Starts the app several times and reports how long it takes until the service list is on screen.
# Times count from the moment Windows creates the process. Close the app and stop builds first.
param([string]$Exe = "$(Split-Path $PSScriptRoot)\target\ServicesReimagined.exe", [int]$Runs = 10, [int]$Limit = 498)
$out = "$env:TEMP\services-app-time.json"
function Wait-Gone {
    # The browser engine closes a little after the window. A leftover one would make the next start look faster.
    $until = (Get-Date).AddSeconds(8)
    while ((Get-Date) -lt $until) {
        if (-not (Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -like '*ServicesApp*' })) { return $true }
        Start-Sleep -Milliseconds 200
    }
    $false
}
function Get-Middle($values) { $v = @($values | Sort-Object); $v[[int][math]::Floor($v.Count / 2)] }
$all = @()
foreach ($i in 1..$Runs) {
    if (-not (Wait-Gone)) { "run ${i}: old browser engine still open, skipped"; continue }
    Remove-Item $out -ErrorAction SilentlyContinue
    $p = Start-Process $Exe -ArgumentList '--measure', "`"$out`"" -PassThru
    if (-not $p.WaitForExit(25000) -or -not (Test-Path $out)) { "run ${i}: no result"; continue }
    $all += Get-Content $out -Raw | ConvertFrom-Json
}
"runs: $($all.Count) of $Runs"
foreach ($step in 'empty window', 'list read', 'browser engine up', 'list on screen', 'details ready') {
    $v = @($all | ForEach-Object { $_.marks.$step })
    '{0,-18} median {1,5} ms   worst {2,5} ms' -f $step, (Get-Middle $v), ($v | Measure-Object -Maximum).Maximum
}
'search per letter   median {0} ms, worst {1} ms until drawn' -f (Get-Middle $all.page.search.frame.median), ($all.page.search.frame.worst | Measure-Object -Maximum).Maximum
$median = Get-Middle ($all | ForEach-Object { $_.marks.'list on screen' })
if ($median -le $Limit) { "PASS: $median ms, limit $Limit ms" } else { "FAIL: $median ms, limit $Limit ms" }
