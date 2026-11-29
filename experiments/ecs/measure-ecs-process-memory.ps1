<#
.SYNOPSIS
Samples memory for a separate Windows diagnostic benchmark session.
.DESCRIPTION
Use a dedicated runner output root and start this observer before launching
the diagnostic runner. ExpectedAttempts is the number of child launches in
that runner plan. The observer reads the runner's PID and process start time
records. It samples the matched child with System.Diagnostics.Process and
changes no settings.

Use the resulting CSV and summary JSON as process-wide diagnostics. Current
values are sampled and may miss brief peaks. PeakWorkingSet64 is the Windows
lifetime maximum available at each read. These values include harness memory
and may include the verification phase. Keep the diagnostic runner's timing
results separate from the controlled comparison.
.EXAMPLE
.\experiments\ecs\measure-ecs-process-memory.ps1 -RunnerOutputRoot target\007a3b\memory-runner -ExpectedAttempts 2 -OutputPath target\007a3b\process-memory.csv
.LINK
https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.workingset64
.LINK
https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.peakworkingset64
.LINK
https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.privatememorysize64
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $RunnerOutputRoot,
    [Parameter(Mandatory)]
    [ValidateRange(1, 100)]
    [int] $ExpectedAttempts,
    [Parameter(Mandatory)]
    [string] $OutputPath,
    [ValidateRange(25, 1000)]
    [int] $IntervalMilliseconds = 50,
    [ValidateRange(1, 1800)]
    [int] $TimeoutSeconds = 120
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'Use PowerShell on Windows.'
}

function Read-Record([string] $Path) {
    Get-Content -LiteralPath $Path -Encoding UTF8 -Raw | ConvertFrom-Json
}

function Escape-Csv([string] $Value) {
    '"' + $Value.Replace('"', '""') + '"'
}

function New-Attempt($Launch, [string] $Directory) {
    [pscustomobject] @{
        Directory = $Directory
        Case = $Launch.case
        Implementation = $Launch.implementation
        Pass = $Launch.pass
        PlanOrder = $Launch.planOrder
        ProcessId = $null
        Process = $null
        Detached = $false
        Status = 'observation-incomplete'
        SamplingError = $null
        Samples = 0
        MaximumSampledWorkingSetBytes = $null
        MaximumReportedPeakWorkingSetBytes = $null
        MaximumSampledPrivateBytes = $null
    }
}

function Measure-Attempt($Attempt, [System.IO.StreamWriter] $Writer) {
    if ($Attempt.Detached) {
        return
    }
    $childPath = Join-Path $Attempt.Directory 'child.json'
    if ($null -eq $Attempt.Process) {
        if (!(Test-Path -LiteralPath $childPath -PathType Leaf)) {
            return
        }
        $child = Read-Record $childPath
        $Attempt.ProcessId = $child.pid
        try {
            $Attempt.Process = [System.Diagnostics.Process]::GetProcessById($child.pid)
            if ($Attempt.Process.StartTime.ToUniversalTime().Ticks -ne [long] $child.processStartedTicks) {
                throw 'The recorded PID no longer identifies the benchmark child.'
            }
        }
        catch {
            $Attempt.Detached = $true
            $Attempt.SamplingError = $_.Exception.GetBaseException().Message
            return
        }
    }

    try {
        $Attempt.Process.Refresh()
        if ($Attempt.Process.HasExited) {
            $Attempt.Detached = $true
            return
        }
        $working = $Attempt.Process.WorkingSet64
        $peak = $Attempt.Process.PeakWorkingSet64
        $private = $Attempt.Process.PrivateMemorySize64
    }
    catch {
        $Attempt.Detached = $true
        $Attempt.SamplingError = $_.Exception.GetBaseException().Message
        return
    }

    $Attempt.Samples++
    $Attempt.MaximumSampledWorkingSetBytes =
        [Math]::Max([long] $Attempt.MaximumSampledWorkingSetBytes, $working)
    $Attempt.MaximumReportedPeakWorkingSetBytes =
        [Math]::Max([long] $Attempt.MaximumReportedPeakWorkingSetBytes, $peak)
    $Attempt.MaximumSampledPrivateBytes =
        [Math]::Max([long] $Attempt.MaximumSampledPrivateBytes, $private)
    $record = @(
        [DateTime]::UtcNow.ToString('o'), (Escape-Csv $Attempt.Directory),
        (Escape-Csv $Attempt.Case), (Escape-Csv $Attempt.Implementation),
        $Attempt.Pass, $Attempt.PlanOrder, $Attempt.ProcessId, $working, $peak, $private
    )
    $Writer.WriteLine($record -join ',')
    $Writer.Flush()
}

