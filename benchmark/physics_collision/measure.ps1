$ErrorActionPreference = 'Stop'
$root = 'evidence/009b2a'
$p = [Diagnostics.Process]::GetCurrentProcess()
$original = $p.ProcessorAffinity.ToInt64()
$p.ProcessorAffinity = [IntPtr]1
$p.Refresh()
$child = & powershell -NoProfile -Command '[Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity.ToInt64()'
if ($LASTEXITCODE -ne 0 -or $p.ProcessorAffinity.ToInt64() -ne 1 -or [long]$child -ne 1) { throw 'Affinity check failed' }
$plan = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Power plan query failed' }
$cpu = (Get-ItemProperty -LiteralPath 'HKLM:/HARDWARE/DESCRIPTION/System/CentralProcessor/0').ProcessorNameString
$os = Get-ItemProperty -LiteralPath 'HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion'
$stamp = [DateTime]::UtcNow.ToString('yyyyMMddHHmmssfff')
@("CPU $cpu", "Windows build $($os.CurrentBuild).$($os.UBR)", "Logical processors $([Environment]::ProcessorCount)", "Original mask $original", "Verified launcher and child mask 1", "Clock Hz $([Diagnostics.Stopwatch]::Frequency)", $plan, (rustc -Vv), (cargo -V), (python --version)) |
    Set-Content -Encoding utf8 "$root/benchmark-environment-$stamp.txt"
& python -B benchmark/physics_collision/run.py run
$code = $LASTEXITCODE
$after = (& powercfg /getactivescheme | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $plan -cne $after) { throw 'Power plan changed during measurement' }
exit $code
