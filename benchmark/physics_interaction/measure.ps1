param([string]$Output = 'evidence/009b3b2')
$ErrorActionPreference = 'Stop'
$process = [Diagnostics.Process]::GetCurrentProcess()
$process.ProcessorAffinity = [IntPtr]1
$childMask = & powershell -NoProfile -Command '[Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity.ToInt64()'
if ($LASTEXITCODE -ne 0 -or [long]$childMask -ne 1) { throw 'Affinity mask was not inherited' }
$cpu = (Get-ItemProperty -LiteralPath 'HKLM:/HARDWARE/DESCRIPTION/System/CentralProcessor/0').ProcessorNameString
$os = Get-ItemProperty -LiteralPath 'HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion'
$plan = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Unable to read power plan' }
New-Item -ItemType Directory -Force $Output | Out-Null
$envPath = Join-Path $Output 'benchmark-environment.txt'
if (!(Test-Path -LiteralPath $envPath)) {
    @("CPU $cpu", "Windows build $($os.CurrentBuild).$($os.UBR)", "Verified child mask 1", "Clock Hz $([Diagnostics.Stopwatch]::Frequency)", $plan, (rustc -Vv), (cargo -V), (python --version)) |
        Set-Content -Encoding utf8 $envPath
}
& python -B benchmark/physics_interaction/measure.py $Output
$code = $LASTEXITCODE
$after = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $plan -cne $after) { throw 'Power plan changed during measurement' }
exit $code
