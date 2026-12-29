function Resolve-ObserverTaskPollState {
    param(
        [AllowNull()][string] $ResultStatus,
        [Parameter(Mandatory = $true)][string] $TaskState,
        [Parameter(Mandatory = $true)][AllowNull()][object] $TaskResult,
        [Parameter(Mandatory = $true)][long] $RegisteredLastRunTimeTicks,
        [Parameter(Mandatory = $true)][long] $LastRunTimeTicks,
        [ValidateSet('Observer', 'Rescue')][string] $Label = 'Observer'
    )

    if (($TaskResult -isnot [int] -and $TaskResult -isnot [long] -and
            $TaskResult -isnot [uint32]) -or
        [decimal]$TaskResult -lt 0 -or [decimal]$TaskResult -gt [uint32]::MaxValue) {
        throw "$Label task polling returned an invalid LastTaskResult."
    }
    if ($RegisteredLastRunTimeTicks -lt 0 -or $LastRunTimeTicks -lt 0) {
        throw "$Label task polling returned an invalid LastRunTime."
    }
    [pscustomobject][ordered]@{
        result_status = $ResultStatus
        task_state = $TaskState
        task_result = [long]$TaskResult
        last_run_time_ticks = $LastRunTimeTicks
        terminal = $TaskState -ceq 'Ready' -and
            $LastRunTimeTicks -gt $RegisteredLastRunTimeTicks
    }
}
function Get-ObserverPollTick {
    [long]([Diagnostics.Stopwatch]::GetTimestamp() * 1000.0 / [Diagnostics.Stopwatch]::Frequency)
}
function Wait-ObserverTaskTerminal {
    param([int] $TimeoutSeconds, [int] $IntervalMilliseconds, [string] $Label, [scriptblock] $Poll)

    # A remote read may finish after the deadline even if it returns Ready.
    $deadline = (Get-ObserverPollTick) + 1000L * $TimeoutSeconds
    while (($remaining = $deadline - (Get-ObserverPollTick)) -gt 0) {
        Start-Sleep -Milliseconds ([Math]::Min([long]$IntervalMilliseconds, $remaining))
        if ((Get-ObserverPollTick) -ge $deadline) { break }
        $state = & $Poll
        if ((Get-ObserverPollTick) -ge $deadline) { break }
        if ($state.terminal) { return $state }
    }
    throw [InvalidOperationException]::new("$Label timed out before the scheduled task reached its terminal state.")
}
function Stop-AcceptanceObserverTaskForRescue {
    param(
        [Parameter(Mandatory = $true)][object] $Session,
        [Parameter(Mandatory = $true)][string] $TaskName,
        [Parameter(Mandatory = $true)][int] $TimeoutSeconds,
        [switch] $IfBound
    )

    Invoke-Command -Session $Session -ArgumentList $TaskName,$TimeoutSeconds,([bool]$IfBound) -ErrorAction Stop -ScriptBlock {
        param($name,$timeout,$ifBound)
        if ($ifBound -and $null -eq $global:DrVmTaskBinding) { return $false }
        $trustedRoot = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
        $task = Get-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop
        if ($task.State.ToString() -cne 'Ready') {
            Assert-DrVmRegisteredTask $name
            Stop-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop
        }
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $limit = [Math]::Max(5, [Math]::Min(60, $timeout)) * 1000
        $observerPath = Join-Path $trustedRoot 'windows-vm-acceptance.ps1'
        $observerToken = '"' + $observerPath + '"'
        do {
            $task = Get-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop
            $taskState = $task.State.ToString()
            if ($taskState -cne 'Ready') {
                Assert-DrVmRegisteredTask $name
                Stop-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop
            }
            $processes = @(Get-CimInstance Win32_Process -ErrorAction Stop -OperationTimeoutSec 5)
            if ($processes.Count -eq 0) {
                throw 'Acceptance recovery received an empty process inventory.'
            }
            foreach ($process in $processes) {
                if ([string]::IsNullOrWhiteSpace($process.Name)) {
                    throw 'Acceptance recovery could not read a process name.'
                }
            }
            $observerCandidates = @($processes | Where-Object { $_.Name -iin @('cmd.exe', 'pwsh.exe') })
            if ($observerCandidates | Where-Object { [string]::IsNullOrWhiteSpace($_.CommandLine) }) {
                throw 'Acceptance recovery could not read an observer candidate command line.'
            }
            $ownedObserverProcesses = @($observerCandidates | Where-Object {
                # pwsh may report an unquoted path even for a quoted task action.
                $line = $_.CommandLine
                if ($line.IndexOf($observerToken, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                    $true
                }
                elseif ($line.IndexOf($observerPath, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                    (Get-DrVmCommandLineArguments -CommandLine $line) -icontains $observerPath
                }
            })
            if ($taskState -ceq 'Ready' -and $ownedObserverProcesses.Count -eq 0) {
                break
            }
            Start-Sleep -Milliseconds 200
        } while ($clock.ElapsedMilliseconds -lt $limit)
        if ($clock.ElapsedMilliseconds -ge $limit -or $taskState -cne 'Ready' -or $ownedObserverProcesses.Count -ne 0) {
            throw 'Acceptance recovery timed out while stopping the original observer task.'
        }
        Remove-DrVmRegisteredTask -Name $name -Required -Quiescent
        if ($ifBound) { return $true }
    }
}
function Test-AcceptanceRestoreSnapshot {
    param(
        [Parameter(Mandatory = $true)][object] $Session,
        [Parameter(Mandatory = $true)][string] $TaskName,
        [Parameter(Mandatory = $true)]
        [ValidateSet('text-scale-snapshot.json', 'high-contrast-restore.json')]
        [string] $Leaf
    )

    Invoke-Command -Session $Session -ArgumentList $TaskName,$Leaf -ScriptBlock {
        param($name,$leaf)
        $trustedRoot = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
        $path = Join-Path (Join-Path $trustedRoot 'out') $leaf
        if (-not (Test-Path -LiteralPath $path)) {
            return $false
        }
        $snapshot = Get-Item -LiteralPath $path -Force -ErrorAction Stop
        if ($snapshot.PSIsContainer -or
            ($snapshot.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
            $snapshot.Length -gt 4MB) {
            throw 'Acceptance recovery snapshot is not one bounded ordinary file.'
        }
        $true
    }
}
function Invoke-AcceptancePollFailureRescue {
    param(
        [Parameter(Mandatory = $true)][object] $Session,
        [Parameter(Mandatory = $true)][string] $GuestRoot,
        [Parameter(Mandatory = $true)][string] $DesktopSid,
        [Parameter(Mandatory = $true)][int] $DesktopSessionId,
        [Parameter(Mandatory = $true)][string] $TaskName,
        [Parameter(Mandatory = $true)][int] $TestTimeoutSeconds,
        [Parameter(Mandatory = $true)][int] $SuiteTimeoutSeconds,
        [Parameter(Mandatory = $true)][string] $ObserverSha256,
        [Parameter(Mandatory = $true)][object[]] $BundleRecords,
        [ValidatePattern('^[0-9a-f]{64}$')][string] $InputManifestSha256,
        [Parameter(Mandatory = $true)][string] $AcceptanceMode,
        [Parameter(Mandatory = $true)][string] $Appearance,
        [Parameter(Mandatory = $true)][int] $TextScalePercent,
        [Parameter(Mandatory = $true)][bool] $HighContrast,
        [Parameter(Mandatory = $true)][string] $HostOutputRoot,
        [string] $AcceptanceProfileId = 'vm-automated-v1-win11-ntfs',
        [AllowNull()][object] $EngineEvidence,
        [Parameter(Mandatory = $true)][object] $OriginalFailure,
        [hashtable] $Reconnect
    )

    $replacement = $null
    try {
        if ($null -ne $Reconnect) {
            $proof = $Reconnect.Evidence
            # Preserve the original identities even if SSH stays unavailable.
            $original = $Reconnect.Binding | ConvertFrom-Json -ErrorAction Stop
            $proof.root_records = $original.roots
            $proof.original_task = [ordered]@{
                name = $original.task.name
                xml_sha256 = Get-LowerTextSha256 $original.task.xml
                security_sha256 = Get-LowerTextSha256 $original.task.security
            }
            $replacement = New-SshControllerSession -HostAlias $Reconnect.HostAlias -RestoreOnly
            $proof.replacement_session = $replacement.InstanceId.ToString('D')
            if ($proof.replacement_session -ceq $proof.original_session) {
                throw 'SSH rescue did not open a distinct session.'
            }
            & $Reconnect.Initialize $replacement $Reconnect
            $proof.binding_verified = $true
            $Session = $replacement
        }
        Stop-AcceptanceObserverTaskForRescue `
            -Session $Session -TaskName $TaskName `
            -TimeoutSeconds $TestTimeoutSeconds
        if ($null -ne $replacement) { $proof.primary_retired = $true }
        $restoredKind = $null
        $inputs = @{
            Session = $Session; GuestRoot = $GuestRoot; DesktopSid = $DesktopSid
            DesktopSessionId = $DesktopSessionId; TaskName = $TaskName
            TestTimeoutSeconds = $TestTimeoutSeconds; SuiteTimeoutSeconds = $SuiteTimeoutSeconds
            ObserverSha256 = $ObserverSha256; BundleRecords = $BundleRecords
            InputManifestSha256 = $InputManifestSha256; Appearance = $Appearance
            HostOutputRoot = $HostOutputRoot
            AcceptanceProfileId = $AcceptanceProfileId; EngineEvidence = $EngineEvidence
        }
        if (($AcceptanceMode -ceq 'text-scale' -or
            ($AcceptanceMode -ceq 'appearance-pair' -and $TextScalePercent -eq 150)) -and
            (Test-AcceptanceRestoreSnapshot `
                -Session $Session -TaskName $TaskName -Leaf 'text-scale-snapshot.json')) {
            Invoke-AcceptanceTextScaleRescue @inputs -RegressionMode $AcceptanceMode
            $restoredKind = 'text-scale'
        }
        if ($HighContrast -and
            (Test-AcceptanceRestoreSnapshot `
                -Session $Session -TaskName $TaskName -Leaf 'high-contrast-restore.json')) {
            Invoke-AcceptanceHighContrastRescue @inputs -AcceptanceMode $AcceptanceMode
            $restoredKind = 'high-contrast'
        }
        if ($null -ne $replacement -and $restoredKind) {
            if (-not (Test-DrRestorationEvidence -Kind $restoredKind -OutputRoot $HostOutputRoot `
                -SourceSha $Reconnect.SourceSha -ObserverSha256 $ObserverSha256)) {
                throw 'SSH rescue evidence does not match the original request.'
            }
            $proof.restore_completed = $true
        }
    }
    catch {
        try {
            $_ | Out-String | Set-Content `
                -LiteralPath (Join-Path $HostOutputRoot 'observer-rescue-error.txt') `
                -Encoding UTF8
        }
        catch {}
    }
    finally {
        if ($null -ne $replacement) {
            $proof.rescue_executions = @($script:DrVmV2RescueExecutions.ToArray())
            # Never clean a recovery registration until the primary was retired.
            # This also covers a failure after registration but before collection.
            if ($proof.primary_retired) {
                try {
                    $retired = Stop-AcceptanceObserverTaskForRescue -Session $replacement `
                        -TaskName $TaskName -TimeoutSeconds $TestTimeoutSeconds -IfBound
                    # Remoting adds note properties even to Boolean output.
                    if ($retired -isnot [bool]) { throw 'Invalid rescue retirement response.' }
                    $proof.rescue_retired = $retired -eq $true
                }
                catch { $proof.retirement_error = $_.Exception.Message }
            }
            if ($proof.workspace_requested) {
                try {
                    Invoke-Command -Session $replacement -ErrorAction Stop -ScriptBlock {
                        # Initialization may have opened only the first directory.
                        foreach ($held in $global:DrVmRescueGuards) { $held.Dispose() }
                    }
                }
                catch { $proof.guard_release_error = $_.Exception.Message }
            }
            try {
                Remove-PSSession -Session $replacement -ErrorAction Stop
                $proof.session_closed = $true
            }
            catch { $proof.close_error = $_.Exception.Message }
        }
    }
    throw $OriginalFailure
}

function Invoke-AcceptanceTerminalFailureRescue {
    param(
        [Parameter(Mandatory)][object] $State,
        [Parameter(Mandatory)][string] $AcceptanceMode,
        [Parameter(Mandatory)][int] $TextScalePercent,
        [Parameter(Mandatory)][bool] $HighContrast,
        [Parameter(Mandatory)][hashtable] $RescueParameters
    )

    if (-not $State.terminal) { throw 'Acceptance rescue requires a terminal task observation.' }
    if ($State.result_status -ceq 'review_required' -and $State.task_result -eq 0) { return }
    if ($AcceptanceMode -ceq 'text-scale' -or
        ($AcceptanceMode -ceq 'appearance-pair' -and $TextScalePercent -eq 150)) {
        $textParameters = @{} + $RescueParameters
        $textParameters['RegressionMode'] = $AcceptanceMode
        Invoke-AcceptanceTextScaleRescue @textParameters
    }
    if ($HighContrast) {
        $highContrastParameters = @{} + $RescueParameters
        $highContrastParameters['AcceptanceMode'] = $AcceptanceMode
        Invoke-AcceptanceHighContrastRescue @highContrastParameters
    }
}

function Open-NativeTaskPipe {
    param([int]$Descriptor, [IO.Pipes.PipeDirection]$Direction)

    # Reopen without inheritance before starting SSH. Use unbuffered writes
    # so a request is delivered before waiting for its reply.
    $path = "/proc/self/fd/$Descriptor"
    if ([IO.FileInfo]::new($path).LinkTarget -cnotmatch '^pipe:\[[0-9]+\]$') {
        throw 'Expected an inherited native task pipe.'
    }
    $inherited = [IO.Pipes.AnonymousPipeClientStream]::new($Direction, [string]$Descriptor)
    try {
        $access = if ($Direction -eq 'In') { [IO.FileAccess]::Read } else { [IO.FileAccess]::Write }
        [IO.FileStream]::new($path, [IO.FileMode]::Open, $access, [IO.FileShare]::ReadWrite, 1)
    } finally { $inherited.Dispose() }
}

function Invoke-NativeController {
    param($Writer, $Reader, [string]$Event)

    # Each event has one ASCII reply. Reject injected frames, truncation,
    # unbounded messages and a stalled or disconnected local controller.
    if ($Event.Length -gt 255 -or $Event -cnotmatch '\A[ -~]+\z') {
        throw 'Invalid native controller event.'
    }
    $bytes = [Text.Encoding]::ASCII.GetBytes($Event + "`n")
    $Writer.Write($bytes, 0, $bytes.Length)
    $buffer = [char[]]::new(512)
    $used = 0
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($used -lt $buffer.Length) {
        $reply = $Reader.ReadAsync($buffer, $used, $buffer.Length - $used)
        $remaining = 5000 - [int]$timer.ElapsedMilliseconds
        if ($remaining -le 0 -or -not $reply.Wait($remaining)) { throw 'Native task controller timed out.' }
        if ($reply.Result -eq 0) { break }
        $used += $reply.Result
        if ($buffer[$used - 1] -eq "`n") {
            $line = [string]::new($buffer, 0, $used - 1)
            if ($line -cmatch '\A[ -~]+\z') { return $line }
            break
        }
    }
    throw 'Invalid native task controller response.'
}

function Get-NativeTaskDecision {
    param($Poll, [long]$Registered, $Writer, $Reader)

    # Preserve the original distinction between exact and folded comparisons.
    # Only these tokens and checked integers cross the host-only pipes.
    $state = if ($Poll.task_state -ceq 'Ready') { 'ready' }
             elseif ($Poll.task_state -eq 'Ready') { 'ready-insensitive' } else { 'other' }
    $status = if ($Poll.result_status -ceq 'passed') { 'passed' }
              elseif ($Poll.result_status -in @('passed','failed')) { 'failed' } else { 'absent' }
    $eventLine = "$state $Registered $($Poll.last_run_time_ticks) $($Poll.task_result) $status"
    switch -CaseSensitive (Invoke-NativeController $Writer $Reader $eventLine) {
        'timeout' { throw 'VM test suite timed out.' }
        'wait' { return 'wait' }
        'collect' { return 'collect' }
        'early' { throw ('Guest test task failed before producing results: ' + $Poll.task_result) }
        'missing' { throw 'Guest test task reached its terminal state without a bounded result document.' }
        'nonzero' { throw 'Guest test task reported a pass with a nonzero task result.' }
        default { throw 'Invalid native task controller response.' }
    }
}
