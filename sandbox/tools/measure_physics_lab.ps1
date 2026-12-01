param(
    [string]$Output = 'evidence/009c/baseline',
    [string]$Executable = 'target/release/gamorama5000-sandbox.exe'
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
New-Item -ItemType Directory -Path $Output | Out-Null
$root = (Resolve-Path -LiteralPath $Output).Path
$cpu = (Get-ItemProperty -LiteralPath 'HKLM:/HARDWARE/DESCRIPTION/System/CentralProcessor/0').ProcessorNameString
$os = Get-ItemProperty -LiteralPath 'HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion'
@("CPU $cpu", "Windows build $($os.CurrentBuild).$($os.UBR)", (& powercfg /getactivescheme | Out-String).Trim(),
  (rustc -Vv), (cargo -V), ((Get-FileHash -LiteralPath $exe).Hash),
  'cargo build --offline --locked --release -p gamorama5000-sandbox --features profiling') |
    Set-Content -Encoding utf8 (Join-Path $root 'environment.txt')

function Fields([string]$line) {
    $items = @{}
    foreach ($field in [regex]::Matches($line,'([a-z_]+)=([^\s]+)')) {
        $items[$field.Groups[1].Value] = $field.Groups[2].Value
    }
    return $items
}

$ledger = foreach ($case in @('mixed', 'contacts100', 'separated1000', 'separated1000-overlays')) {
    $start = [Diagnostics.ProcessStartInfo]::new($exe)
    $start.Arguments = '--physics-lab --preset ' + $case.Replace('-overlays','') + ' --observe-seconds 4'
    if ($case.EndsWith('-overlays')) { $start.Arguments += ' --overlays' }
    $start.WorkingDirectory = (Get-Location).Path
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $begun = [DateTimeOffset]::UtcNow.ToString('o')
    $process = [Diagnostics.Process]::Start($start)
    $out = $process.StandardOutput.ReadToEndAsync()
    $err = $process.StandardError.ReadToEndAsync()
    try {
        if (!$process.WaitForExit(14000)) { throw "$case timed out" }
        $code = $process.ExitCode
    } finally {
        if (!$process.HasExited) { $process.Kill(); [void]$process.WaitForExit(3000) }
        $out.GetAwaiter().GetResult() | Set-Content -Encoding utf8 (Join-Path $root "$case.txt")
        $err.GetAwaiter().GetResult() | Set-Content -Encoding utf8 (Join-Path $root "$case-stderr.txt")
        $process.Dispose()
    }
    if ($code -ne 0) { throw "$case exited with $code" }
    $lines = Get-Content (Join-Path $root "$case.txt")
    $counts = @($lines | Where-Object { $_.StartsWith('LAB update ') })
    $work = @($lines | Where-Object { $_.StartsWith('LAB work ') })
    $frames = @($lines | Where-Object { $_.StartsWith('LAB render ') })
    if ($counts.Count -ne $work.Count -or $work.Count -lt 3 -or $frames.Count -lt 2) {
        throw "$case lacked enough valid observations"
    }
    $n = Fields $counts[-1]
    $w = Fields $work[-1]
    $r = Fields $frames[-1]
    if ($n.state -ne 'running' -or [long]$n.failed -ne 0 -or [long]$n.ticks -le 0) { throw "$case faulted" }
    [pscustomobject]@{
        case=$case; command=$start.Arguments; start_utc=$begun; end_utc=[DateTimeOffset]::UtcNow.ToString('o'); exit_code=$code;
        bodies=$n.bodies; colliders=$n.colliders; ticks=$n.ticks; physical=$n.physical; sensor=$n.sensor;
        discarded=$n.discarded; app_hz=$n.app_hz; tick_hz=$n.tick_hz; present_hz=$r.present_hz;
        physics_us=$w.physics_us; integration_us=$w.integration_us; query_sync_us=$w.query_sync_us;
        query_traversal_us=$w.query_traversal_us; callback_us=$r.callback_us; geometry_us=$r.geometry_us;
        submit_us=$r.submit_us; vertices=$r.vertices; tracked_bytes=$n.tracked_bytes;
        update_windows=$counts.Count; render_windows=$frames.Count
    }
}
$ledger | Export-Csv -NoTypeInformation -Encoding utf8 (Join-Path $root 'summary.csv')
$ledger | Select-Object case,bodies,physical,ticks,physics_us,integration_us,geometry_us,present_hz | Format-Table -AutoSize
