<#
.SYNOPSIS
Analyze protocol-2 ECS result directories without modifying their artifacts.
.DESCRIPTION
Series is the first directory below InputRoot. Pairing is confined to a
manifest session, case and pass. Case summaries use matched launches rather
than treating a launch's individual simulation steps as independent samples.
#>
[CmdletBinding()]
param(
    [string] $InputRoot = 'target/007a3b',
    [string] $OutputDirectory,
    [string[]] $Series,
    [switch] $SelfTest,
    [switch] $VerifySampleRows
)

$ErrorActionPreference = 'Stop'
$culture = [System.Globalization.CultureInfo]::InvariantCulture
$workCounters = @('visited', 'lookups', 'hits', 'writes', 'inserted', 'removed', 'spawned', 'despawned')
$memoryCategories = @('entity_metadata', 'sparse_indices', 'dense_indices', 'archetype_metadata', 'component_capacity', 'free_list', 'auxiliary')
$retentionPhases = @('initial', 'growth', 'structural', 'churn', 'contraction', 'final')
$runNames = @('sparse-set', 'archetype', 'reference')

function Require([bool] $Condition, [string] $Message) {
    if (!$Condition) { throw $Message }
}

function Read-JsonFile([string] $Path) {
    Require (Test-Path -LiteralPath $Path -PathType Leaf) "Missing $Path"
    Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json
}

function Number($Value) {
    $number = [double]::Parse([string] $Value, [System.Globalization.NumberStyles]::Float, $culture)
    Require (![double]::IsInfinity($number) -and ![double]::IsNaN($number)) "Non-finite number $Value"
    $number
}

function UInt($Value) {
    [uint64]::Parse([string] $Value, [System.Globalization.NumberStyles]::None, $culture)
}

function Instant($Value) {
    [DateTimeOffset]::Parse([string] $Value, $culture).ToUniversalTime()
}

function Median([double[]] $Values) {
    Require ($Values.Count -gt 0) 'Cannot summarize an empty series.'
    $sorted = @($Values | Sort-Object)
    $left = [int] [math]::Floor(($sorted.Count - 1) / 2)
    $right = [int] [math]::Floor($sorted.Count / 2)
    ($sorted[$left] + $sorted[$right]) / 2
}

function Signature([string[]] $Values) {
    # Length framing keeps argument vectors and metadata unambiguous.
    ($Values | ForEach-Object { "$($_.Length):$_" }) -join '|'
}

function Options([string[]] $Arguments) {
    Require (($Arguments.Count % 2) -eq 0) 'Argument list must contain flag/value pairs.'
    $options = @{}
    for ($i = 0; $i -lt $Arguments.Count; $i += 2) {
        $flag = $Arguments[$i]
        Require ($flag.StartsWith('--') -and !$options.ContainsKey($flag)) "Invalid or duplicate option $flag"
        $options[$flag] = $Arguments[$i + 1]
    }
    $options
}

function Option($Options, [string] $Flag, [string] $Default) {
    if ($Options.ContainsKey($Flag)) { $Options[$Flag] } else { $Default }
}

function Compare-TextFields($First, $Second, [string[]] $Fields, [string] $Context) {
    foreach ($field in $Fields) {
        Require ($First.PSObject.Properties[$field] -and $Second.PSObject.Properties[$field]) "$Context is missing $field"
        Require ([string] $First.$field -ceq [string] $Second.$field) "$Context differs in $field"
    }
}

function Compare-LaunchArguments($Plan, $Launch, $Manifest) {
    $expected = Options $Plan.arguments
    $actual = Options $Launch.arguments
    Require ($actual['--protocol'] -eq '2' -and $actual['--implementation'] -ceq $Plan.implementation -and
        $actual['--machine-control'] -ceq $Manifest.machineControl) 'Launch omitted or changed runner-owned identity/control options.'
    $runnerOptions = @('--protocol', '--implementation', '--machine-control', '--start-gate', '--csv', '--samples-csv')
    foreach ($key in @($actual.Keys)) {
        if ($key -in $runnerOptions) { continue }
        Require ($expected.ContainsKey($key) -and $expected[$key] -ceq $actual[$key]) "Launch arguments differ for $key"
    }
    foreach ($key in $expected.Keys) {
        Require ($actual.ContainsKey($key)) "Launch omitted planned flag $key"
    }
    $expected
}

function Verify-Coverage($Row) {
    $requested = UInt $Row.requested_verify_steps
    $checked = UInt $Row.verified_steps
    switch ($Row.preflight_scope) {
        'full-state' {
            Require ($checked -eq $requested -and !$Row.preflight_reason) 'Full preflight coverage does not match the requested count.'
        }
        'reduced-full-state' {
            Require ($checked -lt $requested -and $Row.preflight_reason) 'Reduced preflight is missing a scope or reason.'
        }
        'lifecycle-only' {
            Require ($checked -eq 0 -and $Row.preflight_reason) 'Lifecycle-only verification is missing a scope or reason.'
        }
        default { throw "Unknown preflight scope $($Row.preflight_scope)" }
    }
    switch ($Row.final_state_verification) {
        'passed' {
            Require (!$Row.final_state_reason -and (UInt $Row.replayed_warmup_steps) -eq (UInt $Row.warmup_iterations) -and
                (UInt $Row.replayed_measured_steps) -eq (UInt $Row.samples)) 'Final replay counts do not match the completed warm-up and measurement.'
        }
        'skipped' {
            Require ($Row.final_state_reason -and (UInt $Row.replayed_warmup_steps) -eq 0 -and
                (UInt $Row.replayed_measured_steps) -eq 0) 'Skipped final replay is missing an explicit reason or claims replayed steps.'
        }
        default { throw "Unknown final replay status $($Row.final_state_verification)" }
    }
    $expected = if ($Row.preflight_scope -eq 'full-state' -and $Row.final_state_verification -eq 'passed') {
        'passed'
    } else { 'reduced-coverage' }
    Require ($Row.correctness -ceq $expected) 'Overall correctness label disagrees with verification scope.'
}

function Test-Memory($Row, [string] $ReservedColumn) {
    $reserved = UInt $Row.$ReservedColumn
    $total = [uint64] 0
    foreach ($column in $memoryCategories) { $total += UInt $Row.$column }
    Require ($total -eq $reserved -and (UInt $Row.live_payload) -le $reserved) 'Memory category accounting does not sum to reserved bytes.'
    if ($Row.reserved_unused -ne 'unavailable') {
        Require ((UInt $Row.reserved_unused) -le $reserved) 'Unused reserved bytes exceed all reserved bytes.'
    }
}

