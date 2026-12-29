function Invoke-AcceptanceTextScaleRescue {
    param(
        [Parameter(Mandatory = $true)][Management.Automation.Runspaces.PSSession] $Session,
        [Parameter(Mandatory = $true)][string] $GuestRoot,
        [Parameter(Mandatory = $true)][string] $DesktopSid,
        [Parameter(Mandatory = $true)][int] $DesktopSessionId,
        [Parameter(Mandatory = $true)][string] $TaskName,
        [Parameter(Mandatory = $true)][int] $TestTimeoutSeconds,
        [Parameter(Mandatory = $true)][int] $SuiteTimeoutSeconds,
        [Parameter(Mandatory = $true)][string] $ObserverSha256,
        [Parameter(Mandatory = $true)][object[]] $BundleRecords,
        [Parameter(Mandatory = $true)][ValidatePattern('^[0-9a-f]{64}$')][string] $InputManifestSha256,
        [Parameter(Mandatory = $true)][string] $Appearance,
        [ValidateSet('text-scale', 'appearance-pair')][string] $RegressionMode = 'text-scale',
        [Parameter(Mandatory = $true)][string] $HostOutputRoot,
        [string] $AcceptanceProfileId = 'vm-automated-v1-win11-ntfs',
        [AllowNull()][object] $EngineEvidence
    )

    $PSBoundParameters['RegressionMode'] = $RegressionMode
    Invoke-AcceptanceRescueTask -Kind text-scale @PSBoundParameters
}

function Invoke-AcceptanceHighContrastRescue {
    param(
        [Parameter(Mandatory = $true)][Management.Automation.Runspaces.PSSession] $Session,
        [Parameter(Mandatory = $true)][string] $GuestRoot,
        [Parameter(Mandatory = $true)][string] $DesktopSid,
        [Parameter(Mandatory = $true)][int] $DesktopSessionId,
        [Parameter(Mandatory = $true)][string] $TaskName,
        [Parameter(Mandatory = $true)][int] $TestTimeoutSeconds,
        [Parameter(Mandatory = $true)][int] $SuiteTimeoutSeconds,
        [Parameter(Mandatory = $true)][string] $ObserverSha256,
        [Parameter(Mandatory = $true)][object[]] $BundleRecords,
        [ValidatePattern('^[0-9a-f]{64}$')][string] $InputManifestSha256,
        [ValidateSet('current-dpi', 'appearance-pair')][string] $AcceptanceMode = 'current-dpi',
        [ValidateSet('system', 'light', 'dark')][string] $Appearance = 'system',
        [Parameter(Mandatory = $true)][string] $HostOutputRoot,
        [string] $AcceptanceProfileId = 'vm-automated-v1-win11-ntfs',
        [AllowNull()][object] $EngineEvidence
    )

    $PSBoundParameters['AcceptanceMode'] = $AcceptanceMode
    Invoke-AcceptanceRescueTask -Kind high-contrast @PSBoundParameters
}

