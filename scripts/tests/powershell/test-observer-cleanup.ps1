[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../support/windows-vm-module-loader.ps1')
foreach ($kind in @('guest', 'recovery', 'controller')) {
    foreach ($definition in @(Get-DrTestDefinitionScriptBlocks -Kind $kind)) { . $definition }
}

function Assert-Fails {
    param([scriptblock] $Action, [string] $Expected)
    try { & $Action }
    catch {
        if ($_.Exception.Message -notlike "*$Expected*") { throw }
        return
    }
    throw "Expected failure: $Expected"
}

# Exercise the exact deadline boundary without waiting on a real task.
& {
    function Get-ObserverPollTick { $probe.now }
    function Start-Sleep { param($Milliseconds) $probe.now += $Milliseconds }
    foreach ($delay in 499, 500, 501) {
        $probe = @{now=0L; reads=0}
        $wait = {
            Wait-ObserverTaskTerminal -Label 'GUI acceptance' -TimeoutSeconds 1 -IntervalMilliseconds 500 -Poll {
                $probe.reads++
                $probe.now += $delay
                [pscustomobject]@{terminal=$true}
            }
        }
        if ($delay -lt 500) {
            if (-not (& $wait).terminal) { throw 'A timely terminal result was lost.' }
        } else {
            Assert-Fails $wait 'GUI acceptance timed out'
        }
        if ($probe.reads -ne 1) { throw 'A terminal read was retried.' }
    }
    $probe = @{now=0L}
    Assert-Fails {
        Wait-ObserverTaskTerminal -Label 'GUI acceptance' -TimeoutSeconds 1 -IntervalMilliseconds 5000 -Poll {
            throw 'An expired poll started a remote read.'
        }
    } 'GUI acceptance timed out'
    if ($probe.now -ne 1000) { throw 'The poll slept beyond the remaining budget.' }
}

# Execute the producer's initial owned lifetime branch with a native probe stub.
# The separate Windows acceptance contract exercises the real retained handle.
& {
    $source = Join-Path $PSScriptRoot '../../modules/powershell/ui-context-scenarios.ps1'
    $tokens = $null; $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    $definition = @($ast.FindAll({param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Initialize-ObserverOwnedPerformanceLifetime'
    },$true))
    if ($errors.Count -or $definition.Count -ne 1) {
        throw 'Owned performance producer initialization is missing.'
    }
    . ([scriptblock]::Create($definition[0].Extent.Text))
    if ('DarkReNamerVmAcceptanceNative' -as [type]) {
        throw 'Owned performance producer fixture requires an isolated native probe.'
    }
    Add-Type -TypeDefinition @'
using System;
public static class DarkReNamerVmAcceptanceNative {
    public static int Calls;
    public static long[] ReadPerformanceLifetime(IntPtr handle, uint pid, long expected, bool terminal) {
        Calls++;
        if (handle != new IntPtr(7) || pid != 42 || expected != 0 || terminal)
            throw new InvalidOperationException("Producer initial lifetime arguments differ.");
        return new long[] { 123456789000000000L, 0L };
    }
}
'@
    $application=[pscustomobject]@{
        process=[pscustomobject]@{Handle=[IntPtr]7;Id=42}
        owned=[ordered]@{process_start_time_utc_ticks=[long]628368021000000000}
        process_lifecycle=[ordered]@{}
    }
    $observations=[ordered]@{}
    $checkpoints=[Collections.Generic.List[object]]::new()
    $creation=Initialize-ObserverOwnedPerformanceLifetime -Application $application `
        -ObservationSink $observations -Checkpoints $checkpoints
    if ($creation -ne 123456789000000000 -or
        $application.process_lifecycle.creation_filetime -ne $creation -or
        $observations.native_process_lifetime.pid -ne 42 -or
        $checkpoints.Count -ne 1 -or
        [DarkReNamerVmAcceptanceNative]::Calls -ne 1) {
        throw 'Owned performance producer failed to bind initial retained lifetime.'
    }
}

# The new performance cleanup path requires the same observed 100% text-scale
# state in both snapshots before it can authorize either root deletion.
& {
    $source = Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
    $tokens = $null; $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    $definition = @($ast.FindAll({param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Assert-DrControllerOwnedPerformanceTextScale'
    },$true))
    if ($errors.Count -or $definition.Count -ne 1) { throw 'Owned restoration gate is missing.' }
    . ([scriptblock]::Create($definition[0].Extent.Text))
    $snapshot = [pscustomobject]@{
        registry_key_existed=$true; registry_value_existed=$true
        registry_value_kind='DWord'; registry_value=[long]100
        ui_settings_raw_factor=[double]1.0; ui_settings_percent=100
    }
    $proof = [pscustomobject]@{text_scale_restoration=[pscustomobject]@{
        schema_version=1; baseline=$snapshot; final=$snapshot.PSObject.Copy(); snapshot_equal=$true}}
    Assert-DrControllerOwnedPerformanceTextScale -Observations $proof
    foreach ($field in @('registry_value','registry_value_kind','ui_settings_raw_factor',
            'ui_settings_percent','registry_value_existed')) {
        $bad = $snapshot.PSObject.Copy()
        switch ($field) {
            'registry_value' { $bad.$field = [long]150 }
            'registry_value_kind' { $bad.$field = 'String' }
            'ui_settings_raw_factor' { $bad.$field = [double]1.5 }
            'ui_settings_percent' { $bad.$field = 150 }
            'registry_value_existed' { $bad.$field = $false }
        }
        $proof.text_scale_restoration.final = $bad
        Assert-Fails { Assert-DrControllerOwnedPerformanceTextScale -Observations $proof } `
            'Owned performance'
    }
    $proof.text_scale_restoration.final = $null
    Assert-Fails { Assert-DrControllerOwnedPerformanceTextScale -Observations $proof } `
        'Owned performance'
    $proof.text_scale_restoration.final = $snapshot.PSObject.Copy()
    $proof.text_scale_restoration.snapshot_equal = $false
    Assert-Fails { Assert-DrControllerOwnedPerformanceTextScale -Observations $proof } `
        'missing or incomplete'
}

