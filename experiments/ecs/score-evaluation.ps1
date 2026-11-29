<#
.SYNOPSIS
Scores independently matched protocol 2 ECS launches using the frozen 007A.3B rubric.
.EXAMPLE
.\experiments\ecs\score-evaluation.ps1 -AnalysisDirectory target\007a3b\analysis -Definitions target\007a3b\case-definitions.json -OutputDirectory target\007a3b\scores -CorrectnessGatePassed
.EXAMPLE
.\experiments\ecs\score-evaluation.ps1 -SelfTest
#>
[CmdletBinding()]
param(
    [string] $AnalysisDirectory,
    [string] $Definitions,
    [string] $OutputDirectory,
    [string[]] $PrimarySeries = @('primary-priority', 'primary-scale'),
    [string[]] $RetentionSeries = @('retention'),
    [switch] $CorrectnessGatePassed,
    [switch] $SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$culture = [Globalization.CultureInfo]::InvariantCulture
$seeds = @('12345', '20261129')
$timeFloorMs = 0.001
$margin = [Math]::Log(1.05)
$categories = @('correctness', 'simulation', 'maintainability', 'structural', 'memory', 'extensibility')
$ratings = [ordered]@{
    'sparse-set' = [ordered]@{
        correctness = @(4, 5, 4, 4, 4)
        maintainability = @(4, 4, 3, 4, 3)
        extensibility = @(3, 2, 3, 2, 2)
    }
    archetype = [ordered]@{
        correctness = @(4, 5, 4, 4, 4)
        maintainability = @(4, 3, 4, 4, 3)
        extensibility = @(2, 3, 2, 2, 2)
    }
}
$weights = [ordered]@{
    original = @(25, 25, 20, 10, 10, 10)
    'simulation-heavy' = @(25, 40, 10, 10, 10, 5)
    'structural-heavy' = @(25, 15, 20, 25, 10, 5)
    'memory-extension-heavy' = @(25, 15, 15, 10, 20, 15)
}
$simulationGroups = [ordered]@{
    streaming = @('movement', 'integration', 'single')
    'selective-joins' = @('gameplay', 'sparse', 'fragmentation')
    'point-access' = @('random-hit', 'random-absent', 'random-stale')
    'mixed-gameplay' = @('mixed-gameplay')
}
$structuralGroups = [ordered]@{
    structural = @('structural')
    'structural-batch' = @('structural-batch')
    lifecycle = @('lifecycle')
    particles = @('particles')
}
$memoryGroups = [ordered]@{
    homogeneous = @('movement', 'integration', 'single')
    fragmented = @('fragmentation')
    retention = @('contraction', 'final')
}

function Number([string] $Text) {
    $number = [double]::Parse($Text, $culture)
    if ([double]::IsNaN($number) -or [double]::IsInfinity($number) -or $number -lt 0) {
        throw "Invalid measurement value $Text."
    }
    $number
}

function Median([double[]] $Values) {
    if ($Values.Count -eq 0) { throw 'Cannot take a median of an empty series.' }
    $sorted = @($Values | Sort-Object)
    $lower = [int][Math]::Floor(($sorted.Count - 1) / 2)
    $upper = [int][Math]::Floor($sorted.Count / 2)
    ($sorted[$lower] + $sorted[$upper]) / 2
}

function Mean([double[]] $Values) {
    ($Values | Measure-Object -Average).Average
}

function Maybe-Exp($LogRatio) {
    if ($null -ne $LogRatio) { [Math]::Exp($LogRatio) }
}

function Pair-Logs([object[]] $Rows, [string] $Sparse, [string] $Archetype) {
    foreach ($row in $Rows) {
        $left = Number $row.$Sparse
        $right = Number $row.$Archetype
        if ($left -gt 0 -and $right -gt 0) { [Math]::Log($left / $right) }
    }
}

function Require-PinnedSeries([object[]] $Rows) {
    if ($Rows.Count -eq 0) { throw 'No matched pairs found in the requested series.' }
    foreach ($field in 'machine_signature', 'binary_sha256', 'effective_affinity', 'machine_control') {
        $values = @($Rows | ForEach-Object { $_.$field } | Sort-Object -Unique)
        if ($values.Count -ne 1 -or [string]::IsNullOrWhiteSpace($values[0])) {
            throw "Selected series need one shared $field."
        }
    }
    $effective = [string]$Rows[0].effective_affinity
    if ($effective -notmatch '^0x([0-9a-f]+)$' -or $Rows[0].machine_control -ne "affinity-$effective") {
        throw 'Scoring requires a pinned series with read-back control.'
    }
    $mask = [uint64]::Parse($Matches[1], [Globalization.NumberStyles]::HexNumber, $culture)
    if ($mask -eq 0 -or ($mask -band ($mask - [uint64]1)) -ne 0) {
        throw 'Scoring requires a single-bit affinity mask.'
    }
}

function Check-Definition($Row, $Definition) {
    if ($Row.workload -cne $Definition.family -or [int]$Row.entities -ne $Definition.n -or
        $Row.layout -ine $Definition.layout) {
        throw "Matched pair $($Row.case) differs from its workload definition."
    }
    $flags = [ordered]@{
        '--access' = @('access', 'hit')
        '--active-percent' = @('active_percent', '5')
        '--churn-percent' = @('churn_percent', '10')
        '--affected-percent' = @('affected_percent', '10')
        '--signatures' = @('configured_signatures', '32')
        '--payload' = @('large_payload', 'small')
        '--trace-lanes' = @('trace_lanes', '1')
    }
    $expected = @{}
    foreach ($flag in $flags.Keys) { $expected[$flag] = $flags[$flag][1] }
    for ($i = 0; $i -lt $Definition.flags.Count; $i += 2) {
        $flag = [string]$Definition.flags[$i]
        if (!$flags.Contains($flag) -or $i + 1 -ge $Definition.flags.Count) {
            throw "Unknown or incomplete scoring flag $flag in $($Definition.name)."
        }
        $expected[$flag] = [string]$Definition.flags[$i + 1]
    }
    foreach ($flag in $flags.Keys) {
        $field = $flags[$flag][0]
        $value = $expected[$flag]
        if ($flag -eq '--payload') { $value = [string]($value -eq 'large') }
        if ($Row.$field -ine $value) {
            throw "Matched pair $($Row.case) differs from its definition for $flag."
        }
    }
}

function Summarize-Timing([object[]] $Rows, $Definition, [string] $Seed) {
    $case = "$($Definition.name)-$Seed"
    foreach ($row in $Rows) {
        Check-Definition $row $Definition
        if ($row.seed -cne $Seed -or [int]$row.repeats -ne 1) {
            throw "Expected one repeat per independently launched process for $case."
        }
    }
    $passList = @($Rows | ForEach-Object { [int]$_.pass } | Sort-Object)
    $configurationKeys = @($Rows | Select-Object -ExpandProperty configuration_key -Unique)
    if ($configurationKeys.Count -gt 1 -or @($passList | Sort-Object -Unique).Count -ne $Rows.Count -or
        @($passList | Where-Object { $_ -notin 1..4 }).Count -gt 0) {
        throw "Inconsistent options or duplicate/unplanned passes for $case."
    }
    $complete = ($passList -join ',') -ceq '1,2,3,4'
    $timing = @(Pair-Logs $Rows 'sparse_median_ms' 'archetype_median_ms')
    $memory = @(Pair-Logs $Rows 'sparse_reserved_bytes' 'archetype_reserved_bytes')
    if ($memory.Count -ne $Rows.Count) { throw "Nonpositive reserved bytes for $case." }
    $sparseMedian = if ($Rows.Count) { Median @($Rows | ForEach-Object { Number $_.sparse_median_ms }) }
    $archMedian = if ($Rows.Count) { Median @($Rows | ForEach-Object { Number $_.archetype_median_ms }) }
    $medianLog = if ($timing.Count) { Median $timing }
    $ratioStats = if ($timing.Count) { $timing | Measure-Object -Minimum -Maximum }
    $reason = if ([int]$Definition.n -ge 1000000) { 'million-entity' }
        elseif (!$complete) { 'incomplete-pairs' }
        elseif ($sparseMedian -lt $timeFloorMs -or $archMedian -lt $timeFloorMs) { 'below-resolution-floor' }
        elseif ($timing.Count -ne $Rows.Count) { 'nonpositive-time' }
        else { 'eligible' }
    $memoryReason = if ([int]$Definition.n -ge 1000000) { 'million-entity' }
        elseif (!$complete) { 'incomplete-pairs' }
        else { 'eligible' }
    $direction = if ($reason -ne 'eligible') { $reason }
        elseif ($medianLog -gt $margin -and $ratioStats.Minimum -gt 0) { 'archetype' }
        elseif ($medianLog -lt -$margin -and $ratioStats.Maximum -lt 0) { 'sparse-set' }
        else { 'inconclusive' }
    $churnIndex = [Array]::IndexOf([object[]]$Definition.flags, '--churn-percent')
    [pscustomobject][ordered]@{
        case = $case
        variant = $Definition.name
        family = $Definition.family
        subfamily = $Definition.group
        entities = [int]$Definition.n
        layout = $Definition.layout
        seed = $Seed
        churn_percent = if ($churnIndex -ge 0) { [int]$Definition.flags[$churnIndex + 1] } else { 10 }
        paired_launches = $Rows.Count
        passes = $passList -join '|'
        archetype_first = @($Rows | Where-Object { $_.first_implementation -eq 'archetype' }).Count
        sparse_first = @($Rows | Where-Object { $_.first_implementation -eq 'sparse-set' }).Count
        changed_order = @($Rows | Where-Object { $_.matches_plan_order -ine 'true' }).Count
        split_invocations = @($Rows | Where-Object { $_.same_invocation -ine 'true' }).Count
        positive_ratio_pairs = $timing.Count
        sparse_median_us = $(if ($Rows.Count) { 1000 * $sparseMedian })
        archetype_median_us = $(if ($Rows.Count) { 1000 * $archMedian })
        median_ratio = (Maybe-Exp $medianLog)
        min_ratio = $(if ($timing.Count) { [Math]::Exp($ratioStats.Minimum) })
        max_ratio = $(if ($timing.Count) { [Math]::Exp($ratioStats.Maximum) })
        mad_factor = $(if ($timing.Count) {
            [Math]::Exp((Median @($timing | ForEach-Object { [Math]::Abs($_ - $medianLog) })))
        })
        timing_status = $reason
        timing_log = $(if ($reason -eq 'eligible') { $medianLog })
        memory_status = $memoryReason
        memory_log = $(if ($memoryReason -eq 'eligible') { Median $memory })
        stable_side = $direction
    }
}

function Summarize-Retention([object[]] $Rows) {
    foreach ($row in $Rows) {
        if ($row.case -notmatch '^retention-(10k|100k)-(2|30)-(12345|20261129)$') {
            throw "Unexpected primary retention case $($row.case)."
        }
    }
    $byCheckpoint = $Rows | Group-Object -AsHashTable -AsString -Property { "$($_.case)/$($_.checkpoint)" }
    foreach ($size in 10000, 100000) {
        foreach ($churn in 2, 30) {
            foreach ($seed in $seeds) {
                $case = "retention-$($size / 1000)k-$churn-$seed"
                foreach ($checkpoint in 'contraction', 'final') {
                    $key = "$case/$checkpoint"
                    $matchesForCase = if ($byCheckpoint -and $byCheckpoint.ContainsKey($key)) { @($byCheckpoint[$key]) }
                    $matchesForCase = @($matchesForCase | Where-Object { $null -ne $_ })
                    foreach ($row in $matchesForCase) {
                        if ($row.workload -ne 'retention' -or [int]$row.entities -ne $size -or
                            [int]$row.churn_percent -ne $churn -or $row.seed -cne $seed -or [int]$row.pass -ne 1) {
                            throw "Retention pair $key differs from its definition."
                        }
                    }
                    if ($matchesForCase.Count -gt 1) { throw "Duplicate retention pair $key." }
                    $logs = @(Pair-Logs $matchesForCase 'sparse_reserved_bytes' 'archetype_reserved_bytes')
                    if ($logs.Count -ne $matchesForCase.Count) { throw "Nonpositive retention bytes for $key." }
                    [pscustomobject][ordered]@{
                        case = $case
                        variant = "retention-$churn"
                        subfamily = $checkpoint
                        entities = $size
                        seed = $seed
                        paired_launches = $matchesForCase.Count
                        memory_status = if ($logs.Count) { 'eligible' } else { 'incomplete-pairs' }
                        memory_log = $(if ($logs.Count) { Median $logs })
                    }
                }
            }
        }
    }
}

function Balanced-LogMean([object[]] $Rows, [string] $Column) {
    # One row per variant and seed. Balance upward rather than pooling leaves.
    $subfamilies = foreach ($subfamily in $Rows | Group-Object subfamily) {
        $sizes = foreach ($size in $subfamily.Group | Group-Object entities) {
            $variants = foreach ($variant in $size.Group | Group-Object variant) {
                Mean @($variant.Group | ForEach-Object { $_.$Column })
            }
            Mean @($variants)
        }
        Mean @($sizes)
    }
    Mean @($subfamilies)
}

function Summarize-Groups([object[]] $Rows, $Groups, [string] $Category, [string] $Column) {
    foreach ($group in $Groups.Keys) {
        $intended = @($Groups[$group])
        $included = @($Rows | Where-Object { $_.subfamily -in $intended -and $null -ne $_.$Column })
        $seen = @($included | Select-Object -ExpandProperty subfamily -Unique)
        $logRatio = if ($included.Count) { Balanced-LogMean $included $Column }
        [pscustomobject][ordered]@{
            category = $Category
            group = $group
            included_case_seeds = $included.Count
            included_subfamilies = ($intended | Where-Object { $_ -in $seen }) -join '|'
            unavailable_subfamilies = ($intended | Where-Object { $_ -notin $seen }) -join '|'
            log_ratio = $logRatio
            geometric_sparse_over_archetype = (Maybe-Exp $logRatio)
        }
    }
}

function Score-Timed([double] $LogRatio, [int] $Sign) {
    [Math]::Min(100.0, [Math]::Max(0.0, 75 + $Sign * 15 * $LogRatio / [Math]::Log(2)))
}

function Score-Overall($Scores, [int[]] $Weights) {
    $total = 0.0
    for ($i = 0; $i -lt $categories.Count; $i++) {
        $value = $Scores[$categories[$i]]
        if ($null -eq $value) { return }
        $total += $value * $Weights[$i] / 100
    }
    $total
}

function Direction([double] $Gap) {
    if ($Gap -gt 1e-10) { 'archetype' }
    elseif ($Gap -lt -1e-10) { 'sparse-set' }
    else { 'tie' }
}

function Crossover-Points([object[]] $Rows) {
    foreach ($variant in $Rows | Where-Object { $_.family -eq 'mixed-gameplay' } | Group-Object variant) {
        $ordered = @($variant.Group | Sort-Object seed)
        $sides = @($ordered | Select-Object -ExpandProperty stable_side -Unique)
        $first = $ordered[0]
        $side = if (($ordered.seed -join ',') -ceq ($seeds -join ',') -and $sides.Count -eq 1 -and
            $sides[0] -in 'sparse-set', 'archetype') { $sides[0] } else { 'inconclusive' }
        [pscustomobject][ordered]@{
            variant = $variant.Name
            entities = $first.entities
            layout = $first.layout
            churn_percent = $first.churn_percent
            stable_side = $side
            seed_evidence = ($ordered | ForEach-Object { "$($_.seed)=$($_.stable_side)" }) -join '|'
        }
    }
}

function Crossover-Brackets([object[]] $Points) {
    foreach ($condition in $Points | Group-Object entities, layout) {
        $previous = $null
        $between = @()
        foreach ($point in $condition.Group | Sort-Object churn_percent) {
            if ($point.stable_side -eq 'inconclusive') {
                $between += $point.churn_percent
                continue
            }
            if ($null -ne $previous -and $previous.stable_side -ne $point.stable_side) {
                [pscustomobject][ordered]@{
                    entities = $point.entities
                    layout = $point.layout
                    lower_percent = $previous.churn_percent
                    lower_side = $previous.stable_side
                    upper_percent = $point.churn_percent
                    upper_side = $point.stable_side
                    inconclusive_between = $between -join '|'
                }
            }
            $previous = $point
            $between = @()
        }
    }
}

function Write-Csv([object[]] $Rows, [string] $Name, [string] $EmptyHeader) {
    $path = Join-Path $OutputDirectory $Name
    if ($Rows.Count -eq 0) {
        [IO.File]::WriteAllText($path, $EmptyHeader + [Environment]::NewLine)
        return
    }
    $Rows | ForEach-Object {
        $formatted = [ordered]@{}
        foreach ($property in $_.PSObject.Properties) {
            $value = $property.Value
            if ($value -is [double]) { $value = $value.ToString('R', $culture) }
            $formatted[$property.Name] = $value
        }
        [pscustomobject]$formatted
    } | Export-Csv -LiteralPath $path -NoTypeInformation -NoClobber -Encoding UTF8
}

function Test-Scoring {
    if ((Median @(1, 11, 3, 5)) -ne 4 -or
        (Score-Timed ([Math]::Log(2)) 1) -ne 90 -or
        (Score-Timed ([Math]::Log(2)) -1) -ne 60 -or
        [Math]::Abs((Score-Timed ([Math]::Log(2) * 0.1) 1) - 76.5) -gt 1e-10) {
        throw 'Median or frozen score transform failed.'
    }
    $leaves = @(
        [pscustomobject]@{subfamily='A'; entities=10; variant='x'; log=0.0},
        [pscustomobject]@{subfamily='A'; entities=10; variant='x'; log=2.0},
        [pscustomobject]@{subfamily='A'; entities=10; variant='y'; log=3.0},
        [pscustomobject]@{subfamily='A'; entities=100; variant='z'; log=6.0},
        [pscustomobject]@{subfamily='B'; entities=10; variant='w'; log=8.0}
    )
    if ((Balanced-LogMean $leaves 'log') -ne 6) { throw 'Balanced hierarchy failed.' }

    $definition = [pscustomobject]@{
        name='mixed'; family='mixed-gameplay'; group='mixed-gameplay'; n=10000; layout='ordered'
        flags=@('--churn-percent', '1')
    }
    $pairs = @(
        foreach ($pass in 1..4) {
            [pscustomobject]@{
                case='mixed-12345'; workload='mixed-gameplay'; entities=10000; layout='Ordered'
                seed='12345'; repeats=1; pass=$pass; configuration_key='fixture'
                access='Hit'; active_percent='5'; churn_percent='1'; affected_percent='10'
                configured_signatures='32'; large_payload='false'; trace_lanes='1'
                sparse_median_ms='0.004'; archetype_median_ms='0.002'
                sparse_reserved_bytes='200'; archetype_reserved_bytes='100'
                first_implementation='archetype'; matches_plan_order='true'; same_invocation='true'
            }
        }
    )
    $timed = Summarize-Timing $pairs $definition '12345'
    if ($timed.stable_side -ne 'archetype' -or $timed.median_ratio -ne 2) {
        throw 'Stable paired timing classification failed.'
    }
    $pairs[0].sparse_median_ms = '0.0008'
    $timed = Summarize-Timing $pairs $definition '12345'
    if ($timed.timing_status -ne 'eligible' -or $timed.stable_side -ne 'inconclusive') {
        throw 'A single sub-floor launch must affect sign consistency without discarding the case median.'
    }
    $pairs[1].sparse_median_ms = '0.0008'
    $pairs[2].sparse_median_ms = '0.0009'
    $timed = Summarize-Timing $pairs $definition '12345'
    if ($timed.timing_status -ne 'below-resolution-floor' -or $timed.memory_status -ne 'eligible') {
        throw 'The resolution cutoff must apply to representative times and preserve memory evidence.'
    }

    $points = @(
        [pscustomobject]@{entities=10000; layout='ordered'; churn_percent=1; stable_side='archetype'},
        [pscustomobject]@{entities=10000; layout='ordered'; churn_percent=2; stable_side='inconclusive'},
        [pscustomobject]@{entities=10000; layout='ordered'; churn_percent=5; stable_side='sparse-set'}
    )
    $brackets = @(Crossover-Brackets $points)
    if ($brackets.Count -ne 1 -or $brackets[0].lower_percent -ne 1 -or
        $brackets[0].upper_percent -ne 5 -or $brackets[0].inconclusive_between -ne '2') {
        throw 'Crossover bracketing failed.'
    }
    $retention = @(
        [pscustomobject]@{
            case='retention-10k-2-12345'; checkpoint='contraction'; workload='retention'
            entities=10000; churn_percent=2; seed='12345'; pass=1
            sparse_reserved_bytes=200; archetype_reserved_bytes=100
        }
    )
    $memory = @(Summarize-Retention $retention)
    if ($memory.Count -ne 16 -or $memory[0].memory_status -ne 'eligible' -or
        [Math]::Exp($memory[0].memory_log) -ne 2 -or $memory[1].memory_status -ne 'incomplete-pairs') {
        throw 'Retention grouping failed.'
    }
    'ECS scoring self-test passed.'
}

if ($SelfTest) { Test-Scoring; return }
if (!$CorrectnessGatePassed) { throw 'Ratify the correctness gate before scoring.' }
if (!$AnalysisDirectory -or !$Definitions -or !$OutputDirectory) {
    throw 'Supply AnalysisDirectory, Definitions and OutputDirectory.'
}
$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $OutputDirectory) { throw 'Choose a fresh scoring output directory.' }