function Invoke-AcceptanceRescueTask {
    param(
        [ValidateSet('text-scale', 'high-contrast')][string] $Kind,
        [Management.Automation.Runspaces.PSSession] $Session,
        [string] $GuestRoot,
        [string] $DesktopSid,
        [int] $DesktopSessionId,
        [string] $TaskName,
        [int] $TestTimeoutSeconds,
        [int] $SuiteTimeoutSeconds,
        [string] $ObserverSha256,
        [object[]] $BundleRecords,
        [string] $InputManifestSha256,
        [string] $Appearance = 'system',
        [Alias('RegressionMode', 'AcceptanceMode')][string] $Mode,
        [string] $HostOutputRoot,
        [string] $AcceptanceProfileId = 'vm-automated-v1-win11-ntfs',
        [AllowNull()][object] $EngineEvidence
    )

    $textScale = $Kind -ceq 'text-scale'
    $rescueName = if ($textScale) { 'Text-scale' } else { 'High Contrast' }
    $rescueSubject = if ($textScale) { 'text-scale' } else { 'High Contrast' }
    $snapshotLeaf = if ($textScale) { 'text-scale-snapshot.json' } else { 'high-contrast-restore.json' }
    $resultLeaf = "$Kind-rescue-result.json"
    $evidenceLeaves = @(
        $snapshotLeaf
        if ($textScale) { 'text-scale-activation.json' }
        "$Kind-rescue-error.txt"
        $resultLeaf
    )

    $v2 = $AcceptanceProfileId -ceq 'vm-automated-v2-owned-resources'
    if ($v2) { $script:DrVmV2RescueAttempts++ }
    $rescueTimeout = [Math]::Max(120, [Math]::Min(600, $SuiteTimeoutSeconds))
    $rescueGeneration = Invoke-Command -Session $Session -ArgumentList $GuestRoot,$DesktopSid,$DesktopSessionId,
        $TaskName,$TestTimeoutSeconds,$rescueTimeout,$ObserverSha256,$Appearance,$Mode,$BundleRecords,
        $InputManifestSha256,$v2,$EngineEvidence,$textScale,$rescueName,$rescueSubject,$snapshotLeaf,$resultLeaf -ScriptBlock {
        param($root,$sid,$desktopSession,$name,$testTimeout,$rescueSeconds,$observerHash,$appearance,$mode,
            $bundleRecords,$inputManifestHash,$v2,$preflightEngine,$textScale,$rescueName,$rescueSubject,
            $snapshotLeaf,$resultLeaf)
        Remove-DrVmRegisteredTask -Name $name
        $trustedRoot = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
        $observerPath = Join-Path $trustedRoot 'windows-vm-acceptance.ps1'
        if ((Get-FileHash -LiteralPath $observerPath -Algorithm SHA256).Hash -ine $observerHash) {
            throw "Transferred acceptance observer changed before $rescueSubject rescue."
        }
        $bundle = Join-Path $trustedRoot 'bundle'
        $out = Join-Path $trustedRoot 'out'
        $runtime = [IO.Path]::GetFullPath((Join-Path $root 'runtime'))
        $snapshot = Get-Item -LiteralPath (Join-Path $out $snapshotLeaf) -Force -ErrorAction Stop
        if ($snapshot.PSIsContainer -or ($snapshot.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "$rescueName rescue snapshot is not an ordinary file."
        }
        $inputManifest = Join-Path $trustedRoot 'input-manifest.json'
        $powerShell = Get-DrVmTrustedPowerShellPath
        if ($v2) { $engine = $preflightEngine }
        else {
            $engineJson = & $powerShell -NoLogo -NoProfile -NonInteractive -Command `
                '[ordered]@{version=$PSVersionTable.PSVersion.ToString();edition=$PSVersionTable.PSEdition;effective_policy=(Get-ExecutionPolicy).ToString()} | ConvertTo-Json -Compress'
            if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect the configured PowerShell rescue engine.' }
            $engine = $engineJson | ConvertFrom-Json
        }
        if ([version]$engine.version -lt [version]'7.4' -or $engine.edition -cne 'Core' -or
            $engine.effective_policy -cne 'RemoteSigned') {
            throw "$rescueName rescue requires the configured PowerShell 7.4+ Core engine under its existing RemoteSigned policy."
        }
        $observerArguments = '-NoProfile -NonInteractive -WindowStyle Normal -File "' + $observerPath + '" -BundleRoot "' + $bundle + '" -ExpectedSessionId ' + $desktopSession + ' -OutputRoot "' + $out + '" -RuntimeRoot "' + $runtime + '" -ExpectedScriptSha256 ' + $observerHash + ' -TimeoutSeconds ' + $testTimeout
        $manifestBinding = @{}
        if ($textScale) {
            $observerArguments += ' -Appearance ' + $appearance + ' -RegressionMode ' + $mode + ' -InputManifestPath "' + $inputManifest + '" -TextScalePercent 150 -RestoreTextScaleOnly'
        }
        else {
            $observerArguments += ' -Appearance system -HighContrast -RestoreHighContrastOnly'
            if ($mode -ceq 'appearance-pair') {
                if ($appearance -cne 'system' -or $inputManifestHash -cnotmatch '^[0-9a-f]{64}$') {
                    throw 'Appearance pair High Contrast rescue request is unbound.'
                }
                if ((Get-FileHash -LiteralPath $inputManifest -Algorithm SHA256).Hash -ine $inputManifestHash) {
                    throw 'Appearance pair High Contrast rescue manifest changed.'
                }
                $observerArguments += ' -RegressionMode appearance-pair -InputManifestPath "' + $inputManifest + '" -TextScalePercent 100'
            }
        }
        if ($textScale -or $mode -ceq 'appearance-pair') {
            $manifestBinding = @{ InputManifestPath = $inputManifest; InputManifestSha256 = $inputManifestHash }
        }
        if ($v2) { $observerArguments += ' -AcceptanceProfileId vm-automated-v2-owned-resources' }
        $registeredTask = Register-DrVmTask `
            -TaskName $name `
            -UserSid $sid `
            -SessionId $desktopSession `
            -GuestRoot $root `
            -RuntimeRoot $runtime `
            -ObserverPath $observerPath `
            -ObserverSha256 $observerHash `
            -BundleSourcePath $bundle `
            -BundleRecords $bundleRecords `
            @manifestBinding `
            -Execute $powerShell `
            -Arguments $observerArguments `
            -WorkingDirectory $root `
            -TrustedResultLeaf $resultLeaf `
            -ExecutionTimeLimitSeconds ($rescueSeconds + 30)
        $actualAction = if ($v2) { $registeredTask.Definition.Actions.Item(1) } else { $null }
        $registered = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop
        $registeredTicks = [long]$registered.LastRunTime.Ticks
        Start-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop | Out-Null
        [pscustomobject][ordered]@{
            registered_last_run_time_ticks = $registeredTicks
            action_executable = if ($v2) { [string]$actualAction.Path } else { $null }
            action_arguments = if ($v2) { [string]$actualAction.Arguments } else { $null }
        }
    }

    $rescue = Wait-ObserverTaskTerminal -TimeoutSeconds $rescueTimeout -IntervalMilliseconds 2000 -Label "$rescueName rescue" -Poll {
        $observed = Invoke-Command -Session $Session -ArgumentList $TaskName,$resultLeaf -ErrorAction Stop -ScriptBlock {
            param($name,$resultLeaf)
            $resultPath = Join-Path (Join-Path (Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')) 'out') $resultLeaf
            $info = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop
            $task = Get-ScheduledTask -TaskName $name -TaskPath '\' -ErrorAction Stop
            $taskState = $task.State.ToString()
            $taskResult = $info.LastTaskResult
            if ($taskState -ceq 'Ready') {
                $terminalInfo = Get-ScheduledTaskInfo -TaskName $name -TaskPath '\' -ErrorAction Stop
                $taskResult = $terminalInfo.LastTaskResult
            }
            $resultStatus = $null
            if (Test-Path -LiteralPath $resultPath) {
                try {
                    $document = Get-Content -LiteralPath $resultPath -Raw | ConvertFrom-Json
                    $resultStatus = [string]$document.status
                } catch {}
            }
            [pscustomobject]@{
                result_status = $resultStatus
                task_state = $taskState
                task_result = $taskResult
                last_run_time_ticks = [long]$info.LastRunTime.Ticks
            }
        }
        Resolve-ObserverTaskPollState -Label Rescue `
            -ResultStatus $observed.result_status `
            -TaskState $observed.task_state `
            -TaskResult $observed.task_result `
            -RegisteredLastRunTimeTicks $rescueGeneration.registered_last_run_time_ticks `
            -LastRunTimeTicks $observed.last_run_time_ticks
    }

    $rescueFiles = @(Invoke-Command -Session $Session -ArgumentList $TaskName,$evidenceLeaves,$rescueName -ScriptBlock {
        param($name,$leaves,$rescueName)
        $trustedRoot = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
        $out = Join-Path $trustedRoot 'out'
        foreach ($leaf in $leaves) {
            $path = Join-Path $out $leaf
            if (Test-Path -LiteralPath $path -PathType Leaf) {
                $item = Get-Item -LiteralPath $path -Force
                if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or $item.Length -gt 4MB) {
                    throw "$rescueName rescue evidence is not an ordinary bounded file."
                }
                [pscustomobject]@{
                    file = $leaf
                    guest_path = $path
                    bytes = $item.Length
                    sha256 = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
                }
            }
        }
    })
    foreach ($file in $rescueFiles) {
        Assert-PlainFile $file.file
        $guestPath = [string]$file.guest_path
        $hostPath = Join-Path $HostOutputRoot $file.file
        Copy-Item -LiteralPath $guestPath -Destination $hostPath -FromSession $Session
        if ((Get-Item -LiteralPath $hostPath).Length -ne $file.bytes -or
            (Get-FileHash -LiteralPath $hostPath -Algorithm SHA256).Hash -ine $file.sha256) {
            throw "Collected $rescueSubject rescue evidence hash mismatch."
        }
    }
    if ($rescue.result_status -cne 'passed' -or $rescue.task_result -ne 0) {
        throw "$rescueName rescue did not verify exact restoration; inspect rescue evidence."
    }
    if ($v2) {
        $resultPath = Join-Path $HostOutputRoot $resultLeaf
        $document = Get-Content -LiteralPath $resultPath `
            -Raw -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
        $execution = Complete-DrControllerV2TaskExecution -Session $Session -TaskName $TaskName `
            -RunnerSid $DesktopSid -SessionId $DesktopSessionId -Engine $rescueGeneration `
            -CompletedTicks $rescue.last_run_time_ticks -TaskResult $rescue.task_result -Result $document
        $script:DrVmV2RescueExecutions.Add([pscustomobject]@{
            kind = $Kind
            task_execution = $execution
            result_file = $resultLeaf
            result_sha256 = (Get-FileHash -LiteralPath $resultPath -Algorithm SHA256).Hash.ToLowerInvariant()
        })
    }
}

function Test-DrRestorationEvidence {
    param(
        [ValidateSet('high-contrast','text-scale')][string] $Kind,
        [string] $OutputRoot, [string] $SourceSha, [string] $ObserverSha256,
        [object] $Result, [object] $Inventory
    )

    # After a lost channel there is no complete primary inventory. Require
    # the bounded rescue files themselves, never a primary reference alone.
    $snapshotLeaf = $kind + '-snapshot.json'
    if ($kind -ceq 'high-contrast') { $snapshotLeaf = 'high-contrast-restore.json' }
    $rescueLeaf = $kind + '-rescue-result.json'
    if ($null -ne $Inventory -and -not $Inventory.Contains($snapshotLeaf)) { return $false }
    $snapshotPath = Join-Path $OutputRoot $snapshotLeaf
    if ($null -eq $Inventory) {
        foreach ($leaf in $snapshotLeaf,$rescueLeaf) {
            $path = Join-Path $OutputRoot $leaf
            Assert-PathWithoutReparse $path
            $item = Get-Item -LiteralPath $path -Force -ErrorAction Stop
            if ($item.PSIsContainer -or $item.Length -gt 4MB) { return $false }
        }
    }
    $snapshotHash = (Get-FileHash -LiteralPath $snapshotPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($null -eq $Inventory -or $Inventory.Contains($rescueLeaf)) {
        $rescue = Get-Content -LiteralPath (Join-Path $OutputRoot $rescueLeaf) -Raw | ConvertFrom-Json
        if ($rescue.schema_version -isnot [long] -or $rescue.schema_version -ne 1 -or
            $rescue.status -cne 'passed' -or $rescue.restoration_verified -isnot [bool] -or
            -not $rescue.restoration_verified -or $rescue.source_sha -cne $sourceSha -or
            $rescue.acceptance_script_sha256 -cne $ObserverSha256 -or
            $rescue.snapshot_sha256 -cne $snapshotHash) { return $false }
    }
    else {
        # A failed primary restore may not have published a snapshot reference.
        $reference = if ($kind -ceq 'high-contrast') {
            $Result.high_contrast.snapshot
        } else { $Result.text_scale.snapshot }
        if ($null -eq $reference -or $reference.file -cne $snapshotLeaf -or
            $reference.sha256 -cne $snapshotHash) { return $false }
    }
    $snapshot = Get-Content -LiteralPath $snapshotPath -Raw | ConvertFrom-Json
    $expectedSchema = if ($kind -ceq 'high-contrast') { 2 } else { 1 }
    $required = if ($kind -ceq 'high-contrast') { $false } else { $true }
    if ($snapshot.schema_version -isnot [long] -or $snapshot.schema_version -ne $expectedSchema -or
        $snapshot.source_sha -cne $sourceSha -or
        $snapshot.acceptance_script_sha256 -cne $ObserverSha256 -or
        $snapshot.restoration_required -isnot [bool] -or
        $snapshot.restoration_required -ne $required -or
        $snapshot.restoration_verified -isnot [bool] -or
        -not $snapshot.restoration_verified -or $null -eq $snapshot.original -or
        $null -eq $snapshot.restored) { return $false }
    # Match the observer's established equality rules without modifying
    # the retained raw document. Null and empty Scheme are equivalent;
    # UISettings float samples have the observer's existing tolerance.
    $original = $snapshot.original | ConvertTo-Json -Depth 20 | ConvertFrom-Json
    $restored = $snapshot.restored | ConvertTo-Json -Depth 20 | ConvertFrom-Json
    if ($kind -ceq 'high-contrast') {
        if (-not [string]::Equals([string]$original.scheme, [string]$restored.scheme,
            [StringComparison]::Ordinal)) { return $false }
        $restored.scheme = $original.scheme
    } else {
        if (($original.ui_settings_raw_factor -isnot [double] -and
                $original.ui_settings_raw_factor -isnot [long]) -or
            ($restored.ui_settings_raw_factor -isnot [double] -and
                $restored.ui_settings_raw_factor -isnot [long]) -or
            -not ([Math]::Abs([double]$original.ui_settings_raw_factor -
                [double]$restored.ui_settings_raw_factor) -lt 0.000001)) { return $false }
        $restored.ui_settings_raw_factor = $original.ui_settings_raw_factor
    }
    if (($original | ConvertTo-Json -Depth 20 -Compress) -cne
        ($restored | ConvertTo-Json -Depth 20 -Compress)) { return $false }
    return $true
}
