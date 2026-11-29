<#
.SYNOPSIS
Runs the isolated ECS benchmark sequentially under protocol 2.
.DESCRIPTION
The default smoke preset runs ordered and disordered integration in two passes.
Evaluation loads benchmark-evaluation.example.json. Supply ConfigPath to use
explicit cases from your own JSON. Use PlanOnly to inspect the order.

A new session builds one release executable and saves a copy and its SHA-256.
ResumeDirectory reuses that executable and the original plan. Every attempt
has its own files, and completed cases are skipped. A failed attempt stays
available when the case is retried.

With AffinityMask, only the created benchmark child is pinned. The start gate
opens after the process mask is read back and recorded. Without AffinityMask
the child keeps its inherited scheduling. A logical CPU mask alone cannot
identify a performance or efficiency core.
.EXAMPLE
.\experiments\ecs\run-benchmarks.ps1 -Preset Smoke -IncludeReference -ExportSamples
.EXAMPLE
.\experiments\ecs\run-benchmarks.ps1 -Preset Smoke -AffinityMask 0x1
.EXAMPLE
.\experiments\ecs\run-benchmarks.ps1 -ResumeDirectory target\ecs-benchmarks\SESSION
.EXAMPLE
.\experiments\ecs\run-benchmarks.ps1 -Preset Evaluation -PlanOnly
#>
[CmdletBinding()]
param(
    [ValidateSet('Smoke', 'Evaluation')]
    [string] $Preset = 'Smoke',
    [string] $ConfigPath,
    [string] $OutputRoot,
    [string] $ResumeDirectory,
    [string] $AffinityMask,
    [switch] $IncludeReference,
    [switch] $ExportSamples,
    [ValidateRange(1, 3600)]
    [int] $TimeoutSeconds = 600,
    [switch] $PlanOnly,
    [switch] $SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-SessionPath([string] $Path) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
}

function Read-JsonFile([string] $Path) {
    Get-Content -LiteralPath $Path -Encoding UTF8 -Raw | ConvertFrom-Json
}

function Write-NewJsonFile([string] $Path, $Value) {
    $temporary = "$Path.$([guid]::NewGuid().ToString('N')).tmp"
    $json = $Value | ConvertTo-Json -Depth 12
    [System.IO.File]::WriteAllText($temporary, $json, [System.Text.UTF8Encoding]::new($false))
    [System.IO.File]::Move($temporary, $Path)
}

function Read-AffinityMask([string] $Text) {
    $culture = [System.Globalization.CultureInfo]::InvariantCulture
    $number = [uint64] 0
    if ($Text.StartsWith('0x', [System.StringComparison]::OrdinalIgnoreCase)) {
        $ok = [uint64]::TryParse($Text.Substring(2), [System.Globalization.NumberStyles]::AllowHexSpecifier, $culture, [ref] $number)
    }
    else {
        $ok = [uint64]::TryParse($Text, [System.Globalization.NumberStyles]::None, $culture, [ref] $number)
    }
    if (!$ok -or $number -eq 0) {
        throw 'AffinityMask must be a nonzero 64-bit decimal or 0x-prefixed hexadecimal mask.'
    }
    $number
}

function Format-AffinityMask([uint64] $Mask) {
    '0x{0:X}' -f $Mask
}

function Get-ProcessAffinity([System.Diagnostics.Process] $Process) {
    $Process.Refresh()
    $bits = [System.BitConverter]::GetBytes($Process.ProcessorAffinity.ToInt64())
    [System.BitConverter]::ToUInt64($bits, 0)
}

function Quote-ProcessArgument([string] $Argument) {
    # Windows PowerShell 5.1 exposes Arguments as one string. Escape quotes and
    # backslashes for the native argv parser, with no shell interpretation.
    $quoted = $Argument -replace '(\\*)"', '$1$1\"'
    $quoted = $quoted -replace '(\\+)\z', '$1$1'
    '"' + $quoted + '"'
}

function New-SmokeConfig {
    [pscustomobject] @{
        passes = 2
        cases = @(
            foreach ($layout in 'ordered', 'disordered') {
                [pscustomobject] @{
                    name = "integration-$layout-1000"
                    arguments = @(
                        '--family', 'integration', '--entities', '1000', '--seed', '12345',
                        '--layout', $layout, '--warmup', '3', '--iterations', '100',
                        '--repeats', '2', '--verify-steps', '16'
                    )
                }
            }
        )
    }
}