function Verify-TimedRow($Row, $Options, $Plan, $Manifest, [int] $Index) {
    Require ($Row.protocol_version -eq '2' -and $Row.measurement_mode -eq 'individual-step' -and $Row.build -eq 'release' -and
        $Row.implementation -ceq $Plan.implementation -and $Row.machine_control -ceq $Manifest.machineControl) 'Incompatible summary identity, build, or measurement mode.'
    $expected = [ordered] @{
        workload = Option $Options '--family' 'movement'
        entities = Option $Options '--entities' '1000'
        seed = Option $Options '--seed' '12345'
        layout = Option $Options '--layout' 'ordered'
        access = Option $Options '--access' 'hit'
        active_percent = Option $Options '--active-percent' '5'
        churn_percent = Option $Options '--churn-percent' '10'
        large_payload = ([string] ((Option $Options '--payload' 'small') -eq 'large')).ToLowerInvariant()
        configured_signatures = Option $Options '--signatures' '32'
        affected_percent = Option $Options '--affected-percent' '10'
        trace_lanes = Option $Options '--trace-lanes' '1'
        requested_verify_steps = Option $Options '--verify-steps' '20'
        warmup_iterations = Option $Options '--warmup' '3'
        repeats = Option $Options '--repeats' '2'
    }
    foreach ($key in $expected.Keys) {
        if ($key -in @('workload', 'layout', 'access', 'large_payload')) {
            Require ($Row.$key -ieq $expected[$key]) "Summary $key differs from the planned options."
        } else {
            Require ((UInt $Row.$key) -eq (UInt $expected[$key])) "Summary $key differs from the planned options."
        }
    }
    $variant = switch ($expected.workload) {
        { $_ -in @('fragmentation','structural-batch','mixed-gameplay') } { $_; break }
        'random' { if ((UInt $expected.trace_lanes) -gt 1) { 'rotating-trace' } else { 'legacy' }; break }
        default { 'legacy' }
    }
    Require ($Row.workload_variant -ceq $variant) 'Wrong workload variant.'
    $samples = UInt $Row.samples
    $sampleLimit = UInt $Row.sample_limit
    Require ((UInt $Row.repeat) -eq $Index -and $samples -gt 0 -and $samples -le $sampleLimit -and $sampleLimit -eq 100000) 'Invalid repeat ordinal or sample count.'
    if ($Options.ContainsKey('--seconds')) {
        Require ($Row.limit_kind -eq 'seconds' -and [math]::Abs((Number $Row.limit_value) - (Number $Options['--seconds'])) -le 1e-9) 'Duration limit differs from plan.'
        Require ($Row.sample_cap_reached -in @('true', 'false')) 'Invalid duration cap flag.'
        if ($Row.sample_cap_reached -eq 'true') {
            Require ($samples -eq $sampleLimit) 'Duration reports a sample cap before reaching it.'
        } else {
            Require (((Number $Row.measurement_wall_ms) + 0.000001) -ge (1000 * (Number $Row.limit_value))) 'Duration stopped before the requested wall time.'
        }
    } else {
        $steps = UInt (Option $Options '--iterations' '20')
        Require ($Row.limit_kind -eq 'iterations' -and (UInt $Row.limit_value) -eq $steps -and $samples -eq $steps -and
            $Row.sample_cap_reached -eq 'false') 'Fixed measured iterations differ from plan.'
    }
    $min = Number $Row.min_ms
    $median = Number $Row.median_ms
    $mean = Number $Row.mean_ms
    $p95 = Number $Row.p95_ms
    $p99 = Number $Row.p99_ms
    $max = Number $Row.max_ms
    $active = Number $Row.active_sample_ms
    Require ($min -ge 0 -and $min -le $median -and $median -le $p95 -and $p95 -le $p99 -and $p99 -le $max -and
        $min -le $mean -and $mean -le $max -and $active -ge 0 -and
        $active -le ((Number $Row.measurement_wall_ms) + 0.000001) -and (Number $Row.setup_ms) -ge 0) 'Inconsistent sample distribution or measurement intervals.'
    $operations = [uint64] 0
    foreach ($counter in $workCounters) {
        $count = UInt $Row.$counter
        Require ((UInt $Row."total_$counter") -eq $count * $samples) "Total $counter does not match completed sample work."
        if ($counter -ne 'hits') { $operations += $count * $samples }
    }
    Require ((UInt $Row.total_operations) -eq $operations) 'Total logical operation count disagrees with counters.'
    $rate = Number $Row.ops_per_second
    if ($active -gt 0) {
        $expectedRate = [double] $operations * 1000 / $active
        Require ([math]::Abs($rate - $expectedRate) -le [math]::Max(0.000002, $expectedRate * 0.000005)) 'Throughput disagrees with work and active sample time.'
    } elseif ($rate -ne 0) { throw 'Nonzero rate without measured active time.' }
    $null = UInt $Row.checksum
    Require ((UInt $Row.live_entities) -eq (UInt $Row.entities)) 'Live population differs from configured population.'
    Test-Memory $Row 'reserved_bytes'
    Verify-Coverage $Row
}

function Verify-Retention($Rows, $Options, $Plan, $Manifest) {
    Require ($Rows.Count -eq $retentionPhases.Count) 'Retention output must contain six ordered checkpoints.'
    $peak = UInt (Option $Options '--entities' '1000')
    $seed = UInt (Option $Options '--seed' '12345')
    $churn = UInt (Option $Options '--churn-percent' '10')
    for ($i = 0; $i -lt $Rows.Count; $i++) {
        $row = $Rows[$i]
        Require ($row.protocol -eq '2' -and $row.family -eq 'retention' -and $row.measurement_mode -eq 'untimed' -and
            $row.checkpoint -eq $retentionPhases[$i] -and $row.verification -eq 'checkpoint' -and
            $row.implementation -ceq $Plan.implementation -and $row.machine_control -ceq $Manifest.machineControl -and
            (UInt $row.peak_entities) -eq $peak -and (UInt $row.seed) -eq $seed -and (UInt $row.churn_percent) -eq $churn) 'Retention checkpoint identity or options differ from plan.'
        Require ((UInt $row.live_entities) -le $peak -and (UInt $row.populated_signatures) -le (UInt $row.encountered_signatures)) 'Retention population or signature counts are inconsistent.'
        if ($i -gt 0) {
            foreach ($field in @('encountered_signatures', 'added', 'removed', 'spawned', 'despawned')) {
                Require ((UInt $row.$field) -ge (UInt $Rows[$i - 1].$field)) "Retention cumulative $field decreased."
            }
        }
        $spawns = UInt $row.spawned
        $despawns = UInt $row.despawned
        Require ($spawns -ge $despawns -and ($spawns - $despawns) -eq (UInt $row.live_entities)) 'Retention population differs from cumulative births and deaths.'
        Test-Memory $row 'reserved'
    }
}