# Exercise the controller-owned frozen file gate with real hash-bound files.
& {
    $source = Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
    $tokens = $null; $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    foreach ($name in @('Assert-DrControllerOwnedPerformanceTextScale',
                        'Assert-DrControllerRuntimeBaselineProcesses',
                        'New-DrControllerOwnedPerformancePredelete',
                        'Invoke-DrControllerBoundRootDelete')) {
        $definition = @($ast.FindAll({param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                $node.Name -ceq $name
        },$true))
        if ($errors.Count -or $definition.Count -ne 1) { throw "Controller gate $name is missing." }
        . ([scriptblock]::Create($definition[0].Extent.Text))
    }
    $root = Join-Path ([IO.Path]::GetTempPath()) ('darkrenamer-owned-performance-' +
        [guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($root)
    function Save-DrOwnedFixture {
        param([string]$Name,[object]$Value)
        $path = Join-Path $root $Name
        $bytes = [Text.UTF8Encoding]::new($false).GetBytes(
            ($Value | ConvertTo-Json -Depth 24 -Compress) + "`n")
        [IO.File]::WriteAllBytes($path,$bytes)
        [ordered]@{file=$Name;bytes=[long]$bytes.Length;
            sha256=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()}
    }
    try {
        $run='DarkReNamerTests-' + ('a' * 32)
        $runId='performance-sample-v2-owned-r3-1366x768-96-text100-hidden-visible'
        $vm='11111111-2222-3333-4444-555555555555'
        $nonce='b' * 32; $leaseId='c' * 32; $sourceSha='d' * 40
        $profileSha='11ce058fdbb51614ac519fabe37fa587fde284fcba4e76ea5e423570243c494f'
        $appSha='e' * 64
        $baseId='3'*48
        $roots=[ordered]@{
            guest=[ordered]@{file_id='1'*48;base_file_id=$baseId;
                path="C:\ProgramData\DarkReNamerVmRuns\$run"}
            trusted=[ordered]@{file_id='2'*48;base_file_id=$baseId;
                path="C:\ProgramData\DarkReNamerVmRuns\$run-trusted"}
        }
        $profilePath = Join-Path $root 'owned-performance-profile.json'
        [IO.File]::Copy((Join-Path $PSScriptRoot '../../../config/vm-automated-v2.json'),$profilePath)
        $profileRef=[ordered]@{file='owned-performance-profile.json';
            bytes=(Get-Item $profilePath).Length;
            sha256=(Get-FileHash $profilePath -Algorithm SHA256).Hash.ToLowerInvariant()}
        if ($profileRef.sha256 -cne $profileSha) { throw 'Owned test profile bytes changed.' }
        $bundleRef=Save-DrOwnedFixture 'bundle.json' @{source_sha=$sourceSha;application=@{sha256=$appSha}}
        $text=[ordered]@{registry_key_existed=$true;registry_value_existed=$true;
            registry_value_kind='DWord';registry_value=[long]100;
            ui_settings_raw_factor=[double]1.0;ui_settings_percent=100}
        $observations=[ordered]@{run_id=$runId;text_scale_restoration=[ordered]@{
            schema_version=1;baseline=$text;final=$text;snapshot_equal=$true}}
        $observationRef=Save-DrOwnedFixture 'acceptance-observations.json' $observations
        $resultRef=Save-DrOwnedFixture 'acceptance-result.json' ([ordered]@{
            source_sha=$sourceSha;application=@{sha256=$appSha};
            observations=@{sha256=$observationRef.sha256};acceptance_observations=$observations})
        $inputRef=Save-DrOwnedFixture 'owned-performance-input-manifest.json' ([ordered]@{
            run_id=$runId;source_sha=$sourceSha;bundle_manifest=@{sha256=$bundleRef.sha256};
            acceptance_profile_id='vm-automated-v2-owned-resources';
            acceptance_profile_sha256=$profileSha;acceptance_profile=@{sha256=$profileSha};
            request=@{mode='performance-sample';appearance='light';
                desktop=@{width=1366;height=768;dpi=96};text_scale_percent=100;
                readiness_bracket_contract='qpc-polled-readiness-v1';
                performance_plan=@{long_path_order='hidden-visible'}};
            artifacts=@{application=@{sha256=$appSha}}})
        $transportRef=Save-DrOwnedFixture 'original-transport.json' ([ordered]@{
            status='failed';task_kind='ui';owned_cleanup_failure_context=[ordered]@{
                acceptance_mode='performance-sample';source_sha=$sourceSha;
                bundle=$bundleRef;root_records=$roots;output_preservation_verified=$true;
                source_result=$resultRef}})
        $fileRefs=@($transportRef,$resultRef,$observationRef,$inputRef,$profileRef,$bundleRef)
        $receiptPath=Join-Path $root 'owned-cleanup-strict-failure-preservation.json'
        $receiptRef=Save-DrOwnedFixture 'owned-cleanup-strict-failure-preservation.json' ([ordered]@{
            schema_version=3;kind='owned_cleanup_strict_failure_preservation';
            run_name=$run;vm_id=$vm;nonce=$nonce;desktop_lease_id=$leaseId;
            profile_id='vm-automated-v2-owned-resources';profile_sha256=$profileSha;
            root_records=$roots;original_transport=$transportRef;files=$fileRefs})
        $signalRef=Save-DrOwnedFixture 'owned-cleanup-desktop-closed.json' ([ordered]@{
            nonce=$nonce;preservation_sha256=$receiptRef.sha256})
        $leaseRef=Save-DrOwnedFixture 'desktop-lease.json' ([ordered]@{
            lease_id=$leaseId;stop_status='stopped';cleanup_observed=$true})
        $arguments=@{OutputRoot=$root;PreservationPath=$receiptPath;
            TransportPath=(Join-Path $root 'original-transport.json');
            SignalPath=(Join-Path $root 'owned-cleanup-desktop-closed.json');
            LeasePath=(Join-Path $root 'desktop-lease.json');RunName=$run;VmId=$vm;
            Nonce=$nonce;LeaseId=$leaseId;SourceSha=$sourceSha;
            BundleSha256=$bundleRef.sha256;ProfileSha256=$profileSha}
        $accepted=New-DrControllerOwnedPerformancePredelete @arguments
        if ($accepted.kind -cne 'owned_performance_predelete_restoration' -or
            $accepted.files['acceptance-observations.json'].sha256 -cne $observationRef.sha256 -or
            $accepted.files['desktop-lease.json'].sha256 -cne $leaseRef.sha256 -or
            $accepted.files['owned-cleanup-desktop-closed.json'].sha256 -cne $signalRef.sha256) {
            throw 'Controller pre-delete gate did not bind the accepted frozen files.'
        }
        $guestGuard=[pscustomobject]@{}
        $trustedGuard=[pscustomobject]@{}
        $guestGuard | Add-Member -MemberType ScriptMethod -Name Delete -Value {
            $script:guestDeleteCalls++
        }
        $trustedGuard | Add-Member -MemberType ScriptMethod -Name Delete -Value {
            $script:trustedDeleteCalls++
        }
        $v2Evidence=[pscustomobject]@{protected_anchor=[pscustomobject]@{
            source_sha=$sourceSha;bundle_sha256=$bundleRef.sha256}}
        $guestArguments=@{GuestGuard=$guestGuard;TrustedGuard=$trustedGuard;
            RequireOwnedPerformance=$true;Name=$run;ActualVmId=$vm;
            ExpectedNonce=$nonce;ExpectedLeaseId=$leaseId;
            ProfileSha256=$profileSha;V2Evidence=$v2Evidence;Roots=$roots}
        $acceptedJson=$accepted | ConvertTo-Json -Depth 24 -Compress
        $acceptedHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
            [Text.UTF8Encoding]::new($false).GetBytes($acceptedJson))).ToLowerInvariant()
        $script:guestDeleteCalls=0; $script:trustedDeleteCalls=0
        $verifiedHash=Invoke-DrControllerBoundRootDelete @guestArguments `
            -PredeleteJson $acceptedJson -PredeleteSha256 $acceptedHash
        if ($verifiedHash -cne $acceptedHash -or
            $script:guestDeleteCalls -ne 1 -or $script:trustedDeleteCalls -ne 1) {
            throw 'Coherent guest pre-delete receipt did not authorize both root guards once.'
        }
        foreach ($mutation in @('missing','stale-hash','wrong-profile','wrong-lease',
            'wrong-root','wrong-source','missing-file')) {
            $script:guestDeleteCalls=0; $script:trustedDeleteCalls=0
            $bad=$acceptedJson | ConvertFrom-Json
            $caseArguments=$guestArguments.Clone()
            switch ($mutation) {
                'wrong-profile' { $bad.profile_sha256='0'*64 }
                'wrong-lease' { $bad.desktop_lease_id='0'*32 }
                'wrong-root' { $bad.roots.guest.file_id='0'*48 }
                'wrong-source' { $bad.source_sha='0'*40 }
                'missing-file' { $bad.files.PSObject.Properties.Remove('desktop-lease.json') }
            }
            $badJson=$bad | ConvertTo-Json -Depth 24 -Compress
            $badHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
                [Text.UTF8Encoding]::new($false).GetBytes($badJson))).ToLowerInvariant()
            if ($mutation -ceq 'missing') { $badJson=$null; $badHash=$null }
            if ($mutation -ceq 'stale-hash') { $badHash='0'*64 }
            Assert-Fails {
                Invoke-DrControllerBoundRootDelete @caseArguments `
                    -PredeleteJson $badJson -PredeleteSha256 $badHash
            } 'Owned performance'
            if ($script:guestDeleteCalls -ne 0 -or $script:trustedDeleteCalls -ne 0) {
                throw "Rejected $mutation receipt invoked a root guard Delete."
            }
        }
        foreach ($mutation in @('missing-final','stale-observation','wrong-profile','wrong-lease',
                                'missing-receipt')) {
            $path=if ($mutation -ceq 'wrong-profile') { $profilePath }
                elseif ($mutation -ceq 'wrong-lease') { Join-Path $root 'desktop-lease.json' }
                elseif ($mutation -ceq 'missing-receipt') { $receiptPath }
                else { Join-Path $root 'acceptance-observations.json' }
            $original=[IO.File]::ReadAllBytes($path)
            try {
                if ($mutation -ceq 'missing-receipt') { [IO.File]::Delete($path) }
                elseif ($mutation -ceq 'missing-final') {
                    $changed=Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
                    $changed.text_scale_restoration.final=$null
                    [void](Save-DrOwnedFixture 'acceptance-observations.json' $changed)
                }
                else { [IO.File]::AppendAllText($path,'changed') }
                Assert-Fails { New-DrControllerOwnedPerformancePredelete @arguments } `
                    ''
            }
            finally { [IO.File]::WriteAllBytes($path,$original) }
        }
        # Rehash every dependent layer so rejection reaches the controller's
        # own snapshot predicate instead of stopping at a stale file digest.
        $changed=Get-Content -LiteralPath (Join-Path $root 'acceptance-observations.json') -Raw |
            ConvertFrom-Json
        $changed.text_scale_restoration.final.registry_value=[long]150
        $changedObservationRef=Save-DrOwnedFixture 'acceptance-observations.json' $changed
        $changedResult=Get-Content -LiteralPath (Join-Path $root 'acceptance-result.json') -Raw |
            ConvertFrom-Json
        $changedResult.observations.sha256=$changedObservationRef.sha256
        $changedResult.acceptance_observations=$changed
        $changedResultRef=Save-DrOwnedFixture 'acceptance-result.json' $changedResult
        $changedTransport=Get-Content -LiteralPath (Join-Path $root 'original-transport.json') -Raw |
            ConvertFrom-Json
        $changedTransport.owned_cleanup_failure_context.source_result=$changedResultRef
        $changedTransportRef=Save-DrOwnedFixture 'original-transport.json' $changedTransport
        $changedReceipt=Get-Content -LiteralPath $receiptPath -Raw | ConvertFrom-Json
        $changedReceipt.original_transport=$changedTransportRef
        $changedReceipt.files=@($changedTransportRef,$changedResultRef,$changedObservationRef,
            $inputRef,$profileRef,$bundleRef)
        $changedReceiptRef=Save-DrOwnedFixture 'owned-cleanup-strict-failure-preservation.json' $changedReceipt
        $changedSignal=Get-Content -LiteralPath (Join-Path $root 'owned-cleanup-desktop-closed.json') -Raw |
            ConvertFrom-Json
        $changedSignal.preservation_sha256=$changedReceiptRef.sha256
        [void](Save-DrOwnedFixture 'owned-cleanup-desktop-closed.json' $changedSignal)
        Assert-Fails { New-DrControllerOwnedPerformancePredelete @arguments } `
            'not coherent 100 percent'
        # The runtime mode freezes three normal product lifetimes independently.
        $runtimeId='runtime-baseline-v2-1366x768-96-text100'
        $runtimeCells=@(); $runtimeLives=@(); $runtimeJobs=@(); $runtimeDeclared=@()
        foreach ($index in 0..2) {
            $cellId=@('fresh-system','saved-system','saved-english')[$index]
            $ticks=[long]638965440000000000 + [long]$index * 1000000000
            $productId=4242 + $index
            $runtimeCells+=@{id=$cellId;process_id=$productId;process_start_utc_ticks=$ticks;
                normal_exit_code=0;environment=@{main_window=@{process_id=$productId}}}
            $runtimeLives+=@{process_lifecycle=@{pid=$productId;session_id=7;
                start_time_utc_ticks=[string]$ticks;creation_filetime=($ticks - 504911232000000000);
                executable_path='C:\fixture\DarkReNamer.exe';executable_sha256=$appSha;
                start_observed=$true;exit_observed=$true;exit_method='normal-close';exit_code=0}}
            $runtimeJobs+=@{pid=$productId;process_start_time_utc_ticks=[string]$ticks;
                status='clean';job_empty=$true;job_closed=$true;capture_complete=$true;
                forced_termination=$false;had_survivors=$false}
            $runtimeDeclared+=@{pid=$productId;start_time_utc_ticks=[string]$ticks}
        }
        $runtimePlan=[ordered]@{startup_cells=@('fresh-system','saved-system','saved-english');
            idle_seconds=30;populated_rows=1000;sample_interval_ms=200;
            icon_poll_interval_ms=100;maximum_seconds=600;transform_cases=@('grow','shrink','no-op');
            sample_clock_contract='qpc-identity-v2'}
        $runtimeInput=[ordered]@{run_id=$runtimeId;source_sha=$sourceSha;
            bundle_manifest=@{sha256=$bundleRef.sha256};
            acceptance_profile_id='vm-automated-v2-owned-resources';
            acceptance_profile_sha256=$profileSha;acceptance_profile=@{sha256=$profileSha};
            request=[ordered]@{mode='runtime-baseline';appearance='light';
                desktop=@{width=1366;height=768;dpi=96};text_scale_percent=100;
                readiness_bracket_contract='qpc-polled-readiness-v1';
                runtime_baseline_plan=$runtimePlan};artifacts=@{application=@{sha256=$appSha}};
            prepared_bundle=@{origin='external-prepared-source-built-bundle';
                bundle_manifest_sha256=$bundleRef.sha256;application_sha256=$appSha}}
        $runtimeObservations=[ordered]@{run_id=$runtimeId;text_scale_restoration=[ordered]@{
            schema_version=1;baseline=$text;final=$text;snapshot_equal=$true};
            scenario=@{mode='runtime-baseline';executable_sha256=$appSha;cells=$runtimeCells}}
        $runtimeResult=[ordered]@{source_sha=$sourceSha;application=@{sha256=$appSha};
            status='review_required';assertions=@{overall='passed';scope='runtime-baseline-production-v2';
                scenario=$runtimeObservations.scenario};acceptance_observations=$runtimeObservations;
            process_lifecycles=$runtimeLives;process_job_cleanup=$runtimeJobs}
        $runtimeObserver=@{pid=3003;session_id=7;start_time_utc_ticks='638965440000000003'}
        $runtimeResult['observer_lifecycle']=$runtimeObserver
        $runtimeOwned=@{runner_session_id=7;process_job_cleanup=$runtimeJobs;
            declared_processes=$runtimeDeclared;task_execution=@{observer_lifecycle=$runtimeObserver}}
        $runtimeFixture=@{input=$runtimeInput;result=$runtimeResult;
            observations=$runtimeObservations;owned=$runtimeOwned} | ConvertTo-Json -Depth 24 -Compress
        $runtimeParsed=$runtimeFixture | ConvertFrom-Json
        Assert-DrControllerRuntimeBaselineProcesses -InputManifest $runtimeParsed.input `
            -Result $runtimeParsed.result -Observations $runtimeParsed.observations `
            -OwnedEvidence $runtimeParsed.owned
        $legacyRuntime=$runtimeFixture | ConvertFrom-Json
        $legacyRuntime.input.request.PSObject.Properties.Remove('readiness_bracket_contract')
        Assert-DrControllerRuntimeBaselineProcesses -InputManifest $legacyRuntime.input `
            -Result $legacyRuntime.result -Observations $legacyRuntime.observations `
            -OwnedEvidence $legacyRuntime.owned
        foreach ($mutation in @('wrong-tag','boolean-tag','numeric-tag','unknown-field','missing-plan')) {
            $bad=$runtimeFixture | ConvertFrom-Json
            switch ($mutation) {
                'wrong-tag' { $bad.input.request.readiness_bracket_contract='QPC-polled-readiness-v1' }
                'boolean-tag' { $bad.input.request.readiness_bracket_contract=$true }
                'numeric-tag' { $bad.input.request.readiness_bracket_contract=1 }
                'unknown-field' { $bad.input.request | Add-Member -NotePropertyName unreviewed -NotePropertyValue 1 }
                'missing-plan' { $bad.input.request.PSObject.Properties.Remove('runtime_baseline_plan') }
            }
            Assert-Fails {
                Assert-DrControllerRuntimeBaselineProcesses -InputManifest $bad.input `
                    -Result $bad.result -Observations $bad.observations -OwnedEvidence $bad.owned
            } 'Runtime baseline'
        }
        foreach ($mutation in @('missing-cell','duplicate-cell','wrong-lifetime','wrong-session',
            'wrong-executable','forced-close','missing-job','wrong-declared','bad-plan','bool-time','wrong-observer')) {
            $bad=$runtimeFixture | ConvertFrom-Json
            switch ($mutation) {
                'missing-cell' { $bad.observations.scenario.cells=$bad.observations.scenario.cells[0..1] }
                'duplicate-cell' { $bad.observations.scenario.cells[1]=$bad.observations.scenario.cells[0] }
                'wrong-lifetime' { $bad.result.process_lifecycles[2].process_lifecycle.creation_filetime++ }
                'wrong-session' { $bad.result.process_lifecycles[1].process_lifecycle.session_id=8 }
                'wrong-executable' { $bad.result.process_lifecycles[1].process_lifecycle.executable_sha256='f'*64 }
                'forced-close' { $bad.result.process_lifecycles[2].process_lifecycle.exit_method='forced-termination' }
                'missing-job' { $bad.result.process_job_cleanup=$bad.result.process_job_cleanup[0..1] }
                'wrong-declared' { $bad.owned.declared_processes[1].pid=9001 }
                'bad-plan' { $bad.input.request.runtime_baseline_plan.populated_rows=100 }
                'bool-time' { $bad.observations.scenario.cells[1].process_start_utc_ticks=$true }
                'wrong-observer' { $bad.result.observer_lifecycle.pid=9900 }
            }
            $bad.result.assertions.scenario=$bad.observations.scenario
            Assert-Fails {
                Assert-DrControllerRuntimeBaselineProcesses -InputManifest $bad.input `
                    -Result $bad.result -Observations $bad.observations -OwnedEvidence $bad.owned
            } 'Runtime baseline'
        }
        # Rebind every preserved layer and reach the actual frozen-file gate.
        $runtimeObservationRef=Save-DrOwnedFixture 'acceptance-observations.json' $runtimeObservations
        $runtimeResult.observations=@{sha256=$runtimeObservationRef.sha256}
        $runtimeResultRef=Save-DrOwnedFixture 'acceptance-result.json' $runtimeResult
        $runtimeInputRef=Save-DrOwnedFixture 'owned-performance-input-manifest.json' $runtimeInput
        $runtimeTransportRef=Save-DrOwnedFixture 'original-transport.json' ([ordered]@{
            status='failed';task_kind='ui';raw_cleanup=@{owned_resource_evidence=$runtimeOwned};
            owned_cleanup_failure_context=[ordered]@{acceptance_mode='runtime-baseline';source_sha=$sourceSha;
                bundle=$bundleRef;root_records=$roots;output_preservation_verified=$true;
                source_result=$runtimeResultRef}})
        $runtimeReceiptRef=Save-DrOwnedFixture 'owned-cleanup-strict-failure-preservation.json' ([ordered]@{
            schema_version=3;kind='owned_cleanup_strict_failure_preservation';
            run_name=$run;vm_id=$vm;nonce=$nonce;desktop_lease_id=$leaseId;
            profile_id='vm-automated-v2-owned-resources';profile_sha256=$profileSha;
            root_records=$roots;original_transport=$runtimeTransportRef;
            files=@($runtimeTransportRef,$runtimeResultRef,$runtimeObservationRef,
                $runtimeInputRef,$profileRef,$bundleRef)})
        [void](Save-DrOwnedFixture 'owned-cleanup-desktop-closed.json' ([ordered]@{
            nonce=$nonce;preservation_sha256=$runtimeReceiptRef.sha256}))
        $runtimeAccepted=New-DrControllerOwnedPerformancePredelete @arguments
        if ($runtimeAccepted.run_id -cne $runtimeId) { throw 'Runtime pre-delete run identity changed.' }
        $runtimeJson=$runtimeAccepted | ConvertTo-Json -Depth 24 -Compress
        $runtimeHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
            [Text.UTF8Encoding]::new($false).GetBytes($runtimeJson))).ToLowerInvariant()
        $script:guestDeleteCalls=0; $script:trustedDeleteCalls=0
        [void](Invoke-DrControllerBoundRootDelete @guestArguments `
            -PredeleteJson $runtimeJson -PredeleteSha256 $runtimeHash)
        if ($script:guestDeleteCalls -ne 1 -or $script:trustedDeleteCalls -ne 1) {
            throw 'Frozen runtime receipt did not authorize each exact root once.'
        }
        $body=(Get-Content -LiteralPath $source -Raw)
        $gateAt=$body.IndexOf('$predelete = New-DrControllerOwnedPerformancePredelete')
        $invokeAt=$body.IndexOf('$proof = Invoke-DrControllerOwnedCleanupAfterFailure')
        $finalizerAt=$body.IndexOf('function Invoke-DrControllerBoundRootDelete')
        $guestDeleteAt=$body.IndexOf('$GuestGuard.Delete()')
        $trustedDeleteAt=$body.IndexOf('$TrustedGuard.Delete()')
        if ($gateAt -lt 0 -or $gateAt -ge $invokeAt -or $finalizerAt -lt 0 -or
            $finalizerAt -ge $guestDeleteAt -or $guestDeleteAt -ge $trustedDeleteAt) {
            throw 'Owned performance deletion no longer follows both frozen gates.'
        }
    }
    finally { Remove-Item -LiteralPath $root -Recurse -Force }
}

# Reject case variants at real public boundaries before source or VM acquisition.
foreach ($entry in @(
    @{file='run-windows-vm-tests.ps1';args=@{BundleRoot='unused';SshHost='fixture'}},
    @{file='windows-vm-guest.ps1';args=@{BundleRoot='unused';ExpectedSessionId=1;ValidateOnly=$true}},
    @{file='windows-vm-acceptance.ps1';args=@{BundleRoot='unused';ExpectedSessionId=1;OutputRoot='unused';ExpectedScriptSha256=('a'*64);ValidateOnly=$true}},
    @{file='windows-vm-recovery-acceptance.ps1';args=@{BundleRoot='unused';ExpectedSessionId=1;OutputRoot='unused';PrivateEvidenceRoot='unused';ExpectedScriptSha256=('a'*64);ValidateOnly=$true}}
)) {
    $entryPath=Join-Path $PSScriptRoot ('../../'+$entry.file)
    foreach ($profile in @('VM-AUTOMATED-V1-WIN11-NTFS','VM-AUTOMATED-V2-OWNED-RESOURCES')) {
        $arguments=$entry.args.Clone()
        $arguments.AcceptanceProfileId=$profile
        Assert-Fails { & $entryPath @arguments } 'Unsupported VM acceptance profile identity.'
    }
}

# A rescue descendant is owned even when its image and command omit run paths.
& {
    $source=Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
    $tokens=$null;$errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    foreach ($functionName in @('Get-DrControllerV2OwnedStartMap',
        'Test-DrControllerV2OwnedProcessLifetime','Get-V2OwnedScopeProcesses','Assert-V2Inventory')) {
        $definitions=@($ast.FindAll({param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq $functionName
        },$true))
        if($errors.Count -or $definitions.Count -ne 1){throw 'V2 owned inventory function is not unique.'}
        . ([scriptblock]::Create($definitions[0].Extent.Text))
    }
    $name='unique-run';$root='C:\owned\run';$trustedRoot='C:\owned\run-trusted'
    $roots=@{guest=@{path=$root};trusted=@{path=$trustedRoot}}
    $sid='fixture';$desktopSession=2
    $base=[datetime]::ParseExact('2026-10-03T00:00:00.0000000Z',
        'yyyy-MM-ddTHH:mm:ss.fffffffZ',[Globalization.CultureInfo]::InvariantCulture,
        [Globalization.DateTimeStyles]::AssumeUniversal -bor
        [Globalization.DateTimeStyles]::AdjustToUniversal)
    $at={param([int]$seconds) ($base.AddSeconds($seconds).Ticks + 8).ToString(
        [Globalization.CultureInfo]::InvariantCulture)}
    $iso={param([int]$seconds) $base.AddSeconds($seconds).ToString('o')}
    $taskContext=@{declared_processes=@(@{pid=3252;start_time_utc_ticks=(& $at 20)})
        baseline_tasks=@();preflight_child=@{pid=1;start_time_utc_ticks=(& $at 0)}
        engine_child=@{pid=2;start_time_utc_ticks=(& $at 1)}
        task_execution=@{observer_lifecycle=@{pid=3;start_time_utc_ticks=(& $at 2)}}
        rescue_executions=@(@{task_execution=@{observer_lifecycle=@{pid=777;start_time_utc_ticks=(& $at 10)}}})}
    $v2Evidence=$taskContext
    $owned=[pscustomobject]@{kind='full';pid=900;parent_pid=777;identity='900|start';owner_sid=$sid;session_id=2
        creation_time_utc=(& $iso 11)
        executable_path='C:\Windows\helper.exe';command_line='C:\Windows\helper.exe -Embedding';
        native_image_path=$null;protection_level=$null}
    $ambient=[pscustomobject]@{kind='full';pid=901;parent_pid=0;identity='901|start';owner_sid=$sid;session_id=2
        creation_time_utc=(& $iso 5)
        executable_path='C:\Windows\ambient.exe';command_line='C:\Windows\ambient.exe -Embedding';
        native_image_path=$null;protection_level=$null}
    $found=@(Get-V2OwnedScopeProcesses @{processes=@($owned,$ambient)})
    if($found.Count -ne 1 -or $found[0].pid -ne 900){throw 'Rescue descendant escaped normal owned scope.'}
    Assert-V2Inventory @{tasks=@();processes=@($ambient)} @{processes=@()}
    Assert-Fails { Assert-V2Inventory @{tasks=@();processes=@($owned)} @{processes=@()} } 'protected execution scope'
    $staleChild=$ambient.PSObject.Copy();$staleChild.parent_pid=3252
    $staleChild.identity='901|stale-parent'
    if(@(Get-V2OwnedScopeProcesses @{processes=@($staleChild)}).Count -ne 0){
        throw 'A process older than its recycled parent PID was claimed as owned.'
    }
    Assert-V2Inventory @{tasks=@();processes=@($staleChild)} @{processes=@()}
    $direct=$ambient.PSObject.Copy();$direct.pid=3252;$direct.identity='3252|owned'
    $direct.creation_time_utc=& $iso 20
    if(@(Get-V2OwnedScopeProcesses @{processes=@($direct)}).Count -ne 1){
        throw 'Exact owned process lifetime escaped cleanup scope.'
    }
    Assert-Fails { Assert-V2Inventory @{tasks=@();processes=@($direct)} @{processes=@()} } 'protected execution scope'
    $reused=$direct.PSObject.Copy();$reused.identity='3252|reused';$reused.creation_time_utc=& $iso 21
    if(@(Get-V2OwnedScopeProcesses @{processes=@($reused)}).Count -ne 0){
        throw 'Reused direct PID was claimed as the earlier owned lifetime.'
    }
    Assert-V2Inventory @{tasks=@();processes=@($reused)} @{processes=@()}
    $pathOwned=$staleChild.PSObject.Copy();$pathOwned.command_line=$root+'\fixture.exe'
    if(@(Get-V2OwnedScopeProcesses @{processes=@($pathOwned)}).Count -ne 1){
        throw 'Run path lost its independent cleanup scope.'
    }
    Assert-Fails { Assert-V2Inventory @{tasks=@();processes=@($pathOwned)} @{processes=@()} } 'protected execution scope'
    $malformed=$ambient.PSObject.Copy();$malformed.creation_time_utc='invalid'
    Assert-Fails { Get-V2OwnedScopeProcesses @{processes=@($malformed)} } 'creation time'
    Assert-Fails { Assert-V2Inventory @{tasks=@();processes=@($malformed)} @{processes=@()} } 'creation time'
    $taskContext.declared_processes[0].start_time_utc_ticks='invalid'
    Assert-Fails { Get-V2OwnedScopeProcesses @{processes=@($ambient)} } 'owned process lifetime'
    Assert-Fails { Assert-V2Inventory @{tasks=@();processes=@($ambient)} @{processes=@()} } 'owned process lifetime'
}

# Exercise the host binding through the authenticated guest's native argv decoder.
& {
    $source=Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
    $tokens=$null;$errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    $definition=@($ast.FindAll({param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
        $node.Name -ceq 'Complete-DrControllerV2TaskExecution'
    },$true))
    if($errors.Count -or $definition.Count -ne 1){throw 'V2 task binding function is not unique.'}
    . ([scriptblock]::Create($definition[0].Extent.Text))
    function Invoke-Command {
        param($Session,[object[]]$ArgumentList,$ScriptBlock)
        if($ArgumentList.Count -eq 1){return $true}
        & $ScriptBlock @ArgumentList
    }
    function Get-DrVmCommandLineArguments {
        param($CommandLine)
        if($CommandLine -ceq ('task.exe ' + $registeredArguments)) {
            return ,([string[]]$registeredArgv)
        }
        if($CommandLine -ceq $observedLine) {
            if($null -eq $observedArgv){throw 'Native argv parse failed.'}
            return ,([string[]]$observedArgv)
        }
        throw 'Unexpected native argv input.'
    }
    if($IsWindows) {
        $nativeDefinition=@($ast.FindAll({param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'global:Get-DrVmCommandLineArguments'
        },$true))
        if($nativeDefinition.Count -ne 1){throw 'Native Windows argv parser is not unique.'}
        . ([scriptblock]::Create($nativeDefinition[0].Extent.Text.Replace(
            'function global:Get-DrVmCommandLineArguments',
            'function Get-DrVmCommandLineArguments')))
        $quoted='-Value "a\"b" -Path "C:\space dir\\"'
        $adjacent='-Value "a""b" -Path "C:\space dir\\"'
        $registeredNative=[string[]](Get-DrVmCommandLineArguments -CommandLine ('task.exe '+$quoted))
        $observedNative=[string[]](Get-DrVmCommandLineArguments -CommandLine ('"C:\Program Files\PowerShell\7\pwsh.dll" '+$adjacent))
        if($registeredNative.Count -ne 5 -or
            $registeredNative[1] -cne '-Value' -or $registeredNative[2] -cne 'a"b' -or
            $registeredNative[4] -cne 'C:\space dir\') {
            throw 'Native argv parsing changed adjacent quote or backslash semantics.'
        }
        # Shell32 closes its quote mode after this adjacent quote group. It is
        # not equivalent to the escaped-quote argument used by the C runtime.
        if($observedNative.Count -ne 4 -or
            $observedNative[2] -cne 'a"b -Path C:\space' -or
            $observedNative[3] -cne 'dir\') {
            throw 'Native adjacent quotes were treated as escaped quotes.'
        }
    }
    $exe='C:\Program Files\PowerShell\7\pwsh.exe'
    $dll='C:\Program Files\PowerShell\7\pwsh.dll'
    $name='DarkReNamerTests-1234'
    $root='C:\ProgramData\DarkReNamerVmRuns\'+$name+'-trusted'
    foreach($rescue in @($false,$true)) {
        $switch=if($rescue){' -RestoreTextScaleOnly'}else{''}
        $registeredArguments='-NoProfile -File "'+$root+'\windows-vm-guest.ps1" '+
            '-AcceptanceProfileId vm-automated-v2-owned-resources -ElevatedObserver '+
            '-TrustedResultPath "'+$root+'\out\core-result.json"'+$switch
        $observedLine='"'+$dll+'" -NoProfile -File '+$root+'\windows-vm-guest.ps1 '+
            '-AcceptanceProfileId vm-automated-v2-owned-resources -ElevatedObserver '+
            '-TrustedResultPath '+$root+'\out\core-result.json'+$switch
        $registeredArgv=@('task.exe','-NoProfile','-File',($root+'\windows-vm-guest.ps1'),
            '-AcceptanceProfileId','vm-automated-v2-owned-resources','-ElevatedObserver',
            '-TrustedResultPath',($root+'\out\core-result.json'))
        if($rescue){$registeredArgv+= '-RestoreTextScaleOnly'}
        $observedArgv=@($dll)+@($registeredArgv[1..($registeredArgv.Count-1)])
        $lifecycle=[pscustomobject]@{pid=[long]901;start_time_utc_ticks='134041000000000003';
            session_id=2;owner_sid='fixture';image_path=$exe;command_line=$observedLine}
        $engine=[pscustomobject]@{action_executable=$exe;action_arguments=$registeredArguments;
            registered_last_run_time_ticks=[long]10}
        $values=@{Session='fixture';TaskName=$name;RunnerSid='fixture';SessionId=2;
            Engine=$engine;CompletedTicks=[long]11;TaskResult=[long]0;
            Result=[pscustomobject]@{observer_lifecycle=$lifecycle}}
        $bound=Complete-DrControllerV2TaskExecution @values
        if(-not $bound.terminal -or $bound.observer_lifecycle.pid -ne 901){
            throw 'Equivalent v2 task argv failed its lifetime binding.'
        }
        foreach($mutation in @(
            @{label='extra flag';line=$observedLine+' -Unexpected';argv=@($observedArgv)+@('-Unexpected')},
            @{label='duplicate flag';line=$observedLine+' -ElevatedObserver';argv=@($observedArgv)+@('-ElevatedObserver')},
            @{label='changed profile';line=$observedLine.Replace('vm-automated-v2-owned-resources','other-profile');
                argv=@($observedArgv | ForEach-Object {if($_ -ceq 'vm-automated-v2-owned-resources'){'other-profile'}else{$_}})},
            @{label='changed path';line=$observedLine.Replace('core-result.json','other-result.json');
                argv=@($observedArgv | ForEach-Object {if($_ -like '*core-result.json'){$_.Replace('core-result.json','other-result.json')}else{$_}})},
            @{label='unrelated argv0';line=$observedLine.Replace('pwsh.dll','other.dll');
                argv=@('C:\Program Files\PowerShell\7\other.dll')+@($observedArgv[1..($observedArgv.Count-1)])},
            @{label='extra prefix';line='"C:\Other\launcher.exe" '+$observedLine;
                argv=@('C:\Other\launcher.exe')+@($observedArgv)},
            @{label='malformed quote';line=$observedLine+' "unterminated';argv=$null}
        )) {
            $observedLine=$mutation.line
            $observedArgv=$mutation.argv
            $lifecycle.command_line=$observedLine
            $failure=if($null -eq $observedArgv -and -not $IsWindows){'Native argv parse failed.'}else{'did not bind'}
            Assert-Fails { Complete-DrControllerV2TaskExecution @values } $failure
        }
    }
    if($IsWindows) {
        # Registration appends the protected result arguments to the recovery
        # observer action. Its full argv crosses the old 32-argument limit.
        $recoveryArgs='-NoProfile -NonInteractive -WindowStyle Normal -File "'+$root+'\windows-vm-recovery-acceptance.ps1" '+
            '-BundleRoot "'+$root+'\bundle" -ExpectedSessionId 2 '+
            '-OutputRoot "'+$root+'\out" -EvidenceRoot "'+$root+'\evidence" '+
            '-PrivateEvidenceRoot "'+$root+'\private" -RuntimeRoot "'+$root+'\runtime" '+
            '-ExpectedScriptSha256 '+('a'*64)+' -Mode ProcessCrash -FixtureCount 4096 '+
            '-TimeoutSeconds 300 -RecoveryExport -IntentOnlyCandidateDiscard '+
            '-AcceptanceProfileId vm-automated-v2-owned-resources -ElevatedObserver '+
            '-TrustedResultPath "'+$root+'\out\recovery-result.json"'
        $registeredArguments=$recoveryArgs
        $observedLine='"'+$dll+'" '+$recoveryArgs
        $registeredArgv=[string[]](Get-DrVmCommandLineArguments -CommandLine ('task.exe '+$recoveryArgs))
        $observedArgv=[string[]](Get-DrVmCommandLineArguments -CommandLine $observedLine)
        if($registeredArgv.Count -ne 34 -or $observedArgv.Count -ne 34 -or
            $observedArgv[-3] -cne '-ElevatedObserver' -or
            $observedArgv[-1] -cne ($root+'\out\recovery-result.json')) {
            throw 'The native parser rejected or changed the complete recovery task action.'
        }
        $lifecycle=[pscustomobject]@{pid=[long]901;start_time_utc_ticks='134041000000000003';
            session_id=2;owner_sid='fixture';image_path=$exe;command_line=$observedLine}
        $engine=[pscustomobject]@{action_executable=$exe;action_arguments=$recoveryArgs;
            registered_last_run_time_ticks=[long]10}
        $values=@{Session='fixture';TaskName=$name;RunnerSid='fixture';SessionId=2;
            Engine=$engine;CompletedTicks=[long]11;TaskResult=[long]0;
            Result=[pscustomobject]@{observer_lifecycle=$lifecycle}}
        if(-not (Complete-DrControllerV2TaskExecution @values).terminal) {
            throw 'The complete recovery task action failed its lifetime binding.'
        }
        $lifecycle.command_line=$observedLine+' -Unexpected'
        Assert-Fails { Complete-DrControllerV2TaskExecution @values } 'did not bind'

        $boundaryArgs=@(1..63 | ForEach-Object { 'arg'+$_ })
        $atLimit='task.exe '+($boundaryArgs -join ' ')
        $parsed=[string[]](Get-DrVmCommandLineArguments -CommandLine $atLimit)
        if($parsed.Count -ne 64 -or $parsed[-1] -cne 'arg63') {
            throw 'The native argv parser rejected its 64-argument boundary.'
        }
        Assert-Fails {
            Get-DrVmCommandLineArguments -CommandLine ($atLimit+' arg64') | Out-Null
        } 'could not be parsed within its bound'
        Assert-Fails {
            Get-DrVmCommandLineArguments -CommandLine ('x'*4097) | Out-Null
        } 'exceeds its bound'
    }
}

# V2 proof copies omit only remoting annotations and leave raw observations intact.
& {
    $source=Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
    $tokens=$null;$errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    foreach($name in @('Remove-DrControllerProofRemotingMetadata','Copy-DrControllerV2TaskBaseline')){
        $definitions=@($ast.FindAll({param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq $name
        },$true))
        if($errors.Count -or $definitions.Count -ne 1){throw 'V2 baseline copy helper is not unique.'}
        . ([scriptblock]::Create($definitions[0].Extent.Text))
    }
    $raw=[pscustomobject]@{identity='\fixture';task_path='\';task_name='fixture';
        definition_sha256=('a'*64);PSComputerName='fixture-host';RunspaceId=[guid]::NewGuid();
        PSShowComputerName=$true;unrecognized_observation='must-remain-rejectable'}
    $before=$raw|ConvertTo-Json -Depth 16 -Compress
    $copied=@(Copy-DrControllerV2TaskBaseline -Baseline @($raw))
    if($copied.Count -ne 1 -or ($raw|ConvertTo-Json -Depth 16 -Compress) -cne $before){
        throw 'V2 proof copying modified its original task observation.'
    }
    $row=$copied[0]
    foreach($key in @('PSComputerName','RunspaceId','PSShowComputerName')){
        if($key -cin @($row.PSObject.Properties.Name)){throw 'V2 proof retained a transport annotation.'}
    }
    if($row.identity -cne $raw.identity -or $row.task_path -cne $raw.task_path -or
        $row.task_name -cne $raw.task_name -or $row.definition_sha256 -cne $raw.definition_sha256 -or
        $row.unrecognized_observation -cne 'must-remain-rejectable'){
        throw 'V2 proof copying dropped or changed task data.'
    }
    if(@(Copy-DrControllerV2TaskBaseline -Baseline @()).Count -ne 0){
        throw 'Empty task baseline became a synthetic record.'
    }
    # Parameter binding errors are localized; require the stable null-rejection ID.
    $nullRejected = $false
    try { Copy-DrControllerV2TaskBaseline -Baseline @($null) }
    catch {
        if ($_.FullyQualifiedErrorId -cne 'ParameterArgumentValidationErrorNullNotAllowed,Copy-DrControllerV2TaskBaseline') { throw }
        $nullRejected = $true
    }
    if (-not $nullRejected) { throw 'A null task baseline passed parameter validation.' }
}

# Preserve known empty/single inventories across the actual remoting serializer.
& {
    $source=Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
    $tokens=$null;$errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    $keys=@('unexpected_runner_tasks','unexpected_runner_processes',
        'unexpected_runner_tasks_after_intervention','unexpected_runner_processes_after_intervention',
        'unexpected_runner_tasks_after_delete','unexpected_runner_processes_after_delete')
    $rawTables=@($ast.FindAll({param($node)
        if($node -isnot [Management.Automation.Language.HashtableAst]){return $false}
        $names=@($node.KeyValuePairs|ForEach-Object{$_.Item1.Value})
        'owned_resource_evidence' -cin $names -and 'profile_sha256' -cin $names -and
            @($keys|Where-Object{$_ -cnotin $names}).Count -eq 0
    },$true))
    if($errors.Count -or $rawTables.Count -ne 1){throw 'V2 raw inventory serializer is not unique.'}
    $entries=@(foreach($key in $keys){
        $pair=@($rawTables[0].KeyValuePairs|Where-Object{$_.Item1.Value -ceq $key})
        if($pair.Count -ne 1){throw 'V2 raw inventory field is not unique.'}
        $key+' = '+$pair[0].Item2.Extent.Text
    })
    $rawBlock=[scriptblock]::Create('[ordered]@{'+($entries -join "`n")+'}')
    $assignments=@(foreach($name in @('deltaBefore','deltaIntervention','deltaAfter')){
        $matches=@($ast.FindAll({param($node)
            $node -is [Management.Automation.Language.AssignmentStatementAst] -and
            $node.Left -is [Management.Automation.Language.VariableExpressionAst] -and
            $node.Left.VariablePath.UserPath -ceq $name -and
            $node.Right.Extent.Text.Contains('Get-V2ProcessDelta')
        },$true))
        if($matches.Count -ne 1){throw 'V2 process delta assignment is not unique.'}
        [scriptblock]::Create($matches[0].Extent.Text)
    })
    function Get-V2ProcessDelta {param($Snapshot);$Snapshot.processes}
    foreach($count in @(-1,0,1,2)){
        $rows=@(for($index=0;$index -lt $count;$index++){
            [ordered]@{identity=('fixture-'+$index)}
        })
        if($count -lt 0){
            $before=$null;$intervention=$null;$after=$null
            $taskDeltaBefore=$null;$taskDeltaIntervention=$null;$taskDeltaAfter=$null
        }else{
            $before=[pscustomobject]@{processes=$rows};$intervention=$before;$after=$before
            $taskDeltaBefore=[ordered]@{changed=$rows};$taskDeltaIntervention=$taskDeltaBefore
            $taskDeltaAfter=$taskDeltaBefore
        }
        foreach($assignment in $assignments){. $assignment}
        $raw=& $rawBlock
        $returned=[Management.Automation.PSSerializer]::Deserialize(
            [Management.Automation.PSSerializer]::Serialize($raw,16))
        $decoded=$returned|ConvertTo-Json -Depth 16 -Compress|ConvertFrom-Json -AsHashtable
        foreach($key in $keys){
            if($count -lt 0){
                if($null -ne $decoded[$key]){throw 'Unavailable inventory was normalized to known data.'}
            }elseif($decoded[$key] -isnot [Collections.IList] -or $decoded[$key].Count -ne $count){
                throw "V2 inventory lost its array shape after remoting: $key ($count)."
            }else{
                for($index=0;$index -lt $count;$index++){
                    if($decoded[$key][$index].identity -cne ('fixture-'+$index)){
                        throw 'V2 inventory changed a returned observation.'
                    }
                }
            }
        }
    }
}