function New-LaunchPlan($Configuration, [bool] $Reference) {
    $reserved = @('--implementation', '--protocol', '--start-gate', '--machine-control',
        '--csv', '--samples-csv', '--help', '--component-layouts')
    $passes = [int] $Configuration.passes
    if ($passes -lt 1 -or $null -eq $Configuration.cases -or @($Configuration.cases).Count -lt 1) {
        throw 'The config needs a positive passes value and at least one case.'
    }
    $names = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($case in $Configuration.cases) {
        if ($case.name -notmatch '^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$' -or !$names.Add($case.name)) {
            throw 'Case names must be unique and contain only letters, digits, hyphens, or underscores.'
        }
        $arguments = @($case.arguments)
        if ($arguments.Count -eq 0 -or $arguments.Count % 2 -ne 0) {
            throw "Case $($case.name) needs an array of option/value pairs."
        }
        $options = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
        for ($i = 0; $i -lt $arguments.Count; $i += 2) {
            $option = $arguments[$i]
            $value = $arguments[$i + 1]
            if ($option -isnot [string] -or $value -isnot [string] -or
                $option -cnotmatch '^--[a-z][a-z0-9-]*$' -or $option -in $reserved -or
                [string]::IsNullOrEmpty($value) -or $value.StartsWith('--') -or
                $value.Contains([char] 0) -or !$options.Add($option)) {
                throw "Invalid, duplicate, or runner-owned option in case $($case.name) at argument $i."
            }
        }
    }

    $ordinal = 0
    for ($pass = 0; $pass -lt $passes; $pass++) {
        $caseIndex = 0
        foreach ($case in $Configuration.cases) {
            $arguments = @($case.arguments)
            $familyIndex = [array]::IndexOf($arguments, '--family')
            $timed = $familyIndex -lt 0 -or $arguments[$familyIndex + 1] -cne 'retention'
            $order = if (($pass + $caseIndex) % 2 -eq 0) {
                'sparse-set', 'archetype'
            }
            else {
                'archetype', 'sparse-set'
            }
            if ($Reference) {
                $order += 'reference'
            }
            foreach ($implementation in $order) {
                $ordinal++
                [pscustomobject] @{
                    ordinal = $ordinal
                    pass = $pass + 1
                    name = $case.name
                    implementation = $implementation
                    timed = $timed
                    arguments = $arguments
                }
            }
            $caseIndex++
        }
    }
}

function Get-NativeText([string] $Program, [string[]] $Arguments) {
    $ErrorActionPreference = 'Continue'
    if (!(Get-Command $Program -ErrorAction SilentlyContinue)) {
        return 'unavailable'
    }
    $lines = @(& $Program @Arguments 2>&1)
    if ($LASTEXITCODE -ne 0) {
        return "unavailable ($Program exit $LASTEXITCODE) $($lines -join ' ')"
    }
    $lines -join [Environment]::NewLine
}