function Verify-SampleExport([string] $Path, $Rows, [bool] $CheckRows) {
    Require (Test-Path -LiteralPath $Path -PathType Leaf) 'Missing promised sample export.'
    $reader = [IO.File]::OpenText($Path)
    try {
        Require ($reader.ReadLine() -ceq 'protocol_version,measurement_mode,implementation,workload,workload_variant,layout,seed,entities,machine_control,repeat,sample,elapsed_ns') 'Unexpected sample export header.'
        if (!$CheckRows) { return }
        foreach ($row in $Rows) {
            $prefix = "2,$($row.measurement_mode),$($row.implementation),$($row.workload),$($row.workload_variant),$($row.layout),$($row.seed),$($row.entities),$($row.machine_control),$($row.repeat),"
            $sum = [uint64] 0
            for ($i = 1; $i -le [int] $row.samples; $i++) {
                $line = $reader.ReadLine()
                $expected = "$prefix$i,"
                Require ($line -and $line.StartsWith($expected, [StringComparison]::Ordinal)) 'Sample identity, repeat or sequence does not match the summary.'
                $sum += UInt ($line.Substring($expected.Length))
            }
            Require ([math]::Abs($sum / 1000000.0 - (Number $row.active_sample_ms)) -le 0.000001) 'Raw sample duration total does not match the active sample time.'
        }
        Require ($null -eq $reader.ReadLine()) 'Sample export has extra rows.'
    } finally { $reader.Dispose() }
}

function Machine-Signature($Machine) {
    $fields = @('processorIdentifier', 'registryCpu', 'logicalProcessorsVisibleToRunner', 'os', 'activePowerPlan', 'rustc', 'cargo', 'compilerEnvironment')
    $values = foreach ($field in $fields) {
        ConvertTo-Json -InputObject $Machine.$field -Compress -Depth 8
    }
    $digest = [Security.Cryptography.SHA256]::Create()
    try {
        $data = [Text.Encoding]::UTF8.GetBytes((Signature $values))
        [BitConverter]::ToString($digest.ComputeHash($data)).Replace('-', '')
    } finally { $digest.Dispose() }
}

function Verify-Control($Control, $Manifest) {
    Require ($Control.condition -ceq $Manifest.machineControl -and [string] $Control.requestedMask -ieq [string] $Manifest.affinityMask) 'Recorded machine control differs from the manifest.'
    if ($Manifest.affinityMask) {
        Require (!$Control.readbackError -and $Control.effectiveMask -ieq $Manifest.affinityMask -and
            $Control.effectiveMask -match '^0x[0-9a-f]+$') 'Controlled attempt did not record matching affinity readback.'
        $mask = [Convert]::ToUInt64($Control.effectiveMask.Substring(2), 16)
        Require ($mask -ne 0) 'Controlled attempt recorded an empty affinity mask.'
        return (($mask -band ($mask - 1)) -eq 0)
    }
    Require ($Control.readbackError -or !$Control.effectiveMask -or
        $Control.effectiveMask -ieq $Control.inheritedMask) 'Unrestricted attempt did not leave inherited affinity in place.'
    $false
}