$root = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($RunnerOutputRoot)
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
$summaryPath = "$output.summary.json"
if (Test-Path -LiteralPath $summaryPath) {
    throw "A summary already exists at $summaryPath."
}
$started = [DateTime]::UtcNow
$watch = [System.Diagnostics.Stopwatch]::StartNew()
$attempts = @{}
$complete = $false
$stream = [System.IO.File]::Open($output, 'CreateNew', 'Write', 'Read')
$writer = [System.IO.StreamWriter]::new($stream, [System.Text.UTF8Encoding]::new($false))
try {
    $writer.WriteLine('at_utc,attempt_directory,case,implementation,pass,plan_order,pid,working_set_bytes,os_peak_working_set_bytes,private_bytes')
    $writer.Flush()
    while ($watch.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
        if (Test-Path -LiteralPath $root -PathType Container) {
            foreach ($launchFile in Get-ChildItem -LiteralPath $root -Recurse -File -Filter 'launch.json') {
                $directory = $launchFile.DirectoryName
                if (!$attempts.ContainsKey($directory)) {
                    $attempts[$directory] = New-Attempt (Read-Record $launchFile.FullName) $directory
                }
            }
        }
        foreach ($attempt in $attempts.Values) {
            Measure-Attempt $attempt $writer
            $resultPath = Join-Path $attempt.Directory 'result.json'
            if ($attempt.Status -eq 'observation-incomplete' -and (Test-Path -LiteralPath $resultPath -PathType Leaf)) {
                $attempt.Status = (Read-Record $resultPath).status
            }
        }
        if ($attempts.Count -gt $ExpectedAttempts) {
            throw 'More launch records than expected. Use a dedicated runner output root.'
        }
        if ($attempts.Count -eq $ExpectedAttempts -and !($attempts.Values | Where-Object Status -EQ 'observation-incomplete')) {
            $complete = $true
            break
        }
        Start-Sleep -Milliseconds $IntervalMilliseconds
    }
}
finally {
    $writer.Dispose()
    foreach ($attempt in $attempts.Values) {
        if ($null -ne $attempt.Process) {
            $attempt.Process.Dispose()
        }
    }
    $summary = [ordered] @{
        runnerOutputRoot = $root
        samplesCsv = $output
        startedUtc = $started.ToString('o')
        endedUtc = [DateTime]::UtcNow.ToString('o')
        requestedSampleIntervalMilliseconds = $IntervalMilliseconds
        expectedAttempts = $ExpectedAttempts
        observedAttempts = $attempts.Count
        allAttemptOutcomesObserved = $complete
        attempts = @(
            $attempts.Values | Sort-Object PlanOrder, Directory |
                Select-Object Directory, Case, Implementation, Pass, PlanOrder, ProcessId, Status,
                    SamplingError, Samples, MaximumSampledWorkingSetBytes,
                    MaximumReportedPeakWorkingSetBytes, MaximumSampledPrivateBytes
        )
    }
    $data = [System.Text.UTF8Encoding]::new($false).GetBytes(($summary | ConvertTo-Json -Depth 6))
    $summaryFile = [System.IO.File]::Open($summaryPath, 'CreateNew', 'Write')
    try {
        $summaryFile.Write($data, 0, $data.Length)
    }
    finally {
        $summaryFile.Dispose()
    }
}
if (!$complete) {
    throw "Observer timed out after $TimeoutSeconds seconds. Partial artifacts are at $output and $summaryPath."
}
Write-Output $summaryPath