$decodedDefinitions = Get-Content -LiteralPath $Definitions -Encoding UTF8 -Raw | ConvertFrom-Json
$allDefinitions = @($decodedDefinitions)
$definitionCases = @{}
foreach ($definition in $allDefinitions) {
    foreach ($seed in $seeds) {
        $case = "$($definition.name)-$seed"
        if ($definitionCases.ContainsKey($case)) { throw "Duplicate definition $case." }
        $definitionCases[$case] = $definition
    }
}
$timedPath = Join-Path $AnalysisDirectory 'pairs.csv'
$retentionPath = Join-Path $AnalysisDirectory 'retention-pairs.csv'
$timed = @(Import-Csv -LiteralPath $timedPath | Where-Object { $_.series -in $PrimarySeries })
$retention = @(Import-Csv -LiteralPath $retentionPath | Where-Object { $_.series -in $RetentionSeries })
Require-PinnedSeries ($timed + $retention)
foreach ($row in $timed) {
    if (!$definitionCases.ContainsKey($row.case)) { throw "Unexpected primary case $($row.case)." }
}
$timedByCase = $timed | Group-Object -AsHashTable -AsString -Property case
$caseSeeds = @(
    foreach ($definition in $allDefinitions) {
        foreach ($seed in $seeds) {
            $case = "$($definition.name)-$seed"
            $matched = if ($timedByCase -and $timedByCase.ContainsKey($case)) { @($timedByCase[$case]) }
            Summarize-Timing @($matched | Where-Object { $null -ne $_ }) $definition $seed
        }
    }
)
$memoryCases = @(Summarize-Retention $retention)
$groups = @(
    Summarize-Groups $caseSeeds $simulationGroups 'simulation' 'timing_log'
    Summarize-Groups $caseSeeds $structuralGroups 'structural' 'timing_log'
    Summarize-Groups ($caseSeeds + $memoryCases) $memoryGroups 'memory' 'memory_log'
)
$incompleteTimed = @($caseSeeds | Where-Object { $_.timing_status -eq 'incomplete-pairs' }).Count
$incompleteRetention = @($memoryCases | Where-Object { $_.memory_status -eq 'incomplete-pairs' }).Count
$coverage = if ($incompleteTimed + $incompleteRetention -gt 0) { 'incomplete-pairs' } else { 'complete-pairs' }