function Read-Attempt($Plan, $Manifest, [string] $SeriesName, [string] $Session, $Directory, $Invocations, [string] $SessionIssue) {
    $record = [ordered] @{
        series = $SeriesName
        session = $Session
        case = [string] $Plan.name
        pass = [int] $Plan.pass
        implementation = [string] $Plan.implementation
        plan_order = [int] $Plan.ordinal
        launch_order = $null
        invocation = $null
        status = 'missing'
        runner_status = $null
        reason = ''
        exit_code = $null
        timed = [bool] $Plan.timed
        machine_control = [string] $Manifest.machineControl
        requested_affinity = $null
        inherited_affinity = $null
        effective_affinity = $null
        single_processor = $false
        affinity_readback_error = $null
        machine_signature = $null
        binary_sha256 = [string] $Manifest.build.sha256
        profile = [string] $Manifest.build.profile
        target = [string] $Manifest.build.target
        prepared_utc = $null
        process_started_utc = $null
        gate_released_utc = $null
        finished_utc = $null
        attempt_path = $Directory
        summary_path = $null
        sample_path = $null
        sample_audit = 'not-promised'
    }
    $rows = @()
    $optionKey = ''
    if (!$Directory) {
        $record.reason = 'No attempt directory for planned launch.'
        return [pscustomobject] @{ Record = [pscustomobject] $record; Rows = $rows; OptionKey = $optionKey }
    }
    $summary = Join-Path $Directory 'summary.csv'
    $samplesPath = Join-Path $Directory 'samples.csv'
    if (Test-Path -LiteralPath $summary -PathType Leaf) { $record.summary_path = $summary }
    if (Test-Path -LiteralPath $samplesPath -PathType Leaf) { $record.sample_path = $samplesPath }
    try {
        $launch = Read-JsonFile (Join-Path $Directory 'launch.json')
        $record.launch_order = [int] $launch.launchOrder
        $record.invocation = $launch.invocation
        $record.prepared_utc = $launch.preparedUtc
        $resultPath = Join-Path $Directory 'result.json'
        if (!(Test-Path -LiteralPath $resultPath -PathType Leaf)) {
            $record.status = 'incomplete'
            $record.reason = 'No completed result record.'
            return [pscustomobject] @{ Record = [pscustomobject] $record; Rows = $rows; OptionKey = $optionKey }
        }
        $result = Read-JsonFile $resultPath
        $record.runner_status = $result.status
        $record.exit_code = $result.exitCode
        $record.gate_released_utc = $result.gateReleasedUtc
        $record.finished_utc = $result.finishedUtc
        $controlPath = Join-Path $Directory 'control.json'
        if (Test-Path -LiteralPath $controlPath -PathType Leaf) {
            $control = Read-JsonFile $controlPath
            $record.requested_affinity = $control.requestedMask
            $record.inherited_affinity = $control.inheritedMask
            $record.effective_affinity = $control.effectiveMask
            $record.affinity_readback_error = $control.readbackError
        }
        if ($result.status -ne 'completed' -or $null -eq $result.exitCode -or $result.exitCode -ne 0 -or $result.error) {
            $record.status = 'failed'
            $record.reason = if ($result.error) { $result.error } else { 'Runner did not record a successful exit.' }
            return [pscustomobject] @{ Record = [pscustomobject] $record; Rows = $rows; OptionKey = $optionKey }
        }
        Require (!$SessionIssue) $SessionIssue
        Require ($launch.planOrder -eq $Plan.ordinal -and $launch.case -ceq $Plan.name -and $launch.pass -eq $Plan.pass -and
            $launch.implementation -ceq $Plan.implementation -and $launch.launchOrder -gt 0) 'Launch identity differs from the manifest plan.'
        Require ($Invocations.ContainsKey([string] $launch.invocation)) 'Launch has no saved invocation metadata.'
        $invocation = $Invocations[[string] $launch.invocation]
        Require ($invocation.Metadata.binarySha256 -ieq $Manifest.build.sha256 -and $invocation.Metadata.machine) 'Invocation executable or machine metadata differs from the manifest.'
        $record.machine_signature = $invocation.MachineSignature

        $child = Read-JsonFile (Join-Path $Directory 'child.json')
        $record.process_started_utc = $child.processStartedUtc
        $prepared = Instant $launch.preparedUtc
        $started = Instant $child.processStartedUtc
        $gate = Instant $result.gateReleasedUtc
        $finished = Instant $result.finishedUtc
        Require ($child.pid -gt 0 -and $prepared -le $started -and $started -le $gate -and $gate -le $finished -and
            (Test-Path -LiteralPath (Join-Path $Directory 'start.gate') -PathType Leaf)) 'Missing gate or inconsistent launch chronology.'
        $control = Read-JsonFile $controlPath
        $record.single_processor = Verify-Control $control $Manifest
        $planOptions = Compare-LaunchArguments $Plan $launch $Manifest
        $optionKey = Signature @(foreach ($name in ($planOptions.Keys | Sort-Object)) { $name; $planOptions[$name] })
        Require (Test-Path -LiteralPath $summary -PathType Leaf) 'Missing summary CSV.'
        $rows = @(Import-Csv -LiteralPath $summary -Encoding UTF8)
        if ($Plan.timed) {
            Require ($rows.Count -eq (UInt (Option $planOptions '--repeats' '2'))) 'Summary repeat count differs from plan.'
            for ($i = 0; $i -lt $rows.Count; $i++) { Verify-TimedRow $rows[$i] $planOptions $Plan $Manifest ($i + 1) }
            if ($Manifest.exportSamples) {
                Verify-SampleExport $samplesPath $rows ([bool] $VerifySampleRows)
                $record.sample_audit = if ($VerifySampleRows) { 'rows-and-sums' } else { 'header-and-existence' }
            }
        } else { Verify-Retention $rows $planOptions $Plan $Manifest }
        $record.status = 'valid'
    } catch {
        $record.status = 'invalid'
        $record.reason = $_.Exception.Message
    }
    [pscustomobject] @{ Record = [pscustomobject] $record; Rows = $rows; OptionKey = $optionKey }
}

function Tagged-Row($Record, $Row) {
    $columns = [ordered] @{}
    foreach ($field in $Record.PSObject.Properties) { $columns[$field.Name] = $field.Value }
    foreach ($field in $Row.PSObject.Properties) {
        if (!$columns.Contains($field.Name)) { $columns[$field.Name] = $field.Value }
    }
    [pscustomobject] $columns
}

function Summarize-Launch($Attempt) {
    $rows = $Attempt.Rows
    $row = $rows[0]
    $first = $Attempt.Record
    $p95Supported = @($rows | Where-Object { (UInt $_.samples) -lt 20 }).Count -eq 0
    $p99Supported = @($rows | Where-Object { (UInt $_.samples) -lt 100 }).Count -eq 0
    $p95 = if ($p95Supported) { Median @($rows | ForEach-Object { Number $_.p95_ms }) }
    $p99 = if ($p99Supported) { Median @($rows | ForEach-Object { Number $_.p99_ms }) }
    [pscustomobject] @{
        series = $first.series; session = $first.session; case = $first.case; pass = $first.pass
        implementation = $first.implementation; invocation = $first.invocation
        plan_order = $first.plan_order; launch_order = $first.launch_order; gate_released_utc = $first.gate_released_utc
        machine_control = $first.machine_control; effective_affinity = $first.effective_affinity; machine_signature = $first.machine_signature
        binary_sha256 = $first.binary_sha256; attempt_path = $first.attempt_path
        workload = $row.workload; workload_variant = $row.workload_variant; layout = $row.layout; seed = $row.seed; entities = $row.entities
        access = $row.access; active_percent = $row.active_percent; churn_percent = $row.churn_percent
        affected_percent = $row.affected_percent; configured_signatures = $row.configured_signatures
        large_payload = $row.large_payload; trace_lanes = $row.trace_lanes
        repeats = $rows.Count
        mean_of_repeat_means_ms = ($rows | ForEach-Object { Number $_.mean_ms } | Measure-Object -Average).Average
        median_of_repeat_medians_ms = Median @($rows | ForEach-Object { Number $_.median_ms })
        median_repeat_p95_ms = $p95
        median_repeat_p99_ms = $p99
        median_ops_per_second = Median @($rows | ForEach-Object { Number $_.ops_per_second })
        median_setup_ms = Median @($rows | ForEach-Object { Number $_.setup_ms })
        median_active_sample_ms = Median @($rows | ForEach-Object { Number $_.active_sample_ms })
        median_measurement_wall_ms = Median @($rows | ForEach-Object { Number $_.measurement_wall_ms })
        median_reserved_bytes = Median @($rows | ForEach-Object { Number $_.reserved_bytes })
        live_payload = $row.live_payload
        populated_signatures = $row.populated_signatures; encountered_signatures = $row.encountered_signatures
        matching_signatures = $row.matching_signatures; matching_entities = $row.matching_entities
        preflight_scope = $row.preflight_scope
        final_state_verification = ($rows.final_state_verification | Sort-Object -Unique) -join ','
        min_samples = ($rows | ForEach-Object { UInt $_.samples } | Measure-Object -Minimum).Minimum
    }
}

