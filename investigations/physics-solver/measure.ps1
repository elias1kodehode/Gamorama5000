param(
    [Parameter(Mandatory=$true)][ValidateSet('freeze','run')][string]$Action,
    [string]$Phase = '',
    [string]$Evidence = 'evidence/009a3',
    [string]$Executable = 'target/009a3/solver.exe',
    [long]$Mask = 1
)
$ErrorActionPreference = 'Stop'
$parent = [Diagnostics.Process]::GetCurrentProcess()
$original = $parent.ProcessorAffinity.ToInt64()
if ($Mask -ne 0) { $parent.ProcessorAffinity = [IntPtr]$Mask }
$parent.Refresh()
$maskActual = $parent.ProcessorAffinity.ToInt64()
$childMask = & powershell -NoProfile -Command '[Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity.ToInt64()'
if ($LASTEXITCODE -ne 0 -or [long]$childMask -ne $maskActual -or ($Mask -ne 0 -and $maskActual -ne $Mask)) {
    throw 'Affinity verification failed'
}
$plan = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Power plan query failed' }
Add-Type -AssemblyName Microsoft.VisualBasic
$memory = New-Object Microsoft.VisualBasic.Devices.ComputerInfo
$os = Get-ItemProperty -LiteralPath 'HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion'
$envRecord = [ordered]@{
    cpu = (Get-ItemProperty -LiteralPath 'HKLM:/HARDWARE/DESCRIPTION/System/CentralProcessor/0').ProcessorNameString
    os_build = "$($os.CurrentBuild).$($os.UBR)"
    original_mask = $original
    mask = $maskActual
    child_mask = [long]$childMask
    power = $plan
    physical_bytes = $memory.TotalPhysicalMemory
    available_bytes = $memory.AvailablePhysicalMemory
    logical_processors = [Environment]::ProcessorCount
    clock_hz = [Diagnostics.Stopwatch]::Frequency
    rustc = (& rustc -Vv | Out-String).Trim()
    python = (& python --version | Out-String).Trim()
    background = @(Get-Process | Where-Object { $null -ne $_.CPU } | Sort-Object CPU -Descending | Select-Object -First 8 ProcessName,CPU)
}
$utc = [DateTime]::UtcNow.ToString('yyyyMMddHHmmssfff')
$path = "$Evidence/environment-$Action-$Phase-$utc.json"
[IO.File]::WriteAllText((Join-Path (Get-Location).Path $path),($envRecord | ConvertTo-Json -Depth 5))
$runner = 'investigations/physics-solver/run_evaluation.py'
# Supply a nonempty placeholder to Windows PowerShell when freezing.
if (!$Phase) { $Phase = 'none' }
& python -B $runner $Action $Evidence $Executable $path $Phase
$code = $LASTEXITCODE
$after = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $after -cne $plan) { throw 'Power plan changed; review phase environment' }
exit $code