function Get-MachineDetails([string] $Project) {
    $cpu = 'unavailable'
    $registryCpu = 'unavailable'
    $os = [Environment]::OSVersion.VersionString
    try {
        $cpu = @(Get-CimInstance -ClassName Win32_Processor -ErrorAction Stop |
                Select-Object Name, SocketDesignation, NumberOfCores, NumberOfLogicalProcessors)
    }
    catch {
        $cpu = "unavailable ($($_.Exception.Message))"
    }
    try {
        $registryCpu = Get-ItemProperty -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0' |
            Select-Object ProcessorNameString, Identifier
    }
    catch {
        $registryCpu = "unavailable ($($_.Exception.Message))"
    }
    try {
        $version = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
        $os = $version | Select-Object ProductName, DisplayVersion, CurrentBuildNumber, UBR
    }
    catch {
        # Environment.OSVersion is the fallback on systems without registry access.
    }
    Push-Location -LiteralPath $Project
    try {
        $rustVersion = Get-NativeText 'rustc' @('-vV')
        $cargoVersion = Get-NativeText 'cargo' @('-Vv')
    }
    finally {
        Pop-Location
    }
    $worktree = Get-NativeText 'git' @('-C', $Project, 'status', '--porcelain', '--untracked-files=normal')
    [ordered] @{
        collectedUtc = [DateTime]::UtcNow.ToString('o')
        cpu = $cpu
        registryCpu = $registryCpu
        processorIdentifier = $env:PROCESSOR_IDENTIFIER
        logicalProcessorsVisibleToRunner = [Environment]::ProcessorCount
        logicalProcessorCoreClasses = 'unavailable. Package counts do not map logical processor numbers to P/E cores.'
        os = $os
        rustc = $rustVersion
        cargo = $cargoVersion
        activePowerPlan = Get-NativeText 'powercfg' @('/getactivescheme')
        revision = Get-NativeText 'git' @('-C', $Project, 'rev-parse', 'HEAD')
        worktreeState = if (!$worktree) { 'clean' } elseif ($worktree.StartsWith('unavailable')) { 'unavailable' } else { 'dirty' }
        worktree = $worktree
        compilerEnvironment = @(Get-ChildItem Env: | Where-Object Name -Match '^(RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_PROFILE_RELEASE_.*|CARGO_TARGET_.*_RUSTFLAGS)$' |
            Sort-Object Name | Select-Object Name, Value)
    }
}

function Build-Benchmark([string] $Project, [string] $Output, $Machine) {
    if ($Machine.rustc -notmatch '(?m)^host: (\S+)') {
        throw 'Could not determine the compiler host target from rustc -vV.'
    }
    $targetTriple = $Matches[1]
    $buildDirectory = Join-Path $Project 'target'
    $buildArguments = @('build', '--locked', '--release', '-p', 'gamorama5000-ecs-experiment',
        '--target', $targetTriple, '--target-dir', $buildDirectory)
    $buildLog = Join-Path (Split-Path -Parent $Output) 'build.txt'
    Push-Location -LiteralPath $Project
    try {
        # Windows PowerShell 5.1 can surface redirected native stderr as errors.
        # Cargo writes its regular progress there. The actual exit code decides.
        $ErrorActionPreference = 'Continue'
        $buildOutput = @(& cargo @buildArguments 2>&1 | ForEach-Object { $_.ToString() })
        $buildExit = $LASTEXITCODE
    }
    finally {
        Pop-Location
    }
    $ErrorActionPreference = 'Stop'
    $buildOutput | Set-Content -LiteralPath $buildLog -Encoding UTF8
    $buildOutput | Out-Host
    if ($buildExit -ne 0) {
        throw "Cargo release build failed with exit code $buildExit. Build log is at $buildLog."
    }
    $from = Join-Path $buildDirectory "$targetTriple\release\gamorama5000-ecs-experiment.exe"
    [System.IO.File]::Copy($from, $Output)
    [ordered] @{
        profile = 'release'
        target = $targetTriple
        arguments = $buildArguments
        sha256 = (Get-FileHash -LiteralPath $Output -Algorithm SHA256).Hash
    }
}

function Read-CaseCompletion([string] $Directory, [bool] $Samples) {
    if (!(Test-Path -LiteralPath $Directory -PathType Container)) {
        return $false
    }
    $complete = $false
    foreach ($attempt in Get-ChildItem -LiteralPath $Directory -Directory) {
        $resultPath = Join-Path $attempt.FullName 'result.json'
        if (Test-Path -LiteralPath $resultPath -PathType Leaf) {
            $result = Read-JsonFile $resultPath
            if ($result.status -eq 'completed' -and $result.exitCode -eq 0 -and
                (Test-Path -LiteralPath (Join-Path $attempt.FullName 'summary.csv') -PathType Leaf) -and
                (!$Samples -or (Test-Path -LiteralPath (Join-Path $attempt.FullName 'samples.csv') -PathType Leaf))) {
                $complete = $true
                continue
            }
        }
        $childPath = Join-Path $attempt.FullName 'child.json'
        if (Test-Path -LiteralPath $childPath -PathType Leaf) {
            $record = Read-JsonFile $childPath
            $previous = Get-Process -Id $record.pid -ErrorAction SilentlyContinue
            if ($null -ne $previous) {
                try {
                    if (!$previous.HasExited -and $previous.StartTime.ToUniversalTime().Ticks -eq [long] $record.processStartedTicks) {
                        throw "Benchmark child $($record.pid) from prior attempt $($attempt.Name) is still running."
                    }
                }
                finally {
                    $previous.Dispose()
                }
            }
        }
    }
    $complete
}

