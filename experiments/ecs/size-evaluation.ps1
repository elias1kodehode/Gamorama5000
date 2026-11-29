[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $InputRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $InputRoot).Path
$culture = [Globalization.CultureInfo]::InvariantCulture
$utf8 = [Text.UTF8Encoding]::new($false)

function Read-Json([string] $Path) {
    Get-Content -LiteralPath $Path -Encoding UTF8 -Raw | ConvertFrom-Json
}

function Read-CaseOutput([string] $Session, $Launch) {
    $runDirectory = Join-Path (Join-Path $Session 'runs') ('{0:D4}' -f [int]$Launch.ordinal)
    $attempts = @(Get-ChildItem -LiteralPath $runDirectory -Directory | Where-Object {
        $resultPath = Join-Path $_.FullName 'result.json'
        if (Test-Path -LiteralPath $resultPath) {
            $result = Read-Json $resultPath
            $result.status -eq 'completed' -and $result.exitCode -eq 0
        }
    })
    if ($attempts.Count -ne 1) {
        throw "Expected one successful pilot attempt in $runDirectory."
    }
    $path = $attempts[0].FullName
    $control = Read-Json (Join-Path $path 'control.json')
    if ($control.effectiveMask -ne '0x1' -or $control.readbackError) {
        throw "Unexpected pilot affinity at $path."
    }
    $rows = @(Import-Csv -LiteralPath (Join-Path $path 'summary.csv'))
    if ($rows.Count -ne 1) {
        throw "Expected one repeat at $path."
    }
    $row = $rows[0]
    if ($row.implementation -ne $Launch.implementation -or $row.protocol_version -ne '2' -or
        $row.preflight_scope -ne 'full-state' -or $row.final_state_verification -ne 'passed') {
        throw "Pilot identity or full correctness mismatch at $path."
    }
    $row
}

function Write-New([string] $Path, [string] $Contents) {
    $stream = [IO.File]::Open($Path, 'CreateNew', 'Write', 'None')
    try {
        $bytes = $utf8.GetBytes($Contents + [Environment]::NewLine)
        $stream.Write($bytes, 0, $bytes.Length)
    }
    finally {
        $stream.Dispose()
    }
}

$definitions = Read-Json (Join-Path $root 'case-definitions.json')
$pilotRows = @{}
$pilotArguments = @{}
$pilotHash = $null
foreach ($series in 'pilot-priority', 'pilot-scale') {
    $manifests = @(Get-ChildItem -LiteralPath (Join-Path $root $series) -Recurse -Filter manifest.json)
    if ($manifests.Count -ne 1) {
        throw "Expected one $series manifest."
    }
    $manifest = Read-Json $manifests[0].FullName
    if ($null -eq $pilotHash) {
        $pilotHash = $manifest.build.sha256
    }
    if ($manifest.build.sha256 -ne $pilotHash -or $manifest.affinityMask -ne '0x1') {
        throw 'Pilot release or control differs.'
    }
    foreach ($launch in $manifest.plan) {
        $name = $launch.name
        $row = Read-CaseOutput $manifests[0].Directory.FullName $launch
        if (!$pilotRows.ContainsKey($name)) {
            $pilotRows[$name] = @()
            $pilotArguments[$name] = @($launch.arguments)
        }
        if (($pilotArguments[$name] -join [Environment]::NewLine) -cne ($launch.arguments -join [Environment]::NewLine)) {
            throw "Pilot arguments differ for $name."
        }
        $pilotRows[$name] += $row
    }
}

$priority = [Collections.Generic.List[object]]::new()
$scale = [Collections.Generic.List[object]]::new()
$sizing = foreach ($definition in $definitions) {
    $names = @("$($definition.name)-12345", "$($definition.name)-20261129")
    $perStep = foreach ($name in $names) {
        if (!$pilotRows.ContainsKey($name)) {
            throw "Missing pilot case $name."
        }
        $matched = @($pilotRows[$name])
        $implementations = ($matched.implementation | Sort-Object) -join ','
        if ($matched.Count -ne 2 -or $implementations -ne 'archetype,sparse-set' -or
            @($matched.checksum | Select-Object -Unique).Count -ne 1 -or
            @($matched.total_operations | Select-Object -Unique).Count -ne 1) {
            throw "Missing or unequal paired pilot work for $name."
        }
        foreach ($row in $matched) {
            $median = [double]::Parse($row.median_ms, $culture)
            if ($median -gt 0) {
                $median
            }
            else {
                [double]::Parse($row.active_sample_ms, $culture) / [int]$row.samples
            }
        }
    }
    $observed = $perStep | Measure-Object -Minimum -Maximum
    $slower = [Math]::Max(0.000001, $observed.Maximum)
    $steps = [int][Math]::Max(20, [Math]::Min(80000, [Math]::Ceiling(130 / $slower)))
    $warmup = [int][Math]::Max($definition.pilotWarmup, [Math]::Min(200, [Math]::Ceiling(10 / $slower)))
    foreach ($name in $names) {
        $arguments = @($pilotArguments[$name])
        $arguments[[Array]::IndexOf($arguments, '--iterations') + 1] = [string]$steps
        $arguments[[Array]::IndexOf($arguments, '--warmup') + 1] = [string]$warmup
        $entry = [ordered]@{name = $name; arguments = $arguments}
        if ($definition.n -gt 10000) {
            $scale.Add($entry)
        }
        else {
            $priority.Add($entry)
        }
    }
    [pscustomobject]@{
        case = $definition.name
        family = $definition.family
        population = $definition.n
        warmup_steps = $warmup
        measured_steps = $steps
        verification_steps = $definition.verification
        slower_pilot_step_ms = $slower.ToString('G', $culture)
        estimated_fastest_active_ms = ($observed.Minimum * $steps).ToString('F3', $culture)
        estimated_slowest_active_ms = ($observed.Maximum * $steps).ToString('F3', $culture)
        eligible_for_final_replay = ([long]$definition.n * ($steps + $warmup) -le 20000000)
    }
}
if ($priority.Count + $scale.Count -ne $pilotRows.Count) {
    throw 'Pilot cases and sized cases differ.'
}
Write-New (Join-Path $root 'primary-priority.json') ([ordered]@{passes = 4; cases = @($priority.ToArray())} | ConvertTo-Json -Depth 7)
Write-New (Join-Path $root 'primary-scale.json') ([ordered]@{passes = 4; cases = @($scale.ToArray())} | ConvertTo-Json -Depth 7)
Write-New (Join-Path $root 'primary-sizing.csv') ($sizing | ConvertTo-Csv -NoTypeInformation | Out-String)
"Sized $($priority.Count + $scale.Count) seeded cases using executable $pilotHash."