function Match-Case($Sparse, $Arch) {
    $a = $Sparse.Record
    $b = $Arch.Record
    Compare-TextFields $a $b @('series', 'session', 'case', 'pass', 'timed', 'machine_control', 'effective_affinity', 'single_processor', 'machine_signature', 'binary_sha256') 'Matched launch'
    Require ($Sparse.OptionKey -ceq $Arch.OptionKey -and $Sparse.Rows.Count -eq $Arch.Rows.Count) 'Matched launches have different options or row counts.'
    $aGate = Instant $a.gate_released_utc
    $bGate = Instant $b.gate_released_utc
    $aFinished = Instant $a.finished_utc
    $bFinished = Instant $b.finished_utc
    Require ($aFinished -le $bGate -or $bFinished -le $aGate) 'Matched benchmark lifetimes overlap.'
    $first = if ($aGate -lt $bGate) { $a.implementation } else { $b.implementation }
    if ($a.invocation -eq $b.invocation) {
        Require (($a.launch_order -lt $b.launch_order) -eq ($aGate -lt $bGate)) 'Actual launch order disagrees with the gate timestamps.'
    }
    $plannedFirst = if ($a.plan_order -lt $b.plan_order) { $a.implementation } else { $b.implementation }
    [pscustomobject] @{
        series = $a.series; session = $a.session; case = $a.case; pass = $a.pass
        machine_control = $a.machine_control; effective_affinity = $a.effective_affinity; single_processor = $a.single_processor
        machine_signature = $a.machine_signature; binary_sha256 = $a.binary_sha256
        configuration_key = $Sparse.OptionKey
        first_implementation = $first; planned_first = $plannedFirst; matches_plan_order = $first -eq $plannedFirst
        same_invocation = $a.invocation -eq $b.invocation
        gate_gap_seconds = [math]::Abs(($aGate - $bGate).TotalSeconds)
        sparse_attempt = $a.attempt_path; archetype_attempt = $b.attempt_path
    }
}

function Timed-Pair($Sparse, $Arch, $Identity) {
    $fields = @('workload', 'workload_variant', 'phase', 'distribution', 'layout', 'seed', 'entities', 'access',
        'build', 'os', 'arch', 'cpu', 'logical_cpus',
        'active_percent', 'churn_percent', 'affected_percent', 'large_payload', 'trace_lanes', 'trace_indices',
        'configured_signatures', 'populated_signatures', 'encountered_signatures', 'matching_signatures', 'matching_entities',
        'repeat', 'repeats', 'samples', 'warmup_iterations', 'limit_kind', 'limit_value', 'sample_limit',
        'requested_verify_steps', 'verified_steps', 'preflight_scope', 'preflight_reason', 'final_state_verification',
        'final_state_reason', 'replayed_warmup_steps', 'replayed_measured_steps', 'live_entities', 'live_payload',
        'checksum', 'total_operations') + $workCounters + @($workCounters | ForEach-Object { "total_$_" })
    for ($i = 0; $i -lt $Sparse.Rows.Count; $i++) {
        Compare-TextFields $Sparse.Rows[$i] $Arch.Rows[$i] $fields "Matched repeat $($i + 1)"
        Require ($Sparse.Rows[$i].sample_cap_reached -eq 'false' -and $Arch.Rows[$i].sample_cap_reached -eq 'false') 'A capped duration does not form a complete matched window.'
    }

    $s = Summarize-Launch $Sparse
    $a = Summarize-Launch $Arch
    $sm = $s.median_of_repeat_medians_ms
    $am = $a.median_of_repeat_medians_ms
    $ratio = $relativeTime = $null
    if ($sm -gt 0.0 -and $am -gt 0.0) {
        $ratio = $sm / $am
        $relativeTime = 100 * ($am - $sm) / $sm
    }
    Tagged-Row $Identity ([pscustomobject] @{
        workload = $s.workload; workload_variant = $s.workload_variant; layout = $s.layout; seed = $s.seed; entities = $s.entities
        access = $s.access; active_percent = $s.active_percent; churn_percent = $s.churn_percent
        affected_percent = $s.affected_percent; configured_signatures = $s.configured_signatures
        large_payload = $s.large_payload; trace_lanes = $s.trace_lanes
        repeats = $s.repeats; min_samples = [math]::Min($s.min_samples, $a.min_samples)
        sparse_median_ms = $sm; archetype_median_ms = $am
        sparse_mean_ms = $s.mean_of_repeat_means_ms; archetype_mean_ms = $a.mean_of_repeat_means_ms
        sparse_ops_per_second = $s.median_ops_per_second; archetype_ops_per_second = $a.median_ops_per_second
        sparse_active_ms = $s.median_active_sample_ms; archetype_active_ms = $a.median_active_sample_ms
        sparse_wall_ms = $s.median_measurement_wall_ms; archetype_wall_ms = $a.median_measurement_wall_ms
        sparse_p95_ms = $s.median_repeat_p95_ms; archetype_p95_ms = $a.median_repeat_p95_ms
        sparse_p99_ms = $s.median_repeat_p99_ms; archetype_p99_ms = $a.median_repeat_p99_ms
        sparse_reserved_bytes = $s.median_reserved_bytes; archetype_reserved_bytes = $a.median_reserved_bytes
        archetype_minus_sparse_reserved_bytes = $a.median_reserved_bytes - $s.median_reserved_bytes
        live_payload = $s.live_payload
        populated_signatures = $s.populated_signatures; encountered_signatures = $s.encountered_signatures
        matching_signatures = $s.matching_signatures; matching_entities = $s.matching_entities
        preflight_scope = $s.preflight_scope; final_state_verification = $s.final_state_verification
        sparse_over_archetype_median = $ratio
        archetype_relative_time_percent = $relativeTime
    })
}

function Retention-Pairs($Sparse, $Arch, $Identity) {
    $fields = @('seed', 'peak_entities', 'churn_percent', 'checkpoint', 'live_entities', 'live_payload',
        'populated_signatures', 'encountered_signatures', 'added', 'removed', 'spawned', 'despawned')
    $rows = for ($i = 0; $i -lt $Sparse.Rows.Count; $i++) {
        $s = $Sparse.Rows[$i]
        $a = $Arch.Rows[$i]
        Compare-TextFields $s $a $fields "Matched retention checkpoint $($s.checkpoint)"
        $metrics = [ordered] @{
            workload = 'retention'; seed = $s.seed; entities = $s.peak_entities; churn_percent = $s.churn_percent
            checkpoint = $s.checkpoint; live_entities = $s.live_entities; live_payload = $s.live_payload
            populated_signatures = $s.populated_signatures; encountered_signatures = $s.encountered_signatures
            added = $s.added; removed = $s.removed; spawned = $s.spawned; despawned = $s.despawned
            sparse_reserved_bytes = UInt $s.reserved; archetype_reserved_bytes = UInt $a.reserved
            archetype_minus_sparse_reserved_bytes = [long] $a.reserved - [long] $s.reserved
        }
        foreach ($field in $memoryCategories + 'reserved_unused') {
            $metrics["sparse_$field"] = $s.$field
            $metrics["archetype_$field"] = $a.$field
        }
        Tagged-Row $Identity ([pscustomobject] $metrics)
    }
    $rows
}