# Exercise the production atomic replacement expression with actual files.
$replaceRoot = Join-Path ([IO.Path]::GetTempPath()) ('darkrenamer-proof-replace-' + [guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($replaceRoot)
try {
    $proofPath = Join-Path $replaceRoot 'proof.json'
    $temporaryProof = $proofPath + '.tmp'
    [IO.File]::WriteAllText($proofPath, '{"status":"incomplete"}')
    [IO.File]::WriteAllText($temporaryProof, '{"status":"complete"}')
    $controllerSource = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1') -Raw
    $replacement = [regex]::Matches($controllerSource, '(?m)^\s*\[IO\.File\]::Replace\(\$temporaryProof,\$proofPath,[^\r\n]+')
    if ($replacement.Count -ne 1) { throw 'The production proof replacement expression was not unique.' }
    & ([scriptblock]::Create($replacement[0].Value.Trim()))
    if ([IO.File]::ReadAllText($proofPath) -cne '{"status":"complete"}' -or
        (Test-Path -LiteralPath $temporaryProof) -or
        @(Get-ChildItem -LiteralPath $replaceRoot).Count -ne 1) {
        throw 'Atomic proof replacement did not publish the complete proof without residue.'
    }
}
finally { Remove-Item -LiteralPath $replaceRoot -Recurse -Force }

# Execute the finalizer's actual inventory predicate against owned and adjacent paths.
& {
    $roots = @{guest=@{path='C:\owned\run'};trusted=@{path='C:\owned\run-trusted'}}
    $sid = 'fixture'; $desktopSession = 2; $name = 'fixture'; $v2 = $false
    function Get-DrVmRunnerProcesses { param($UserSid,$SessionId,[switch]$IncludeExecutionScope); @{complete=$true;processes=@()} }
    function Get-DrVmRunnerTasks { param($UserSid) }
    function Get-ScheduledTask { param($ErrorAction) }
    function Get-CimInstance {
        param($ClassName,$OperationTimeoutSec,$ErrorAction)
        $paths = @('C:\owned\run\app.exe','c:\OWNED\run-trusted\app.exe',
            'C:\Windows\system32\DllHost.exe','C:\owned\run-other\app.exe',
            'C:\owned\run-trusted-other\app.exe',$null)
        for ($i=0; $i -lt $paths.Count; $i++) {
            [pscustomobject]@{ProcessId=$i+1;SessionId=2;ExecutablePath=$paths[$i]}
        }
    }
    $source = Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
    $tokens=$null; $errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
    $inventory=@($ast.FindAll({param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
        $node.Name -ceq 'Get-CurrentOwnedInventory'
    },$true))
    if ($errors.Count -ne 0 -or $inventory.Count -ne 1) { throw 'Finalizer inventory definition is unavailable.' }
    . ([scriptblock]::Create($inventory[0].Extent.Text))
    $observed=Get-CurrentOwnedInventory
    if (-not $observed.complete -or $observed.owned_processes.Count -ne 2 -or
        $observed.owned_processes[0].pid -ne 1 -or $observed.owned_processes[1].pid -ne 2) {
        throw 'Finalizer inventory classified unrelated, adjacent, or unknown paths as owned.'
    }
}

# Remoting annotations must not alter the exact independent proof schema.
Invoke-DrTestPowerShellModuleScope -Kind controller -Action {
    foreach ($shape in @('object','dictionary','deserialized-dictionary')) {
        $proof = if ($shape -ceq 'object') { [pscustomobject]@{status='incomplete';errors=@('retained');unexpected='retained'} }
            else { [ordered]@{status='incomplete';errors=@('retained');unexpected='retained'} }
        if ($shape -ceq 'deserialized-dictionary') {
            $proof = [Management.Automation.PSSerializer]::Deserialize([Management.Automation.PSSerializer]::Serialize($proof))
        }
        foreach ($name in @('PSComputerName','RunspaceId','PSShowComputerName')) {
            $proof | Add-Member -NotePropertyName $name -NotePropertyValue 'transport' -Force
        }
        Remove-DrControllerProofRemotingMetadata -Proof $proof
        $json = $proof | ConvertTo-Json -Depth 8 -Compress | ConvertFrom-Json
        if ($json.status -cne 'incomplete' -or $json.errors[0] -cne 'retained' -or
            $json.unexpected -cne 'retained' -or @($json.PSObject.Properties.Name).Count -ne 3) {
            throw "Proof payload changed or remoting annotations leaked for $shape."
        }
    }
    $proof = @{status='incomplete';PSComputerName='transport';RunspaceId='transport';PSShowComputerName=$true}
    Remove-DrControllerProofRemotingMetadata -Proof $proof
    if ($proof.Count -ne 1 -or $proof.status -cne 'incomplete') { throw 'Dictionary annotation keys remained.' }
}

# Test the same completion predicate serialized into the guest cleanup command.
Invoke-DrTestPowerShellModuleScope -Kind controller -Action {
    foreach ($result in @($null, [pscustomobject]@{guest_cleanup=$true},
        [pscustomobject]@{owned_cleanup_after_strict_failure_eligible=$false},
        [pscustomobject]@{owned_cleanup_after_strict_failure_eligible='true'},
        [pscustomobject]@{owned_cleanup_after_strict_failure_eligible=1})) {
        if (Test-DrControllerOwnedCleanupFailureEligible -CleanupResult $result) {
            throw 'Absent or unknown failure context must not authorize owned cleanup.'
        }
    }
    if (-not (Test-DrControllerOwnedCleanupFailureEligible -CleanupResult (
        [pscustomobject]@{owned_cleanup_after_strict_failure_eligible=$true}))) {
        throw 'An explicit typed eligibility result was not recognized.'
    }
    function New-CleanObservation {
        [pscustomobject]@{
            scheduled_task_present = $false; guest_root_present = $false; trusted_task_root_present = $false
            process_jobs_closed = $true; runner_process_inventory_complete = $true
            unexpected_runner_tasks = @(); unexpected_runner_processes = @()
            unexpected_runner_tasks_after_intervention = @(); unexpected_runner_processes_after_intervention = @()
            unexpected_runner_tasks_after_delete = @(); unexpected_runner_processes_after_delete = @()
            removed_runner_tasks = @(); terminated_runner_processes = @(); resource_cleanup_errors = @()
            owned_processes_after = @(); runner_process_natural_exit = [pscustomobject]@{
                schema_version=2;process_class=$null;native_exit=$null;initial_native_observations=@()
                status='not-required';candidate_identity=$null;natural_exit_observed=$false
                final_inventory_complete=$true;final_runner_process_delta_identities=@();final_runner_task_delta_identities=@()
            }
        }
    }
    $completion = [scriptblock]::Create(${function:Test-DrControllerCleanupObservation}.ToString())
    $clean = New-CleanObservation
    if (-not (& $completion -Observation $clean)) { throw 'Observed-empty cleanup did not pass.' }
    if (& $completion -Observation $null) { throw 'Missing cleanup evidence passed.' }
    foreach ($field in $clean.PSObject.Properties.Name) {

        foreach ($mutation in @('missing', 'null', 'residue', 'wrong-type')) {
            $raw = New-CleanObservation
            switch ($mutation) {
                'missing' { $raw.PSObject.Properties.Remove($field) }
                'null' { $raw.$field = $null }
                'wrong-type' { $raw.$field = 'false' }
                'residue' {
                    $raw.$field = if ($field -in @('process_jobs_closed', 'runner_process_inventory_complete')) { $false } `
                        elseif ($field -like '*present') { $true } else { @([pscustomobject]@{ identity = 'residue' }) }
                }
            }
            if (& $completion -Observation $raw) { throw "Cleanup accepted $mutation evidence for $field." }
        }
    }
    $raw = New-CleanObservation
    $raw.unexpected_runner_processes = @([pscustomobject]@{ identity = 'broker' })
    $raw.runner_process_natural_exit = [pscustomobject]@{
        schema_version=2;process_class='smart-screen';native_exit=$null;initial_native_observations=@();status = 'natural-exit'; candidate_identity = 'broker'; natural_exit_observed = $true
        final_inventory_complete = $true; final_runner_process_delta_identities = @()
        final_runner_task_delta_identities = @()
    }
    if (-not (& $completion -Observation $raw)) { throw 'The observed SmartScreen natural exit lost its existing exception.' }
    foreach ($field in $raw.runner_process_natural_exit.PSObject.Properties.Name) {
        $changed = New-CleanObservation
        $changed.unexpected_runner_processes = $raw.unexpected_runner_processes
        $changed.runner_process_natural_exit = $raw.runner_process_natural_exit.PSObject.Copy()
        $changed.runner_process_natural_exit.PSObject.Properties.Remove($field)
        if (& $completion -Observation $changed) { throw "Incomplete SmartScreen $field evidence passed." }
    }
    # A nonzero OS exit code is evidence of exit, not an acceptance failure.
    $desktop=New-CleanObservation
    $desktop.unexpected_runner_processes=@([pscustomobject]@{identity='desktop'})
    $desktop.runner_process_natural_exit=[pscustomobject]@{
        schema_version=2;process_class='desktop-spotlight';status='natural-exit';candidate_identity='desktop'
        initial_native_observations=@([pscustomobject]@{attempt=1})
        broker=[pscustomobject]@{native_identity=[pscustomobject]@{pid=9468;creation_filetime_100ns='134351408602899385'}}
        native_exit=[pscustomobject]@{pid=9468;creation_filetime_100ns='134351408602899385';exit_filetime_100ns='134351409203675720'
            wait_result=0;times_succeeded=$true;times_win32_error=0;exit_code_succeeded=$true;exit_code_win32_error=0
            exit_code=[uint32]1;handle_closed=$true;close_win32_error=0}
        natural_exit_observed=$true;final_inventory_complete=$true;final_runner_process_delta_identities=@();final_runner_task_delta_identities=@()
    }
    if(-not(& $completion -Observation $desktop)){throw 'Exact same-handle exit code1 was rejected.'}
    foreach($field in $desktop.runner_process_natural_exit.native_exit.PSObject.Properties.Name){
        $saved=$desktop.runner_process_natural_exit.native_exit.$field
        $desktop.runner_process_natural_exit.native_exit.$field=$null
        if(& $completion -Observation $desktop){throw "Missing native exit field $field accepted."}
        $desktop.runner_process_natural_exit.native_exit.$field=$saved
    }
    $desktop.runner_process_natural_exit.native_exit.close_win32_error=5
    if(& $completion -Observation $desktop){throw 'Native close failure accepted.'}
    $desktop.runner_process_natural_exit.native_exit.close_win32_error=0
    $desktop.runner_process_natural_exit.initial_native_observations+=@([pscustomobject]@{attempt=2})
    if(& $completion -Observation $desktop){throw 'Two initial native observations accepted.'}
    $raw.runner_process_natural_exit.candidate_identity = 'foreign'
    if (& $completion -Observation $raw) { throw 'Another process inherited the SmartScreen exception.' }
}

& {
    $events = [Collections.Generic.List[string]]::new()
    $failure = ''
    function Invoke-AcceptanceTextScaleRescue {
        param($Session, $GuestRoot, $DesktopSid, $DesktopSessionId, $TaskName, $TestTimeoutSeconds,
            $SuiteTimeoutSeconds, $ObserverSha256, $BundleRecords, $InputManifestSha256, $Appearance, $RegressionMode, $HostOutputRoot)
        $events.Add('text-scale')
        if ($failure -ceq 'text-scale') { throw 'injected text-scale rescue failure' }
        if ($InputManifestSha256 -cne ('c' * 64) -or $Appearance -cne 'system') { throw 'Text-scale rescue lost its input binding.' }
    }
    function Invoke-AcceptanceHighContrastRescue {
        param($Session, $GuestRoot, $DesktopSid, $DesktopSessionId, $TaskName, $TestTimeoutSeconds,
            $SuiteTimeoutSeconds, $ObserverSha256, $BundleRecords, $InputManifestSha256, $AcceptanceMode, $Appearance, $HostOutputRoot)
        $events.Add('high-contrast')
        if ($failure -ceq 'high-contrast') { throw 'injected high-contrast rescue failure' }
    }
    $parameters = @{
        Session = [pscustomobject]@{}; GuestRoot = 'owned'; DesktopSid = 'runner'; DesktopSessionId = 7
        TaskName = 'owned'; TestTimeoutSeconds = 60; SuiteTimeoutSeconds = 120; ObserverSha256 = 'a' * 64
        BundleRecords = @([pscustomobject]@{file='fixture'}); InputManifestSha256 = 'c' * 64
        Appearance = 'system'; HostOutputRoot = 'output'
    }
    foreach ($mode in @('current-dpi', 'text-scale')) {
        foreach ($hc in @($false, $true)) {
            foreach ($status in @('review_required', 'failed', 'environment_blocked', 'unsupported', 'not_run')) {
                foreach ($exitCode in @(0, 1)) {
                    $events.Clear()
                    $state = [pscustomobject]@{ terminal = $true; result_status = $status; task_result = $exitCode }
                    Invoke-AcceptanceTerminalFailureRescue -State $state -AcceptanceMode $mode `
                        -TextScalePercent $(if ($mode -ceq 'text-scale') { 150 } else { 100 }) `
                        -HighContrast $hc -RescueParameters $parameters
                    $expected = @()
                    if ($status -cne 'review_required' -or $exitCode -ne 0) {
                        if ($mode -ceq 'text-scale') { $expected += 'text-scale' }
                        if ($hc) { $expected += 'high-contrast' }
                    }
                    if (($events -join ',') -cne ($expected -join ',')) { throw "Incorrect terminal rescue dispatch for $mode/$hc/$status/$exitCode." }
                }
            }
        }
    }
    $state = [pscustomobject]@{ terminal = $true; result_status = 'failed'; task_result = 1 }
    $events.Clear()
    Invoke-AcceptanceTerminalFailureRescue -State $state -AcceptanceMode 'appearance-pair' `
        -TextScalePercent 150 -HighContrast $false -RescueParameters $parameters
    if (($events -join ',') -cne 'text-scale') { throw 'Pair Text150 terminal failure missed text-scale rescue.' }
    $events.Clear()
    Invoke-AcceptanceTerminalFailureRescue -State $state -AcceptanceMode 'appearance-pair' `
        -TextScalePercent 100 -HighContrast $true -RescueParameters $parameters
    if (($events -join ',') -cne 'high-contrast') { throw 'Pair Forced Colors terminal failure missed High Contrast rescue.' }
    foreach ($failure in @('text-scale', 'high-contrast')) {
        $events.Clear()
        $state = [pscustomobject]@{ terminal = $true; result_status = 'failed'; task_result = 0 }
        Assert-Fails {
            Invoke-AcceptanceTerminalFailureRescue -State $state -AcceptanceMode 'text-scale' -TextScalePercent 150 -HighContrast $true -RescueParameters $parameters
        } "injected $failure rescue failure"
        $expected = if ($failure -ceq 'text-scale') { 'text-scale' } else { 'text-scale,high-contrast' }
        if (($events -join ',') -cne $expected) { throw 'A failed rescue was swallowed or dispatched again.' }
    }
    $state.terminal = $false
    $events.Clear()
    Assert-Fails {
        Invoke-AcceptanceTerminalFailureRescue -State $state -AcceptanceMode 'text-scale' -TextScalePercent 150 -HighContrast $true -RescueParameters $parameters
    } 'requires a terminal task observation'
    if ($events.Count -ne 0) { throw 'Rescue started before terminal observation.' }
    if ($parameters.Count -ne 12) { throw 'High Contrast dispatch mutated the shared rescue parameters.' }
}

& {
    $events = [Collections.Generic.List[string]]::new()
    $snapshotPresent = $true
    function Stop-AcceptanceObserverTaskForRescue { param($Session,$TaskName,$TimeoutSeconds) $events.Add('stop') }
    function Test-AcceptanceRestoreSnapshot {
        param($Session,$TaskName,$Leaf)
        $events.Add('snapshot:' + $Leaf)
        $snapshotPresent
    }
    function Invoke-AcceptanceTextScaleRescue {
        param($Session,$GuestRoot,$DesktopSid,$DesktopSessionId,$TaskName,$TestTimeoutSeconds,
            $SuiteTimeoutSeconds,$ObserverSha256,$BundleRecords,$InputManifestSha256,
            $Appearance,$RegressionMode,$HostOutputRoot,$AcceptanceProfileId,$EngineEvidence)
        if ($RegressionMode -cne 'appearance-pair' -or $InputManifestSha256 -cne ('c' * 64)) {
            throw 'Pair text rescue lost its bound manifest.'
        }
        $events.Add('text-rescue')
    }
    function Invoke-AcceptanceHighContrastRescue {
        param($Session,$GuestRoot,$DesktopSid,$DesktopSessionId,$TaskName,$TestTimeoutSeconds,
            $SuiteTimeoutSeconds,$ObserverSha256,$BundleRecords,$InputManifestSha256,
            $AcceptanceMode,$Appearance,$HostOutputRoot,$AcceptanceProfileId,$EngineEvidence)
        if ($AcceptanceMode -cne 'appearance-pair' -or $Appearance -cne 'system' -or
            $InputManifestSha256 -cne ('c' * 64)) {
            throw 'Pair High Contrast rescue lost its bound manifest.'
        }
        $events.Add('contrast-rescue')
    }
    $arguments = @{
        Session = [pscustomobject]@{}; GuestRoot = 'owned'; DesktopSid = 'runner'; DesktopSessionId = 7
        TaskName = 'owned'; TestTimeoutSeconds = 60; SuiteTimeoutSeconds = 120
        ObserverSha256 = 'a' * 64; BundleRecords = @([pscustomobject]@{file='fixture'})
        InputManifestSha256 = 'c' * 64; AcceptanceMode = 'appearance-pair'; Appearance = 'system'
        TextScalePercent = 100; HighContrast = $true; HostOutputRoot = 'output'
        OriginalFailure = [InvalidOperationException]::new('injected observer timeout')
    }
    Assert-Fails { Invoke-AcceptancePollFailureRescue @arguments } 'injected observer timeout'
    if (($events -join ',') -cne 'stop,snapshot:high-contrast-restore.json,contrast-rescue') {
        throw 'Pair timeout did not stop the observer and rescue a pending High Contrast snapshot.'
    }
    $events.Clear(); $snapshotPresent = $false
    Assert-Fails { Invoke-AcceptancePollFailureRescue @arguments } 'injected observer timeout'
    if (($events -join ',') -cne 'stop,snapshot:high-contrast-restore.json') {
        throw 'Pair timeout attempted High Contrast rescue without a pending snapshot.'
    }
    $events.Clear(); $snapshotPresent = $true
    $arguments.HighContrast = $false; $arguments.TextScalePercent = 150; $arguments.Appearance = 'light'
    Assert-Fails { Invoke-AcceptancePollFailureRescue @arguments } 'injected observer timeout'
    if (($events -join ',') -cne 'stop,snapshot:text-scale-snapshot.json,text-rescue') {
        throw 'Pair Text150 timeout did not rescue its pending snapshot.'
    }
}

& {
    $name = 'DarkReNamerTests-' + ('a' * 32)
    $oldProgramData = $env:ProgramData
    $env:ProgramData = [IO.Path]::GetTempPath()
    try {
        # Exercise the actual guest helpers with inert task and COM adapters.
        $source = Get-DrTestCombinedPowerShellSource -Kind controller
        $ast = [Management.Automation.Language.Parser]::ParseInput($source, [ref]$null, [ref]$null)
        foreach ($helper in 'Assert-DrVmRegisteredTask','Remove-DrVmRegisteredTask') {
            $functions = @($ast.FindAll({
                param($node)
                $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                    $node.Name -ceq "global:$helper"
            }, $true))
            if ($functions.Count -ne 1) { throw "Missing task ownership helper $helper" }
            . ([scriptblock]::Create($functions[0].Extent.Text.Replace('function global:', 'function ')))
        }
        $taskFixture = [pscustomobject]@{Xml = '<task />'; security = 'protected'}
        $taskFixture | Add-Member ScriptMethod GetSecurityDescriptor {
            param($flags)
            if ($flags -ne 7) { throw 'Descriptor query weakened.' }
            $this.security
        }
        $serviceFixture = [pscustomobject]@{}
        $serviceFixture | Add-Member ScriptMethod Connect {}
        $serviceFixture | Add-Member ScriptMethod GetFolder {
            param($path)
            if ($path -cne '\') { throw 'Wrong scheduler folder.' }
            $this
        }
        $serviceFixture | Add-Member ScriptMethod GetTask {
            param($leaf)
            if ($leaf -cne $name) { throw 'Wrong task name.' }
            $taskFixture
        }
        function New-Object {
            param($ComObject, $ErrorAction)
            if ($ComObject -cne 'Schedule.Service') { throw 'Unexpected COM object.' }
            $serviceFixture
        }
        function Stop-ScheduledTask {
            param($TaskName, $TaskPath, $ErrorAction)
            if ($TaskName -cne $name -or $TaskPath -cne '\') { throw 'Unscoped task stop.' }
            $probe.stopped++
            if ($mode -ceq 'replaced-after-stop') { $taskFixture.Xml = 'replacement' }
        }
        function New-FixtureBinding {
            [pscustomobject]@{name=$name;xml='<task />';security='protected'}
        }
        # A remote script starts with Continue even when the host uses Stop.
        function Invoke-Command {
            [CmdletBinding()]
            param($Session, $ArgumentList, $ScriptBlock)
            try {
                & {
                    $ErrorActionPreference = 'Continue'
                    & $ScriptBlock @ArgumentList
                }
            } catch {
                Write-Error -ErrorRecord $_
            }
        }
        function Get-ScheduledTask {
            [CmdletBinding()]
            param($TaskName, $TaskPath)
            if ($TaskName -and $TaskPath -cne '\') { throw 'Unscoped task read.' }
            if (-not $probe.unregistered) {
                if ($mode -ceq 'task-read-denied') {
                    Write-Error 'Task state access denied.' -Category PermissionDenied
                }
                [pscustomobject]@{ State = 'Ready'; TaskName = $name }
                return
            }
            $probe.removalChecks++
            [pscustomobject]@{ State = 'Ready'; TaskName = "$name-unrelated" }
            if ($mode -ceq 'removal-read-denied') {
                Write-Error 'Task inventory access denied.' -Category PermissionDenied
            }
            if ($mode -ceq 'task-remains') {
                [pscustomobject]@{ State = 'Ready'; TaskName = $name.ToUpperInvariant() }
            }
        }
        function Get-DrVmCommandLineArguments {
            param($CommandLine)
            if ($CommandLine.EndsWith(' -unreadable')) { throw 'Observer argument parsing failed.' }
            # Only the arguments used by the inert process inventory below.
            return ,([string[]]@('pwsh', '-File', $CommandLine.Substring(11).Trim('"')))
        }
        function Get-CimInstance {
            [CmdletBinding()]
            param($ClassName, $OperationTimeoutSec)
            $probe.processReads++
            if ($mode -ceq 'empty-process-inventory') { return }
            [pscustomobject]@{ Name = 'System'; CommandLine = $null }
            if ($mode -ceq 'opaque-name') {
                [pscustomobject]@{ Name = ' '; CommandLine = $null }
            }
            if ($mode -ceq 'no-observer-candidates') { return }
            $trustedRoot = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
            $observer = Join-Path $trustedRoot 'windows-vm-acceptance.ps1'
            [pscustomobject]@{ Name = 'pwsh.exe'; CommandLine = 'pwsh -File "' + $observer + '.bak"' }
            if ($mode -ceq 'process-read-denied') {
                Write-Error 'Process inventory access denied.' -Category PermissionDenied
            }
            if ($mode -ceq 'opaque-pwsh') {
                [pscustomobject]@{ Name = 'pwsh.exe'; CommandLine = $null }
            }
            if ($mode -ceq 'opaque-cmd') {
                [pscustomobject]@{ Name = 'cmd.exe'; CommandLine = '  ' }
            }
            if ($mode -ceq 'unquoted-exits' -and $probe.processReads -eq 1) {
                [pscustomobject]@{ Name = 'pwsh.exe'; CommandLine = 'pwsh -File ' + $observer.ToUpperInvariant() }
            }
            if ($mode -ceq 'argument-error') {
                [pscustomobject]@{ Name = 'pwsh.exe'; CommandLine = 'pwsh -File ' + $observer + ' -unreadable' }
            }
            if ($mode -ceq 'observer-exits' -and $probe.processReads -eq 1) {
                [pscustomobject]@{ Name = 'pwsh.exe'; CommandLine = 'pwsh -File "' + $observer + '"' }
            }
        }
        function Start-Sleep { param($Milliseconds) }
        function Unregister-ScheduledTask {
            param($TaskName, $TaskPath, $Confirm, $ErrorAction)
            if ($TaskName -cne $name -or $TaskPath -cne '\' -or $Confirm) { throw 'Unscoped removal.' }
            $probe.unregistered = $true
        }
        $cases = @(
            @{ Mode = 'task-read-denied'; Error = 'Task state access denied.'; Reads = 0; Removed = $false },
            @{ Mode = 'process-read-denied'; Error = 'Process inventory access denied.'; Reads = 1; Removed = $false },
            @{ Mode = 'empty-process-inventory'; Error = 'empty process inventory'; Reads = 1; Removed = $false },
            @{ Mode = 'opaque-name'; Error = 'could not read a process name'; Reads = 1; Removed = $false },
            @{ Mode = 'opaque-pwsh'; Error = 'could not read an observer candidate command line'; Reads = 1; Removed = $false },
            @{ Mode = 'opaque-cmd'; Error = 'could not read an observer candidate command line'; Reads = 1; Removed = $false },
            @{ Mode = 'removal-read-denied'; Error = 'Task inventory access denied.'; Reads = 1; Removed = $true },
            @{ Mode = 'task-remains'; Error = 'could not prove the original observer task was removed'; Reads = 1; Removed = $true },
            @{ Mode = 'no-observer-candidates'; Error = $null; Reads = 1; Removed = $true },
            @{ Mode = 'unquoted-exits'; Error = $null; Reads = 2; Removed = $true },
            @{ Mode = 'argument-error'; Error = 'Observer argument parsing failed.'; Reads = 1; Removed = $false },
            @{ Mode = 'observer-exits'; Error = $null; Reads = 2; Removed = $true }
        )
        foreach ($case in $cases) {
            $mode = $case.Mode
            $probe = [pscustomobject]@{ processReads = 0; unregistered = $false; removalChecks = 0 }
            $global:DrVmTaskBinding = New-FixtureBinding
            $stop = {
                Stop-AcceptanceObserverTaskForRescue -Session @{} -TaskName $name -TimeoutSeconds 5
            }
            if ($case.Error) { Assert-Fails $stop $case.Error }
            else { & $stop }
            if ($probe.processReads -ne $case.Reads -or $probe.unregistered -ne $case.Removed -or
                $probe.removalChecks -ne [int]$case.Removed) {
                throw "Observer quiescence changed task state before proof in case $mode."
            }
        }
        foreach ($mode in 'wrong-name','incomplete','changed-xml','changed-security','missing','replaced-after-stop','verified') {
            $probe = [pscustomobject]@{ unregistered=$false;stopped=0;removalChecks=0 }
            $global:DrVmTaskBinding = New-FixtureBinding
            $taskFixture.Xml = '<task />'
            $taskFixture.security = 'protected'
            switch ($mode) {
                'wrong-name' { $global:DrVmTaskBinding.name = "$name-other" }
                'incomplete' { $global:DrVmTaskBinding.security = $null }
                'missing' { $global:DrVmTaskBinding = $null }
                'changed-xml' { $taskFixture.Xml = 'replacement' }
                'changed-security' { $taskFixture.security = 'replaced' }
            }
            if ($mode -ceq 'verified') {
                Remove-DrVmRegisteredTask -Name $name -Required
                Remove-DrVmRegisteredTask -Name $name
                if (!$probe.unregistered -or $probe.stopped -ne 1 -or $probe.removalChecks -ne 1 -or
                    $null -ne $global:DrVmTaskBinding) { throw 'Task retirement was not idempotent.' }
            } else {
                $message = if ($mode -in 'wrong-name','incomplete','missing') { 'ownership record' } else { 'definition changed' }
                Assert-Fails { Remove-DrVmRegisteredTask -Name $name -Required } $message
                if ($probe.unregistered -or $probe.stopped -ne [int]($mode -eq 'replaced-after-stop')) {
                    throw 'Task mutation crossed the ownership boundary.'
                }
            }
        }
    } finally {
        Remove-Variable -Name DrVmTaskBinding -Scope Global -ErrorAction SilentlyContinue
        $env:ProgramData = $oldProgramData
    }
}

$root = Join-Path ([IO.Path]::GetTempPath()) ('darkrenamer-observer-cleanup-' + [guid]::NewGuid().ToString('N'))
try {
    $null = New-Item -ItemType Directory -Path $root
    & {
        function Get-ScheduledTask {
            [CmdletBinding()]
            param($TaskName, $TaskPath)
            [pscustomobject]@{ State = 'Ready' }
        }
        function Get-ScheduledTaskInfo {
            [CmdletBinding()]
            param($TaskName, $TaskPath)
            $probe.reads++
            $result = if ($probe.reads -eq 1) { [uint32]7 } else { $terminalResult }
            [pscustomobject]@{ LastRunTime = [datetime]::new(101); LastTaskResult = $result }
        }
        $oldProgramData = $env:ProgramData
        $env:ProgramData = $root
        try {
            foreach ($source in @(
                @{ Leaf = 'controller-entry.psm1'; Polls = 3 },
                @{ Leaf = 'controller-rescue.ps1'; Polls = 1 }
            )) {
                $path = Join-Path (Get-ToolingTestPaths).ScriptsRoot ('modules/powershell/' + $source.Leaf)
                $tokens = $null; $errors = $null
                $ast = [Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$errors)
                $polls = @($ast.FindAll({
                    param($node)
                    $node -is [Management.Automation.Language.ScriptBlockExpressionAst] -and
                        $node.Parent -is [Management.Automation.Language.CommandAst] -and
                        $node.Parent.GetCommandName() -ceq 'Invoke-Command' -and
                        $node.Extent.Text -match '(?m)^\s+task_result\s*=' -and
                        $node.Extent.Text -match '\bGet-ScheduledTaskInfo\b'
                }, $true))
                if ($errors.Count -ne 0 -or $polls.Count -ne $source.Polls) {
                    throw "Expected $($source.Polls) task polls in $($source.Leaf)."
                }
                foreach ($poll in $polls) {
                    $arguments = @('missing-terminal-result', 'text-scale-rescue-result.json')
                    if ($source.Leaf -ceq 'controller-entry.psm1') {
                        $arguments = @($root, 'missing-terminal-result')
                        if ($poll.ScriptBlock.ParamBlock.Parameters.Count -eq 4) { $arguments += @(1024, 100) }
                    }
                    foreach ($terminalResult in @($null, [uint32]0)) {
                        $probe = [pscustomobject]@{ reads = 0 }
                        $observed = & ($poll.ScriptBlock.GetScriptBlock()) @arguments
                        if ($probe.reads -ne 2) { throw 'The second task result read was not exercised.' }
                        $resolve = {
                            Resolve-ObserverTaskPollState `
                                -ResultStatus $observed.result_status -TaskState $observed.task_state `
                                -TaskResult $observed.task_result -RegisteredLastRunTimeTicks 100 `
                                -LastRunTimeTicks $observed.last_run_time_ticks
                        }
                        if ($null -eq $terminalResult) { Assert-Fails $resolve 'invalid LastTaskResult' }
                        else {
                            $state = & $resolve
                            if (-not $state.terminal -or $state.task_result -ne 0) {
                                throw 'An observed zero did not survive terminal poll validation.'
                            }
                        }
                    }
                }
            }
        } finally {
            $env:ProgramData = $oldProgramData
        }
    }
    Invoke-DrTestPowerShellModuleScope -Kind controller -ArgumentList @($root) -Action {
        param($FixtureRoot)
        $output = Join-Path $FixtureRoot 'preserved-output'
        [void](New-Item -ItemType Directory -Path $output)
        $source = 'a' * 40
        $observer = 'b' * 64
        $terminal = [pscustomobject]@{ state = 'exited'; exit_code = 1 }
        function Write-PreservedFixture {
            param([string] $Leaf, [object] $Value)
            $path = Join-Path $output $Leaf
            [void](New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force)
            $Value | ConvertTo-Json -Depth 32 | Set-Content -LiteralPath $path -Encoding utf8NoBOM
            [pscustomobject]@{
                file = $Leaf; bytes = (Get-Item -LiteralPath $path).Length
                sha256 = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
            }
        }
        $ui = [pscustomobject]@{
            schema_version = 1; source_sha = $source; status = 'failed'
            failure_reason = 'gui_regression_observer_failed'; high_contrast = $null; text_scale = $null
        }
        $uiSummary = Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui
        $args = @{
            Role = 'ui'; Result = $ui; Inventory = @($uiSummary); OutputRoot = $output
            ObserverSha256 = $observer; AcceptanceMode = 'current-dpi'
            HighContrastRequested = $false; ProcessJobsClosed = $true
            ObserverProcess = $terminal; PollFailure = $null
        }
        if (-not (Test-DrControllerPreservedOutputCleanupAuthorization @args)) {
            throw 'A collected failed UI result with closed jobs was not cleanup eligible.'
        }
        $args.Inventory = @()
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'Missing copied output authorized cleanup.'
        }
        $args.Inventory = @($uiSummary)
        $args.ProcessJobsClosed = $false
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'Open process jobs authorized cleanup.'
        }
        $args.ProcessJobsClosed = $true
        $args.ObserverProcess = $null
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'A nonterminal observer authorized cleanup.'
        }
        $args.ObserverProcess = $terminal
        $args.ObserverProcess = [pscustomobject]@{ state = 'exited'; exit_code = $null }
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'An observer without an exact terminal exit code authorized cleanup.'
        }
        $args.ObserverProcess = $terminal
        $args.PollFailure = [Exception]::new('poll failed')
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'An uncertain task poll authorized cleanup.'
        }
        $args.PollFailure = $null
        $ui.failure_reason = 'execution_state_restore_failed'
        $args.Inventory = @(Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui)
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'Uncertain execution-state restoration authorized cleanup.'
        }
        $ui.failure_reason = 'gui_regression_observer_failed'

        $snapshot = [ordered]@{
            schema_version = 2; source_sha = $source; acceptance_script_sha256 = $observer
            restoration_required = $false; restoration_verified = $true
            original = [ordered]@{ flags = 1; scheme = 'fixture' }
            restored = [ordered]@{ flags = 1; scheme = 'fixture' }
        }
        $snapshotRow = Write-PreservedFixture -Leaf 'high-contrast-restore.json' -Value $snapshot
        $ui.high_contrast = [pscustomobject]@{
            snapshot = [pscustomobject]@{ file = $snapshotRow.file; sha256 = $snapshotRow.sha256 }
        }
        $args.HighContrastRequested = $true
        $args.Inventory = @($snapshotRow, (Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui))
        if (-not (Test-DrControllerPreservedOutputCleanupAuthorization @args)) {
            throw 'Copied failed UI evidence with verified High Contrast restoration was rejected.'
        }
        $snapshot.original.scheme = $null
        $snapshot.restored.scheme = ''
        $snapshotRow = Write-PreservedFixture -Leaf 'high-contrast-restore.json' -Value $snapshot
        $ui.high_contrast.snapshot.sha256 = $snapshotRow.sha256
        $args.Inventory = @($snapshotRow, (Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui))
        if (-not (Test-DrControllerPreservedOutputCleanupAuthorization @args)) {
            throw 'Observer-equivalent null/empty High Contrast Scheme was rejected.'
        }
        $ui.failure_reason = 'high_contrast_restore_failed'
        $rescue = [ordered]@{
            schema_version = 1; status = 'passed'; restoration_verified = $true; source_sha = $source
            acceptance_script_sha256 = $observer; snapshot_sha256 = $snapshotRow.sha256
        }
        $rescueRow = Write-PreservedFixture -Leaf 'high-contrast-rescue-result.json' -Value $rescue
        $args.Inventory = @($snapshotRow, $rescueRow,
            (Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui))
        if (-not (Test-DrControllerPreservedOutputCleanupAuthorization @args)) {
            throw 'A verified rescue did not authorize preservation of failed UI evidence.'
        }
        $rescue.restoration_verified = $false
        $args.Inventory = @($snapshotRow,
            (Write-PreservedFixture -Leaf 'high-contrast-rescue-result.json' -Value $rescue),
            $args.Inventory[-1])
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'An uncertain rescue authorized cleanup.'
        }
        $ui.failure_reason = 'gui_regression_observer_failed'
        $args.Inventory = @($snapshotRow, (Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui))
        foreach ($change in @('missing', 'pending', 'source', 'different', 'hash')) {
            $savedSource = $snapshot.source_sha
            $savedVerified = $snapshot.restoration_verified
            $savedScheme = $snapshot.restored.scheme
            switch ($change) {
                'pending' { $snapshot.restoration_verified = $false }
                'source' { $snapshot.source_sha = 'c' * 40 }
                'different' { $snapshot.restored.scheme = 'different' }
            }
            if ($change -ne 'missing' -and $change -ne 'hash') {
                [void](Write-PreservedFixture -Leaf 'high-contrast-restore.json' -Value $snapshot)
            }
            if ($change -ceq 'hash') {
                [IO.File]::AppendAllText((Join-Path $output $snapshotRow.file), 'partial')
            }
            $args.Inventory = if ($change -ceq 'missing') { @($args.Inventory[1]) } else { @($snapshotRow, $args.Inventory[1]) }
            if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
                throw "Incomplete $change restoration evidence authorized cleanup."
            }
            $snapshot.source_sha = $savedSource
            $snapshot.restoration_verified = $savedVerified
            $snapshot.restored.scheme = $savedScheme
            $snapshotRow = Write-PreservedFixture -Leaf 'high-contrast-restore.json' -Value $snapshot
            $args.Inventory = @($snapshotRow, $args.Inventory[-1])
        }
        $args.HighContrastRequested = $false
        $args.AcceptanceMode = 'text-scale'
        $scale = [ordered]@{
            schema_version = 1; source_sha = $source; acceptance_script_sha256 = $observer
            restoration_required = $true; restoration_verified = $true
            original = [ordered]@{ ui_settings_percent = 100; ui_settings_raw_factor = 1.0 }
            restored = [ordered]@{ ui_settings_percent = 100; ui_settings_raw_factor = 1.0000005 }
        }
        $scaleRow = Write-PreservedFixture -Leaf 'text-scale-snapshot.json' -Value $scale
        $ui.text_scale = [pscustomobject]@{
            snapshot = [pscustomobject]@{ file = $scaleRow.file; sha256 = $scaleRow.sha256 }
        }
        $args.Inventory = @($scaleRow, (Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui))
        if (-not (Test-DrControllerPreservedOutputCleanupAuthorization @args)) {
            throw 'Verified text-scale restoration did not authorize failed evidence cleanup.'
        }
        # A failed restore can leave the primary setting null or absent. The
        # rescue must still bind the exact restored snapshot in that case.
        foreach ($kind in 'text-scale', 'high-contrast') {
            $args.HighContrastRequested = $kind -ceq 'high-contrast'
            $args.AcceptanceMode = if ($args.HighContrastRequested) { 'appearance-pair' } else { 'text-scale' }
            $row = if ($args.HighContrastRequested) { $snapshotRow } else { $scaleRow }
            $failed = [pscustomobject]@{
                schema_version = 1; source_sha = $source; status = 'failed'
                failure_reason = 'gui_regression_observer_failed'; text_scale = $null
            }
            $args.Result = $failed
            $summary = Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $failed
            $args.Inventory = @($row, $summary)
            if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
                throw "Missing $kind rescue authorized cleanup."
            }
            $rescue.restoration_verified = $true
            foreach ($hash in @($row.sha256, ('0' * 64))) {
                $rescue.snapshot_sha256 = $hash
                $args.Inventory = @($row, $summary,
                    (Write-PreservedFixture -Leaf "$kind-rescue-result.json" -Value $rescue))
                if ((Test-DrControllerPreservedOutputCleanupAuthorization @args) -ne ($hash -ceq $row.sha256)) {
                    throw "Cleanup did not follow the bound $kind rescue when the primary snapshot was unavailable."
                }
                $bound = @{Kind=$kind; OutputRoot=$output; SourceSha=$source; ObserverSha256=$observer}
                if ((Test-DrRestorationEvidence @bound) -ne ($hash -ceq $row.sha256)) {
                    throw "SSH recovery did not require the exact $kind snapshot digest."
                }
                $bound.SourceSha = '0' * 40
                if (Test-DrRestorationEvidence @bound) { throw "SSH recovery accepted a foreign $kind source." }
            }
        }
        $args.Result = $ui
        $args.HighContrastRequested = $false
        $args.AcceptanceMode = 'text-scale'
        $scale.restored.ui_settings_raw_factor = 1.000002
        $args.Inventory = @((Write-PreservedFixture -Leaf 'text-scale-snapshot.json' -Value $scale),
            (Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui))
        $ui.text_scale.snapshot.sha256 = $args.Inventory[0].sha256
        $args.Inventory[-1] = Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'Out-of-tolerance UISettings restoration authorized cleanup.'
        }
        $scale.restored.ui_settings_raw_factor = 1.0000005
        $scaleRow = Write-PreservedFixture -Leaf 'text-scale-snapshot.json' -Value $scale
        $ui.text_scale.snapshot.sha256 = $scaleRow.sha256
        $ui.status = 'review_required'
        $args.Inventory = @($scaleRow, (Write-PreservedFixture -Leaf 'acceptance-result.json' -Value $ui))
        if (-not (Test-DrControllerPreservedOutputCleanupAuthorization @args)) {
            throw 'Review-required UI evidence lost cleanup eligibility.'
        }
        $ui.status = 'failed'
        $scale.restoration_verified = $false
        $args.Inventory = @((Write-PreservedFixture -Leaf 'text-scale-snapshot.json' -Value $scale), $args.Inventory[-1])
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'Pending text-scale restoration authorized cleanup.'
        }

        $recovery = [pscustomobject]@{
            schema_version = 1; source_sha = $source; status = 'failed'
            failure_reason = 'recovery_acceptance_error'
        }
        $recoveryRow = Write-PreservedFixture -Leaf 'recovery-fixture/summary.json' -Value $recovery
        $args.Role = 'recovery'; $args.Result = $recovery; $args.Inventory = @($recoveryRow)
        $args.AcceptanceMode = $null
        if (-not (Test-DrControllerPreservedOutputCleanupAuthorization @args)) {
            throw 'A collected failed recovery result with closed jobs was not cleanup eligible.'
        }
        [IO.File]::AppendAllText((Join-Path $output $recoveryRow.file), 'partial')
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'Partial recovery copy authorized cleanup.'
        }
        $args.Inventory = @(Write-PreservedFixture -Leaf $recoveryRow.file -Value $recovery)
        $recovery.failure_reason = 'execution_state_restore_failed'
        $args.Inventory = @(Write-PreservedFixture -Leaf $recoveryRow.file -Value $recovery)
        if (Test-DrControllerPreservedOutputCleanupAuthorization @args) {
            throw 'Recovery restoration uncertainty authorized cleanup.'
        }
    }
    Invoke-DrTestPowerShellModuleScope -Kind controller -ArgumentList @($root) -Action {
        param($FixtureRoot)
        $hashed = [Collections.Generic.List[string]]::new()
        $copied = [Collections.Generic.List[string]]::new()
        function Get-FileHash {
            param($LiteralPath, $Algorithm)
            $hashed.Add($LiteralPath)
            [pscustomobject]@{ Hash = 'a' * 64 }
        }
        function Copy-Item { param($LiteralPath); $copied.Add($LiteralPath); throw 'Unexpected copy during inventory.' }
        function Assert-RejectedInventory {
            param([scriptblock] $Action, [string] $Expected)
            $hashed.Clear(); $copied.Clear()
            try { & $Action; throw 'Invalid output inventory passed.' }
            catch {
                if ($_.Exception.Message -notlike "*$Expected*") { throw }
            }
            if ($hashed.Count -ne 0 -or $copied.Count -ne 0) {
                throw 'An invalid complete output inventory began hashing or copying.'
            }
        }
        function Write-SparseFile {
            param([string] $Path, [long] $Bytes)
            $stream = [IO.File]::Create($Path)
            try { $stream.SetLength($Bytes) } finally { $stream.Dispose() }
        }
        foreach ($kind in @('ui', 'recovery')) {
            foreach ($case in @('valid', 'per-file', 'aggregate', 'private-per-file', 'private-aggregate', 'file-count', 'reparse', 'summary-reparse', 'summary-directory', 'directory', 'directory-count')) {
                if ($kind -ceq 'ui' -and $case -in @('directory-count', 'private-per-file', 'private-aggregate')) { continue }
                $caseRoot = Join-Path $FixtureRoot ("inventory-$kind-$case")
                $trustedRoot = Join-Path $caseRoot 'trusted'
                $out = Join-Path $trustedRoot 'out'
                $private = Join-Path $out 'private'
                $evidence = Join-Path $out 'recovery-fixture'
                [void](New-Item -ItemType Directory -Path $out -Force)
                if ($kind -ceq 'recovery') {
                    [void](New-Item -ItemType Directory -Path $private,$evidence)
                }
                $filesRoot = if ($kind -ceq 'ui') { $out } else { $evidence }
                $summary = Join-Path $out $(if ($kind -ceq 'ui') { 'acceptance-result.json' } else { 'recovery-summary.json' })
                Write-SparseFile -Path $summary -Bytes 0
                Write-SparseFile -Path (Join-Path $filesRoot 'a.bin') -Bytes 0
                $read = if ($kind -ceq 'ui') {
                    { Get-DrControllerUiOutputInventory -root $caseRoot -trustedRoot $trustedRoot }
                } else {
                    { Get-DrControllerRecoveryOutputInventory -root $caseRoot -trustedRoot $trustedRoot -recoveryEvidenceRootPath $evidence }
                }
                $expected = 'unsafe file'
                switch ($case) {
                    'per-file' { Write-SparseFile -Path (Join-Path $filesRoot 'z.bin') -Bytes (128MB + 1) }
                    'aggregate' {
                        foreach ($index in 1..5) { Write-SparseFile -Path (Join-Path $filesRoot "$index.bin") -Bytes 128MB }
                        $expected = 'aggregate size bound'
                    }
                    'private-per-file' { Write-SparseFile -Path (Join-Path $private 'z.bin') -Bytes (128MB + 1) }
                    'private-aggregate' {
                        foreach ($index in 1..4) { Write-SparseFile -Path (Join-Path $filesRoot "$index.bin") -Bytes 128MB }
                        Write-SparseFile -Path (Join-Path $private 'z.bin') -Bytes 1
                        $expected = 'aggregate size bound'
                    }
                    'file-count' {
                        $limit = if ($kind -ceq 'ui') { 128 } else { 256 }
                        # Exactly the file cap before appending the protected summary.
                        foreach ($index in 1..($limit - 1)) { Write-SparseFile -Path (Join-Path $filesRoot "$index.bin") -Bytes 0 }
                        $expected = 'file count exceeds its bound'
                    }
                    'reparse' {
                        [void](New-Item -ItemType SymbolicLink -Path (Join-Path $filesRoot 'z-link.bin') -Target (Join-Path $filesRoot 'a.bin'))
                        if ($kind -ceq 'recovery') { $expected = 'reparse entry' }
                    }
                    'summary-reparse' {
                        Remove-Item -LiteralPath $summary
                        [void](New-Item -ItemType SymbolicLink -Path $summary -Target (Join-Path $filesRoot 'a.bin'))
                    }
                    'summary-directory' {
                        Remove-Item -LiteralPath $summary
                        [void](New-Item -ItemType Directory -Path $summary)
                    }
                    'directory' {
                        [void](New-Item -ItemType Directory -Path (Join-Path $filesRoot 'z-directory'))
                        if ($kind -ceq 'recovery') {
                            [void](New-Item -ItemType SymbolicLink -Path (Join-Path $private 'z-link') -Target (Join-Path $filesRoot 'z-directory'))
                            $expected = 'reparse entry'
                        }
                    }
                    'directory-count' {
                        foreach ($index in 1..33) { [void](New-Item -ItemType Directory -Path (Join-Path $filesRoot "$index-dir")) }
                        $expected = 'directory count exceeds its bound'
                    }
                }
                if ($case -ceq 'valid') {
                    # Candidate-writable output/private data must never enter the protected inventory.
                    $mutable = Join-Path $caseRoot 'out'
                    [void](New-Item -ItemType Directory -Path $mutable)
                    Write-SparseFile -Path (Join-Path $mutable 'mutable.bin') -Bytes (128MB + 1)
                    if ($kind -ceq 'recovery') {
                        Write-SparseFile -Path (Join-Path $private 'index.json') -Bytes 1
                        Write-SparseFile -Path (Join-Path $evidence 'summary.json') -Bytes 1
                    }
                    $hashed.Clear(); $copied.Clear()
                    $rows = @(& $read)
                    $expectedNames = if ($kind -ceq 'ui') { @('a.bin', 'acceptance-result.json') } `
                        else { @('recovery-fixture/a.bin', 'recovery-fixture/summary.json', 'private/index.json') }
                    if ((($rows.file | Sort-Object) -join ',') -cne (($expectedNames | Sort-Object) -join ',') -or
                        $hashed.Count -ne $expectedNames.Count -or $copied.Count -ne 0) {
                        throw "The $kind inventory lost its protected files or summary mapping."
                    }
                    foreach ($row in $rows) {
                        if ($row.sha256 -cne ('a' * 64) -or $row.guest_path -notlike "$trustedRoot*" -or
                            (($row.PSObject.Properties.Name | Sort-Object) -join ',') -cne 'bytes,file,guest_path,sha256') {
                            throw 'The bounded inventory changed its source-bound record contract.'
                        }
                    }
                }
                else { Assert-RejectedInventory -Action $read -Expected $expected }
                Remove-Item -LiteralPath $caseRoot -Recurse -Force
            }
        }
    }
    & {
        # Construct a typed, unopened session; Invoke-Command is intercepted below.
        # No connection, desktop, task, or privilege mutation is performed.
        $connection = [Management.Automation.Runspaces.SSHConnectionInfo]::new('fixture', 'unused.invalid', 'fixture')
        $runspace = [Management.Automation.Runspaces.RunspaceFactory]::CreateRunspace($connection)
        $constructor = [Management.Automation.Runspaces.PSSession].GetConstructors([Reflection.BindingFlags]'Instance,NonPublic')[0]
        $session = $constructor.Invoke(@($runspace))
        $oldProgramData = $env:ProgramData
        $env:ProgramData = Join-Path $root 'rescue-programdata'
        try {
            function Invoke-Command {
                [CmdletBinding()]
                param($Session, $ArgumentList, $ScriptBlock)
                & {
                    $ErrorActionPreference = 'Continue'
                    & $ScriptBlock @ArgumentList
                }
            }
            function Get-DrVmTrustedPowerShellPath { 'Get-FixtureRescueEngine' }
            function Get-FixtureRescueEngine {
                $global:LASTEXITCODE = 0
                '{"version":"7.4.0","edition":"Core","effective_policy":"RemoteSigned"}'
            }
            function Get-ScheduledTask {
                param($TaskName, $TaskPath, $ErrorAction)
                if (-not $probe.registered) { return $null }
                [pscustomobject]@{ State = $(if ($probe.polls -le 1) { 'Running' } else { 'Ready' }) }
            }
            function Get-ScheduledTaskInfo {
                [CmdletBinding()]
                param($TaskName, $TaskPath)
                if (-not $probe.started) { return [pscustomobject]@{ LastRunTime = [datetime]::new(10); LastTaskResult = 0 } }
                $probe.polls++
                [pscustomobject]@{
                    LastRunTime = [datetime]::new(11)
                    LastTaskResult = $(if ($probe.mode -ceq 'nonzero' -and $probe.polls -ge 3) { 7 } else { 0 })
                }
                if ($probe.mode -ceq 'terminal-read-denied' -and $probe.polls -eq 3) {
                    Write-Error 'Terminal task result access denied.' -Category PermissionDenied
                }
            }
            function Remove-DrVmRegisteredTask { param($Name) }
            function Register-DrVmTask {
                param($TaskName, $UserSid, $SessionId, $GuestRoot, $RuntimeRoot, $ObserverPath, $ObserverSha256,
                    $BundleSourcePath, $BundleRecords, $InputManifestPath, $InputManifestSha256, $Execute,
                    $Arguments, $WorkingDirectory, $TrustedResultLeaf, $ExecutionTimeLimitSeconds)
                $probe.registered = $true
                $probe.arguments = $Arguments
                $probe.result_leaf = $TrustedResultLeaf
                $probe.observer_path = $ObserverPath
                $probe.bundle_path = $BundleSourcePath
                $probe.input_sha256 = $InputManifestSha256
                $actions = [pscustomobject]@{
                    Path = $Execute
                    Arguments = ($Arguments + ' -ElevatedObserver -TrustedResultPath "' +
                        (Join-Path $out $TrustedResultLeaf) + '"')
                }
                $actions | Add-Member -MemberType ScriptMethod -Name Item -Value {
                    param($index)
                    [pscustomobject]@{Path=$this.Path;Arguments=$this.Arguments}
                }
                [pscustomobject]@{Definition=[pscustomobject]@{Actions=$actions}}
            }
            function Start-ScheduledTask {
                param($TaskName)
                $probe.started = $true
                $resultText = if ($probe.mode -ceq 'failed-result') { '{"status":"failed"}' }
                    elseif ($probe.mode -ceq 'v2-passed') {
                        '{"status":"passed","observer_lifecycle":{"pid":901}}'
                    } else { '{"status":"passed"}' }
                [IO.File]::WriteAllText((Join-Path $out $probe.result_leaf),$resultText)
            }
            function Complete-DrControllerV2TaskExecution {
                param($Session,$TaskName,$RunnerSid,$SessionId,$Engine,$CompletedTicks,$TaskResult,$Result)
                if ($Result.observer_lifecycle.pid -ne 901 -or
                    $Engine.action_arguments -notlike '*-ElevatedObserver -TrustedResultPath*' -or
                    $Engine.action_arguments -notlike '*-AcceptanceProfileId vm-automated-v2-owned-resources*') {
                    throw 'The v2 rescue did not pass registered action and exact observer evidence.'
                }
                [ordered]@{observer_lifecycle=$Result.observer_lifecycle;terminal=$true;exit_code=[long]$TaskResult}
            }
            function Start-Sleep { param($Milliseconds); $probe.sleeps++ }
            function Get-ObserverPollTick {
                if (($probe.mode -ceq 'timeout' -and $probe.polls -ge 1) -or
                    ($probe.mode -ceq 'late-terminal' -and $probe.polls -eq 3)) { return 120000L }
                return 0L
            }
            function Copy-Item {
                param($LiteralPath, $Destination, $FromSession)
                if ($probe.polls -lt 3) { throw 'Rescue evidence copy preceded terminal task confirmation.' }
                if (-not $LiteralPath.StartsWith($out + [IO.Path]::DirectorySeparatorChar, [StringComparison]::Ordinal)) {
                    throw 'Rescue evidence escaped its protected output root.'
                }
                $probe.copies++
                [IO.File]::Copy($LiteralPath, $Destination)
            }
            foreach ($kind in @('text-scale', 'high-contrast')) {
                foreach ($mode in @('passed', 'failed-result', 'nonzero', 'timeout', 'late-terminal', 'terminal-read-denied')) {
                    $probe = [pscustomobject]@{
                        registered = $false; started = $false; polls = 0; copies = 0; sleeps = 0
                        mode = $mode; arguments = ''; result_leaf = ''; observer_path = ''; bundle_path = ''; input_sha256 = ''
                    }
                    $name = "rescue-$kind-$mode"
                    $trusted = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
                    $out = Join-Path $trusted 'out'
                    [void](New-Item -ItemType Directory -Path $out -Force)
                    $observer = Join-Path $trusted 'windows-vm-acceptance.ps1'
                    [IO.File]::WriteAllText($observer, 'source-bound observer fixture')
                    $hostOut = Join-Path $root ("rescue-host-$kind-$mode")
                    [void](New-Item -ItemType Directory -Path $hostOut)
                    $snapshotLeaf = if ($kind -ceq 'text-scale') { 'text-scale-snapshot.json' } else { 'high-contrast-restore.json' }
                    [IO.File]::WriteAllText((Join-Path $out $snapshotLeaf), '{}')
                    $arguments = @{
                        Session = $session; GuestRoot = (Join-Path $root 'rescue-guest'); DesktopSid = 'fixture-sid'
                        DesktopSessionId = 7; TaskName = $name; TestTimeoutSeconds = 60; SuiteTimeoutSeconds = 120
                        ObserverSha256 = Get-LowerSha256 -Path $observer
                        BundleRecords = @([pscustomobject]@{file='fixture';sha256=('a' * 64)})
                        HostOutputRoot = $hostOut
                    }
                    $command = if ($kind -ceq 'text-scale') { 'Invoke-AcceptanceTextScaleRescue' } else { 'Invoke-AcceptanceHighContrastRescue' }
                    if ($kind -ceq 'text-scale') {
                        $arguments.InputManifestSha256 = 'c' * 64
                        $arguments.Appearance = 'system'
                    }
                    if ($mode -ceq 'passed') { & $command @arguments }
                    elseif ($mode -in 'timeout','late-terminal') {
                        $expectedPolls = if ($mode -eq 'timeout') { 1 } else { 3 }
                        Assert-Fails { & $command @arguments } 'timed out before the scheduled task reached its terminal state'
                        if ($probe.copies -ne 0 -or $probe.polls -ne $expectedPolls) { throw 'An expired rescue copied evidence or lost its timeout.' }
                        continue
                    }
                    elseif ($mode -ceq 'terminal-read-denied') {
                        Assert-Fails { & $command @arguments } 'Terminal task result access denied.'
                        if ($probe.copies -ne 0 -or $probe.polls -ne 3) { throw 'A failed terminal read did not stop collection.' }
                        continue
                    }
                    else { Assert-Fails { & $command @arguments } 'did not verify exact restoration' }
                    $switch = if ($kind -ceq 'text-scale') { '-RestoreTextScaleOnly' } else { '-RestoreHighContrastOnly' }
                    if ($probe.copies -ne 2 -or $probe.sleeps -ne 2 -or $probe.polls -ne 3 -or
                        $probe.result_leaf -cne ($kind + '-rescue-result.json') -or
                        $probe.observer_path -cne $observer -or $probe.bundle_path -cne (Join-Path $trusted 'bundle') -or
                        $probe.arguments -notlike "*$switch*" -or
                        $probe.arguments -notlike ('*-OutputRoot "' + $out + '"*')) {
                        throw 'The real rescue lost its restore-only, protected-output, terminal, or evidence collection contract.'
                    }
                    if ($kind -ceq 'text-scale' -and $probe.input_sha256 -cne ('c' * 64)) {
                        throw 'Text-scale rescue lost the input manifest source binding.'
                    }
                }
            }
            foreach ($kind in @('text-scale', 'high-contrast')) {
                $probe = [pscustomobject]@{
                    registered=$false;started=$false;polls=0;copies=0;sleeps=0
                    mode='passed';arguments='';result_leaf='';observer_path='';bundle_path='';input_sha256=''
                }
                $name = 'rescue-pair-' + $kind
                $trusted = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
                $out = Join-Path $trusted 'out'
                [void](New-Item -ItemType Directory -Path $out -Force)
                $observer = Join-Path $trusted 'windows-vm-acceptance.ps1'
                [IO.File]::WriteAllText($observer, 'source-bound pair observer fixture')
                $manifest = Join-Path $trusted 'input-manifest.json'
                [IO.File]::WriteAllText($manifest, 'source-bound pair manifest fixture')
                $manifestHash = Get-LowerSha256 -Path $manifest
                $snapshotLeaf = if ($kind -ceq 'text-scale') { 'text-scale-snapshot.json' } else { 'high-contrast-restore.json' }
                [IO.File]::WriteAllText((Join-Path $out $snapshotLeaf), '{}')
                $hostOut = Join-Path $root ('rescue-host-pair-' + $kind)
                [void](New-Item -ItemType Directory -Path $hostOut)
                $arguments = @{
                    Session=$session;GuestRoot=(Join-Path $root 'rescue-guest');DesktopSid='fixture-sid'
                    DesktopSessionId=7;TaskName=$name;TestTimeoutSeconds=60;SuiteTimeoutSeconds=120
                    ObserverSha256=(Get-LowerSha256 -Path $observer)
                    BundleRecords=@([pscustomobject]@{file='fixture';sha256=('a' * 64)})
                    InputManifestSha256=$manifestHash;Appearance=$(if ($kind -ceq 'text-scale') {'light'} else {'system'})
                    HostOutputRoot=$hostOut
                }
                if ($kind -ceq 'text-scale') {
                    $arguments.RegressionMode = 'appearance-pair'
                    Invoke-AcceptanceTextScaleRescue @arguments
                }
                else {
                    $arguments.AcceptanceMode = 'appearance-pair'
                    $arguments.InputManifestSha256 = 'c' * 64
                    Assert-Fails { Invoke-AcceptanceHighContrastRescue @arguments } 'manifest changed'
                    if ($probe.registered) { throw 'Unbound pair High Contrast rescue registered a task.' }
                    $arguments.InputManifestSha256 = $manifestHash
                    Invoke-AcceptanceHighContrastRescue @arguments
                }
                if ($probe.arguments -notlike '*-RegressionMode appearance-pair*' -or
                    $probe.arguments -notlike '*-InputManifestPath*' -or
                    $probe.input_sha256 -cne $manifestHash -or $probe.copies -ne 2) {
                    throw 'Pair rescue lost its mode, source-bound manifest, or restored-evidence collection.'
                }
            }
            $script:DrVmV2RescueAttempts = 0
            $script:DrVmV2RescueExecutions = [Collections.Generic.List[object]]::new()
            foreach ($kind in @('text-scale', 'high-contrast')) {
                $probe = [pscustomobject]@{
                    registered=$false;started=$false;polls=0;copies=0;sleeps=0
                    mode='v2-passed';arguments='';result_leaf='';observer_path='';bundle_path='';input_sha256=''
                }
                $name = "rescue-v2-$kind"
                $trusted = Join-Path (Join-Path $env:ProgramData 'DarkReNamerVmRuns') ($name + '-trusted')
                $out = Join-Path $trusted 'out'
                [void](New-Item -ItemType Directory -Path $out -Force)
                $observer = Join-Path $trusted 'windows-vm-acceptance.ps1'
                [IO.File]::WriteAllText($observer,'source-bound observer fixture')
                $snapshotLeaf = if ($kind -ceq 'text-scale') { 'text-scale-snapshot.json' } else { 'high-contrast-restore.json' }
                [IO.File]::WriteAllText((Join-Path $out $snapshotLeaf),'{}')
                $hostOut = Join-Path $root "rescue-host-v2-$kind"
                [void](New-Item -ItemType Directory -Path $hostOut)
                $arguments = @{
                    Session=$session;GuestRoot=(Join-Path $root 'rescue-guest');DesktopSid='fixture-sid'
                    DesktopSessionId=7;TaskName=$name;TestTimeoutSeconds=60;SuiteTimeoutSeconds=120
                    ObserverSha256=(Get-LowerSha256 -Path $observer)
                    BundleRecords=@([pscustomobject]@{file='fixture';sha256=('a' * 64)})
                    HostOutputRoot=$hostOut;AcceptanceProfileId='vm-automated-v2-owned-resources'
                    EngineEvidence=[pscustomobject]@{version='7.4.0';edition='Core';effective_policy='RemoteSigned'}
                }
                if ($kind -ceq 'text-scale') {
                    Invoke-AcceptanceTextScaleRescue @arguments -InputManifestSha256 ('c' * 64) -Appearance system
                }
                else { Invoke-AcceptanceHighContrastRescue @arguments }
                $receipt = $script:DrVmV2RescueExecutions[$script:DrVmV2RescueExecutions.Count - 1]
                $resultLeaf = "$kind-rescue-result.json"
                if ($receipt.kind -cne $kind -or $receipt.result_file -cne $resultLeaf -or
                    $receipt.result_sha256 -cne (Get-LowerSha256 -Path (Join-Path $hostOut $resultLeaf)) -or
                    $receipt.task_execution.observer_lifecycle.pid -ne 901) {
                    throw 'V2 rescue lost its separate task execution receipt.'
                }
            }
            if ($script:DrVmV2RescueAttempts -ne 2 -or $script:DrVmV2RescueExecutions.Count -ne 2) {
                throw 'V2 rescue attempts and receipts must cover both rescue kinds.'
            }
            if ($runspace.RunspaceStateInfo.State -ne [Management.Automation.Runspaces.RunspaceState]::BeforeOpen) {
                throw 'The rescue fixture unexpectedly opened a remote session.'
            }
        }
        finally {
            $env:ProgramData = $oldProgramData
            $runspace.Dispose()
        }
    }
    Invoke-DrTestPowerShellModuleScope -Kind controller -ArgumentList @($root) -Action {
        param($FixtureRoot)
        $tokens = $null; $errors = $null
        $ast = [Management.Automation.Language.Parser]::ParseFile(
            (Join-Path (Get-ToolingTestPaths).ScriptsRoot 'modules/powershell/controller-entry.psm1'), [ref]$tokens, [ref]$errors)
        if ($errors.Count -ne 0) { throw 'Controller cleanup source did not parse.' }
        $preservationCalls = @($ast.FindAll({ param($node)
            $node -is [Management.Automation.Language.CommandAst] -and
            $node.GetCommandName() -ceq 'Test-DrControllerPreservedOutputCleanupAuthorization'
        }, $true))
        if ($preservationCalls.Count -ne 2 -or
            @($preservationCalls | Where-Object { $_.Extent.Text -notmatch '-Role (ui|recovery)' }).Count -ne 0) {
            throw 'UI and recovery collection no longer use the preserved-output predicate.'
        }
        $authorization = @($ast.FindAll({ param($node)
            $node -is [Management.Automation.Language.AssignmentStatementAst] -and
            $node.Left.Extent.Text -ceq '$cleanupAuthorized'
        }, $true))
        if ($authorization.Count -lt 1 -or
            $authorization[0].Right.Extent.Text -notmatch '\$outputPreservedForCleanup' -or
            $authorization[0].Right.Extent.Text -match '\$acceptancePassed') {
            throw 'Guest deletion authorization is still coupled to acceptance success.'
        }
        if ($ast.Extent.Text -notmatch '\(\$observerTask -and -not \$acceptancePassed\)') {
            throw 'The final acceptance rejection was weakened.'
        }
        $assignment = @($ast.FindAll({ param($node)
            $node -is [Management.Automation.Language.AssignmentStatementAst] -and
                $node.Extent.Text -match '^\$cleanupResult\s*=\s*Invoke-Command\b'
        }, $true))
        if ($assignment.Count -ne 1) { throw 'The controller cleanup command is ambiguous.' }
        $remoteBody = $assignment[0].Find({ param($node)
            $node -is [Management.Automation.Language.ScriptBlockExpressionAst]
        }, $true).ScriptBlock.GetScriptBlock()
        $completionDefinition = ${function:Test-DrControllerCleanupObservation}.ToString()
        $startMapDefinition = ${function:Get-DrControllerV2OwnedStartMap}.ToString()
        $lifetimeDefinition = ${function:Test-DrControllerV2OwnedProcessLifetime}.ToString()
        foreach($name in @('New-DrVmSpotlightCaptureContext','Close-DrVmSpotlightCaptureContext')){
            $definition=@($ast.FindAll({param($node)$node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq ('global:'+$name)}.GetNewClosure(),$true))
            . ([scriptblock]::Create($definition[0].Extent.Text.Replace('function global:','function ')))
        }
        $oldProgramData = $env:ProgramData
        $env:ProgramData = Join-Path $FixtureRoot 'cleanup-programdata'
        try {
            function Get-ScheduledTask {
                param($ErrorAction)
                $probe.task_reads++
                if ($probe.task_reads -eq 2 -and $probe.mode -ceq 'task') {
                    [pscustomobject]@{ TaskName = $taskName; TaskPath = '\' }
                }
            }
            function Get-DrVmRunnerTasks {
                param($UserSid)
                if ($UserSid -cne 'runner-sid') { throw 'Runner task observation escaped its identity.' }
                $probe.runner_task_reads++
                if ($probe.runner_task_reads -eq 3 -and $probe.mode -ceq 'removed-baseline-task') { return }
                $hash = if ($probe.runner_task_reads -eq 3 -and $probe.mode -ceq 'changed-baseline-task') { 'b' * 64 } else { 'a' * 64 }
                [pscustomobject]@{ identity = 'baseline-task'; definition_sha256 = $hash }
            }
            function Get-DrVmRunnerProcesses {
                param($UserSid, $SessionId, $CaptureContext)
                if ($UserSid -cne 'runner-sid' -or $SessionId -ne 7) { throw 'Runner process observation escaped its identity.' }
                $probe.process_reads++
                if($probe.process_reads -eq 1 -and $probe.mode -ceq 'failed-capture'){
                    $CaptureContext.failed=$true
                    $CaptureContext.observations.Add([ordered]@{attempt=1;cim_row=$null;native_identity=$null;capture_error=[ordered]@{error_type='System.Exception';hresult=-1}})
                }
                [pscustomobject]@{
                    complete = -not ($probe.process_reads -eq 3 -and $probe.mode -ceq 'incomplete')
                    processes = @($(if ($probe.process_reads -eq 3 -and $probe.mode -ceq 'runner-process') {
                        [pscustomobject]@{ identity = 'foreign-process'; pid = 99 }
                    }))
                }
            }
            function Get-CimInstance {
                param($ClassName, $OperationTimeoutSec, $ErrorAction)
                if ($probe.deletes -eq 2 -and $probe.mode -ceq 'owned-process') {
                    [pscustomobject]@{ ExecutablePath = $guestRoot + '\fixture.exe'; ProcessId = 99; SessionId = 7 }
                }
            }
            function Remove-Item {
                param($LiteralPath, [switch] $Recurse, [switch] $Force)
                $probe.deletes++
                if (($probe.mode -ceq 'guest-root' -and $LiteralPath -ceq $guestRoot) -or
                    ($probe.mode -ceq 'trusted-root' -and $LiteralPath -ceq $trustedRoot)) { return }
                Microsoft.PowerShell.Management\Remove-Item -LiteralPath $LiteralPath -Recurse -Force
            }
            foreach ($mode in @('clean', 'task', 'guest-root', 'trusted-root', 'runner-process', 'owned-process', 'incomplete', 'removed-baseline-task', 'changed-baseline-task','failed-capture')) {
                $probe = [pscustomobject]@{ mode = $mode; task_reads = 0; runner_task_reads = 0; process_reads = 0; deletes = 0 }
                $taskName = 'DarkReNamerTests-' + [guid]::NewGuid().ToString('N')
                $base = Join-Path $env:ProgramData 'DarkReNamerVmRuns'
                $guestRoot = Join-Path $base $taskName
                $trustedRoot = Join-Path $base ($taskName + '-trusted')
                [void](New-Item -ItemType Directory -Path $guestRoot,$trustedRoot -Force)
                $global:DrVmOwnedRootRecords = [ordered]@{
                    guest = [pscustomobject]@{ path = $guestRoot }
                    trusted = [pscustomobject]@{ path = $trustedRoot }
                }
                $context = [pscustomobject]@{
                    runner_sid = 'runner-sid'; runner_session_id = 7
                    baseline_tasks = @([pscustomobject]@{ identity = 'baseline-task'; definition_sha256 = 'a' * 64 })
                    baseline_process_identities = @()
                }
                $observed = & $remoteBody $guestRoot $trustedRoot $taskName $true $true $context `
                    $completionDefinition $startMapDefinition $lifetimeDefinition
                if ($mode -ceq 'clean' -and
                    (Test-DrControllerOwnedCleanupFailureEligible -CleanupResult $observed)) {
                    throw 'A normal successful cleanup must bypass the strict-failure finalizer.'
                }
                if ($null -ne $observed.PSObject.Properties['owned_cleanup_after_strict_failure_eligible']) {
                    if ($observed.guest_cleanup -or $probe.deletes -ne 0 -or
                        $null -ne $observed.raw_cleanup.unexpected_runner_tasks_after_delete -or
                        $null -ne $observed.raw_cleanup.unexpected_runner_processes_after_delete -or
                        -not $observed.raw_cleanup.guest_root_present -or
                        -not $observed.raw_cleanup.trusted_task_root_present) {
                        throw 'Strict failure changed its raw observation or deleted owned roots.'
                    }
                    foreach ($ownedRoot in @($guestRoot,$trustedRoot)) {
                        Microsoft.PowerShell.Management\Remove-Item -LiteralPath $ownedRoot -Recurse -Force
                    }
                    continue
                }
                if($mode -ceq 'failed-capture'){
                    if($observed.guest_cleanup -or $probe.deletes -ne 0 -or
                        -not $observed.raw_cleanup.guest_root_present -or -not $observed.raw_cleanup.trusted_task_root_present -or
                        $observed.raw_cleanup.runner_process_natural_exit.status -cne 'rejected'){
                        throw 'A sticky failed capture and empty retry deleted retained roots.'
                    }
                    foreach($ownedRoot in @($guestRoot,$trustedRoot)){Microsoft.PowerShell.Management\Remove-Item -LiteralPath $ownedRoot -Recurse -Force}
                    continue
                }
                if ($observed.guest_cleanup -isnot [bool] -or $observed.guest_cleanup -ne ($mode -ceq 'clean') -or
                    $probe.deletes -ne 2 -or $probe.process_reads -ne 3 -or $probe.runner_task_reads -ne 3 -or
                    $null -eq $observed.raw_cleanup.unexpected_runner_tasks_after_delete -or
                    $null -eq $observed.raw_cleanup.unexpected_runner_processes_after_delete) {
                    throw ("The actual cleanup producer misclassified or lost final $mode observations: " + ($observed | ConvertTo-Json -Depth 5 -Compress) + "; probe=" + ($probe | ConvertTo-Json -Compress))
                }
                if ($mode -ceq 'task' -and -not $observed.raw_cleanup.scheduled_task_present) { throw 'Task residue was fabricated as absent.' }
                if ($mode -ceq 'guest-root' -and -not $observed.raw_cleanup.guest_root_present) { throw 'Guest directory residue was fabricated as absent.' }
                if ($mode -ceq 'trusted-root' -and -not $observed.raw_cleanup.trusted_task_root_present) { throw 'Trusted directory residue was fabricated as absent.' }
                if ($mode -ceq 'incomplete' -and $observed.raw_cleanup.runner_process_inventory_complete) { throw 'Incomplete process observation was fabricated as complete.' }
                foreach ($ownedRoot in @($guestRoot, $trustedRoot)) {
                    if (Test-Path -LiteralPath $ownedRoot) { Microsoft.PowerShell.Management\Remove-Item -LiteralPath $ownedRoot -Recurse -Force }
                }
            }
        }
        finally { $env:ProgramData = $oldProgramData }
    }
    $binaryPath = Join-Path $root 'fixture.exe'
    [IO.File]::WriteAllText($binaryPath, 'not an executable')
    $changedArtifact = [pscustomobject]@{ file = 'fixture.exe'; sha256 = '0' * 64 }
    foreach ($budget in @(0, 1024)) {
        $row = Invoke-RustTestBinary -Test $changedArtifact -Root $root -OutputRoot $root `
            -RuntimeRoot $root -Index $budget -TimeoutSeconds 1 -OutputBudgetBytes $budget
        $expectedReason = if ($budget -eq 0) { 'suite_output_limit_exceeded' } else { 'artifact_changed_after_preflight' }
        if ($row.status -cne 'failed' -or $row.failure_reason -cne $expectedReason -or
            -not $row.job_cleanup -or $row.stdout.bytes -ne 0 -or $row.stderr.bytes -ne 0 -or
            $row.stdout.sha256 -cne 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855' -or
            $row.stderr.sha256 -cne $row.stdout.sha256) {
            throw 'A rejected test launch lost its final output or cleanup evidence.'
        }
    }
    $gui = Invoke-GuiSmoke -Application $changedArtifact -Root $root -OutputRoot $root `
        -RuntimeRoot $root -ExpectedSession 1 -TimeoutSeconds 1
    if ($gui.status -cne 'failed' -or $gui.failure_reason -cne 'artifact_changed_after_preflight' -or
        -not $gui.job_cleanup) {
        throw 'A rejected GUI launch lost its final cleanup evidence.'
    }
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
        Assert-Fails { Initialize-GuiObserverProcessDpi } 'requires Windows'
    }
    foreach ($nativeError in @(0, 5)) {
        $row = [ordered]@{ error_detail = $null }
        try { Assert-GuiObserverProcessDpiResult -NativeError $nativeError }
        catch { Set-GuiSmokeFailureDetail -Row $row -ErrorRecord $_ }
        if ($row.error_detail.native_error -ne $nativeError -or
            $row.error_detail.message -notlike "*Win32 $nativeError*") {
            throw 'GUI observer DPI bootstrap lost its native failure code.'
        }
    }
    Assert-GuiObserverProcessDpiResult -NativeError $null
    & {
        $source = Join-Path $PSScriptRoot '../../modules/powershell/guest-scenario.ps1'
        $tokens = $null; $errors = $null
        $ast = [Management.Automation.Language.Parser]::ParseFile($source, [ref]$tokens, [ref]$errors)
        $guiDefinition = @($ast.FindAll({ param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                $node.Name -ceq 'Invoke-GuiSmoke'
        }, $true))
        if ($errors.Count -or $guiDefinition.Count -ne 1) {
            throw 'The production GUI cleanup function is missing or invalid.'
        }
        $guiBody = $guiDefinition[0].Body.Extent.Text
        $artifactCheck = $guiBody.IndexOf('artifact_changed_after_preflight', [StringComparison]::Ordinal)
        $processDpi = $guiBody.IndexOf('Initialize-GuiObserverProcessDpi', [StringComparison]::Ordinal)
        $nativeInit = $guiBody.IndexOf('Initialize-NativeCapture', [StringComparison]::Ordinal)
        $threadScope = $guiBody.IndexOf('DpiAwarenessScope]::Enter', [StringComparison]::Ordinal)
        if ($artifactCheck -lt 0 -or $processDpi -le $artifactCheck -or
            $nativeInit -le $processDpi -or $threadScope -le $nativeInit) {
            throw 'Private GUI process DPI initialization must precede native, UIA, and thread-scope initialization.'
        }
        $cleanupBlocks = @($guiDefinition[0].Body.FindAll({ param($node)
            $node -is [Management.Automation.Language.TryStatementAst] -and $null -ne $node.Finally
        }, $true))
        if ($cleanupBlocks.Count -ne 1) { throw 'The production GUI finalizer is missing or ambiguous.' }
        $cleanupText = $cleanupBlocks[0].Finally.Extent.Text
        $cleanup = [scriptblock]::Create($cleanupText.Substring(1, $cleanupText.Length - 2))

        foreach ($fault in @('capture disposal', 'fixture predicate')) {
            $dpiScope = [pscustomobject]@{ restores = 0 }
            $dpiScope | Add-Member ScriptMethod Dispose { $this.restores++ }
            $captureState = [pscustomobject]@{ graphics = $null; bitmap = $null }
            $flowFixtureRoot = $null
            if ($fault -ceq 'capture disposal') {
                $captureState.graphics = [pscustomobject]@{}
                $captureState.graphics | Add-Member ScriptMethod Dispose { throw 'capture disposal failed' }
                $expected = 'capture disposal failed'
            }
            else {
                $flowFixtureRoot = 'fixture'
                function Test-Path { throw 'fixture predicate failed' }
                $expected = 'fixture predicate failed'
            }
            $processState = [pscustomobject]@{ process = $null }
            $row = [ordered]@{ status = 'failed'; job_cleanup = $false; failure_reason = 'gui_error' }
            $RawEvidence = $false
            Assert-Fails { & $cleanup } $expected
            if ($dpiScope.restores -ne 1) {
                throw "Observer DPI was not restored before $fault failed."
            }
        }

        $dpiScope = [pscustomobject]@{}
        $dpiScope | Add-Member ScriptMethod Dispose { throw 'DPI restoration failed' }
        $captureState = [pscustomobject]@{ graphics = $null; bitmap = $null }
        $processState = [pscustomobject]@{ process = $null }
        $flowFixtureRoot = $null
        $row = [ordered]@{ status = 'passed'; job_cleanup = $false; failure_reason = $null; error_detail = $null }
        & $cleanup
        if ($row.status -cne 'failed' -or $row.failure_reason -cne 'dpi_restore_failed' -or
            $row.error_detail.message -notlike '*DPI restoration failed*') {
            throw 'A failed observer DPI restoration was not recorded as a GUI failure.'
        }

        function Stop-JobBoundProcess {
            param($State, [switch] $RequireSolePrimary)
            $State.stop_calls++
            if (-not $RequireSolePrimary) { throw 'GUI failure cleanup used generic Job termination.' }
            if ($State.reject_verified_stop) { throw 'Verified primary termination refused.' }
            $State.process.HasExited = $true
            $State.process.ExitCode = 5678
        }
        function Complete-AcceptanceOwnedProcessJob {
            param($Owned, [switch] $StopActive)
            $Owned.complete_calls++
            if ($StopActive) { throw 'GUI failure cleanup used generic active Job cleanup.' }
            $Owned.job_closed = $true
            $Owned.job_cleanup_recorded = $true
            $Owned.job_cleanup_record = [pscustomobject]@{ status = 'clean' }
            [pscustomobject]@{
                status = 'clean'; job_empty = $true; job_closed = $true
                forced_termination = $Owned.stop_calls -eq 1
            }
        }
        foreach ($mode in @('live-sole', 'exited-empty', 'live-empty', 'live-descendant',
                'exited-descendant', 'unknown-count', 'verified-stop-refused')) {
            $hasExited = $mode -in @('exited-empty', 'exited-descendant')
            $activeCount = switch ($mode) {
                'live-empty' { 0 }
                'live-descendant' { 2 }
                'exited-empty' { 0 }
                'exited-descendant' { 1 }
                'unknown-count' { $null }
                default { 1 }
            }
            $process = [pscustomobject]@{ HasExited = $hasExited; ExitCode = 0; disposed = 0 }
            $process | Add-Member ScriptMethod Refresh {}
            $process | Add-Member ScriptMethod Dispose { $this.disposed++ }
            $owned = [pscustomobject]@{
                process = $process; owner = [pscustomobject]@{ ActiveProcessCount = $activeCount }
                job_closed = $false; job_cleanup_recorded = $false; job_cleanup_record = $null
                stop_calls = 0; complete_calls = 0
                reject_verified_stop = $mode -ceq 'verified-stop-refused'
            }
            $dpiScope = $null
            $captureState = [pscustomobject]@{ graphics = $null; bitmap = $null }
            $processState = [pscustomobject]@{ process = $owned }
            $flowFixtureRoot = $null
            $RawEvidence = $mode -ceq 'live-sole'
            $row = [ordered]@{
                status = 'failed'; job_cleanup = $false
                failure_reason = 'window_not_foreground'; error_detail = $null
                process_lifecycle = [ordered]@{
                    exit_observed = $false; exit_method = $null; exit_code = $null
                }
            }
            & $cleanup
            if ($process.disposed -ne 1 -or $row.failure_reason -cne 'window_not_foreground') {
                throw "GUI $mode cleanup lost the original failure or process disposal."
            }
            if ($mode -in @('live-sole', 'exited-empty')) {
                $expectedStops = [int]($mode -ceq 'live-sole')
                if (-not $row.job_cleanup -or $owned.stop_calls -ne $expectedStops -or
                    $owned.complete_calls -ne 1 -or -not $owned.job_closed -or
                    $row.Contains('cleanup_failure_reason')) {
                    throw "GUI $mode cleanup did not use the verified live or empty exited path."
                }
                if ($mode -ceq 'live-sole' -and
                    (-not $row.process_lifecycle.exit_observed -or
                        $row.process_lifecycle.exit_method -cne 'forced-termination' -or
                        $row.process_lifecycle.exit_code -ne 5678)) {
                    throw 'Verified GUI failure cleanup lost its process exit observation.'
                }
            }
            elseif ($row.job_cleanup -or $owned.complete_calls -ne 0 -or
                $owned.job_closed -or $row.cleanup_failure_reason -cne 'process_cleanup_failed' -or
                $null -eq $row.error_detail -or
                $owned.stop_calls -ne [int]($mode -ceq 'verified-stop-refused')) {
                throw "GUI $mode cleanup did not fail closed before generic Job cleanup."
            }
        }
    }
    $details = [ordered]@{ error_detail = $null }
    foreach ($message in @('original GUI failure', 'process cleanup failed', 'fixture retained')) {
        try { throw $message }
        catch { Set-GuiSmokeFailureDetail -Row $details -ErrorRecord $_ }
    }
    if ($details.error_detail.message -cne 'original GUI failure' -or
        ($details.additional_error_details.message -join ',') -cne 'process cleanup failed,fixture retained') {
        throw 'Cleanup diagnostics must preserve the original GUI error and each later failure.'
    }
    Assert-OrdinaryDirectoryTree -Path $root
    Assert-Fails { Assert-OrdinaryDirectoryTree -Path (Join-Path $root 'absent') } 'does not exist'

    foreach ($failure in @('query', 'terminate', 'wait', 'close', 'capture', 'none')) {
        $owner = [pscustomobject]@{
            failure = $failure
            closed = 0
            captured = 0
        }
        $owner | Add-Member ScriptProperty ActiveProcessCount {
            if ($this.failure -ceq 'query') { throw 'query failed' }
            if ($this.failure -ceq 'terminate') { return 1 }
            return 0
        }
        $owner | Add-Member ScriptMethod Terminate { param($code); throw 'terminate failed' }
        $owner | Add-Member ScriptMethod WaitForEmpty {
            param($milliseconds)
            if ($this.failure -ceq 'wait') { throw 'wait failed' }
            return $true
        }
        $owner | Add-Member ScriptMethod CloseJob {
            $this.closed++
            if ($this.failure -ceq 'close') { throw 'close failed' }
            return $true
        }
        $owner | Add-Member ScriptMethod WaitForCapture {
            param($milliseconds)
            $this.captured++
            if ($this.failure -ceq 'capture') { throw 'capture failed' }
        }
        $state = [pscustomobject]@{
            owner = $owner; job_active_processes_at_close = $null; job_had_survivors = $false
            job_forced_termination = $false; job_empty = $false; job_closed = $false
            job_capture_complete = $false; job_cleanup_error = $null
        }
        if ($failure -ceq 'none') {
            if (-not (Close-JobBoundProcess -State $state)) { throw 'Ordinary job cleanup failed.' }
        }
        else {
            $expected = if ($failure -ceq 'query') { 'active-process count could not be observed' } else { "$failure failed" }
            Assert-Fails { Close-JobBoundProcess -State $state } $expected
        }
        if ($owner.closed -ne 1 -or $owner.captured -ne 1 -or
            ($failure -cin @('query', 'terminate', 'wait') -and $state.job_empty)) {
            throw 'A cleanup failure skipped remaining resources or fabricated job emptiness.'
        }
    }

    # Recovery and GUI own separate module roles with the same local function name.
    # Exercise the GUI definition through its maintained module source.
    & {
    $uiSource = Join-Path $PSScriptRoot '../../modules/powershell/ui-application.ps1'
    $uiTokens = $null; $uiErrors = $null
    $uiAst = [Management.Automation.Language.Parser]::ParseFile($uiSource, [ref]$uiTokens, [ref]$uiErrors)
    $uiDefinition = @($uiAst.FindAll({ param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Stop-AndDisposeAcceptanceOwnedProcess'
    }, $true))
    if ($uiErrors.Count -or $uiDefinition.Count -ne 1) {
        throw 'GUI Job cleanup production function is not unique.'
    }
    . ([scriptblock]::Create($uiDefinition[0].Extent.Text))

    # The GUI observer's failure cleanup must use the native, exact-primary Job
    # termination receipt. Generic Job termination cannot prove the PID or exit code.
    foreach ($mode in @('verified', 'unverified')) {
        $process = [pscustomobject]@{ Id = 4242; HasExited = $false; disposed = 0; job = $null }
        $process | Add-Member ScriptMethod Refresh {}
        $process | Add-Member ScriptMethod WaitForExit {
            param($milliseconds)
            if ($this.job.stopped) { $this.HasExited = $true }
            return $this.HasExited
        }
        $process | Add-Member ScriptMethod Dispose { $this.disposed++ }
        $owner = [pscustomobject]@{ mode = $mode; stopped = $false; verified_calls = 0; generic_calls = 0 }
        $owner | Add-Member ScriptProperty ActiveProcessCount { if ($this.stopped) { 0 } else { 1 } }
        $owner | Add-Member ScriptMethod TerminateVerifiedSingleProcess {
            param($expectedProcessId)
            $this.verified_calls++
            if ($expectedProcessId -ne 4242) { throw 'Wrong retained primary PID.' }
            if ($this.mode -ceq 'unverified') { throw 'Exact Job membership unavailable.' }
            $this.stopped = $true
            [pscustomobject]@{ ProcessId = 4242; ActiveProcesses = 1; TotalProcesses = 1; ExitCode = 5678 }
        }
        $owner | Add-Member ScriptMethod Terminate { param($exitCode) $this.generic_calls++; $this.stopped = $true }
        $owner | Add-Member ScriptMethod WaitForEmpty { param($milliseconds) return $this.stopped }
        $owner | Add-Member ScriptMethod CloseJob { return $true }
        $owner | Add-Member ScriptMethod WaitForCapture { param($milliseconds) }
        $process.job = $owner
        $state = [pscustomobject]@{
            process = $process; owner = $owner; process_start_time_utc_ticks = '123456789'
            job_closed = $false; job_empty = $false; job_capture_complete = $false
            job_cleanup_error = $null; job_had_survivors = $false
            job_forced_termination = $false; job_active_processes_at_primary_exit = $null
            job_active_processes_at_close = $null; job_active_processes_at_stop = $null
            job_active_process_ids_at_stop = @(); job_total_processes_at_stop = $null
            job_primary_process_active_at_stop = $null; job_termination_exit_code = $null
            job_cleanup_recorded = $false; job_cleanup_record = $null
        }
        if ($mode -ceq 'verified') {
            Stop-AndDisposeAcceptanceOwnedProcess -Owned $state
            $receipt = $state.job_cleanup_record
            if ($receipt.status -cne 'clean' -or -not $receipt.forced_termination -or
                $receipt.active_processes_at_stop -ne 1 -or
                @($receipt.active_process_ids_at_stop).Count -ne 1 -or
                $receipt.active_process_ids_at_stop[0] -ne 4242 -or
                $receipt.total_processes_at_stop -ne 1 -or
                $receipt.primary_process_active_at_stop -ne $true -or
                $receipt.termination_exit_code -ne 5678 -or
                $owner.verified_calls -ne 1 -or $owner.generic_calls -ne 0) {
                throw 'GUI failure cleanup lost the exact native Job termination receipt.'
            }
        }
        else {
            Assert-Fails { Stop-AndDisposeAcceptanceOwnedProcess -Owned $state } 'did not close cleanly'
            if ($owner.verified_calls -ne 1 -or $state.job_cleanup_record.status -cne 'failed' -or
                $state.job_cleanup_record.error -notlike '*Exact Job membership unavailable*' -or
                $null -ne $state.job_cleanup_record.termination_exit_code) {
                throw 'Unverified native termination was incorrectly accepted or fabricated.'
            }
        }
        if ($process.disposed -ne 1) { throw 'GUI failure cleanup did not dispose its primary process.' }
    }
    }

    $initial = foreach ($index in 1..3) {
        [pscustomobject]@{
            name = if ($index -eq 3) { 'sentinel.bin' } else { "$index.txt" }
            kind = 'file'; bytes = 1; content_sha256 = 'a' * 64
            file_identity = [pscustomobject]@{
                volume_serial = '1' * 16; file_id = $index.ToString('x32')
            }
        }
    }
    $renamed = $initial[1].PSObject.Copy()
    $renamed.name = 'new-' + $renamed.name
    $partial = @($initial[0], $renamed, $initial[2])
    $counts = Assert-AcceptancePartialState -Initial $initial -Partial $partial -Prefix 'new-' -ExpectedCount 2
    if ($counts.original -ne 1 -or $counts.renamed -ne 1) { throw 'A genuine partial state was rejected.' }
    $duplicate = $initial[0].PSObject.Copy()
    $duplicate.name = 'new-' + $duplicate.name
    Assert-Fails {
        Assert-AcceptancePartialState -Initial $initial -Partial @($initial[0], $duplicate, $initial[2]) `
            -Prefix 'new-' -ExpectedCount 2
    } 'duplicate NTFS identity'
    Assert-Fails {
        Assert-AcceptancePartialState -Initial $initial -Partial @($initial[0], $initial[2], $initial[2]) `
            -Prefix 'new-' -ExpectedCount 2
    } 'duplicate NTFS identity'
    $unknown = $initial[1].PSObject.Copy()
    $unknown.file_identity = [pscustomobject]@{ volume_serial = '1' * 16; file_id = 'f' * 32 }
    Assert-Fails {
        Assert-AcceptancePartialState -Initial $initial -Partial @($initial[0], $unknown, $initial[2]) `
            -Prefix 'new-' -ExpectedCount 2
    } 'unknown NTFS identity'

    & {
        function New-TestRecoveryApplication {
            param([int] $Sequence, [string] $Mode)
            $safe = [pscustomobject]@{ IsClosed = $false; IsInvalid = $false }
            $safe | Add-Member ScriptMethod DangerousGetHandle { [IntPtr]42 }
            $process = [pscustomobject]@{
                Id = 100 + $Sequence; SessionId = 2; StartTime = [DateTime]::UtcNow
                SafeHandle = $safe; HasExited = $Mode -in @('exited', 'recorded')
                ExitCode = if ($Mode -ceq 'exited') { 37 } else { 0 }; disposed = 0
                mode = $Mode; refresh_calls = 0
            }
            $process | Add-Member ScriptMethod Refresh {
                $this.refresh_calls++
                if ($this.mode -ceq 'race' -and $this.refresh_calls -eq 2) {
                    $this.HasExited = $true; $this.ExitCode = 37
                }
            }
            $process | Add-Member ScriptMethod WaitForExit { param($timeout); return $this.HasExited }
            $process | Add-Member ScriptMethod Dispose { $this.disposed++ }
            $binding = [pscustomobject]@{
                sequence = $Sequence; role = 'rename-worker'; pid = $process.Id; session_id = 2
                start_time_utc_ticks = $process.StartTime.ToUniversalTime().Ticks.ToString([Globalization.CultureInfo]::InvariantCulture)
                executable_path = 'fixture.exe'; executable_sha256 = 'a' * 64
            }
            [pscustomobject]@{
                owned = [pscustomobject]@{ process = $process; mode = $Mode; receipt = $null; stop_calls = 0; close_calls = 0 }
                main_handle = [IntPtr]4096; session_id = 2
                raw_process_object = $process; raw_process_handle = [IntPtr]42
                raw_process_binding = $binding; raw_process_exit_recorded = $Mode -ceq 'recorded'
            }
        }
        function Complete-AcceptanceOwnedProcessJob {
            param($Owned, [switch] $StopActive, [switch] $RequireSolePrimary)
            if ($null -ne $Owned.receipt) { return $Owned.receipt }
            $Owned.close_calls++
            if ($StopActive) {
                $Owned.stop_calls++
                if (-not $RequireSolePrimary) { throw 'Failure cleanup omitted exact primary termination.' }
                $Owned.process.HasExited = $true
                $Owned.process.ExitCode = 12345
            }
            $failed = $Owned.mode -in @('survivors', 'close-failure')
            $exact = $StopActive -and -not $failed
            $Owned.receipt = [pscustomobject]@{
                status = if ($failed) { 'failed' } else { 'clean' }
                job_empty = $true; job_closed = $Owned.mode -cne 'close-failure'
                forced_termination = [bool]$exact; active_processes_at_stop = if ($exact) { 1 } else { 0 }
                active_process_ids_at_stop = [int[]]@(if ($exact) { $Owned.process.Id })
                total_processes_at_stop = if ($exact) { 1 } else { 0 }
                primary_process_active_at_stop = [bool]$exact
                termination_exit_code = if ($exact) { 12345 } else { $null }
                had_survivors = $Owned.mode -ceq 'survivors'
            }
            $Owned.receipt
        }
        $private = Join-Path $root 'failure-processes'
        $null = New-Item -ItemType Directory -Path $private
        $sequence = 0
        foreach ($mode in @('live', 'exited', 'recorded', 'race', 'survivors', 'close-failure')) {
            $sequence++
            $application = New-TestRecoveryApplication -Sequence $sequence -Mode $mode
            $references = [Collections.Generic.List[object]]::new()
            if ($mode -in @('race', 'survivors', 'close-failure')) {
                Assert-Fails {
                    Complete-AcceptanceFailureProcessCleanup -Application $application -PrivateRoot $private -Processes $references
                } $(if ($mode -ceq 'race') { 'exited before' } else { 'Job Object' })
            }
            else {
                Complete-AcceptanceFailureProcessCleanup -Application $application -PrivateRoot $private -Processes $references
            }
            if ($application.owned.close_calls -ne 1 -or
                $application.owned.stop_calls -ne [int]($mode -notin @('exited', 'recorded', 'race'))) {
                throw 'Failure cleanup selected the wrong live/exited job dispatch.'
            }
            if ($mode -ceq 'recorded') {
                if ($references.Count -ne 0) { throw 'Failure cleanup duplicated recorded process exit.' }
                continue
            }
            $exit = Get-Content -LiteralPath (Join-Path $private ('process-{0:D2}-failure-cleanup.json' -f $sequence)) -Raw | ConvertFrom-Json
            $method = if ($mode -ceq 'live') { 'forced-termination' } else { 'observed-exit' }
            if ($references.Count -ne 1 -or $exit.lifecycle.exit_method -cne $method -or
                $exit.lifecycle.exit_code -ne $application.owned.process.ExitCode -or
                ($method -ceq 'observed-exit' -and $null -ne $exit.termination)) {
                throw 'Failure cleanup fabricated an exit method, code or termination receipt.'
            }
        }
        $application = New-TestRecoveryApplication -Sequence 20 -Mode exited
        Assert-Fails {
            Write-AcceptanceProcessExitEvidence -Application $application -PrivateRoot $private `
                -Boundary normal-exit -ExitMethod observed-exit
        } 'restricted to failure cleanup'

        $source = Get-DrTestCombinedPowerShellSource -Kind recovery
        $tokens = $null; $parseErrors = $null
        $ast = [Management.Automation.Language.Parser]::ParseInput($source, [ref]$tokens, [ref]$parseErrors)
        foreach ($name in @('Invoke-AcceptanceSession', 'Invoke-AcceptanceIntentOnlyCandidateDiscard')) {
            $function = $ast.Find({ param($node)
                $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq $name
            }, $true)
            $finally = @($function.Body.FindAll({ param($node)
                $node -is [Management.Automation.Language.TryStatementAst] -and
                    $null -ne $node.Finally -and $node.Finally.Extent.Text.Contains('Complete-AcceptanceFailureProcessCleanup')
            }, $true))[0].Finally.Extent.Text
            $cleanupBlock = [scriptblock]::Create($finally.Substring(1, $finally.Length - 2))
            $cancelApplication = New-TestRecoveryApplication -Sequence 30 -Mode survivors
            $relaunchApplication = New-TestRecoveryApplication -Sequence 31 -Mode live
            $discardApplication = $null
            $applications = @($cancelApplication, $relaunchApplication)
            $processes = [Collections.Generic.List[object]]::new()
            $PrivateRoot = $private
            $sessionError = $null; $scenarioError = $null
            Assert-Fails {
                try { throw 'original scenario failure' }
                catch { $sessionError = $_; $scenarioError = $_; throw }
                finally { . $cleanupBlock }
            } 'original scenario failure'
            if ($cancelApplication.owned.process.disposed -ne 1 -or
                $relaunchApplication.owned.process.disposed -ne 1 -or
                $relaunchApplication.owned.stop_calls -ne 1) {
                throw 'A scenario cleanup failure skipped another owned application or its disposal.'
            }
            Remove-Item -LiteralPath (Join-Path $private 'process-30-failure-cleanup.json'), (Join-Path $private 'process-31-failure-cleanup.json')
        }

        $application = New-TestRecoveryApplication -Sequence 40 -Mode live
        $pattern = [pscustomobject]@{ calls = 0 }
        $pattern | Add-Member ScriptMethod Invoke { $this.calls++ }
        $element = [pscustomobject]@{}
        $element | Add-Member ScriptProperty Current { throw 'No late UIA property lookup is allowed at the worker boundary.' }
        $binding = [pscustomobject]@{
            hwnd = [IntPtr]4097; main_handle = $application.main_handle
            pid = $application.raw_process_binding.pid; session_id = 2
            start_time_utc_ticks = $application.raw_process_binding.start_time_utc_ticks
            pattern = $pattern; element = $element
        }
        $native = [pscustomobject]@{
            live = $true; child = [IntPtr]4097; parent = [IntPtr]4096; root = [IntPtr]4096
            pid = $binding.pid; root_pid = $binding.pid; class = 'Button'; name = '취소'
            root_class = 'DarkReNamerWindow'; root_name = 'DarkReNamer'; control_id = 1009
            enabled = $true; visible = $true; main_enabled = $true; focused = $false
        }
        function Read-AcceptanceWorkerControlState { param($Binding); $native }
        function Find-UniqueAutomationElement { throw 'No late UIA discovery is allowed at the worker boundary.' }
        & {
            # Keep the real binding function; only substitute the unavailable
            # framework's opaque pattern identifier at the API boundary.
            $bindingFunction = $ast.Find({ param($node)
                $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                    $node.Name -ceq 'New-AcceptanceWorkerCancelBinding'
            }, $true)
            $bindingText = $bindingFunction.Extent.Text.Replace(
                '[Windows.Automation.InvokePattern]::Pattern', "'test-invoke-pattern'"
            )
            . ([scriptblock]::Create($bindingText))
            $factoryCalls = [Collections.Generic.List[long]]::new()
            function Get-AcceptanceWorkerCancelHandle {
                param($MainHandle)
                if ($MainHandle -ne [IntPtr]4096) { throw 'Native lookup received an unpinned main window.' }
                [IntPtr]4097
            }
            $provider = [pscustomobject]@{
                Current = [pscustomobject]@{
                    ProcessId = $binding.pid; NativeWindowHandle = 4097
                    AutomationId = '1009'; Name = '취소'
                    ControlType = [pscustomobject]@{ ProgrammaticName = 'ControlType.Button' }
                    IsEnabled = $false; IsOffscreen = $true
                }
                Pattern = $pattern; SupportsInvoke = $true
            }
            $provider | Add-Member ScriptMethod TryGetCurrentPattern {
                param($identifier, [ref]$result)
                if ($identifier -cne 'test-invoke-pattern') { throw 'Wrong pattern identifier.' }
                $result.Value = $this.Pattern
                return $this.SupportsInvoke
            }
            function Get-AcceptanceWorkerCancelAutomationElement {
                param($Handle)
                $factoryCalls.Add([long]$Handle)
                $provider
            }
            # The child is absent from the UIA tree, yet its HWND provider exists.
            function Find-UniqueAutomationElement { throw 'Hidden child is absent from the UIA tree.' }
            $native.enabled = $false; $native.visible = $false
            $hiddenBinding = New-AcceptanceWorkerCancelBinding -Application $application -SessionId 2
            if ($factoryCalls.Count -ne 1 -or $factoryCalls[0] -ne 4097 -or
                $hiddenBinding.hwnd -ne [IntPtr]4097 -or
                -not [object]::ReferenceEquals($hiddenBinding.element, $provider) -or
                -not [object]::ReferenceEquals($hiddenBinding.pattern, $pattern) -or $pattern.calls -ne 0) {
                throw 'Hidden child HWND binding did not retain its real provider element and pattern.'
            }
            foreach ($invalid in @(
                @{ name = 'pid'; value = 99 }, @{ name = 'parent'; value = [IntPtr]99 }
                @{ name = 'root'; value = [IntPtr]99 }, @{ name = 'class'; value = 'Edit' }
                @{ name = 'control_id'; value = 1010 }
            )) {
                $saved = $native.($invalid.name)
                $native.($invalid.name) = $invalid.value
                Assert-Fails { New-AcceptanceWorkerCancelBinding -Application $application -SessionId 2 } 'native child or root identity'
                $native.($invalid.name) = $saved
            }
            if ($factoryCalls.Count -ne 1) { throw 'Invalid native ownership reached FromHandle.' }
            foreach ($invalid in @(
                @{ name = 'ProcessId'; value = 99 }, @{ name = 'NativeWindowHandle'; value = 99 }
                @{ name = 'AutomationId'; value = '1010' }, @{ name = 'Name'; value = 'wrong' }
                @{ name = 'ControlType'; value = [pscustomobject]@{ ProgrammaticName = 'ControlType.Edit' } }
            )) {
                $saved = $provider.Current.($invalid.name)
                $provider.Current.($invalid.name) = $invalid.value
                Assert-Fails { New-AcceptanceWorkerCancelBinding -Application $application -SessionId 2 } 'unexpected UIA identity'
                $provider.Current.($invalid.name) = $saved
            }
            $provider.SupportsInvoke = $false
            Assert-Fails { New-AcceptanceWorkerCancelBinding -Application $application -SessionId 2 } 'no UIA InvokePattern'
            $provider.SupportsInvoke = $true
            $provider.Pattern = $null
            Assert-Fails { New-AcceptanceWorkerCancelBinding -Application $application -SessionId 2 } 'no UIA InvokePattern'
            $provider.Pattern = $pattern
            $native.enabled = $true; $native.visible = $true
        }

        $fixture = Join-Path $root 'worker-boundary'
        $localData = Join-Path $root 'worker-local'
        $journal = Join-Path $localData 'DarkReNamer/journal'
        $null = New-Item -ItemType Directory -Path $fixture, $journal -Force
        $first = Join-Path $fixture 'new-item-00000.txt'
        $last = Join-Path $fixture 'item-00127.txt'
        $active = Join-Path $journal 'active.drj'
        foreach ($path in @($first, $last, $active)) { [IO.File]::WriteAllText($path, 'fixture') }
        function Get-FullFileIdentity { param($Path); [pscustomobject]@{ volume_serial = '1' * 16; file_id = '2' * 32 } }
        $initialFirst = [pscustomobject]@{
            name = 'item-00000.txt'; file_identity = Get-FullFileIdentity -Path $first; content_sha256 = Get-LowerSha256 -Path $first
        }
        $initialLast = [pscustomobject]@{
            name = 'item-00127.txt'; file_identity = Get-FullFileIdentity -Path $last; content_sha256 = Get-LowerSha256 -Path $last
        }
        $boundary = Get-AcceptanceActiveWorkerBoundary -Application $application -Cancel $binding `
            -FixtureRoot $fixture -Prefix 'new-' -LocalAppData $localData -InitialFirst $initialFirst `
            -InitialLast $initialLast -ExpectedCount 128 -SessionId 2
        $interruption = Invoke-AcceptanceWorkerInterruption -Application $application -Binding $binding -Boundary $boundary `
            -FixtureRoot $fixture -LocalAppData $localData -Mode WorkerCancellation
        if ($pattern.calls -ne 1 -or $interruption.target.control_id -ne 1009) {
            throw 'The live partial worker did not use its retained real invocation path.'
        }
        foreach ($invalid in @(
            @{ name = 'live'; value = $false }, @{ name = 'child'; value = [IntPtr]99 }
            @{ name = 'parent'; value = [IntPtr]99 }, @{ name = 'root'; value = [IntPtr]99 }
            @{ name = 'pid'; value = 99 }, @{ name = 'root_pid'; value = 99 }
            @{ name = 'class'; value = 'Edit' }, @{ name = 'name'; value = 'wrong' }
            @{ name = 'root_class'; value = 'OtherWindow' }, @{ name = 'root_name'; value = 'wrong' }
            @{ name = 'control_id'; value = 1010 }, @{ name = 'main_enabled'; value = $false }
            @{ name = 'enabled'; value = $false }, @{ name = 'visible'; value = $false }
        )) {
            $saved = $native.($invalid.name)
            $native.($invalid.name) = $invalid.value
            Assert-Fails {
                Invoke-AcceptanceWorkerInterruption -Application $application -Binding $binding -Boundary $boundary `
                    -FixtureRoot $fixture -LocalAppData $localData -Mode WorkerCancellation
            } 'cancellation'
            $native.($invalid.name) = $saved
        }
        foreach ($path in @($first, $last, $active)) {
            Remove-Item -LiteralPath $path
            Assert-Fails {
                Invoke-AcceptanceWorkerInterruption -Application $application -Binding $binding -Boundary $boundary `
                    -FixtureRoot $fixture -LocalAppData $localData -Mode WorkerCancellation
            } 'witnesses or active journal'
            [IO.File]::WriteAllText($path, 'fixture')
        }
        $candidate = Join-Path $journal 'candidate.drj'
        [IO.File]::WriteAllText($candidate, 'fixture')
        Assert-Fails {
            Invoke-AcceptanceWorkerInterruption -Application $application -Binding $binding -Boundary $boundary `
                -FixtureRoot $fixture -LocalAppData $localData -Mode WorkerCancellation
        } 'witnesses or active journal'
        Remove-Item -LiteralPath $candidate
        foreach ($field in @('pid', 'session_id', 'start_time_utc_ticks', 'main_handle')) {
            $saved = $binding.$field
            $binding.$field = if ($field -ceq 'start_time_utc_ticks') { '0' } else { 99 }
            Assert-Fails { Get-AcceptanceWorkerCancelTarget -Application $application -Binding $binding -RequireActive } 'binding changed'
            $binding.$field = $saved
        }
        if ($pattern.calls -ne 1) { throw 'A stale native binding or lost witness still invoked cancellation.' }
        $closeCalls = [Collections.Generic.List[long]]::new()
        function Request-AcceptanceWorkerWindowClose { param($Handle); $closeCalls.Add([long]$Handle) }
        [void](Invoke-AcceptanceWorkerInterruption -Application $application -Binding $binding -Boundary $boundary `
            -FixtureRoot $fixture -LocalAppData $localData -Mode WorkerClose)
        if ($closeCalls.Count -ne 1 -or $closeCalls[0] -ne 4096 -or $pattern.calls -ne 1) {
            throw 'Worker close did not dispatch ordinary close to the exact retained native main window.'
        }
    }

    $controllerPath = Join-Path (Get-ToolingTestPaths).ScriptsRoot 'modules/powershell/controller-entry.psm1'
    $tokens = $null
    $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseFile($controllerPath, [ref]$tokens, [ref]$errors)
    if ($errors.Count -gt 0) { throw $errors[0] }
    foreach ($name in @('Get-DrControllerRecoveryProcessIdentities',
            'Test-DrControllerProcessJobCleanupLedger')) {
        $function = $ast.Find({ param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                $node.Name -ceq $name
        }, $false)
        if ($null -eq $function) { throw "Missing controller cleanup function: $name" }
        . ([scriptblock]::Create($function.Extent.Text))
    }
    $private = Join-Path $root 'private'
    $null = New-Item -ItemType Directory -Path $private
    $references = @()
    $files = foreach ($processId in @(101, 102)) {
        $leaf = 'process-{0:D2}-started.json' -f ($processId - 100)
        $path = Join-Path $private $leaf
        [IO.File]::WriteAllText($path, (@{
            boundary = 'started'
            binding = @{ pid = $processId; start_time_utc_ticks = [string]$processId }
        } | ConvertTo-Json))
        $reference = [pscustomobject]@{
            boundary = 'started'; sha256 = Get-LowerSha256 -Path $path
            bytes = (Get-Item -LiteralPath $path).Length
        }
        $references += $reference, [pscustomobject]@{ boundary = 'exited' }
        @{ file = $leaf; sha256 = $reference.sha256; bytes = $reference.bytes }
    }
    $indexPath = Join-Path $private 'private-index.json'
    [IO.File]::WriteAllText($indexPath, (@{
        classification = 'private-path-bearing-raw-recovery-evidence'; files = @($files)
    } | ConvertTo-Json -Depth 6))
    $result = [pscustomobject]@{
        status = 'passed'
        selected_mode = 'ProcessCrash'
        process_crash = [pscustomobject]@{ status = 'passed'; processes = $references[0..1] }
        intent_only_candidate_discard = [pscustomobject]@{ status = 'not-run'; reason = 'switch-not-selected' }
        private_evidence = [pscustomobject]@{
            sha256 = Get-LowerSha256 -Path $indexPath; bytes = (Get-Item -LiteralPath $indexPath).Length
        }
    }
    $identities = Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root
    if ($identities.Count -ne 1 -or -not $identities.Contains('101|101')) {
        throw 'Default ProcessCrash lost its required process binding.'
    }
    $result.intent_only_candidate_discard = [pscustomobject]@{ status = 'passed'; processes = $references[2..3] }
    $identities = Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root
    if ($identities.Count -ne 2 -or -not $identities.Contains('102|102')) {
        throw 'Selected intent evidence lost its additional process binding.'
    }
    $result.intent_only_candidate_discard = [pscustomobject]@{ status = 'not-run'; reason = 'interrupted' }
    Assert-Fails { Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root } 'invalid status'
    $result.intent_only_candidate_discard = [pscustomobject]@{ status = 'not-run'; reason = 'switch-not-selected' }
    $savedDigest = $result.private_evidence.sha256
    $result.private_evidence.sha256 = 'a' * 64
    Assert-Fails { Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root } 'does not match'
    $result.private_evidence.sha256 = $savedDigest

    $result.status = 'failed'
    $result | Add-Member -NotePropertyName failure_reason -NotePropertyValue 'recovery_acceptance_error'
    $result.process_crash = [pscustomobject]@{ status = 'failed'; reason = 'recovery_acceptance_error' }
    $result | Add-Member -NotePropertyName process_job_cleanup -NotePropertyValue @(
        foreach ($processId in @(101, 102)) {
            [pscustomobject]@{
                pid = $processId; process_start_time_utc_ticks = [string]$processId
                status = 'clean'; job_empty = $true; job_closed = $true
                capture_complete = $true; had_survivors = $false; forced_termination = $false
                error = $null; active_processes_at_close = 0
                active_process_ids_at_stop = @(); active_processes_at_primary_exit = $null
                active_processes_at_stop = $null; total_processes_at_stop = $null
                primary_process_active_at_stop = $null; termination_exit_code = $null
            }
        }
    )
    $identities = Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root
    if ($identities.Count -ne 2 -or -not $identities.Contains('101|101') -or
        -not $identities.Contains('102|102') -or
        -not (Test-DrControllerProcessJobCleanupLedger -Result $result -RecoveryEvidenceRoot $root)) {
        throw 'Failed recovery lost its protected start receipts or clean Job proof.'
    }
    foreach ($mode in @('WorkerCancellation', 'WorkerClose')) {
        $result.selected_mode = $mode
        $field = if ($mode -ceq 'WorkerCancellation') { 'worker_cancellation' } else { 'worker_close' }
        $result | Add-Member -NotePropertyName $field -NotePropertyValue ([pscustomobject]@{
            status = 'failed'; reason = 'recovery_acceptance_error'
        })
        $identities = Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root
        if ($identities.Count -ne 2 -or
            -not (Test-DrControllerProcessJobCleanupLedger -Result $result -RecoveryEvidenceRoot $root)) {
            throw "Failed $mode lost its protected process and Job identities."
        }
    }
    $result.selected_mode = 'ProcessCrash'
    $result.process_job_cleanup[0].pid = 999
    if (Test-DrControllerProcessJobCleanupLedger -Result $result -RecoveryEvidenceRoot $root) {
        throw 'A failed recovery Job identity without a protected start receipt was accepted.'
    }
    $result.process_job_cleanup[0].pid = 101
    $result.process_crash = [pscustomobject]@{
        status = 'failed'; reason = 'recovery_acceptance_error'; processes = $references[0..1]
    }
    Assert-Fails { Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root } 'invalid status'
    $result.process_crash = [pscustomobject]@{ status = 'failed'; reason = 'wrong-reason' }
    Assert-Fails { Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root } 'invalid status'
    $result.process_crash = [pscustomobject]@{ status = 'failed'; reason = 'recovery_acceptance_error' }
    $result.private_evidence.sha256 = 'a' * 64
    Assert-Fails { Get-DrControllerRecoveryProcessIdentities -Result $result -EvidenceRoot $root } 'does not match'

    & {
        $script:resourceCalls = [Collections.Generic.List[string]]::new()
        function Remove-PSSession {
            [CmdletBinding()]param([object] $Session)
            $script:resourceCalls.Add('session')
            throw 'session failure'
        }
        $password = [pscustomobject]@{}
        $password | Add-Member ScriptMethod Dispose { $script:resourceCalls.Add('password'); throw 'password failure' }
        $mutex = [pscustomobject]@{}
        $mutex | Add-Member ScriptMethod ReleaseMutex { $script:resourceCalls.Add('release'); throw 'release failure' }
        $mutex | Add-Member ScriptMethod Dispose { $script:resourceCalls.Add('mutex'); throw 'mutex failure' }
        $failures = @(Close-DrControllerResources -Session 1 `
            -Credential ([pscustomobject]@{ Password = $password }) -Mutex $mutex -MutexHeld $true)
        if (($script:resourceCalls -join ',') -cne 'session,password,release,mutex' -or $failures.Count -ne 4) {
            throw 'Controller teardown must attempt every independent resource and retain every failure.'
        }
    }
}
finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
if ($IsWindows) {
    & {
        $source=Join-Path $PSScriptRoot '../../modules/powershell/controller-entry.psm1'
        $tokens=$null;$errors=$null
        $ast=[Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
        $definitions=@($ast.FindAll({param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'global:Get-DrVmRunnerTasks'
        },$true))
        if($errors.Count -or $definitions.Count -ne 1){throw 'Runner task inventory function is not unique.'}
        . ([scriptblock]::Create($definitions[0].Extent.Text.Replace(
            'function global:Get-DrVmRunnerTasks','function Get-DrVmRunnerTasks')))
        $targetSid='S-1-5-21-111-222-333-444'
        $taskInventoryFixtures=@(
            [pscustomobject]@{TaskPath='\';TaskName='system';Principal=[pscustomobject]@{UserId='S-1-5-18';GroupId=''}},
            [pscustomobject]@{TaskPath='\';TaskName='runner';Principal=[pscustomobject]@{UserId=$targetSid;GroupId=''}},
            [pscustomobject]@{TaskPath='\';TaskName='other';Principal=[pscustomobject]@{UserId='S-1-5-21-111-222-333-555';GroupId=''}},
            [pscustomobject]@{TaskPath='\';TaskName='group';Principal=[pscustomobject]@{UserId='';GroupId='S-1-5-32-545'}}
        )
        function Get-ScheduledTask {
            [CmdletBinding()]param()
            $taskInventoryFixtures
        }
        function Export-ScheduledTask {
            [CmdletBinding()]param([string]$TaskName,[string]$TaskPath)
            '<Task>'+ $TaskName +'</Task>'
        }
        $rows=@(Get-DrVmRunnerTasks -UserSid $targetSid | Sort-Object task_name)
        if($rows.Count -ne 2 -or $rows[0].task_name -cne 'group' -or $rows[1].task_name -cne 'runner') {
            throw 'Task inventory lost the requested runner SID or included an unrelated principal.'
        }
        foreach($row in $rows) {
            $xml='<Task>'+ $row.task_name +'</Task>'
            $expected=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
                [Text.Encoding]::UTF8.GetBytes($xml))).ToLowerInvariant()
            if($row.identity -cne ('\'+$row.task_name) -or $row.task_path -cne '\' -or
                $row.definition_sha256 -cne $expected) {
                throw 'Runner task inventory changed its definition binding.'
            }
        }
        $taskInventoryFixtures=@([pscustomobject]@{
            TaskPath='\';TaskName='unknown';Principal=[pscustomobject]@{UserId='';GroupId=''}})
        Assert-Fails { Get-DrVmRunnerTasks -UserSid $targetSid } 'principal is unavailable'
        Assert-Fails { Get-DrVmRunnerTasks -UserSid 'invalid' } 'principal SID is invalid'
    }
}
Write-Host 'Observer cleanup contracts passed.'