function Invoke-BenchmarkCase(
    $Case, [string] $Directory, [string] $Executable, [string] $Project,
    $Manifest, [string] $Invocation, [int] $LaunchOrder, [int] $Timeout
) {
    $attempt = Join-Path $Directory ('attempt-{0}-{1}' -f [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfff'), [guid]::NewGuid().ToString('N'))
    [void] [System.IO.Directory]::CreateDirectory($attempt)
    $csv = Join-Path $attempt 'summary.csv'
    $sampleCsv = Join-Path $attempt 'samples.csv'
    $gate = Join-Path $attempt 'start.gate'
    $expectSamples = $Manifest.exportSamples -and $Case.timed
    $arguments = @('--protocol', '2', '--implementation', $Case.implementation,
        '--machine-control', $Manifest.machineControl,
        '--start-gate', $gate, '--csv', $csv) + @($Case.arguments)
    if ($expectSamples) {
        $arguments += @('--samples-csv', $sampleCsv)
    }
    Write-NewJsonFile (Join-Path $attempt 'launch.json') ([ordered] @{
        invocation = $Invocation
        launchOrder = $LaunchOrder
        planOrder = $Case.ordinal
        case = $Case.name
        pass = $Case.pass
        implementation = $Case.implementation
        executable = $Executable
        arguments = $arguments
        preparedUtc = [DateTime]::UtcNow.ToString('o')
    })

    $info = [System.Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Executable
    $info.Arguments = ($arguments | ForEach-Object { Quote-ProcessArgument $_ }) -join ' '
    $info.WorkingDirectory = $Project
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true

    $child = [System.Diagnostics.Process]::new()
    $child.StartInfo = $info
    $stdout = $stderr = $stdoutCopy = $stderrCopy = $exitCode = $failure = $gateReleasedUtc = $null
    $started = $false
    $cleanupFailed = $false
    $control = [ordered] @{
        condition = $Manifest.machineControl
        requestedMask = $Manifest.affinityMask
        inheritedMask = $null
        effectiveMask = $null
        readbackError = $null
    }
    try {
        $stdout = [System.IO.File]::Open((Join-Path $attempt 'stdout.txt'), 'CreateNew', 'Write', 'Read')
        $stderr = [System.IO.File]::Open((Join-Path $attempt 'stderr.txt'), 'CreateNew', 'Write', 'Read')
        if (!$child.Start()) {
            throw 'Could not start the benchmark child.'
        }
        $started = $true
        $stdoutCopy = $child.StandardOutput.BaseStream.CopyToAsync($stdout)
        $stderrCopy = $child.StandardError.BaseStream.CopyToAsync($stderr)
        $actualStart = $child.StartTime.ToUniversalTime()
        Write-NewJsonFile (Join-Path $attempt 'child.json') ([ordered] @{
            pid = $child.Id
            processStartedUtc = $actualStart.ToString('o')
            processStartedTicks = $actualStart.Ticks
        })
        try {
            $inherited = Get-ProcessAffinity $child
            $control.inheritedMask = Format-AffinityMask $inherited
            if ($Manifest.affinityMask) {
                $requested = Read-AffinityMask $Manifest.affinityMask
                $signedBits = [System.BitConverter]::ToInt64([System.BitConverter]::GetBytes($requested), 0)
                $child.ProcessorAffinity = [IntPtr]::new($signedBits)
                $effective = Get-ProcessAffinity $child
                $control.effectiveMask = Format-AffinityMask $effective
                if ($effective -ne $requested) {
                    throw "Affinity readback $($control.effectiveMask) differs from requested $($Manifest.affinityMask)."
                }
            }
            else {
                $control.effectiveMask = $control.inheritedMask
            }
        }
        catch {
            $control.readbackError = $_.Exception.Message
            if ($Manifest.affinityMask) {
                throw
            }
        }
        finally {
            Write-NewJsonFile (Join-Path $attempt 'control.json') $control
        }
        [System.IO.File]::Open($gate, 'CreateNew').Dispose()
        $gateReleasedUtc = [DateTime]::UtcNow.ToString('o')
        if (!$child.WaitForExit($Timeout * 1000)) {
            throw "Benchmark exceeded the $Timeout second process timeout."
        }
        $exitCode = $child.ExitCode
        if ($exitCode -ne 0) {
            throw "Benchmark exited with code $exitCode."
        }
        if (!(Test-Path -LiteralPath $csv -PathType Leaf) -or
            ($expectSamples -and !(Test-Path -LiteralPath $sampleCsv -PathType Leaf))) {
            throw 'Benchmark exited without writing all requested CSV artifacts.'
        }
    }
    catch {
        $failure = $_.Exception.Message
    }
    finally {
        if ($started -and !$child.HasExited) {
            try {
                $child.Kill()
                if (!$child.WaitForExit(5000)) {
                    throw 'The started benchmark child did not exit after cleanup.'
                }
            }
            catch {
                $cleanupFailed = !$child.HasExited
                $failure = "$failure Worker cleanup failed. $($_.Exception.Message)"
            }
        }
        foreach ($copy in $stdoutCopy, $stderrCopy) {
            if (!$cleanupFailed -and $null -ne $copy) {
                try {
                    [void] $copy.GetAwaiter().GetResult()
                }
                catch {
                    $failure = "$failure Console capture failed. $($_.Exception.Message)"
                }
            }
        }
        foreach ($stream in $stdout, $stderr) {
            if ($null -ne $stream) {
                $stream.Dispose()
            }
        }
        $child.Dispose()
        Write-NewJsonFile (Join-Path $attempt 'result.json') ([ordered] @{
            status = if ($exitCode -eq 0 -and $null -eq $failure) { 'completed' } else { 'failed' }
            exitCode = $exitCode
            error = $failure
            gateReleasedUtc = $gateReleasedUtc
            finishedUtc = [DateTime]::UtcNow.ToString('o')
        })
    }
    if ($cleanupFailed) {
        throw "Benchmark child is still running. Session stopped at $attempt."
    }
    [pscustomobject] @{
        completed = $exitCode -eq 0 -and $null -eq $failure
        error = $failure
        directory = $attempt
    }
}

function Test-Runner {
    $config = New-SmokeConfig
    $config.passes = 1
    $plan = @(New-LaunchPlan $config $true)
    if (($plan.implementation -join ',') -ne 'sparse-set,archetype,reference,archetype,sparse-set,reference') {
        throw 'Smoke plan did not alternate implementations and append the optional reference.'
    }
    $config.passes = 2
    $plan = @(New-LaunchPlan $config $false)
    if (($plan.implementation -join ',') -ne 'sparse-set,archetype,archetype,sparse-set,archetype,sparse-set,sparse-set,archetype' -or
        ($plan.ordinal -join ',') -ne '1,2,3,4,5,6,7,8') {
        throw 'Two-pass launch order is incorrect.'
    }
    $config.cases[0].arguments = @('--family', 'retention', '--entities', '1000')
    $plan = @(New-LaunchPlan $config $false)
    if ($plan[0].timed -or !$plan[2].timed) {
        throw 'Retention was not separated from timed cases.'
    }
    $config.cases[0].arguments = @('--protocol', '1')
    $rejected = $false
    try { $null = @(New-LaunchPlan $config $false) } catch { $rejected = $true }
    if (!$rejected) {
        throw 'The configuration accepted an override of a runner-owned option.'
    }
    $rejected = $false
    try { $null = @(New-LaunchPlan ([pscustomobject] @{ passes = 1; cases = $null }) $false) }
    catch { $rejected = $true }
    if (!$rejected) {
        throw 'The configuration accepted a null case list.'
    }
    if ((Read-AffinityMask '0x10') -ne 16 -or (Read-AffinityMask '32') -ne 32) {
        throw 'Affinity mask conversion is incorrect.'
    }
    if ((Quote-ProcessArgument 'C:\a b\') -cne '"C:\a b\\"' -or (Quote-ProcessArgument 'a"b') -cne '"a\"b"') {
        throw 'Windows argument escaping is incorrect.'
    }
    'Runner self-test passed.'
}

if ($SelfTest) {
    Test-Runner
    return
}

$project = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$resuming = ![string]::IsNullOrEmpty($ResumeDirectory)
if ($resuming) {
    foreach ($override in 'Preset', 'ConfigPath', 'OutputRoot', 'AffinityMask', 'IncludeReference', 'ExportSamples') {
        if ($PSBoundParameters.ContainsKey($override)) {
            throw "Resume uses the recorded plan and cannot be combined with $override."
        }
    }
    $output = Get-SessionPath $ResumeDirectory
    $manifest = Read-JsonFile (Join-Path $output 'manifest.json')
    if ($manifest.protocol -ne 2) {
        throw 'This runner resumes protocol-2 sessions.'
    }
}
else {
    $configuration = if ($ConfigPath) {
        Read-JsonFile (Get-SessionPath $ConfigPath)
    }
    elseif ($Preset -eq 'Evaluation') {
        Read-JsonFile (Join-Path $PSScriptRoot 'benchmark-evaluation.example.json')
    }
    else {
        New-SmokeConfig
    }
    $mask = $null
    if ($PSBoundParameters.ContainsKey('AffinityMask')) {
        $mask = Format-AffinityMask (Read-AffinityMask $AffinityMask)
    }
    $manifest = [ordered] @{
        protocol = 2
        createdUtc = [DateTime]::UtcNow.ToString('o')
        machineControl = if ($mask) { "affinity-$mask" } else { 'unrestricted' }
        affinityMask = $mask
        exportSamples = [bool] $ExportSamples
        plan = @(New-LaunchPlan $configuration ([bool] $IncludeReference))
        build = $null
        machine = $null
    }
}

if ($PlanOnly) {
    $manifest | ConvertTo-Json -Depth 12
    return
}
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or ![Environment]::Is64BitProcess) {
    throw 'Run benchmarks from 64-bit PowerShell on Windows.'
}
if (!$resuming) {
    $sessionRoot = if ($OutputRoot) { Get-SessionPath $OutputRoot } else { Join-Path $project 'target\ecs-benchmarks' }
    $output = Join-Path $sessionRoot ('{0}-{1}' -f [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfff'), [guid]::NewGuid().ToString('N'))
    [void] [System.IO.Directory]::CreateDirectory($output)
}

$lock = [System.IO.File]::Open((Join-Path $output '.runner.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
try {
    $executable = Join-Path $output 'gamorama5000-ecs-experiment.exe'
    $machine = Get-MachineDetails $project
    if ($resuming) {
        if ((Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash -ne $manifest.build.sha256) {
            throw 'The saved release executable hash does not match the manifest.'
        }
    }
    else {
        $manifest.machine = $machine
        $manifest.build = Build-Benchmark $project $executable $machine
        Write-NewJsonFile (Join-Path $output 'manifest.json') $manifest
    }
    $invocation = [guid]::NewGuid().ToString('N')
    Write-NewJsonFile (Join-Path $output "invocation-$invocation.json") ([ordered] @{
        resumed = $resuming
        processTimeoutSeconds = $TimeoutSeconds
        machine = $machine
        binarySha256 = $manifest.build.sha256
    })
    Write-Host "Session output $output"
    $launchOrder = 0
    $failures = 0
    $directories = @{}
    $completed = @{}
    foreach ($case in $manifest.plan) {
        $directory = Join-Path (Join-Path $output 'runs') ('{0:D4}' -f [int] $case.ordinal)
        $directories[$case.ordinal] = $directory
        $completed[$case.ordinal] = Read-CaseCompletion $directory ($manifest.exportSamples -and $case.timed)
    }
    foreach ($case in $manifest.plan) {
        if ($completed[$case.ordinal]) {
            Write-Host "Skipping completed run $($case.ordinal) $($case.name) $($case.implementation)"
            continue
        }
        $launchOrder++
        Write-Host "Running $($case.ordinal) $($case.name) $($case.implementation)"
        $attempt = Invoke-BenchmarkCase $case $directories[$case.ordinal] $executable $project $manifest $invocation $launchOrder $TimeoutSeconds
        if (!$attempt.completed) {
            $failures++
            Write-Warning "$($case.name) / $($case.implementation) failed. $($attempt.error) Artifacts at $($attempt.directory)."
        }
    }
    if ($failures -ne 0) {
        throw "$failures benchmark attempts failed. Artifacts are in $output."
    }
}
finally {
    $lock.Dispose()
}
