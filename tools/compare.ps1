#   tools\compare.ps1 -Signatures    also compares who signed each file. Takes longer.
# Compares what the app reads with Windows' own list. Run it twice: a service may change state between the two reads.
param([string]$Exe = "$(Split-Path $PSScriptRoot)\target\ServicesReimagined.exe", [switch]$Signatures)
$file = "$env:TEMP\services-app-dump.json"
Start-Process $Exe -ArgumentList '--dump' -RedirectStandardOutput $file -Wait
$windows = @(Get-CimInstance Win32_Service)
$dump = [IO.File]::ReadAllText($file, [Text.Encoding]::UTF8) | ConvertFrom-Json
if ($dump.error) { throw $dump.error }
$mine = @{}; foreach ($s in $dump.list) { $mine[$s.id] = $s }
$starts = @{ Auto = 'Automatic'; Manual = 'Manual'; Disabled = 'Disabled' }
$different = 0
foreach ($w in $windows) {
    $m = $mine[$w.Name]
    if (-not $m) { "$($w.Name): missing in the app"; $different++; continue }
    $pairs = @(
        @('state', $m.state, $w.State), @('pid', $m.pid, $w.ProcessId), @('start', $m.start, $starts[$w.StartMode]),
        @('path', $m.path, $w.PathName), @('account', $m.account, $w.StartName), @('description', $dump.details.($w.Name).about, $w.Description)
    )
    # Windows gives the service name when it cannot load the display name.
    if ($w.DisplayName -ne $w.Name) { $pairs += , @('name', $m.name, $w.DisplayName) }
    # The flag can be set on other services too, where it has no effect.
    if ($m.start -eq 'Automatic') { $pairs += , @('delayed', $m.delayed, $w.DelayedAutoStart) }
    foreach ($p in $pairs) {
        if ($null -eq $p[2] -or '' -eq "$($p[2])") { continue }
        if ("$($p[1])" -cne "$($p[2])") { "$($w.Name): $($p[0]) '$($p[1])' but Windows says '$($p[2])'"; $different++ }
    }
}
"app $($dump.list.Count), Windows $($windows.Count), differences $different"
"without a start type: $(@($dump.list | Where-Object { -not $_.start } | ForEach-Object { "$($_.id) ($($_.problem))" }) -join ', ')"
if ($Signatures) {
    $other = 0
    foreach ($s in $dump.signatures) {
        if ($s.is.state -in 'hidden', 'missing', 'runner') { "$($s.file): $($s.is.state)"; continue }
        $w = Get-AuthenticodeSignature -LiteralPath $s.file
        $windows = if ($w.Status -eq 'Valid') { $w.SignerCertificate.GetNameInfo('SimpleName', $false) } elseif ($w.Status -eq 'NotSigned') { 'unsigned' } else { "$($w.Status)" }
        $app = if ($s.is.state -eq 'valid') { $s.is.signer } else { $s.is.state }
        # Windows looks in its catalogs first, the app in the file. So both can be right with another name, if they agree on Microsoft.
        $own = 'Microsoft Windows', 'Microsoft Corporation', 'Microsoft Windows Publisher'
        if ($s.is.state -eq 'valid' -and $w.Status -eq 'Valid' -and $s.is.microsoft -eq ($windows -cin $own)) { continue }
        if ($app -cne $windows) { "$($s.file): signed by '$app' but Windows says '$windows'"; $other++ }
    }
    "signatures $(@($dump.signatures).Count) in $($dump.signatures_ms) ms, differences $other, not from Microsoft: $(@($dump.signatures | Where-Object { -not $_.is.microsoft }).Count)"
}