$scores = @{'sparse-set' = @{}; archetype = @{}}
$categoryRows = @(
    foreach ($category in $categories) {
        $ratio = $null
        if ($ratings['sparse-set'].Contains($category)) {
            foreach ($candidate in $ratings.Keys) {
                $scores[$candidate][$category] = 4 * ($ratings[$candidate][$category] | Measure-Object -Sum).Sum
            }
        }
        else {
            $categoryGroups = @($groups | Where-Object { $_.category -eq $category })
            if (@($categoryGroups | Where-Object { $null -eq $_.log_ratio }).Count -eq 0) {
                $logRatio = Mean @($categoryGroups | ForEach-Object { $_.log_ratio })
                $ratio = [Math]::Exp($logRatio)
                $scores['sparse-set'][$category] = Score-Timed $logRatio -1
                $scores.archetype[$category] = Score-Timed $logRatio 1
            }
        }
        [pscustomobject][ordered]@{
            category = $category
            geometric_sparse_over_archetype = $ratio
            sparse_set_score = $scores['sparse-set'][$category]
            archetype_score = $scores.archetype[$category]
        }
    }
)
$overallRows = @(
    foreach ($scenario in $weights.Keys) {
        $sparse = Score-Overall $scores['sparse-set'] $weights[$scenario]
        $arch = Score-Overall $scores.archetype $weights[$scenario]
        $gap = if ($null -ne $sparse -and $null -ne $arch) { $arch - $sparse }
        [pscustomobject][ordered]@{
            scenario = $scenario
            weights_correctness_simulation_maintainability_structural_memory_extensibility = $weights[$scenario] -join '|'
            sparse_set_score = $sparse
            archetype_score = $arch
            archetype_minus_sparse_set = $gap
            direction = if ($null -ne $gap) { Direction $gap } else { 'unavailable' }
            pair_coverage = $coverage
        }
    }
)
$facetRows = @(
    foreach ($candidate in $ratings.Keys) {
        foreach ($category in $ratings[$candidate].Keys) {
            for ($i = 0; $i -lt 5; $i++) {
                [pscustomobject]@{ candidate=$candidate; category=$category; facet=$i+1; rating=$ratings[$candidate][$category][$i] }
            }
        }
    }
)
$sensitivityRows = @(
    foreach ($overall in $overallRows | Where-Object direction -ne 'unavailable') {
        foreach ($facet in $facetRows | Where-Object category -in 'maintainability', 'extensibility') {
            $categoryIndex = [Array]::IndexOf($categories, $facet.category)
            $perLevel = 4 * $weights[$overall.scenario][$categoryIndex] / 100
            $sign = if ($facet.candidate -eq 'archetype') { 1 } else { -1 }
            $base = $overall.archetype_minus_sparse_set
            foreach ($delta in -1, 1) {
                if ($facet.rating + $delta -notin 0..5) { continue }
                $changed = $base + $sign * $delta * $perLevel
                $towardOther = ($base * $sign * $delta -lt 0)
                $newDirection = Direction $changed
                $levels = if ($towardOther) { 1 + [Math]::Floor([Math]::Abs($base) / $perLevel + 1e-10) }
                $available = if ($delta -eq 1) { 5 - $facet.rating } else { $facet.rating }
                [pscustomobject][ordered]@{
                    scenario = $overall.scenario
                    candidate = $facet.candidate
                    category = $facet.category
                    facet = $facet.facet
                    prior_rating = $facet.rating
                    delta = $delta
                    new_gap = $changed
                    new_direction = $newDirection
                    one_level_reverses = ($overall.direction -ne 'tie' -and $newDirection -ne 'tie' -and
                        $overall.direction -ne $newDirection)
                    levels_to_reverse = $levels
                    levels_available = $available
                    threshold_feasible = ($null -ne $levels -and $levels -le $available)
                }
            }
        }
    }
)
$points = @(Crossover-Points $caseSeeds)