function Optional-Median($Rows, [string] $Field) {
    $values = @($Rows | ForEach-Object { if ($null -ne $_.$Field) { [double] $_.$Field } })
    if ($values.Count) { Median $values }
}

function Summarize-Case($Rows) {
    $first = $Rows[0]
    $identity = [ordered] @{}
    foreach ($field in @('series', 'case', 'machine_control', 'effective_affinity', 'single_processor', 'machine_signature', 'binary_sha256',
        'configuration_key', 'workload', 'workload_variant', 'layout', 'seed', 'entities', 'access', 'active_percent',
        'churn_percent', 'affected_percent', 'configured_signatures', 'large_payload', 'trace_lanes', 'live_payload',
        'populated_signatures', 'encountered_signatures', 'matching_signatures', 'matching_entities')) {
        $identity[$field] = $first.$field
    }
    $ratios = @($Rows | ForEach-Object { [double] $_.sparse_over_archetype_median })
    $logs = @($ratios | ForEach-Object { [math]::Log($_) })
    $sparse = @($Rows | ForEach-Object { [double] $_.sparse_median_ms })
    $arch = @($Rows | ForEach-Object { [double] $_.archetype_median_ms })
    $sm = Median $sparse
    $am = Median $arch
    $identity['paired_launches'] = $Rows.Count
    $identity['sparse_first_pairs'] = @($Rows | Where-Object first_implementation -EQ 'sparse-set').Count
    $identity['archetype_first_pairs'] = @($Rows | Where-Object first_implementation -EQ 'archetype').Count
    $identity['cross_invocation_pairs'] = @($Rows | Where-Object { !$_.same_invocation }).Count
    $identity['altered_order_pairs'] = @($Rows | Where-Object { !$_.matches_plan_order }).Count
    $identity['sparse_over_archetype_median'] = [math]::Exp((Median $logs))
    $identity['sparse_over_archetype_geomean'] = [math]::Exp(($logs | Measure-Object -Average).Average)
    $identity['sparse_over_archetype_min'] = ($ratios | Measure-Object -Minimum).Minimum
    $identity['sparse_over_archetype_max'] = ($ratios | Measure-Object -Maximum).Maximum
    $identity['archetype_relative_time_percent'] = 100 * (1 / $identity['sparse_over_archetype_median'] - 1)
    $identity['sparse_across_launch_median_ms'] = $sm
    $identity['archetype_across_launch_median_ms'] = $am
    $identity['sparse_min_launch_median_ms'] = ($sparse | Measure-Object -Minimum).Minimum
    $identity['sparse_max_launch_median_ms'] = ($sparse | Measure-Object -Maximum).Maximum
    $identity['archetype_min_launch_median_ms'] = ($arch | Measure-Object -Minimum).Minimum
    $identity['archetype_max_launch_median_ms'] = ($arch | Measure-Object -Maximum).Maximum
    $identity['sparse_launch_median_mad_percent'] = 100 * (Median @($sparse | ForEach-Object { [math]::Abs($_ - $sm) })) / $sm
    $identity['archetype_launch_median_mad_percent'] = 100 * (Median @($arch | ForEach-Object { [math]::Abs($_ - $am) })) / $am
    $identity['sparse_arithmetic_launch_mean_ms'] = ($Rows.sparse_mean_ms | Measure-Object -Average).Average
    $identity['archetype_arithmetic_launch_mean_ms'] = ($Rows.archetype_mean_ms | Measure-Object -Average).Average
    foreach ($field in @('sparse_p95_ms', 'archetype_p95_ms', 'sparse_p99_ms', 'archetype_p99_ms',
        'sparse_ops_per_second', 'archetype_ops_per_second', 'sparse_active_ms', 'archetype_active_ms',
        'sparse_wall_ms', 'archetype_wall_ms', 'sparse_reserved_bytes', 'archetype_reserved_bytes',
        'archetype_minus_sparse_reserved_bytes')) {
        $identity[$field] = Optional-Median $Rows $field
    }
    $identity['p95_pairs'] = @($Rows | Where-Object { $null -ne $_.sparse_p95_ms -and $null -ne $_.archetype_p95_ms }).Count
    $identity['p99_pairs'] = @($Rows | Where-Object { $null -ne $_.sparse_p99_ms -and $null -ne $_.archetype_p99_ms }).Count
    $identity['preflight_scopes'] = ($Rows.preflight_scope | Sort-Object -Unique) -join ','
    $identity['final_state_verification'] = ($Rows.final_state_verification | Sort-Object -Unique) -join ','
    [pscustomobject] $identity
}

function Add-Issue([string] $Severity, [string] $Code, $Context, [string] $Detail) {
    $issues.Add([pscustomobject] @{
        severity = $Severity; code = $Code
        series = $Context.series; session = $Context.session; case = $Context.case; pass = $Context.pass
        detail = $Detail; path = $Context.attempt_path
    })
}

