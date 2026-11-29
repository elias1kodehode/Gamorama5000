<#
.SYNOPSIS
Records Windows CPU topology, available memory, and a short CPU load sample.
.DESCRIPTION
Use a 64-bit Windows PowerShell session. The probe reads Windows CPU set,
physical memory, and processor time counters. It changes no settings. A
higher Windows EfficiencyClass identifies the faster class when multiple
classes are reported. Affinity masks use the logical index in processor group
0 when Windows reports only that group. The benchmark runner must still
verify the requested mask on its own child.
.EXAMPLE
.\experiments\ecs\measure-windows-environment.ps1 -OutputPath target\007a3b\environment.json
.EXAMPLE
.\experiments\ecs\measure-windows-environment.ps1 -BackgroundSamples 0
.LINK
https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-system_cpu_set_information
.LINK
https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-globalmemorystatusex
.LINK
https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getsystemtimes
#>
[CmdletBinding()]
param(
    [ValidateRange(0, 20)]
    [int] $BackgroundSamples = 3,
    [ValidateRange(100, 5000)]
    [int] $SampleIntervalMilliseconds = 1000,
    [string] $OutputPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or ![Environment]::Is64BitProcess) {
    throw 'Use 64-bit PowerShell on Windows.'
}

$nativeError = $null
try {
    if (!('EcsWindowsEnvironment' -as [type])) {
        Add-Type -Language CSharp -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class EcsWindowsEnvironment
{
    public sealed class CpuSet
    {
        public uint Id { get; set; }
        public ushort Group { get; set; }
        public byte LogicalIndex { get; set; }
        public byte CoreIndex { get; set; }
        public byte LastLevelCacheIndex { get; set; }
        public byte NumaNodeIndex { get; set; }
        public byte EfficiencyClass { get; set; }
        public bool Parked { get; set; }
        public bool Allocated { get; set; }
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct MemoryStatus
    {
        public uint Length;
        public uint MemoryLoadPercent;
        public ulong TotalPhysicalBytes;
        public ulong AvailablePhysicalBytes;
        public ulong CommitLimitBytes;
        public ulong AvailableCommitBytes;
        public ulong TotalVirtualBytes;
        public ulong AvailableVirtualBytes;
        public ulong Reserved;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FileTime
    {
        public uint Low;
        public uint High;

        public ulong Ticks { get { return ((ulong)High << 32) | Low; } }
    }

    public sealed class CpuTimes
    {
        public ulong Idle { get; set; }
        public ulong Kernel { get; set; }
        public ulong User { get; set; }
    }

    [DllImport("kernel32.dll", ExactSpelling = true, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetSystemCpuSetInformation(
        [Out] byte[] buffer, uint bufferLength, out uint length, IntPtr process, uint flags);

    [DllImport("kernel32.dll", ExactSpelling = true, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GlobalMemoryStatusEx(ref MemoryStatus memory);

    [DllImport("kernel32.dll", ExactSpelling = true, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetSystemTimes(out FileTime idle, out FileTime kernel, out FileTime user);

    public static CpuSet[] ReadCpuSets()
    {
        uint length;
        bool sized = GetSystemCpuSetInformation(null, 0, out length, IntPtr.Zero, 0);
        if (!sized && Marshal.GetLastWin32Error() != 122)
            throw new Win32Exception(Marshal.GetLastWin32Error());
        var buffer = new byte[checked((int)length)];
        if (!GetSystemCpuSetInformation(buffer, length, out length, IntPtr.Zero, 0))
            throw new Win32Exception(Marshal.GetLastWin32Error());

        var cpuSets = new List<CpuSet>();
        for (int offset = 0; offset < length;)
        {
            // Every record begins with Size and Type. Skip unfamiliar types.
            if (length - offset < 8)
                throw new InvalidOperationException("Incomplete CPU set record header.");
            int size = checked((int)BitConverter.ToUInt32(buffer, offset));
            int type = BitConverter.ToInt32(buffer, offset + 4);
            if (size < 8 || size > length - offset)
                throw new InvalidOperationException("Invalid CPU set record size.");
            if (type == 0)
            {
                if (size < 20)
                    throw new InvalidOperationException("Incomplete CpuSet record.");
                cpuSets.Add(new CpuSet
                {
                    Id = BitConverter.ToUInt32(buffer, offset + 8),
                    Group = BitConverter.ToUInt16(buffer, offset + 12),
                    LogicalIndex = buffer[offset + 14],
                    CoreIndex = buffer[offset + 15],
                    LastLevelCacheIndex = buffer[offset + 16],
                    NumaNodeIndex = buffer[offset + 17],
                    EfficiencyClass = buffer[offset + 18],
                    Parked = (buffer[offset + 19] & 1) != 0,
                    Allocated = (buffer[offset + 19] & 2) != 0
                });
            }
            offset += size;
        }
        return cpuSets.ToArray();
    }

    public static MemoryStatus ReadMemory()
    {
        var memory = new MemoryStatus { Length = (uint)Marshal.SizeOf(typeof(MemoryStatus)) };
        if (!GlobalMemoryStatusEx(ref memory))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        return memory;
    }

    public static CpuTimes ReadCpuTimes()
    {
        FileTime idle, kernel, user;
        if (!GetSystemTimes(out idle, out kernel, out user))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        return new CpuTimes { Idle = idle.Ticks, Kernel = kernel.Ticks, User = user.Ticks };
    }
}
'@
    }
}
catch {
    $nativeError = $_.Exception.Message
}

$topology = @()
$memory = $null
$load = @()
$topologyError = $memoryError = $loadError = $nativeError
if ($null -eq $nativeError) {
    try {
        $topology = @([EcsWindowsEnvironment]::ReadCpuSets() | Sort-Object Group, LogicalIndex)
    }
    catch {
        $topologyError = $_.Exception.GetBaseException().Message
    }
    try {
        $memory = [EcsWindowsEnvironment]::ReadMemory() |
            Select-Object TotalPhysicalBytes, AvailablePhysicalBytes, MemoryLoadPercent, AvailableCommitBytes, CommitLimitBytes
    }
    catch {
        $memoryError = $_.Exception.GetBaseException().Message
    }
    try {
        $load = @(
            for ($i = 0; $i -lt $BackgroundSamples; $i++) {
                $before = [EcsWindowsEnvironment]::ReadCpuTimes()
                $watch = [System.Diagnostics.Stopwatch]::StartNew()
                Start-Sleep -Milliseconds $SampleIntervalMilliseconds
                $after = [EcsWindowsEnvironment]::ReadCpuTimes()
                $watch.Stop()
                $total = ($after.Kernel - $before.Kernel) + ($after.User - $before.User)
                if ($total -eq 0) {
                    throw 'Windows returned no elapsed processor time.'
                }
                $idle = $after.Idle - $before.Idle
                [pscustomobject] @{
                    collectedUtc = [DateTime]::UtcNow.ToString('o')
                    elapsedMilliseconds = [Math]::Round($watch.Elapsed.TotalMilliseconds, 3)
                    busyPercent = [Math]::Round(100.0 * (1.0 - ($idle / $total)), 3)
                }
            }
        )
    }
    catch {
        $loadError = $_.Exception.GetBaseException().Message
    }
}

$runner = [System.Diagnostics.Process]::GetCurrentProcess()
$eligibleMask = $null
try {
    $bits = [System.BitConverter]::GetBytes($runner.ProcessorAffinity.ToInt64())
    $eligibleMask = [System.BitConverter]::ToUInt64($bits, 0)
}
catch {
    # Keep the topology available even if the runner's mask cannot be read.
}
finally {
    $runner.Dispose()
}
$groups = @($topology | Group-Object Group)
$classes = @($topology | Group-Object EfficiencyClass | Sort-Object { [int] $_.Name })
$preferred = @()
if ($classes.Count -gt 1 -and $groups.Count -eq 1 -and [int] $groups[0].Name -eq 0 -and $null -ne $eligibleMask) {
    $highestClass = [int] $classes[-1].Name
    $preferred = @(
        foreach ($cpu in $topology) {
            $mask = [uint64] 1 -shl $cpu.LogicalIndex
            if ($cpu.EfficiencyClass -eq $highestClass -and !$cpu.Parked -and !$cpu.Allocated -and ($eligibleMask -band $mask) -ne 0) {
                [pscustomobject] @{
                    group = $cpu.Group
                    logicalIndex = $cpu.LogicalIndex
                    coreIndex = $cpu.CoreIndex
                    efficiencyClass = $cpu.EfficiencyClass
                    affinityMask = '0x{0:X}' -f $mask
                }
            }
        }
    )
}

$cpuName = $env:PROCESSOR_IDENTIFIER
try {
    $cpuName = (Get-ItemProperty -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').ProcessorNameString
}
catch {
    # PROCESSOR_IDENTIFIER is the fallback.
}
$result = [ordered] @{
    collectedUtc = [DateTime]::UtcNow.ToString('o')
    cpuName = $cpuName
    topologySource = 'GetSystemCpuSetInformation'
    topologyUnavailableReason = $topologyError
    cpuSets = $topology
    efficiencyClasses = @(
        foreach ($class in $classes) {
            [pscustomobject] @{
                efficiencyClass = [int] $class.Name
                logicalProcessors = $class.Count
                distinctReportedCores = @($class.Group | Group-Object Group, CoreIndex).Count
            }
        }
    )
    inheritedAffinityMask = if ($null -ne $eligibleMask) { '0x{0:X}' -f $eligibleMask } else { $null }
    eligibleHigherClassProcessors = $preferred
    memorySource = 'GlobalMemoryStatusEx'
    memoryUnavailableReason = $memoryError
    memory = $memory
    backgroundLoadSource = 'GetSystemTimes'
    backgroundLoadScope = 'Whole system up to 64 logical processors. On larger systems, the primary processor group.'
    backgroundLoadUnavailableReason = $loadError
    backgroundLoad = $load
}

$json = $result | ConvertTo-Json -Depth 8
if ($OutputPath) {
    $path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
    $content = [System.Text.UTF8Encoding]::new($false).GetBytes($json)
    $file = [System.IO.File]::Open($path, 'CreateNew', 'Write')
    try {
        $file.Write($content, 0, $content.Length)
    }
    finally {
        $file.Dispose()
    }
}
$json