[void][IO.Directory]::CreateDirectory($OutputDirectory)
$inputRow = ($timed + $retention)[0]
$provenance = [ordered]@{
    primarySeries = $PrimarySeries
    retentionSeries = $RetentionSeries
    analyzedPairsSha256 = (Get-FileHash -LiteralPath $timedPath -Algorithm SHA256).Hash
    analyzedRetentionPairsSha256 = (Get-FileHash -LiteralPath $retentionPath -Algorithm SHA256).Hash
    definitionsSha256 = (Get-FileHash -LiteralPath $Definitions -Algorithm SHA256).Hash
    machineSignature = $inputRow.machine_signature
    executableSha256 = $inputRow.binary_sha256
    effectiveAffinity = $inputRow.effective_affinity
    incompleteTimedCaseSeeds = $incompleteTimed
    incompleteRetentionCheckpoints = $incompleteRetention
}
[IO.File]::WriteAllText((Join-Path $OutputDirectory 'scoring-inputs.json'), ($provenance | ConvertTo-Json))
Write-Csv $caseSeeds 'case-seed-scores.csv'
Write-Csv $memoryCases 'retention-score-inputs.csv'
Write-Csv $groups 'group-ratios.csv'
Write-Csv $categoryRows 'category-scores.csv'
Write-Csv $overallRows 'weighted-scores.csv'
Write-Csv $facetRows 'qualitative-facets.csv'
Write-Csv $sensitivityRows 'qualitative-sensitivity.csv' 'scenario,candidate,category,facet,prior_rating,delta,new_gap,new_direction,one_level_reverses,levels_to_reverse,levels_available,threshold_feasible'
Write-Csv $points 'crossover-points.csv' 'variant,entities,layout,churn_percent,stable_side,seed_evidence'
Write-Csv @(Crossover-Brackets $points) 'crossover-brackets.csv' 'entities,layout,lower_percent,lower_side,upper_percent,upper_side,inconclusive_between'
$caseSeeds | Group-Object timing_status | Select-Object Name, Count | Format-Table
$overallRows | Format-Table scenario, sparse_set_score, archetype_score, archetype_minus_sparse_set, direction
"Scoring outputs saved to $OutputDirectory."