function Read-Session($ManifestFile, [string] $SeriesName) {
    $session = $ManifestFile.Directory.Name
    $context = [pscustomobject] @{ series = $SeriesName; session = $session; attempt_path = $ManifestFile.FullName }
    try {
        $manifest = Read-JsonFile $ManifestFile.FullName
        Require ($manifest.protocol -eq 2 -and $manifest.plan.Count -gt 0) 'Manifest is missing a protocol-2 plan.'
    } catch {
        Add-Issue 'error' 'manifest' $context $_.Exception.Message
        return
    }

    $directory = $ManifestFile.DirectoryName
    $binaryPath = Join-Path $directory 'gamorama5000-ecs-experiment.exe'
    $sessionIssue = ''
    try {
        Require ($manifest.build.profile -eq 'release' -and $manifest.build.sha256 -match '^[0-9A-Fa-f]{64}$' -and
            $manifest.build.target -and $manifest.machineControl) 'Manifest does not identify a release build and machine condition.'
        Require (Test-Path -LiteralPath $binaryPath -PathType Leaf) 'Saved release executable is missing.'
        Require ((Get-FileHash -LiteralPath $binaryPath -Algorithm SHA256).Hash -ieq $manifest.build.sha256) 'Saved executable SHA-256 differs from the manifest.'
    } catch {
        $sessionIssue = $_.Exception.Message
        Add-Issue 'error' 'binary' $context $sessionIssue
    }

    $invocations = @{}
    foreach ($file in (Get-ChildItem -LiteralPath $directory -File -Filter 'invocation-*.json')) {
        try {
            $metadata = Read-JsonFile $file.FullName
            $invocations[$file.BaseName.Substring('invocation-'.Length)] = [pscustomobject] @{
                Metadata = $metadata
                MachineSignature = Machine-Signature $metadata.machine
            }
        } catch { Add-Issue 'error' 'invocation' $context $_.Exception.Message }
    }
    $known = @{}
    foreach ($plan in $manifest.plan) {
        if ($plan.implementation -notin $runNames -or $plan.ordinal -lt 1 -or $known.ContainsKey([int] $plan.ordinal)) {
            Add-Issue 'error' 'plan' $context 'Manifest contains an invalid or duplicated plan ordinal.'
            continue
        }
        $known[[int] $plan.ordinal] = $true
        $run = Join-Path (Join-Path $directory 'runs') ('{0:D4}' -f [int] $plan.ordinal)
        $attempts = if (Test-Path -LiteralPath $run -PathType Container) {
            @(Get-ChildItem -LiteralPath $run -Directory -Filter 'attempt-*' | Sort-Object Name)
        }
        if (!$attempts) {
            $found.Add((Read-Attempt $plan $manifest $SeriesName $session $null $invocations $sessionIssue))
        } else {
            foreach ($attempt in $attempts) {
                $found.Add((Read-Attempt $plan $manifest $SeriesName $session $attempt.FullName $invocations $sessionIssue))
            }
        }
    }
}

function Audit-Chronology($Attempts) {
    $valid = @($Attempts | Where-Object { $_.Record.status -eq 'valid' } | Sort-Object { Instant $_.Record.gate_released_utc })
    $previous = $null
    $lastInInvocation = @{}
    foreach ($attempt in $valid) {
        $current = $attempt.Record
        if ($previous -and (Instant $previous.finished_utc) -gt (Instant $current.gate_released_utc)) {
            $previous.status = $current.status = 'invalid'
            $previous.reason = $current.reason = 'Execution intervals overlap another recorded benchmark attempt.'
        }
        $key = Signature @($current.series, $current.session, $current.invocation)
        $earlier = $lastInInvocation[$key]
        if ($earlier -and $earlier.launch_order -ge $current.launch_order) {
            $earlier.status = $current.status = 'invalid'
            $earlier.reason = $current.reason = 'Launch order is duplicated or disagrees with recorded gate times.'
        }
        $lastInInvocation[$key] = $current
        if (!$previous -or (Instant $previous.finished_utc) -lt (Instant $current.finished_utc)) {
            $previous = $current
        }
    }
}

function Write-Rows([string] $Name, $Rows) {
    $path = Join-Path $OutputDirectory "$Name.csv"
    if ($Rows.Count -gt 0) {
        $Rows | ForEach-Object {
            $columns = [ordered] @{}
            foreach ($field in $_.PSObject.Properties) {
                $value = $field.Value
                $columns[$field.Name] = if ($value -is [double]) { $value.ToString('R', $culture) } else { $value }
            }
            [pscustomobject] $columns
        } | Export-Csv -LiteralPath $path -NoTypeInformation -Encoding UTF8 -NoClobber
    } else {
        [IO.File]::Open($path, 'CreateNew', 'Write', 'None').Dispose()
    }
}

function Test-Rejection([scriptblock] $Check, [string] $Expected) {
    try { & $Check; throw "Expected rejection containing $Expected." } catch {
        if ($_.Exception.Message -notlike "*$Expected*" -or $_.Exception.Message -like 'Expected rejection*') { throw }
    }
}

function Invoke-SelfTest {
    Require ((Median @(5.0, 1.0, 3.0, 11.0)) -eq 4.0) 'Median of sorted middle pair is wrong.'
    Require ((Median @(8.0, 2.0, 3.0)) -eq 3.0) 'Median of odd sample count is wrong.'
    Require ((UInt '18446744073709551615') -eq [uint64]::MaxValue) 'Checksum precision was lost.'
    Test-Rejection { Options @('--seed', '1', '--seed', '2') } 'duplicate option'
    Test-Rejection { Number 'Infinity' } 'Non-finite'
    $row = @('warmup_iterations,samples,requested_verify_steps,verified_steps,preflight_scope,preflight_reason,final_state_verification,final_state_reason,replayed_warmup_steps,replayed_measured_steps,correctness',
        '3,100,20,20,full-state,,passed,,3,100,passed') | ConvertFrom-Csv
    Verify-Coverage $row
    $row.replayed_measured_steps = '99'
    Test-Rejection { Verify-Coverage $row } 'Final replay counts'
    $row.final_state_verification = 'skipped'
    $row.final_state_reason = 'budget'
    $row.replayed_warmup_steps = $row.replayed_measured_steps = '0'
    $row.correctness = 'reduced-coverage'
    Verify-Coverage $row
    $row.final_state_reason = ''
    Test-Rejection { Verify-Coverage $row } 'Skipped final replay'
    $a = [pscustomobject] @{ checksum = '18446744073709551615' }
    $b = [pscustomobject] @{ checksum = '18446744073709551614' }
    Test-Rejection { Compare-TextFields $a $b @('checksum') 'Matched repeat' } 'differs in checksum'
    $manifest = [pscustomobject] @{ machineControl = 'affinity-0x4'; affinityMask = '0x4' }
    $control = [pscustomobject] @{ condition = 'affinity-0x4'; requestedMask = '0x4'; effectiveMask = '0x4' }
    Require (Verify-Control $control $manifest) 'Single-processor control was not recognized.'
    $control.effectiveMask = '0x2'
    Test-Rejection { Verify-Control $control $manifest } 'affinity readback'
    $base = [ordered] @{
        series = 'test'; session = 'one'; case = 'same'; pass = 1; timed = $true
        machine_control = 'affinity-0x4'; effective_affinity = '0x4'; single_processor = $true
        machine_signature = 'same'; binary_sha256 = 'same'; invocation = 'first'
        launch_order = 1; plan_order = 1; implementation = 'sparse-set'; attempt_path = 'sparse'
        gate_released_utc = '2026-11-29T11:00:00Z'; finished_utc = '2026-11-29T11:00:01Z'
    }
    $sparse = [pscustomobject] @{ Record = [pscustomobject] $base; Rows = @('one'); OptionKey = 'same' }
    $base.launch_order = $base.plan_order = 2
    $base.implementation = 'archetype'
    $base.attempt_path = 'arch'
    $base.gate_released_utc = '2026-11-29T11:00:02Z'
    $base.finished_utc = '2026-11-29T11:00:03Z'
    $arch = [pscustomobject] @{ Record = [pscustomobject] $base; Rows = @('one'); OptionKey = 'same' }
    Require ((Match-Case $sparse $arch).first_implementation -eq 'sparse-set') 'Pair order was not inferred from actual chronology.'
    $arch.OptionKey = 'different'
    Test-Rejection { Match-Case $sparse $arch } 'different options'
    $arch.OptionKey = 'same'
    $arch.Record.gate_released_utc = '2026-11-29T11:00:00.5Z'
    Test-Rejection { Match-Case $sparse $arch } 'lifetimes overlap'
    $logs = @([math]::Log(1.0), [math]::Log(4.0))
    Require ([math]::Abs([math]::Exp((Median $logs)) - 2.0) -lt 1e-12) 'Matched log-ratio median was not geometric.'
    'Evaluation analyzer self-test passed.'
}

