param(
    [Parameter(Mandatory=$true)][string]$Action,
    [string]$Phase = '',
    [string]$Evidence = 'evidence/009a2d',
    [string]$Executable = 'target/009a2d/broadphase.exe',
    [long]$Mask = 1
)
$ErrorActionPreference = 'Stop'
$parent = [Diagnostics.Process]::GetCurrentProcess()
$original = $parent.ProcessorAffinity.ToInt64()
if ($Mask -ne 0) { $parent.ProcessorAffinity = [IntPtr]$Mask }
$parent.Refresh()
$actual = $parent.ProcessorAffinity.ToInt64()
if ($Mask -ne 0 -and $actual -ne $Mask) { throw 'Parent affinity mismatch' }
$child = & powershell -NoProfile -Command '[Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity.ToInt64()'
if ($LASTEXITCODE -ne 0 -or [long]$child -ne $actual) { throw 'Inherited child affinity mismatch' }

$plan = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or !$plan) { throw 'Unable to read active power plan' }
Add-Type -AssemblyName Microsoft.VisualBasic
$memory = New-Object Microsoft.VisualBasic.Devices.ComputerInfo
$cpu = (Get-ItemProperty -LiteralPath 'HKLM:/HARDWARE/DESCRIPTION/System/CentralProcessor/0').ProcessorNameString
$os = Get-ItemProperty -LiteralPath 'HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion'
$top = Get-Process | Where-Object { $null -ne $_.CPU } | Sort-Object CPU -Descending |
    Select-Object -First 8 ProcessName,CPU
$environment = [ordered]@{
    cpu_model = $cpu
    logical_processors = [Environment]::ProcessorCount
    os_version = [Environment]::OSVersion.VersionString
    os_build = "$($os.CurrentBuild).$($os.UBR)"
    total_physical_bytes = $memory.TotalPhysicalMemory
    available_physical_bytes = $memory.AvailablePhysicalMemory
    original_mask = $original
    parent_mask = $actual
    verified_child_mask = [long]$child
    timer_frequency_hz = [Diagnostics.Stopwatch]::Frequency
    timer_high_resolution = [Diagnostics.Stopwatch]::IsHighResolution
    power_plan = $plan
    recent_process_snapshot = @($top)
    rustc = (& rustc -Vv | Out-String).Trim()
    python = (& python --version | Out-String).Trim()
}
$target = Join-Path $Evidence "environment-$Action-$Phase.json"
if (Test-Path -LiteralPath $target) {
    $target = Join-Path $Evidence "environment-$Action-$Phase-$([DateTime]::UtcNow.ToString('yyyyMMddHHmmssfff')).json"
}
[IO.File]::WriteAllText((Join-Path (Get-Location).Path $target),($environment | ConvertTo-Json -Depth 6))
& python -B investigations/physics-broadphase/evaluation/run.py $Action $Evidence $Executable $target $Phase
$code = $LASTEXITCODE
$after = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $after -cne $plan) { throw 'Power plan changed during the phase; retain results for review' }
exit $code