if ($SelfTest) {
    Invoke-SelfTest
    return
}

$root = (Resolve-Path -LiteralPath $InputRoot).Path
if (!$OutputDirectory) {
    $OutputDirectory = Join-Path $root ("analysis-{0}" -f [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfff'))
}
$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
Require (!(Test-Path -LiteralPath $OutputDirectory)) "Choose a fresh output directory. $OutputDirectory already exists."
$found = [Collections.Generic.List[object]]::new()
$issues = [Collections.Generic.List[object]]::new()
$manifestCount = 0
foreach ($file in (Get-ChildItem -LiteralPath $root -File -Recurse -Filter 'manifest.json' | Sort-Object FullName)) {
    $relative = $file.DirectoryName.Substring($root.Length).TrimStart([char[]] '\/')
    $seriesName = if ($relative) { ($relative -split '[\\/]')[0] } else { $file.Directory.Name }
    if ($Series -and $seriesName -notin $Series) { continue }
    Read-Session $file $seriesName
    $manifestCount++
}
Require ($manifestCount -gt 0) 'No runner manifests matched the input root and series filter.'

Audit-Chronology ($found.ToArray())
$attemptRecords = @($found.ToArray() | ForEach-Object Record)
$validAttempts = @($found.ToArray() | Where-Object { $_.Record.status -eq 'valid' })
foreach ($item in $attemptRecords) {
    if ($item.status -ne 'valid') { Add-Issue 'error' $item.status $item $item.reason }
}

$repeats = [Collections.Generic.List[object]]::new()
$launches = [Collections.Generic.List[object]]::new()
$retention = [Collections.Generic.List[object]]::new()
foreach ($attempt in $validAttempts) {
    if ($attempt.Record.timed) {
        foreach ($row in $attempt.Rows) { $repeats.Add((Tagged-Row $attempt.Record $row)) }
        $launches.Add((Summarize-Launch $attempt))
    } else {
        foreach ($row in $attempt.Rows) { $retention.Add((Tagged-Row $attempt.Record $row)) }
    }
}

$pairs = [Collections.Generic.List[object]]::new()
$retentionPairs = [Collections.Generic.List[object]]::new()
$plannedTimedPairs = $plannedRetentionPairs = $unratioablePairs = 0
$pairGroups = $found.ToArray() | Group-Object { Signature @($_.Record.series, $_.Record.session, $_.Record.case, $_.Record.pass) }
foreach ($group in $pairGroups) {
    $sparse = @($group.Group | Where-Object { $_.Record.implementation -eq 'sparse-set' -and $_.Record.status -eq 'valid' })
    $arch = @($group.Group | Where-Object { $_.Record.implementation -eq 'archetype' -and $_.Record.status -eq 'valid' })
    $context = $group.Group[0].Record
    if ($context.timed) { $plannedTimedPairs++ } else { $plannedRetentionPairs++ }
    try {
        Require ($sparse.Count -eq 1 -and $arch.Count -eq 1) "Need exactly one successful launch per candidate, found $($sparse.Count) sparse-set and $($arch.Count) archetype."
        $identity = Match-Case $sparse[0] $arch[0]
        if (!$identity.matches_plan_order -or !$identity.same_invocation) {
            Add-Issue 'warning' 'resume-order' $context 'Matched launches share settings, binary and machine metadata but were resumed or ran out of planned order.'
        }
        if ($context.timed) {
            $pair = Timed-Pair $sparse[0] $arch[0] $identity
            if ($null -eq $pair.sparse_over_archetype_median) {
                $unratioablePairs++
                Add-Issue 'warning' 'timer-floor' $context 'A verified match has a zero reported median. Repeat and launch rows remain available without a ratio.'
            } else { $pairs.Add($pair) }
        } else {
            foreach ($row in (Retention-Pairs $sparse[0] $arch[0] $identity)) { $retentionPairs.Add($row) }
        }
    } catch { Add-Issue 'error' 'unmatched-pair' $context $_.Exception.Message }
}

$summary = @(
    foreach ($group in ($pairs.ToArray() | Group-Object {
        Signature @($_.series, $_.case, $_.machine_control, $_.effective_affinity, $_.machine_signature, $_.binary_sha256,
            $_.configuration_key, $_.preflight_scope, $_.final_state_verification)
    })) {
        Summarize-Case $group.Group
    }
)

[void] [IO.Directory]::CreateDirectory($OutputDirectory)
$orderedAttempts = @($attemptRecords | Sort-Object gate_released_utc, prepared_utc, series, session, plan_order)
Write-Rows 'attempts' $orderedAttempts
Write-Rows 'repeats' ($repeats.ToArray())
Write-Rows 'launches' ($launches.ToArray())
Write-Rows 'pairs' ($pairs.ToArray())
Write-Rows 'case-summary' $summary
Write-Rows 'retention' ($retention.ToArray())
Write-Rows 'retention-pairs' ($retentionPairs.ToArray())
Write-Rows 'audit' ($issues.ToArray())
Write-Host "$manifestCount manifests, $($attemptRecords.Count) attempt records, $($pairs.Count) of $plannedTimedPairs timed pair ratios ($unratioablePairs matched at timer floor), $($retentionPairs.Count) of $($plannedRetentionPairs * $retentionPhases.Count) retention checkpoint pairs, $($issues.Count) audit findings."
Write-Host "Analysis saved to $OutputDirectory"
