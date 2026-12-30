[CmdletBinding()]
param()

. (Join-Path $PSScriptRoot '../support/paths.ps1')
$toolingTestPaths = Get-ToolingTestPaths
$toolingScriptsRoot = $toolingTestPaths.ScriptsRoot

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $toolingScriptsRoot 'tests/support/windows-vm-module-loader.ps1')
. (Join-Path $toolingScriptsRoot 'tests/support/protected-result-fixture-cleanup.ps1')
foreach ($definition in @(Get-DrTestDefinitionScriptBlocks -Kind guest)) { . $definition }
foreach ($definition in @(Get-DrTestDefinitionScriptBlocks -Kind controller)) { . $definition }

function Invoke-TestGuest {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string] $EntryPointPath,
        [Parameter(Mandatory)][string] $BundleRoot,
        [Parameter(Mandatory)][int] $ExpectedSessionId,
        [int] $TestTimeoutSeconds = 300,
        [switch] $ValidateOnly
    )
    $parameters = @{} + $PSBoundParameters
    [void]$parameters.Remove('EntryPointPath')
    & $EntryPointPath @parameters
}

function Assert-Fails {
    param(
        [Parameter(Mandatory)][scriptblock] $Action,
        [Parameter(Mandatory)][string] $Expected
    )

    try {
        & $Action
    }
    catch {
        if ($_.Exception.Message.IndexOf($Expected, [StringComparison]::Ordinal) -lt 0) {
            throw "Expected failure containing '$Expected', got '$($_.Exception.Message)'."
        }
        return
    }
    throw "Expected failure containing '$Expected'."
}

function Assert-Win32Failure {
    param(
        [Parameter(Mandatory)][scriptblock] $Action,
        [Parameter(Mandatory)][int] $NativeErrorCode,
        [Parameter(Mandatory)][string] $Label,
        [string[]] $MessageFragments = @()
    )

    try {
        & $Action
    }
    catch {
        $exception = $_.Exception
        while ($null -ne $exception -and
            $exception -isnot [ComponentModel.Win32Exception]) {
            $exception = $exception.InnerException
        }
        if ($null -eq $exception -or $exception.NativeErrorCode -ne $NativeErrorCode) {
            throw "$Label returned an unexpected exception: $($_.Exception.Message)"
        }
        foreach ($fragment in $MessageFragments) {
            if ($exception.Message.IndexOf($fragment, [StringComparison]::Ordinal) -lt 0) {
                throw "$Label is missing diagnostic '$fragment': $($exception.Message)"
            }
        }
        return
    }
    throw "$Label did not fail."
}

function Get-Sha256([string] $Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Write-Utf8Json {
    param([string] $Path, [object] $Value)

    $json = $Value | ConvertTo-Json -Depth 8
    [IO.File]::WriteAllText($Path, $json, [Text.UTF8Encoding]::new($false))
}

function New-Fixture {
    param([Parameter(Mandatory)][string] $Name)

    $root = Join-Path $script:temporaryRoot $Name
    [void](New-Item -ItemType Directory -Path $root)
    $runnerPath = Join-Path $root 'windows-vm-guest.ps1'
    Copy-Item -LiteralPath $script:runner -Destination $runnerPath
    [void](New-DrTestFrozenToolingBundle `
        -TaskRoot $root -Kind guest -EntrypointPaths @($runnerPath))
    [IO.File]::WriteAllText((Join-Path $root 'DarkReNamer.exe'), 'application fixture')
    [IO.File]::WriteAllText((Join-Path $root 'core-tests.exe'), 'test fixture')
    $manifest = [ordered]@{
        schema_version = 1
        source_sha = '0123456789abcdef0123456789abcdef01234567'
        source_state = 'clean'
        target = 'x86_64-pc-windows-msvc'
        cargo_lock_sha256 = '1' * 64
        test_binaries = @(
            [ordered]@{
                name = 'core-tests'
                file = 'core-tests.exe'
                sha256 = Get-Sha256 (Join-Path $root 'core-tests.exe')
            }
        )
        application = [ordered]@{
            file = 'DarkReNamer.exe'
            sha256 = Get-Sha256 (Join-Path $root 'DarkReNamer.exe')
        }
        runner = [ordered]@{
            file = 'windows-vm-guest.ps1'
            sha256 = Get-Sha256 $runnerPath
        }
    }
    Write-Utf8Json -Path (Join-Path $root 'bundle.json') -Value $manifest
    [pscustomobject]@{ root = $root; manifest = $manifest; runner = $runnerPath }
}

function New-CandidateFixture {
    param([Parameter(Mandatory)][string] $Name)

    $fixture = New-Fixture -Name $Name
    Remove-Item -LiteralPath (Join-Path $fixture.root 'core-tests.exe')
    foreach ($row in @(
        @{ name = 'test-windows-vm.py'; content = 'launcher fixture' }
        @{ name = 'run-windows-vm-tests.ps1'; content = 'controller fixture' }
        @{ name = 'windows-vm-acceptance.ps1'; content = 'ui observer fixture' }
        @{ name = 'windows-vm-recovery-acceptance.ps1'; content = 'recovery observer fixture' }
        @{ name = 'validate-release-handoff.ps1'; content = 'handoff validator fixture' }
        @{ name = 'validate-release-candidate-metadata.ps1'; content = 'metadata validator fixture' }
        @{ name = 'measure-windows-binary.ps1'; content = 'binary measurement fixture' }
        @{ name = 'release-handoff.json'; content = '{"source_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","workflow_run":"10","executable":{"filename":"DarkReNamer.exe","sha256":"APP_HASH"}}' }
        @{ name = 'candidate-run.json'; content = '{"id":10,"run_attempt":1,"head_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}' }
        @{ name = 'candidate-artifact.json'; content = '{"id":20,"name":"DarkReNamer-dry-run-10-1-windows","workflow_run":{"id":10,"head_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}' }
    )) {
        [IO.File]::WriteAllText((Join-Path $fixture.root $row.name), $row.content)
    }
    $applicationHash = Get-Sha256 (Join-Path $fixture.root 'DarkReNamer.exe')
    $handoffPath = Join-Path $fixture.root 'release-handoff.json'
    [IO.File]::WriteAllText(
        $handoffPath,
        ([IO.File]::ReadAllText($handoffPath).Replace('APP_HASH', $applicationHash))
    )
    $artifact = {
        param([string] $Leaf)
        [ordered]@{ file = $Leaf; sha256 = Get-Sha256 (Join-Path $fixture.root $Leaf) }
    }
    $fixture.manifest = [ordered]@{
        schema_version = 2
        lane = 'candidate-gui-only'
        target = 'x86_64-pc-windows-msvc'
        product = [ordered]@{
            source_sha = 'a' * 40
            source_state = 'clean'
            candidate = [ordered]@{
                workflow_run = '10'
                run_attempt = '1'
                artifact_id = '20'
                artifact_name = 'DarkReNamer-dry-run-10-1-windows'
                origin_authentication = 'pending-hosted'
            }
            application = & $artifact 'DarkReNamer.exe'
            provenance = [ordered]@{
                release_handoff = & $artifact 'release-handoff.json'
                run_metadata = & $artifact 'candidate-run.json'
                artifact_metadata = & $artifact 'candidate-artifact.json'
            }
        }
        harness = [ordered]@{
            source_sha = 'b' * 40
            source_state = 'clean'
            launcher = & $artifact 'test-windows-vm.py'
            controller = & $artifact 'run-windows-vm-tests.ps1'
            runner = & $artifact 'windows-vm-guest.ps1'
            observers = [ordered]@{
                ui = & $artifact 'windows-vm-acceptance.ps1'
                recovery = & $artifact 'windows-vm-recovery-acceptance.ps1'
            }
            validators = [ordered]@{
                release_handoff = & $artifact 'validate-release-handoff.ps1'
                candidate_metadata = & $artifact 'validate-release-candidate-metadata.ps1'
                binary_measurement = & $artifact 'measure-windows-binary.ps1'
            }
        }
        test_binaries = @()
    }
    Save-Manifest $fixture
    $fixture
}

function Save-Manifest([object] $Fixture) {
    Write-Utf8Json -Path (Join-Path $Fixture.root 'bundle.json') -Value $Fixture.manifest
}

$runner = Join-Path $toolingScriptsRoot 'windows-vm-guest.ps1'
$temporaryRoot = Join-Path ([IO.Path]::GetTempPath()) ('darkrenamer-vm-guest-' + [Guid]::NewGuid().ToString('N'))
$script:protectedResultFixturePaths = [Collections.Generic.List[string]]::new()
$testFailure = $null
[void](New-Item -ItemType Directory -Path $temporaryRoot)
try {
    if ($IsWindows) {
        Initialize-NativeCapture
        $lockedJournal = Join-Path $temporaryRoot 'held-active.drj'
        [IO.File]::WriteAllBytes($lockedJournal, [Text.Encoding]::ASCII.GetBytes('held-journal-fixture'))
        $fullBefore = Get-ProductionJournalCheckpoint -Path $lockedJournal -MinimumBytes 1
        $held = [IO.FileStream]::new($lockedJournal, [IO.FileMode]::Open,
            [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
        try {
            $live = Get-ProductionJournalCheckpoint -Path $lockedJournal -MinimumBytes 1 -LiveJournal
            Assert-ProductionLiveJournalCheckpoint -Expected $fullBefore -Actual $live
            if ($live.Contains('sha256') -or $live.native_error -ne 32) {
                throw 'Live held journal incorrectly reported readable content.'
            }
        }
        finally { $held.Dispose() }
        $fullAfter = Get-ProductionJournalCheckpoint -Path $lockedJournal -MinimumBytes 1
        if (($fullBefore | ConvertTo-Json -Compress) -cne
            ($fullAfter | ConvertTo-Json -Compress)) {
            throw 'Held journal full checkpoint changed after releasing its content lock.'
        }
        Assert-Fails {
            Get-ProductionJournalCheckpoint -Path $lockedJournal -MinimumBytes 1 -LiveJournal
        } 'unexpectedly allowed a content read handle'
    }
    $languageRoot = Join-Path $temporaryRoot 'language-record'
    $languageDirectory = Join-Path $languageRoot 'DarkReNamer'
    [void](New-Item -ItemType Directory -Path $languageDirectory -Force)
    $languagePath = Join-Path $languageDirectory 'ui-language-v1'
    $record = [Convert]::FromHexString('44524c414e470000010000000200000030e5e75c')
    [IO.File]::WriteAllBytes($languagePath, $record)
    $decoded = Read-ProductionLanguagePreference -LocalAppData $languageRoot
    if ($decoded.value -ne 2 -or $decoded.sha256 -cne (Get-Sha256 $languagePath)) {
        throw 'Language preference fixture did not decode the fixed English record.'
    }
    $record[12] = 3
    [IO.File]::WriteAllBytes($languagePath, $record)
    Assert-Fails { Read-ProductionLanguagePreference -LocalAppData $languageRoot } 'checksum'
    $record[12] = 2
    $record[0] = 0
    [IO.File]::WriteAllBytes($languagePath, $record)
    Assert-Fails { Read-ProductionLanguagePreference -LocalAppData $languageRoot } 'header'
    [IO.File]::WriteAllBytes($languagePath, ([byte[]]$record + [byte]0))
    Assert-Fails { Read-ProductionLanguagePreference -LocalAppData $languageRoot } '20-byte record'
    $menuStage = [ordered]@{
        phase = 'pre-enter'; pid = 10; session_id = 2; hwnd = [long]100
        thread_id = [long]20; language_handle = [long]200; menu_owner = [long]100
        gui_flags = [long]0x14; view_language_state = [long]0
        top_states = @(0, 0, 0x80, 0, 0, 0)
        view_states = @(0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
        popup_count = 2
        popups = @(
            [ordered]@{ hwnd = [long]301; owner = [long]100; process_id = 10
                class = '#32768'; visible = $true
                bounds = [ordered]@{ left = 10; top = 10; right = 200; bottom = 200 } },
            [ordered]@{ hwnd = [long]302; owner = [long]100; process_id = 10
                class = '#32768'; visible = $true
                bounds = [ordered]@{ left = 200; top = 10; right = 400; bottom = 200 } }
        )
        commands = @(0x9020, 0x9021, 0x9022, 0x9023)
        states = @(0, 0, 0x80, 0); highlighted_indices = @(2)
    }
    if (-not (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 2)) {
        throw 'Bound native language target stage was rejected.'
    }
    $menuStage.phase = 'language-open'
    $menuStage.view_language_state = [long]0x80
    $menuStage.view_states[9] = 0x80
    $menuStage.states = @(0, 0, 0, 0)
    $menuStage.highlighted_indices = @()
    if (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 0 -RequireViewLanguageHighlight) {
        throw 'Transient unhighlighted System item was accepted as ready for Down.'
    }
    $menuStage.states[0] = 0x80
    $menuStage.highlighted_indices = @(0)
    if (-not (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 0 -RequireViewLanguageHighlight)) {
        throw 'Selected System item was not accepted as ready for Down.'
    }
    $menuStage.phase = 'down-1'
    $menuStage.states[0] = 0
    $menuStage.states[1] = 0x80
    $menuStage.highlighted_indices = @(1)
    if (-not (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 1)) {
        throw 'First Down did not accept the selected Korean item.'
    }
    $menuStage.phase = 'pre-enter'
    $menuStage.view_language_state = [long]0
    $menuStage.view_states[9] = 0
    $menuStage.states = @(0, 0, 0x80, 0)
    $menuStage.highlighted_indices = @(2)
    Assert-ProductionLanguagePopupContinuity -Open $menuStage -Stage $menuStage
    $changedPopup = [ordered]@{
        language_handle = [long]200
        popups = @(
            [ordered]@{ hwnd = [long]301 },
            [ordered]@{ hwnd = [long]999 }
        )
    }
    Assert-Fails {
        Assert-ProductionLanguagePopupContinuity -Open $menuStage -Stage $changedPopup
    } 'popup handles changed'
    $menuStage.states[1] = 0x80
    $menuStage.highlighted_indices = @(1, 2)
    if (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 2) {
        throw 'Ambiguous native language highlight was accepted.'
    }
    $menuStage.states[1] = 0
    $menuStage.highlighted_indices = @(2)
    $menuStage.states[2] = 0x83
    if (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 2) {
        throw 'Disabled native language target was accepted.'
    }
    $menuStage.states[2] = 0x80
    $menuStage.popups = @($menuStage.popups[0])
    $menuStage.popup_count = 1
    if (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 2) {
        throw 'Language target without its visible submenu popup was accepted.'
    }
    $menuStage.popups = @(
        [ordered]@{ hwnd = [long]301; owner = [long]100; process_id = 10
            class = '#32768'; visible = $true
            bounds = [ordered]@{ left = 10; top = 10; right = 200; bottom = 200 } },
        [ordered]@{ hwnd = [long]302; owner = [long]100; process_id = 10
            class = '#32768'; visible = $true
            bounds = [ordered]@{ left = 200; top = 10; right = 400; bottom = 200 } }
    )
    $menuStage.popup_count = 2
    $menuStage.menu_owner = [long]999
    if (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 2) {
        throw 'Foreign language menu owner was accepted.'
    }
    $menuStage.menu_owner = [long]100
    $menuStage.gui_flags = [long]0x4
    if (-not (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 2)) {
        throw 'Bound menu mode without optional popup-mode flag was rejected.'
    }
    $menuStage.gui_flags = [long]0
    if (Test-ProductionLanguageMenuStage -Stage $menuStage -ExpectedProcessId 10 `
        -ExpectedSession 2 -ExpectedWindow 100 -ExpectedHighlight 2) {
        throw 'A non-menu GUI thread was accepted as the language menu.'
    }
    foreach ($language in @('ko', 'en', 'ja')) {
        $labels = Get-ProductionLanguageSpec -Language $language
        if ([string]::IsNullOrEmpty($labels.picker) -or
            [string]::IsNullOrEmpty($labels.prefix) -or
            [string]::IsNullOrEmpty($labels.apply) -or
            [string]::IsNullOrEmpty($labels.menu) -or
            [string]::IsNullOrEmpty($labels.rail)) {
            throw "$language language acceptance catalog is incomplete."
        }
    }
    $nativeOk = [ordered]@{
        native_handle = 42; native_live = $true; native_parent_bound = $true
        native_control_id = 2; native_class = 'Button'; enabled = $true
        automation_id = 'provider-specific'
    }
    $wrongId = [ordered]@{
        native_handle = 43; native_live = $false; native_parent_bound = $true
        native_control_id = 1; native_class = 'Button'; enabled = $true; automation_id = '1'
    }
    $wrongParent = [ordered]@{
        native_handle = 44; native_live = $true; native_parent_bound = $false
        native_control_id = 1; native_class = 'Button'; enabled = $true; automation_id = '1'
    }
    $wrongClass = [ordered]@{
        native_handle = 47; native_live = $true; native_parent_bound = $true
        native_control_id = 1; native_class = 'Static'; enabled = $true; automation_id = '1'
    }
    $selectedOk = Select-ProductionMessageBoxOkCandidate -Candidates @(
        $wrongId, $nativeOk, $wrongParent, $wrongClass)
    if ($selectedOk.native_handle -ne 42 -or
        $null -ne (Select-ProductionMessageBoxOkCandidate -Candidates @(
            $wrongId, $wrongParent, $wrongClass))) {
        throw 'Sole native MessageBox Button selection accepted a foreign or stale child.'
    }
    $disabled = [ordered]@{
        native_handle = 45; native_live = $true; native_parent_bound = $true
        native_control_id = 3; native_class = 'Button'; enabled = $false; automation_id = '3'
    }
    $invalidId = [ordered]@{
        native_handle = 46; native_live = $true; native_parent_bound = $true
        native_control_id = 0; native_class = 'Button'; enabled = $true; automation_id = '4'
    }
    Assert-Fails {
        Select-ProductionMessageBoxOkCandidate -Candidates @($nativeOk, $disabled)
    } 'more than one live native Button child'
    Assert-Fails { Select-ProductionMessageBoxOkCandidate -Candidates @($disabled) } 'disabled'
    Assert-Fails { Select-ProductionMessageBoxOkCandidate -Candidates @($invalidId) } 'invalid control ID'
    $preferred = Resolve-ProductionSystemLanguage -Tags @('fr-FR', 'ja-JP', 'ko-KR')
    if ($preferred.language -cne 'ja' -or $preferred.selected_tag -cne 'ja-JP') {
        throw 'System language resolution did not select the first supported UI tag.'
    }
    $fallback = Resolve-ProductionSystemLanguage -Tags @('fr-FR')
    if ($fallback.language -cne 'en' -or $null -ne $fallback.selected_tag) {
        throw 'System language resolution did not use English after unsupported tags.'
    }
    Initialize-ProductionLanguageMenuReader
    $expectedInputLayout = switch ([IntPtr]::Size) {
        8 { @(24, 32, 32, 40, 8) }
        4 { @(16, 24, 24, 28, 4) }
        default { throw 'The guest test runs on an unsupported native INPUT pointer size.' }
    }
    $actualInputLayout = @([DarkReNamerLanguageMenuReader]::InputLayout())
    if (($actualInputLayout -join ',') -cne ($expectedInputLayout -join ',')) {
        throw "Native SendInput layout is wrong: $($actualInputLayout -join ',')."
    }
    foreach ($key in @(
        @{ action = 'language-mnemonic'; virtual_key = 0x4C; extended = $false },
        @{ action = 'down'; virtual_key = 0x28; extended = $true },
        @{ action = 'enter'; virtual_key = 0x0D; extended = $false }
    )) {
        $dispatch = Get-ProductionLanguageKeyPacket -Action $key.action
        if ($dispatch.virtual_key -ne $key.virtual_key -or
            $dispatch.extended -ne $key.extended) {
            throw "Native language action dispatch differs for $($key.action)."
        }
        $actualPackets = @([DarkReNamerLanguageMenuReader]::InspectTapPackets(
            [uint16]$dispatch.virtual_key, [bool]$dispatch.extended))
        $expectedPackets = @(1, $key.virtual_key, [int]$key.extended, 1,
            $key.virtual_key, $(if ($key.extended) { 3 } else { 2 }))
        if (($actualPackets -join ',') -cne ($expectedPackets -join ',')) {
            throw "Native language key packet flags differ for virtual key $($key.virtual_key)."
        }
    }
    $altVPackets = @([DarkReNamerLanguageMenuReader]::InspectTapPackets([uint16]0x56, $false))
    if (($altVPackets -join ',') -cne '1,86,0,1,86,2') {
        throw 'Native Alt+V mnemonic lost its ordinary V key packet.'
    }
    Initialize-ProductionLanguageMenuReader
    $valid = New-Fixture -Name 'valid'
    Invoke-TestGuest -EntryPointPath $valid.runner -BundleRoot $valid.root -ExpectedSessionId 1 -ValidateOnly
    $focused = New-Fixture -Name 'focused-selection'
    $focused.manifest.test_binaries[0].name = 'darknamer_app'
    $focused.manifest.diagnostic = [ordered]@{
        kind = 'focused-icon-tests'
        test_profile = 'debug'
        test_filter = 'windows::list_view::native_tests::icon_worker_'
        test_names = @(
            'windows::list_view::native_tests::icon_worker_bootstrap_and_miss_keep_ui_responsive',
            'windows::list_view::native_tests::icon_worker_bounds_eviction_and_stale_results',
            'windows::list_view::native_tests::icon_worker_close_and_forced_destroy_retire',
            'windows::list_view::native_tests::icon_worker_failures_and_message_loop_retire'
        )
    }
    Save-Manifest $focused
    Invoke-TestGuest -EntryPointPath $focused.runner -BundleRoot $focused.root -ExpectedSessionId 1 -ValidateOnly
    $focused.manifest.diagnostic.test_filter = 'windows::list_view::native_tests::'
    Save-Manifest $focused
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $focused.runner -BundleRoot $focused.root -ExpectedSessionId 1 -ValidateOnly
    } 'fixed focused native selection is invalid'
    $refreshBundle = New-Fixture -Name 'refresh-profile-selection'
    $refreshBundle.manifest.test_binaries[0].name = 'darknamer_app'
    $refreshBundle.manifest.diagnostic = [ordered]@{
        kind = 'profile-refresh-stages'
        test_profile = 'release'
        test_name = 'windows::list_view::native_tests::profile_refresh_stages'
        record_schema_version = 4
        orders = @('hidden-visible', 'visible-hidden')
    }
    Save-Manifest $refreshBundle
    Invoke-TestGuest -EntryPointPath $refreshBundle.runner `
        -BundleRoot $refreshBundle.root -ExpectedSessionId 1 -ValidateOnly
    foreach ($version in @(3, $true)) {
        $refreshBundle.manifest.diagnostic.record_schema_version = $version
        Save-Manifest $refreshBundle
        Assert-Fails {
            Invoke-TestGuest -EntryPointPath $refreshBundle.runner `
                -BundleRoot $refreshBundle.root -ExpectedSessionId 1 -ValidateOnly
        } 'fixed refresh diagnostic is invalid'
    }
    [void]$refreshBundle.manifest.diagnostic.Remove('record_schema_version')
    Save-Manifest $refreshBundle
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $refreshBundle.runner `
            -BundleRoot $refreshBundle.root -ExpectedSessionId 1 -ValidateOnly
    } 'unexpected fields'
    $runtimeModelBundle = New-Fixture -Name 'runtime-model-selection'
    $runtimeModelBundle.manifest.test_binaries[0].name = 'darknamer_app'
    $runtimeModelBundle.manifest.diagnostic = [ordered]@{
        kind = 'runtime-model-baseline'
        test_profile = 'release'
        test_name = 'windows::list_view::native_tests::profile_runtime_model_baseline'
        scope = 'instrumented-windows-libtest'
        schema_version = 1
        records = 183
    }
    Save-Manifest $runtimeModelBundle
    Invoke-TestGuest -EntryPointPath $runtimeModelBundle.runner `
        -BundleRoot $runtimeModelBundle.root -ExpectedSessionId 1 -ValidateOnly
    foreach ($mutation in @(
        @{ name = 'test_profile'; value = 'debug' },
        @{ name = 'test_name'; value = 'arbitrary_test' },
        @{ name = 'scope'; value = 'production' },
        @{ name = 'schema_version'; value = $true },
        @{ name = 'schema_version'; value = 2 },
        @{ name = 'records'; value = $true },
        @{ name = 'records'; value = 182 }
    )) {
        $original = $runtimeModelBundle.manifest.diagnostic[$mutation.name]
        $runtimeModelBundle.manifest.diagnostic[$mutation.name] = $mutation.value
        Save-Manifest $runtimeModelBundle
        Assert-Fails {
            Invoke-TestGuest -EntryPointPath $runtimeModelBundle.runner `
                -BundleRoot $runtimeModelBundle.root -ExpectedSessionId 1 -ValidateOnly
        } 'runtime model selection is invalid'
        $runtimeModelBundle.manifest.diagnostic[$mutation.name] = $original
    }
    $runtimeModelBundle.manifest.test_binaries[0].name = 'rename_windows_backend'
    Save-Manifest $runtimeModelBundle
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $runtimeModelBundle.runner `
            -BundleRoot $runtimeModelBundle.root -ExpectedSessionId 1 -ValidateOnly
    } 'one exact test binary'
    $runtimeModelBundle.manifest.test_binaries[0].name = 'darknamer_app'
    $runtimeModelBundle.manifest.diagnostic['extra'] = 1
    Save-Manifest $runtimeModelBundle
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $runtimeModelBundle.runner `
            -BundleRoot $runtimeModelBundle.root -ExpectedSessionId 1 -ValidateOnly
    } 'unexpected fields'
    $virtual = New-Fixture -Name 'virtual-execution-selection'
    $virtual.manifest.test_binaries[0].name = 'rename_windows_backend'
    $virtual.manifest.diagnostic = [ordered]@{
        kind = 'virtual-execution'
        test_profile = 'release'
        test_name = 'benchmark_durable_production_path'
        count = 100
        iteration = 1
        media = 'virtual'
        evidence_class = 'virtual-execution'
        scope = 'vm-durable'
        variant = 'baseline'
        topology = 'same-parent'
    }
    Save-Manifest $virtual
    Invoke-TestGuest -EntryPointPath $virtual.runner -BundleRoot $virtual.root -ExpectedSessionId 1 -ValidateOnly
    foreach ($mutation in @(
        @{ name = 'evidence_class'; value = 'directional-hosted' },
        @{ name = 'scope'; value = 'planning-only' },
        @{ name = 'variant'; value = 'validation-skip-estimate' },
        @{ name = 'count'; value = 99 },
        @{ name = 'iteration'; value = 6 }
    )) {
        $original = $virtual.manifest.diagnostic[$mutation.name]
        $virtual.manifest.diagnostic[$mutation.name] = $mutation.value
        Save-Manifest $virtual
        Assert-Fails {
            Invoke-TestGuest -EntryPointPath $virtual.runner -BundleRoot $virtual.root -ExpectedSessionId 1 -ValidateOnly
        } 'virtual execution selection is invalid'
        $virtual.manifest.diagnostic[$mutation.name] = $original
    }
    $refreshFocused = New-Fixture -Name 'focused-refresh-selection'
    $refreshFocused.manifest.test_binaries[0].name = 'darknamer_app'
    $refreshFocused.manifest.diagnostic = [ordered]@{
        kind = 'focused-refresh-tests'
        test_profile = 'debug'
        test_filter = 'windows::list_view::native_tests::full_refresh_'
        test_names = @(
            'windows::list_view::native_tests::full_refresh_native_rows_and_proposals',
            'windows::list_view::native_tests::full_refresh_native_fallback_and_apply_lock',
            'windows::list_view::native_tests::full_refresh_native_dates_follow_locale_and_timezone',
            'windows::list_view::native_tests::full_refresh_native_viewport_focus_and_close'
        )
    }
    Save-Manifest $refreshFocused
    Invoke-TestGuest -EntryPointPath $refreshFocused.runner -BundleRoot $refreshFocused.root -ExpectedSessionId 1 -ValidateOnly
    [array]::Reverse($refreshFocused.manifest.diagnostic.test_names)
    Save-Manifest $refreshFocused
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $refreshFocused.runner -BundleRoot $refreshFocused.root -ExpectedSessionId 1 -ValidateOnly
    } 'fixed focused native selection is invalid'
    [array]::Reverse($refreshFocused.manifest.diagnostic.test_names)
    [void]$refreshFocused.manifest.diagnostic.Remove('test_names')
    $refreshFocused.manifest.diagnostic['test_name'] =
        'windows::list_view::native_tests::full_refresh_native_dates_follow_locale_and_timezone'
    Save-Manifest $refreshFocused
    Invoke-TestGuest -EntryPointPath $refreshFocused.runner -BundleRoot $refreshFocused.root -ExpectedSessionId 1 -ValidateOnly
    $refreshFocused.manifest.diagnostic['test_name'] =
        'windows::list_view::native_tests::full_refresh_not_allowed'
    Save-Manifest $refreshFocused
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $refreshFocused.runner -BundleRoot $refreshFocused.root -ExpectedSessionId 1 -ValidateOnly
    } 'fixed focused native selection is invalid'
    $focused.manifest.diagnostic.test_filter = 'windows::list_view::native_tests::icon_worker_'
    [array]::Reverse($focused.manifest.diagnostic.test_names)
    Save-Manifest $focused
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $focused.runner -BundleRoot $focused.root -ExpectedSessionId 1 -ValidateOnly
    } 'fixed focused native selection is invalid'
    [array]::Reverse($focused.manifest.diagnostic.test_names)
    $focused.manifest.diagnostic.test_profile = 'release'
    Save-Manifest $focused
    Invoke-TestGuest -EntryPointPath $focused.runner -BundleRoot $focused.root -ExpectedSessionId 1 -ValidateOnly
    [void]$focused.manifest.diagnostic.Remove('test_names')
    $focused.manifest.diagnostic['test_name'] =
        'windows::list_view::native_tests::icon_worker_close_and_forced_destroy_retire'
    Save-Manifest $focused
    Invoke-TestGuest -EntryPointPath $focused.runner -BundleRoot $focused.root -ExpectedSessionId 1 -ValidateOnly
    $focused.manifest.diagnostic['test_name'] =
        'windows::list_view::native_tests::icon_worker_not_allowed'
    Save-Manifest $focused
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $focused.runner -BundleRoot $focused.root -ExpectedSessionId 1 -ValidateOnly
    } 'fixed focused native selection is invalid'
    $leakedCommand = Get-Command Get-DrToolingVerifiedBundle -ErrorAction SilentlyContinue
    $leakedModules = @(Get-Module | Where-Object Name -Like 'DarkReNamer.*')
    if ($null -ne $leakedCommand) { throw "The public guest facade leaked loader command from $($leakedCommand.ModuleName)." }
    if ($leakedModules.Count -ne 0) { throw 'The public guest facade leaked its private modules.' }
    $tamperedTooling = New-Fixture -Name 'tampered-tooling'
    [IO.File]::AppendAllText(
        (Join-Path $tamperedTooling.root 'guest-contracts.ps1'),
        "`n# changed after manifest freeze"
    )
    Assert-Fails {
        Invoke-TestGuest `
            -EntryPointPath $tamperedTooling.runner `
            -BundleRoot $tamperedTooling.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'mismatch'
    foreach ($layout in @('checkout', 'bundle')) {
        $controllerFixture = New-DrTestControllerFacadeFixture `
            -Root (Join-Path $temporaryRoot "controller-$layout") `
            -Layout $layout
        $facadeResult = & $controllerFixture.entrypoint `
            -BundleRoot $controllerFixture.root `
            -SshHost fixture
        if ($facadeResult.bundle_root -cne $controllerFixture.root -or
            $facadeResult.ssh_host -cne 'fixture' -or
            $facadeResult.entrypoint_path -cne $controllerFixture.entrypoint -or
            $facadeResult.library_count -ne 6 -or
            $facadeResult.record_count -ne 8) {
            throw "The public controller facade did not execute its verified $layout fixture."
        }
        if ($null -ne (Get-Command Get-DrToolingVerifiedBundle -ErrorAction SilentlyContinue) -or
            @(Get-Module | Where-Object Name -Like 'DarkReNamer.loader.*').Count -ne 0 -or
            @(Get-Module | Where-Object Name -Like 'DarkReNamer.controller.*').Count -ne 0) {
            throw "The public controller facade leaked private $layout tooling state."
        }
    }
    $tamperedController = New-DrTestControllerFacadeFixture `
        -Root (Join-Path $temporaryRoot 'controller-tampered') `
        -Layout bundle
    [IO.File]::AppendAllText($tamperedController.controller_entry, "`n# changed after manifest freeze")
    Assert-Fails {
        & $tamperedController.entrypoint -BundleRoot $tamperedController.root -SshHost fixture
    } 'SHA-256 mismatch for tooling role'
    $missingController = New-DrTestControllerFacadeFixture `
        -Root (Join-Path $temporaryRoot 'controller-missing') `
        -Layout bundle
    Remove-Item -LiteralPath $missingController.loader
    Assert-Fails {
        & $missingController.entrypoint -BundleRoot $missingController.root -SshHost fixture
    } 'layout is missing or ambiguous'
    $ambiguousController = New-DrTestControllerFacadeFixture `
        -Root (Join-Path $temporaryRoot 'controller-ambiguous') `
        -Layout checkout
    Copy-Item -LiteralPath $ambiguousController.manifest `
        -Destination (Join-Path (Split-Path $ambiguousController.entrypoint -Parent) 'tooling-bundle.json')
    Copy-Item -LiteralPath $ambiguousController.loader `
        -Destination (Join-Path (Split-Path $ambiguousController.entrypoint -Parent) 'tooling-loader.ps1')
    Assert-Fails {
        & $ambiguousController.entrypoint -BundleRoot $ambiguousController.root -SshHost fixture
    } 'layout is missing or ambiguous'
    $transferManifestText = '{"schema_version":1,"modules":[]}'
    $transferModuleText = 'function Test-FrozenTransfer { $true }'
    $transferStage = New-ControllerToolingTransferStage -VerifiedTooling ([pscustomobject]@{
        ManifestBase64 = [Convert]::ToBase64String(
            [Text.Encoding]::UTF8.GetBytes($transferManifestText)
        )
        ManifestSha256 = Get-LowerTextSha256 -Value $transferManifestText
        Records = @([pscustomobject]@{
            Role = 'powershell-controller-contracts'
            Bundle = 'controller-contracts.ps1'
            Sha256 = Get-LowerTextSha256 -Value $transferModuleText
            FrozenBase64 = [Convert]::ToBase64String(
                [Text.Encoding]::UTF8.GetBytes($transferModuleText)
            )
            Length = [Text.Encoding]::UTF8.GetByteCount($transferModuleText)
        })
    })
    try {
        if ((Get-Sha256 (Join-Path $transferStage.root 'tooling-bundle.json')) -cne
                $transferStage.manifest_sha256 -or
            (Get-Sha256 (Join-Path $transferStage.root 'controller-contracts.ps1')) -cne
                $transferStage.records[0].sha256) {
            throw 'The controller did not materialize its frozen tooling closure exactly.'
        }
    }
    finally {
        Remove-Item -LiteralPath $transferStage.root -Recurse -Force
    }
    $throwingTransfer = [pscustomobject]@{}
    $throwingTransfer | Add-Member -MemberType ScriptProperty -Name root -Value {
        throw 'cleanup fixture failure'
    }
    $cleanupContinuation = $false
    $cleanupFailure = Remove-ControllerToolingTransferStage -Transfer $throwingTransfer
    $cleanupContinuation = $true
    if (-not $cleanupContinuation -or
        $cleanupFailure -cne 'Local frozen-tooling transfer cleanup failed.') {
        throw 'A local tooling cleanup failure escaped its best-effort boundary.'
    }
    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
        Assert-Fails {
            Invoke-TestGuest -EntryPointPath $valid.runner -BundleRoot $valid.root -ExpectedSessionId 1
        } 'requires Windows'
        $failedResultText = [IO.File]::ReadAllText((Join-Path $valid.root 'result.json'))
        $failedResult = $failedResultText | ConvertFrom-Json
        if ($failedResult.schema_version -ne 1 -or
            $failedResult.source_sha -cne $valid.manifest.source_sha -or
            $failedResult.source_state -cne 'clean' -or
            $failedResult.status -cne 'failed' -or
            $failedResult.failure_reason -cne 'unsupported_platform' -or
            @($failedResult.tests).Count -ne 0 -or
            $null -ne $failedResult.gui) {
            throw 'The fail-closed result document was parsed incorrectly.'
        }
        if ($failedResultText.IndexOf($valid.root, [StringComparison]::Ordinal) -ge 0) {
            throw 'The result document must not contain BundleRoot.'
        }
    }

    $caseFixtureFailureRoot = Join-Path $valid.root 'case-fixture-cleanup-failure'
    [void](New-Item -ItemType Directory -Path $caseFixtureFailureRoot)
    [IO.File]::WriteAllText((Join-Path $caseFixtureFailureRoot 'unexpected.txt'), 'retained')
    $caseFixtureFailureRow = [ordered]@{
        status = 'passed'
        failure_reason = $null
    }
    Assert-Fails {
        Complete-JobBoundCaseSensitiveFixture `
            -FixtureRoot $caseFixtureFailureRoot -Row $caseFixtureFailureRow
    } 'was not emptied before cleanup'
    if ($caseFixtureFailureRow.status -cne 'failed' -or
        $caseFixtureFailureRow.failure_reason -cne 'process_error' -or
        -not (Test-Path -LiteralPath $caseFixtureFailureRoot)) {
        throw 'Case-sensitive fixture cleanup failure must fail the test row and preserve its evidence.'
    }

    $candidate = New-CandidateFixture -Name 'candidate-valid'
    Invoke-TestGuest -EntryPointPath $candidate.runner -BundleRoot $candidate.root -ExpectedSessionId 1 -ValidateOnly
    Invoke-TestGuest -EntryPointPath $candidate.runner -BundleRoot $candidate.root -ExpectedSessionId 1 -ValidateOnly
    $candidateContract = Resolve-VerifiedBundle `
        -Root $candidate.root `
        -InvokedScriptPath $candidate.runner
    if ($candidateContract.contract.lane -cne 'candidate-gui-only' -or
        $candidateContract.contract.product_source_sha -cne ('a' * 40) -or
        $candidateContract.contract.harness_source_sha -cne ('b' * 40) -or
        $candidateContract.contract.observers.ui.file -cne 'windows-vm-acceptance.ps1' -or
        $candidateContract.contract.observers.recovery.file -cne 'windows-vm-recovery-acceptance.ps1' -or
        $candidateContract.tests.Count -ne 0) {
        throw 'The candidate product and harness normalization contract is invalid.'
    }

    $exactMain = [pscustomobject]@{
        Handle = 5151L; Owner = 0L; ProcessId = 700
        ClassName = 'DarkReNamerWindow'; Title = 'DarkReNamer'; Visible = $true
        Left = 10; Top = 20; Right = 810; Bottom = 620
    }
    $ownerlessShadow = [pscustomobject]@{
        Handle = 4141L; Owner = 0L; ProcessId = 700
        ClassName = 'SysShadow'; Title = ''; Visible = $true
        Left = 600; Top = 300; Right = 900; Bottom = 350
    }
    $selectedMain = Resolve-ExactApplicationMainWindowCandidate `
        -Windows @($ownerlessShadow, $exactMain) `
        -ExpectedProcessId 700 `
        -ExpectedClassName 'DarkReNamerWindow' `
        -ExpectedTitle 'DarkReNamer'
    if ($selectedMain.Handle -ne 5151L) {
        throw 'Exact main-window selection accepted an ownerless shadow before the application window.'
    }
    $duplicateMain = $exactMain | ConvertTo-Json | ConvertFrom-Json
    $duplicateMain.Handle = 5152L
    Assert-Fails {
        Resolve-ExactApplicationMainWindowCandidate `
            -Windows @($exactMain, $duplicateMain) `
            -ExpectedProcessId 700 `
            -ExpectedClassName 'DarkReNamerWindow' `
            -ExpectedTitle 'DarkReNamer'
    } 'matched more than one exact native window'

    $topLevelCandidate = [pscustomobject]@{
        Current = [pscustomobject]@{ NativeWindowHandle = 101 }
    }
    $fallbackCandidate = [pscustomobject]@{
        Current = [pscustomobject]@{ NativeWindowHandle = 102 }
    }
    $fallbackProbe = [pscustomobject]@{ calls = 0 }
    $fallbackQuery = {
        $fallbackProbe.calls++
        $fallbackCandidate
    }.GetNewClosure()
    $selected = Resolve-UniqueAutomationWindowCandidate `
        -TopLevelCandidates @($topLevelCandidate) `
        -FallbackQuery $fallbackQuery `
        -Label 'top-level fixture'
    if ($selected.Current.NativeWindowHandle -ne 101 -or $fallbackProbe.calls -ne 0) {
        throw 'A unique top-level window did not bypass the descendant fallback query.'
    }
    $selected = Resolve-UniqueAutomationWindowCandidate `
        -TopLevelCandidates @() `
        -FallbackQuery $fallbackQuery `
        -Label 'fallback fixture'
    if ($selected.Current.NativeWindowHandle -ne 102 -or $fallbackProbe.calls -ne 1) {
        throw 'The descendant fallback did not run exactly once after an empty top-level query.'
    }
    $ambiguousCandidate = [pscustomobject]@{
        Current = [pscustomobject]@{ NativeWindowHandle = 103 }
    }
    Assert-Fails {
        Resolve-UniqueAutomationWindowCandidate `
            -TopLevelCandidates @($topLevelCandidate, $ambiguousCandidate) `
            -FallbackQuery $fallbackQuery `
            -Label 'ambiguous fixture'
    } 'matched more than one top-level window'
    if ($fallbackProbe.calls -ne 1) {
        throw 'An ambiguous top-level query incorrectly invoked the descendant fallback.'
    }
    Assert-Fails {
        Resolve-UniqueAutomationWindowCandidate `
            -TopLevelCandidates @() `
            -FallbackQuery { @($fallbackCandidate, $ambiguousCandidate) } `
            -Label 'ambiguous fallback fixture'
    } 'matched more than one top-level window'

    $candidateSwappedObserver = New-CandidateFixture -Name 'candidate-swapped-observer'
    $uiObserver = $candidateSwappedObserver.manifest.harness.observers.ui
    $candidateSwappedObserver.manifest.harness.observers.ui =
        $candidateSwappedObserver.manifest.harness.observers.recovery
    $candidateSwappedObserver.manifest.harness.observers.recovery = $uiObserver
    Save-Manifest $candidateSwappedObserver
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $candidateSwappedObserver.runner `
            -BundleRoot $candidateSwappedObserver.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'observer ui file is invalid'

    $candidateObserverHashMismatch = New-CandidateFixture -Name 'candidate-observer-hash-mismatch'
    $candidateObserverHashMismatch.manifest.harness.observers.ui.sha256 = 'f' * 64
    Save-Manifest $candidateObserverHashMismatch
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $candidateObserverHashMismatch.runner `
            -BundleRoot $candidateObserverHashMismatch.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'manifest artifact hash mismatch'

    $candidateMetadataMismatch = New-CandidateFixture -Name 'candidate-metadata-mismatch'
    $candidateMetadataMismatch.manifest.product.candidate.artifact_id = '21'
    Save-Manifest $candidateMetadataMismatch
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $candidateMetadataMismatch.runner `
            -BundleRoot $candidateMetadataMismatch.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'GitHub metadata differs'

    $candidateHashMismatch = New-CandidateFixture -Name 'candidate-hash-mismatch'
    $candidateHashMismatch.manifest.product.application.sha256 = 'f' * 64
    Save-Manifest $candidateHashMismatch
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $candidateHashMismatch.runner `
            -BundleRoot $candidateHashMismatch.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'manifest artifact hash mismatch'

    $candidateDuplicateMetadata = New-CandidateFixture -Name 'candidate-duplicate-metadata'
    $duplicateRunPath = Join-Path $candidateDuplicateMetadata.root 'candidate-run.json'
    [IO.File]::WriteAllText(
        $duplicateRunPath,
        '{"id":10,"id":10,"run_attempt":1,"head_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}'
    )
    $candidateDuplicateMetadata.manifest.product.provenance.run_metadata.sha256 =
        Get-Sha256 $duplicateRunPath
    Save-Manifest $candidateDuplicateMetadata
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $candidateDuplicateMetadata.runner `
            -BundleRoot $candidateDuplicateMetadata.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'duplicate field: id'

    $candidateDuplicateArtifact = New-CandidateFixture -Name 'candidate-duplicate-artifact'
    $duplicateArtifactPath = Join-Path $candidateDuplicateArtifact.root 'candidate-artifact.json'
    [IO.File]::WriteAllText(
        $duplicateArtifactPath,
        '{"id":20,"id":20,"name":"DarkReNamer-dry-run-10-1-windows","workflow_run":{"id":10,"head_sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}'
    )
    $candidateDuplicateArtifact.manifest.product.provenance.artifact_metadata.sha256 =
        Get-Sha256 $duplicateArtifactPath
    Save-Manifest $candidateDuplicateArtifact
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $candidateDuplicateArtifact.runner `
            -BundleRoot $candidateDuplicateArtifact.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'duplicate field: id'

    $emptyDefault = New-Fixture -Name 'empty-default'
    $emptyDefault.manifest.test_binaries = @()
    Save-Manifest $emptyDefault
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $emptyDefault.runner -BundleRoot $emptyDefault.root -ExpectedSessionId 1 -ValidateOnly
    } 'non-empty array'

    $duplicateManifest = New-Fixture -Name 'duplicate-manifest'
    $duplicateJson = $duplicateManifest.manifest | ConvertTo-Json -Depth 8
    $duplicateJson = $duplicateJson.Replace(
        '"schema_version": 1,',
        '"schema_version": 1, "schema_version": 1,'
    )
    [IO.File]::WriteAllText(
        (Join-Path $duplicateManifest.root 'bundle.json'),
        $duplicateJson,
        [Text.UTF8Encoding]::new($false)
    )
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $duplicateManifest.runner `
            -BundleRoot $duplicateManifest.root `
            -ExpectedSessionId 1 `
            -ValidateOnly
    } 'duplicate field: schema_version'

    $numericType = New-CandidateFixture -Name 'candidate-numeric-type'
    $numericType.manifest.schema_version = [double]2.0
    Save-Manifest $numericType
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $numericType.runner -BundleRoot $numericType.root -ExpectedSessionId 1 -ValidateOnly
    } 'JSON integer 2'

    $badHash = New-Fixture -Name 'bad-hash'
    $badHash.manifest.test_binaries[0].sha256 = '2' * 64
    Save-Manifest $badHash
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $badHash.runner -BundleRoot $badHash.root -ExpectedSessionId 1 -ValidateOnly
    } 'test binary hash mismatch'

    $traversal = New-Fixture -Name 'traversal'
    $traversal.manifest.test_binaries[0].file = '..\outside.exe'
    Save-Manifest $traversal
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $traversal.runner -BundleRoot $traversal.root -ExpectedSessionId 1 -ValidateOnly
    } 'safe leaf filename'

    $duplicate = New-Fixture -Name 'duplicate'
    $duplicate.manifest.test_binaries += [ordered]@{
        name = 'second-test'
        file = 'CORE-TESTS.EXE'
        sha256 = $duplicate.manifest.test_binaries[0].sha256
    }
    Save-Manifest $duplicate
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $duplicate.runner -BundleRoot $duplicate.root -ExpectedSessionId 1 -ValidateOnly
    } 'filenames must be unique'

    $extraField = New-Fixture -Name 'extra-field'
    $extraField.manifest.application.extra = 'untrusted'
    Save-Manifest $extraField
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $extraField.runner -BundleRoot $extraField.root -ExpectedSessionId 1 -ValidateOnly
    } 'unexpected fields'

    $wrongTarget = New-Fixture -Name 'wrong-target'
    $wrongTarget.manifest.target = 'x86_64-pc-windows-gnu'
    Save-Manifest $wrongTarget
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $wrongTarget.runner -BundleRoot $wrongTarget.root -ExpectedSessionId 1 -ValidateOnly
    } 'target is invalid'

    $changedRunner = New-Fixture -Name 'changed-runner'
    [IO.File]::AppendAllText($changedRunner.runner, "`n# changed")
    Assert-Fails {
        Invoke-TestGuest -EntryPointPath $changedRunner.runner -BundleRoot $changedRunner.root -ExpectedSessionId 1 -ValidateOnly
    } 'manifest artifact hash mismatch'

    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
        $reparse = New-Fixture -Name 'reparse'
        $targetPath = Join-Path $reparse.root 'real-tests.exe'
        [IO.File]::WriteAllText($targetPath, 'linked fixture')
        Remove-Item -LiteralPath (Join-Path $reparse.root 'core-tests.exe')
        [void](New-Item -ItemType SymbolicLink -Path (Join-Path $reparse.root 'core-tests.exe') -Target $targetPath)
        $reparse.manifest.test_binaries[0].sha256 = Get-Sha256 $targetPath
        Save-Manifest $reparse
        Assert-Fails {
            Invoke-TestGuest -EntryPointPath $reparse.runner -BundleRoot $reparse.root -ExpectedSessionId 1 -ValidateOnly
        } 'must not be a reparse point'
    }

    Invoke-TestGuest -EntryPointPath $valid.runner -BundleRoot $valid.root -ExpectedSessionId 1 -ValidateOnly
    # UI Automation providers may expose an empty Name for a valid focused control.
    if ((Get-LowerTextSha256 -Value '') -cne
        'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855') {
        throw 'The source-bound text digest helper rejected an empty UI Automation name.'
    }
    if ((Get-LowerTextSha256 -Value 'abc') -cne
        'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad') {
        throw 'The source-bound identity digest helper returned the wrong SHA-256 value.'
    }
    foreach ($helper in @(
        'Get-FullFileIdentity',
        'Get-VmAutomatedEnvironment',
        'Get-VmAutomatedFixtureInventory',
        'Get-VmAutomatedJournalInventory',
        'Get-VmAutomatedCheckpoint',
        'Get-VmAutomatedOwnedProcessInventory',
        'Get-VmAutomatedOwnedProcessCleanupObservation',
        'Get-VmAutomatedRuntimeRootObservation',
        'New-VmAutomatedJournalCleanupObservation'
    )) {
        if ($null -eq (Get-Command $helper -CommandType Function -ErrorAction SilentlyContinue)) {
            throw "The shared VM-Automated helper $helper is unavailable after dot-sourcing."
        }
    }
    $observedJournal = New-VmAutomatedJournalCleanupObservation `
        -Observed $true `
        -Entries @([ordered]@{ name = 'runtime.lock'; kind = 'file'; bytes = [long]0 })
    if ($null -eq $observedJournal -or
        @($observedJournal.entries).Count -ne 1 -or
        $observedJournal.entries[0].name -cne 'runtime.lock' -or
        $null -ne (New-VmAutomatedJournalCleanupObservation -Observed $false -Entries @())) {
        throw 'Cleanup journal evidence must distinguish an observed inventory from an unobserved one.'
    }
    # Exercise the actual fixture producer in a fresh process so Linux-only native stubs cannot leak.
    $producerScript = @'
param([string] $ScriptsRoot, [string] $TestRoot)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $ScriptsRoot 'tests/support/windows-vm-module-loader.ps1')
foreach ($definition in @(Get-DrTestDefinitionScriptBlocks -Kind guest)) { . $definition }
if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
    Initialize-NativeCapture
}
else {
    # Only Windows identity/drive-path boundaries are substituted; inventories and hashes remain real.
    Add-Type 'public static class DarkReNamerVmNative { public static string GetFileIdentity(string path) { return "portable-fixture-id"; } }'
    function Get-VmAutomatedCanonicalRootPath([string] $Path) {
        (Get-Item -LiteralPath $Path -Force -ErrorAction Stop).FullName
    }
    function Get-FullFileIdentity([string] $Path) {
        [ordered]@{ volume_serial = 'aabbccdd11223344'; file_id = 'ffffffff000000000000000000000001' }
    }
}
[void](New-Item -ItemType Directory -Path $TestRoot)
$applicationRoot = Join-Path $TestRoot 'application'
[void](New-Item -ItemType Directory -Path $applicationRoot)
[IO.File]::WriteAllText((Join-Path $applicationRoot 'DarkReNamer.exe'), 'fixture application bytes')
foreach ($rawEvidence in @($true, $false)) {
    $caseRoot = Join-Path $TestRoot ([string]$rawEvidence)
    $fixtureRoot = Join-Path $caseRoot 'fixture'
    $localAppData = Join-Path $caseRoot 'local-app-data'
    [void](New-Item -ItemType Directory -Path $fixtureRoot -Force)
    [void](New-Item -ItemType Directory -Path $localAppData)
    $initial = Initialize-ProductionRenameFlowFixture -FixtureRoot $fixtureRoot `
        -ApplicationRoot $applicationRoot -LocalAppData $localAppData -RawEvidence:$rawEvidence
    if ($initial.checkpoints -isnot [array] -or $initial.checkpoints.Count -ne 1) {
        throw 'The actual fixture producer must return a singleton legacy checkpoint array.'
    }
    if ($initial.raw_checkpoints -isnot [array] -or
        $initial.raw_checkpoints.Count -ne $(if ($rawEvidence) { 1 } else { 0 })) {
        throw "The actual fixture producer must return a raw checkpoint array (RawEvidence=$rawEvidence)."
    }
    $journalRoot = Join-Path $localAppData 'DarkReNamer/journal'
    [void](New-Item -ItemType Directory -Path $journalRoot -Force)
    [IO.File]::WriteAllBytes((Join-Path $journalRoot 'runtime.lock'), [byte[]]@())
    $startup = @((Get-FlowCheckpoint -Phase initial -FixtureRoot $fixtureRoot -LocalAppData $localAppData))
    Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $initial.checkpoints[0] -Startup $startup[0]
    if ($rawEvidence) {
        $rawStartup = @((Get-VmAutomatedCheckpoint -Phase initial -FixtureRoot $fixtureRoot -LocalAppData $localAppData))
        if ($initial.raw_checkpoints[0] -isnot [Collections.IDictionary] -or
            $initial.raw_checkpoints[0].phase -cne 'initial' -or
            @($initial.raw_checkpoints[0].journal_entries).Count -ne 0 -or
            @($rawStartup[0].journal_entries).Count -ne 1) {
            throw 'The actual singleton raw checkpoint must retain prelaunch and observed startup state.'
        }
        # Match the production call shape; an unwrapped OrderedDictionary indexes to "initial" here.
        Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $initial.raw_checkpoints[0] -Startup $rawStartup[0]
    }
}
'@
    $producerScriptPath = Join-Path $temporaryRoot 'fixture-producer-regression.ps1'
    [IO.File]::WriteAllText($producerScriptPath, $producerScript, [Text.UTF8Encoding]::new($false))
    $producerStartInfo = [Diagnostics.ProcessStartInfo]::new((Get-Process -Id $PID).Path)
    $producerStartInfo.UseShellExecute = $false
    $producerStartInfo.CreateNoWindow = $true
    $producerStartInfo.RedirectStandardOutput = $true
    $producerStartInfo.RedirectStandardError = $true
    foreach ($argument in @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $producerScriptPath,
        '-ScriptsRoot', $toolingScriptsRoot, '-TestRoot', (Join-Path $temporaryRoot 'fixture-producer'))) {
        [void]$producerStartInfo.ArgumentList.Add($argument)
    }
    $producerProcess = [Diagnostics.Process]::Start($producerStartInfo)
    try {
        $producerOutput = $producerProcess.StandardOutput.ReadToEndAsync()
        $producerError = $producerProcess.StandardError.ReadToEndAsync()
        if (-not $producerProcess.WaitForExit(30000)) { throw 'Fixture producer regression timed out.' }
        if ($producerProcess.ExitCode -ne 0) {
            throw "Actual fixture producer regression failed: $($producerError.GetAwaiter().GetResult())"
        }
        [void]$producerOutput.GetAwaiter().GetResult()
    }
    finally {
        if (-not $producerProcess.HasExited) { $producerProcess.Kill($true); $producerProcess.WaitForExit() }
        $producerProcess.Dispose()
    }
    # Startup may create the runtime lock; Cancel starts from the observed running state.
    $startupLocalAppData = Join-Path $temporaryRoot 'startup-local-app-data'
    [void](New-Item -ItemType Directory -Path $startupLocalAppData)
    $prelaunchJournal = @(Get-VmAutomatedJournalInventory -LocalAppData $startupLocalAppData)
    $startupJournalRoot = Join-Path $startupLocalAppData 'DarkReNamer/journal'
    [void](New-Item -ItemType Directory -Path $startupJournalRoot -Force)
    [IO.File]::WriteAllBytes((Join-Path $startupJournalRoot 'runtime.lock'), [byte[]]@())
    $startupJournal = @(Get-VmAutomatedJournalInventory -LocalAppData $startupLocalAppData)
    foreach ($rawIdentity in @($false, $true)) {
        $entry = [ordered]@{
            name = 'vm-flow-source.txt'; kind = 'file'; bytes = [long]65
            content_sha256 = 'a' * 64
        }
        if ($rawIdentity) {
            $entry['file_identity'] = [ordered]@{
                volume_serial = 'aabbccdd11223344'
                file_id = 'ffffffff000000000000000000000001'
            }
        }
        else { $entry['file_identity_sha256'] = 'b' * 64 }
        $prelaunch = [ordered]@{
            phase = 'initial'; fixture_entries = @($entry); journal_entries = $prelaunchJournal
        }
        $startup = [ordered]@{
            phase = 'initial'; fixture_entries = @($entry); journal_entries = $startupJournal
        }
        $observedBefore = $startup | ConvertTo-Json -Depth 8 -Compress
        Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $prelaunch -Startup $startup
        Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $prelaunch -Startup $prelaunch
        if (@($prelaunch.journal_entries).Count -ne 0 -or
            @($startup.journal_entries).Count -ne 1 -or
            ($startup | ConvertTo-Json -Depth 8 -Compress) -cne $observedBefore) {
            throw 'Startup validation must preserve the actual prelaunch and post-startup observations.'
        }
        foreach ($mutation in @('content', 'size', 'name', 'extra', 'identity', 'file-id')) {
            $changed = $observedBefore | ConvertFrom-Json -Depth 8
            switch ($mutation) {
                content { $changed.fixture_entries[0].content_sha256 = 'c' * 64 }
                size { $changed.fixture_entries[0].bytes++ }
                name { $changed.fixture_entries[0].name = 'changed.txt' }
                extra { $changed.fixture_entries += $changed.fixture_entries[0] }
                identity {
                    if ($rawIdentity) {
                        $changed.fixture_entries[0].file_identity.volume_serial = '0000000011223344'
                    }
                    else { $changed.fixture_entries[0].file_identity_sha256 = 'd' * 64 }
                }
                file-id {
                    if ($rawIdentity) {
                        $changed.fixture_entries[0].file_identity.file_id = '00000000000000000000000000000001'
                    }
                    else { $changed.fixture_entries[0].file_identity_sha256 = 'e' * 64 }
                }
            }
            Assert-Fails {
                Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $prelaunch -Startup $changed
            } 'Startup changed the production flow fixture inventory'
        }
        foreach ($mutation in @('bytes', 'boolean-bytes', 'kind', 'name', 'extra')) {
            $changed = $observedBefore | ConvertFrom-Json -Depth 8
            switch ($mutation) {
                bytes { $changed.journal_entries[0].bytes = 1 }
                boolean-bytes { $changed.journal_entries[0].bytes = $false }
                kind { $changed.journal_entries[0].kind = 'directory' }
                name { $changed.journal_entries[0].name = 'active.drj' }
                extra { $changed.journal_entries += $changed.journal_entries[0] }
            }
            Assert-Fails {
                Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $prelaunch -Startup $changed
            } 'Startup left an unexpected production flow journal inventory'
        }
        $dirtyPrelaunch = $observedBefore | ConvertFrom-Json -Depth 8
        Assert-Fails {
            Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $dirtyPrelaunch -Startup $startup
        } 'The prelaunch production flow journal inventory is not empty'
        Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $dirtyPrelaunch `
            -Startup $startup -ExpectExistingRuntimeLock
        foreach ($mutation in @('missing', 'active', 'extra', 'bytes', 'boolean-bytes', 'kind')) {
            $changedPrelaunch = $observedBefore | ConvertFrom-Json -Depth 8
            switch ($mutation) {
                missing { $changedPrelaunch.journal_entries = @() }
                active { $changedPrelaunch.journal_entries[0].name = 'active.drj' }
                extra { $changedPrelaunch.journal_entries += $changedPrelaunch.journal_entries[0] }
                bytes { $changedPrelaunch.journal_entries[0].bytes = 1 }
                boolean-bytes { $changedPrelaunch.journal_entries[0].bytes = $false }
                kind { $changedPrelaunch.journal_entries[0].kind = 'reparse' }
            }
            Assert-Fails {
                Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $changedPrelaunch `
                    -Startup $startup -ExpectExistingRuntimeLock
            } 'The reused production flow requires exactly one prelaunch runtime lock'
        }
        $startupWithoutLock = $observedBefore | ConvertFrom-Json -Depth 8
        $startupWithoutLock.journal_entries = @()
        Assert-Fails {
            Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $dirtyPrelaunch `
                -Startup $startupWithoutLock -ExpectExistingRuntimeLock
        } 'Startup left an unexpected production flow journal inventory'
        $changedFixture = $observedBefore | ConvertFrom-Json -Depth 8
        $changedFixture.fixture_entries[0].content_sha256 = 'f' * 64
        Assert-Fails {
            Assert-ProductionRenameFlowStartupCheckpoint -Prelaunch $dirtyPrelaunch `
                -Startup $changedFixture -ExpectExistingRuntimeLock
        } 'Startup changed the production flow fixture inventory'
    }
    $injectedOwnedPath = [IO.Path]::GetFullPath($valid.root).TrimEnd('\\') +
        '\\injected-owned.exe'
    $observedOwned = Get-VmAutomatedOwnedProcessCleanupObservation `
        -Root $valid.root `
        -ProcessQuery {
            [pscustomobject]@{
                ProcessId = 42
                SessionId = 7
                ExecutablePath = $injectedOwnedPath
            }
        }
    if (-not $observedOwned.observed -or
        $null -ne $observedOwned.error -or
        @($observedOwned.entries).Count -ne 1 -or
        $observedOwned.entries[0].pid -ne 42 -or
        $observedOwned.entries[0].session_id -ne 7 -or
        $observedOwned.entries[0].executable_path -cne $injectedOwnedPath) {
        throw 'Injected CIM cleanup inventory did not retain its observed process identity.'
    }
    $unobservedOwned = Get-VmAutomatedOwnedProcessCleanupObservation `
        -Root $valid.root `
        -ProcessQuery { throw 'injected CIM cleanup failure' }
    if ($unobservedOwned.observed -or
        $null -ne $unobservedOwned.entries -or
        $null -eq $unobservedOwned.error -or
        $unobservedOwned.error.type -cne 'System.Management.Automation.RuntimeException' -or
        $unobservedOwned.error.message -cne 'injected CIM cleanup failure' -or
        $unobservedOwned.diagnostic.IndexOf(
            'injected CIM cleanup failure', [StringComparison]::Ordinal
        ) -lt 0) {
        throw 'Cleanup inventory failure must remain explicit and distinguishable from an empty inventory.'
    }
    $runtimeObservationRoot = Join-Path $valid.root 'runtime-observation'
    [void](New-Item -ItemType Directory -Path $runtimeObservationRoot)
    [IO.File]::WriteAllText((Join-Path $runtimeObservationRoot 'first.txt'), 'first')
    [IO.File]::WriteAllText((Join-Path $runtimeObservationRoot 'second.txt'), 'second')
    $runtimeObservation = Get-VmAutomatedRuntimeRootObservation `
        -Root $runtimeObservationRoot `
        -MaximumEntries 2
    if (-not $runtimeObservation.exists -or @($runtimeObservation.entries).Count -ne 2) {
        throw 'The bounded runtime inventory did not enumerate its complete ordinary tree.'
    }
    [IO.File]::WriteAllText((Join-Path $runtimeObservationRoot 'third.txt'), 'third')
    Assert-Fails {
        Get-VmAutomatedRuntimeRootObservation -Root $runtimeObservationRoot -MaximumEntries 2
    } 'entry count exceeds its bound'
    $reparseTarget = Join-Path $valid.root 'runtime-reparse-target'
    [void](New-Item -ItemType Directory -Path $reparseTarget)
    $reparsePath = Join-Path $runtimeObservationRoot 'linked'
    if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
        & "$env:SystemRoot\System32\cmd.exe" /d /c mklink /J $reparsePath $reparseTarget | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Could not create the runtime-observation junction fixture.' }
    }
    else {
        [void](New-Item -ItemType SymbolicLink -Path $reparsePath -Target $reparseTarget)
    }
    Assert-Fails {
        Get-VmAutomatedRuntimeRootObservation -Root $runtimeObservationRoot -MaximumEntries 8
    } 'contains a reparse point'
    $runnerText = Get-DrTestCombinedPowerShellSource -Kind guest
    foreach ($requiredJobSource in @(
        'JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE',
        'CREATE_SUSPENDED = 0x00000004',
        'EXTENDED_STARTUPINFO_PRESENT = 0x00080000',
        'CREATE_UNICODE_ENVIRONMENT = 0x00000400',
        'MAX_ENVIRONMENT_BLOCK_CHARS = 32767',
        'UOI_NAME = 2',
        'HANDLE_LIST_ATTRIBUTE',
        'CopyCurrentEnvironmentBlock()',
        'GetEnvironmentStringsW()',
        'FreeEnvironmentStringsW(source)',
        'consecutiveNulls == 2',
        'flags |= CREATE_UNICODE_ENVIRONMENT;',
        'Inherit the task desktop so CreateProcessWithTokenW grants the verified user access.',
        'flags, environmentBlock,',
        'commandLine.Length >= 1024',
        'The CreateProcessWithTokenW command line exceeds its supported bound.',
        'function Resolve-JobBoundCapturePaths',
        '$BoundParameters.Keys -contains ''StdoutPath''',
        'bool redirect = !String.IsNullOrEmpty(stdoutPath) || !String.IsNullOrEmpty(stderrPath);',
        'public static class DarkReNamerVmFileSystem',
        'public static string GetShortPathName(string longPath)',
        'public static void SetCaseSensitiveDirectory(string path)',
        'function Resolve-JobBoundShortPath',
        '$temporaryRoot = Resolve-JobBoundShortPath -Path $temporaryRoot',
        '[DarkReNamerVmFileSystem]::SetCaseSensitiveDirectory($caseSensitiveFixtureRoot)',
        'DARKRENAMER_CASE_SENSITIVE_FIXTURE_ROOT',
        '-CaseSensitiveFixtureRoot $caseSensitiveFixtureRoot',
        'function Complete-JobBoundCaseSensitiveFixture',
        '$Row.status = ''failed''',
        '$row[''process_lifecycle''] = [ordered]@{',
        'start_time_utc_ticks = $processStartTimeUtcTicks',
        '$capturePaths.stdout_path',
        '$capturePaths.stderr_path',
        'AssertDefaultObserverDesktop();',
        'GetProcessWindowStation()',
        'GetThreadDesktop(GetCurrentThreadId())',
        'GetUserObjectInformationW(handle, UOI_NAME, name,',
        'The elevated observer is not attached to WinSta0\\Default.',
        'ref StartupInfo startupInfo, out ProcessInformation processInformation);',
        'ref startup.StartupInfo, out created)',
        'TOKEN_LINKED_TOKEN = 19',
        'TOKEN_ASSIGN_PRIMARY = 0x0001',
        'TOKEN_DUPLICATE = 0x0002',
        'TOKEN_ADJUST_DEFAULT = 0x0080',
        'TOKEN_ADJUST_SESSIONID = 0x0100',
        'SECURITY_IMPERSONATION = 2',
        'uint desiredAccess = TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY |',
        'TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID;',
        'DuplicateTokenEx(shellToken, desiredAccess, IntPtr.Zero,',
        'The duplicated shell token is not primary.',
        'DuplicateTokenEx returned the existing shell token identity.',
        'The duplicated shell token belongs to a different interactive logon.',
        'TOKEN_PRIMARY = 1',
        'TOKEN_ELEVATION_TYPE = 18',
        'TOKEN_ELEVATION_TYPE_FULL = 2',
        'TOKEN_ELEVATION_TYPE_LIMITED = 3',
        'TOKEN_UI_ACCESS = 26',
        'GetTokenInformation(token, informationClass',
        'OpenVerifiedLinkedShellPrimaryToken',
        'OpenVerifiedShellPrimaryToken',
        'GetShellWindow()',
        'GetWindowThreadProcessId(shellWindow, out processId)',
        'PROCESS_QUERY_LIMITED_INFORMATION, false, shellProcessId)',
        'QueryFullProcessImageNameW(process, 0, imagePath, ref length)',
        'GetWindowsDirectoryW(windowsDirectory, (uint)windowsDirectory.Capacity)',
        'TokenDword(shellToken, TOKEN_TYPE) != TOKEN_PRIMARY',
        'ReadTokenStatistics(linkedToken).AuthenticationId',
        'TokenStatistics shellStatistics = ReadTokenStatistics(shellToken);',
        'Luid shellAuthenticationId = shellStatistics.AuthenticationId;',
        'ReadTokenStatistics(observerToken).AuthenticationId',
        'SameLuid(expectedAuthenticationId, ReadTokenStatistics(token).AuthenticationId)',
        'SameLuid(linkedAuthenticationId, shellAuthenticationId)',
        'token, 1, TOKEN_ELEVATION_TYPE_FULL, expectedSession,',
        'linked, 0, TOKEN_ELEVATION_TYPE_LIMITED, expectedSession,',
        'shellToken, 0, TOKEN_ELEVATION_TYPE_LIMITED, expectedSession,',
        'Win32Exception Win32Failure(string operation)',
        'GetTokenInformation for class ',
        'CreateProcessWithTokenW for the verified medium shell token',
        'The shell token belongs to a different interactive logon.',
        'The suspended observer child belongs to a different logon session.',
        'The interactive shell image is not the Windows Explorer binary.',
        'The interactive shell process changed during token acquisition.',
        'CreateProcessWithTokenW(observerToken, 0, filePath',
        'RequireCreatedChild(created.hProcess, observerSession, observerUserSid,',
        'AssertHighObserverToken',
        'Assert-VmObserverExecutionContext',
        'Test-MediumObserverBoundary',
        'DARKRENAMER_VM_ELEVATED_OBSERVER',
        'AssignProcessToJobObject(job, created.hProcess)',
        'ResumeThread(created.hThread)',
        'output_limit_exceeded',
        'process_job_not_empty',
        'function Set-GuiSmokeFailureDetail',
        'error_detail = $null',
        '$row.job_cleanup = $true',
        'job_active_processes_at_primary_exit',
        'WaitForEmpty(1000)',
        'GetSoleActiveProcessId()',
        'uint bufferLength = (uint)(8 + IntPtr.Size);',
        'if (error == 122 || error == 234) return -1;',
        'if (assigned > 1 || listed > 1) return -1;',
        'if (listed == 0) return 0;',
        'public uint LastProcessListAssigned;',
        'public uint LastProcessListListed;',
        'public int LastProcessListError;',
        'sole_process_name = $null',
        'Get-Process -Id ([int]$soleActiveProcessId) -ErrorAction Stop',
        '$State.job_process_snapshot.query_error = [int]$State.owner.LastProcessListError',
        'process_job_snapshot = $State.job_process_snapshot',
        'function Set-ProcessCleanupFailureReason',
        'if ($soleActiveProcessId -lt 0)',
        '-not $State.job_had_survivors',
        '[System.IO.FileSystemAclExtensions]::CreateDirectory($security, $path)',
        'job_cleanup = $false',
        'AggregateOutputLimitBytes =',
        '$script:VmTestOutputAggregateLimitBytes',
        'aggregate_output_limit_bytes = $AggregateOutputLimitBytes',
        'Protect-CurrentRunnerProcess',
        'medium-boundary-probe.stdout.log',
        'medium-boundary-probe.stderr.log',
        'BOUNDARY_PROBE_FAILURE type={0} native_error={1} message={2}',
        '-AggregateOutputLimitBytes $probeOutputLimitBytes',
        '$probeSucceeded = $false',
        '$state.owner.WaitForCapture(10000)',
        'Get-CapturedOutputBytes -Path $channel.path',
        'medium integrity child could access or could not verify observer process/thread boundaries.',
        '$probeSucceeded = $true',
        'if ($probeSucceeded)',
        'Remove-Item -LiteralPath $stdoutPath, $stderrPath, $probeScriptPath',
        'PROCESS_WRITE_DAC',
        'ProtectCurrentProcess(string runnerSid)',
        'new System.Security.Principal.SecurityIdentifier(runnerSid).Value',
        'D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00101000;;;',
        'validatedRunnerSid + ',
        ')(A;;0x00101000;;;OW)',
        '[Security.Principal.WindowsIdentity]::GetCurrent().User.Value',
        '[DarkReNamerVmRunnerSecurity]::ProtectCurrentProcess($runnerSid)',
        'PROTECTED_DACL_SECURITY_INFORMATION',
        'Initialize-TrustedResultWriter',
        'CreateTrustedResultFile(string path, bool createNew)',
        'const uint CREATE_NEW = 1;',
        'createNew ? CREATE_NEW : OPEN_EXISTING',
        '$trustedPath, -not $elevatedObserver)',
        'ProtectResultFile($writer.SafeFileHandle, $runnerSid)',
        'D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;',
        'function New-ObserverFixtureDirectory',
        'function New-ObserverCandidateWriteDirectory',
        'FileSystemRights]::DeleteSubdirectoriesAndFiles',
        'FileSystemRights]::Modify',
        'ObjectInherit',
        'InheritOnly',
        '[IO.FileMode]::CreateNew',
        '[IO.FileShare]::Read'
    )) {
        if ($runnerText.IndexOf($requiredJobSource, [StringComparison]::Ordinal) -lt 0) {
            throw "The guest process containment contract is missing '$requiredJobSource'."
        }
    }
    $guiProcessStartIndex = $runnerText.IndexOf(
        '$processState.process = Start-JobBoundProcess',
        [StringComparison]::Ordinal
    )
    $guiProcessLifecycleIndex = $runnerText.IndexOf(
        '$row[''process_lifecycle''] = [ordered]@{',
        $guiProcessStartIndex,
        [StringComparison]::Ordinal
    )
    $guiRawEvidenceIndex = $runnerText.IndexOf(
        'if ($RawEvidence) {',
        $guiProcessStartIndex,
        [StringComparison]::Ordinal
    )
    if ($guiProcessStartIndex -lt 0 -or
        $guiProcessLifecycleIndex -le $guiProcessStartIndex -or
        $guiRawEvidenceIndex -le $guiProcessLifecycleIndex) {
        throw 'Every started GUI process must record its PID and creation time before optional raw-evidence enrichment.'
    }
    $preservedCleanupFailure = [ordered]@{
        failure_reason = 'process_job_not_empty'
        cleanup_failure_reason = $null
    }
    Set-ProcessCleanupFailureReason -Row $preservedCleanupFailure -Reason 'process_job_cleanup_failed'
    $primaryCleanupFailure = [ordered]@{
        failure_reason = $null
        cleanup_failure_reason = $null
    }
    Set-ProcessCleanupFailureReason -Row $primaryCleanupFailure -Reason 'process_job_cleanup_failed'
    if ($preservedCleanupFailure.failure_reason -cne 'process_job_not_empty' -or
        $preservedCleanupFailure.cleanup_failure_reason -cne 'process_job_cleanup_failed' -or
        $primaryCleanupFailure.failure_reason -cne 'process_job_cleanup_failed' -or
        $primaryCleanupFailure.cleanup_failure_reason) {
        throw 'Cleanup failures must preserve an earlier process failure reason and retain cleanup failure separately.'
    }
    $pickerProcess = [Diagnostics.Process]::GetCurrentProcess()
    $pickerHandle = [IntPtr]42
    $focusSamples = @(
        [pscustomobject]@{ Current = [pscustomobject]@{
            ProcessId = $pickerProcess.Id; ControlType = 'Edit'; AutomationId = '1148'; RootHandle = [IntPtr]42 } },
        [pscustomobject]@{ Current = [pscustomobject]@{
            ProcessId = $pickerProcess.Id; ControlType = 'Button'; AutomationId = 'other'; RootHandle = [IntPtr]42 } },
        [pscustomobject]@{ Current = [pscustomobject]@{
            ProcessId = $pickerProcess.Id + 1; ControlType = 'Edit'; AutomationId = 'address'; RootHandle = [IntPtr]42 } },
        [pscustomobject]@{ Current = [pscustomobject]@{
            ProcessId = $pickerProcess.Id; ControlType = 'Edit'; AutomationId = 'address'; RootHandle = [IntPtr]7 } },
        [pscustomobject]@{ Current = [pscustomobject]@{
            ProcessId = $pickerProcess.Id; ControlType = 'Edit'; AutomationId = 'address'; RootHandle = [IntPtr]::Zero } },
        [pscustomobject]@{ Current = [pscustomobject]@{
            ProcessId = $pickerProcess.Id; ControlType = 'Edit'; AutomationId = 'address'; RootHandle = [IntPtr]42 } }
    )
    $focusState = [pscustomobject]@{ calls = 0; samples = $focusSamples }
    $focusProbe = {
        $sample = $focusState.samples[[Math]::Min($focusState.calls, $focusState.samples.Count - 1)]
        $focusState.calls++
        $sample
    }.GetNewClosure()
    $foregroundProbe = { [IntPtr]42 }
    $rootProbe = { param($element, $processId) $element.Current.RootHandle }
    $address = Wait-FocusedPickerAddressEdit -Process $pickerProcess `
        -ExpectedSession $pickerProcess.SessionId -DialogHandle $pickerHandle -TimeoutSeconds 2 `
        -EditControlType 'Edit' -ReadFocus $focusProbe -ReadForeground $foregroundProbe -ReadRoot $rootProbe
    if ($address.Current.AutomationId -cne 'address' -or $focusState.calls -ne 6) {
        throw 'Folder address readiness accepted a filename, non-Edit, foreign focus, or wrong dialog root.'
    }
    Assert-Fails -Expected 'type=Edit, automation_id=1148' -Action {
        Wait-FocusedPickerAddressEdit -Process $pickerProcess `
            -ExpectedSession $pickerProcess.SessionId -DialogHandle $pickerHandle -TimeoutSeconds 0 `
            -EditControlType 'Edit' -ReadFocus { $focusSamples[0] } -ReadForeground $foregroundProbe
    }
    Assert-Fails -Expected 'lost foreground' -Action {
        Wait-FocusedPickerAddressEdit -Process $pickerProcess `
            -ExpectedSession $pickerProcess.SessionId -DialogHandle $pickerHandle -TimeoutSeconds 1 `
            -EditControlType 'Edit' -ReadFocus { throw 'Focus must not be sampled after foreground loss.' } `
            -ReadForeground { [IntPtr]7 }
    }
    Assert-Fails -Expected 'expected process or desktop session' -Action {
        Wait-FocusedPickerAddressEdit -Process $pickerProcess `
            -ExpectedSession ($pickerProcess.SessionId + 1) -DialogHandle $pickerHandle -TimeoutSeconds 1 `
            -EditControlType 'Edit' -ReadFocus { throw 'Focus must not be sampled after session loss.' } `
            -ReadForeground $foregroundProbe
    }
    $guiFailureDetail = [ordered]@{ error_detail = $null }
    try { throw [ComponentModel.Win32Exception]::new(5) }
    catch {
        Set-GuiSmokeFailureDetail -Row $guiFailureDetail -ErrorRecord $_
    }
    if ($guiFailureDetail.error_detail.exception_type -cne 'System.ComponentModel.Win32Exception' -or
        $guiFailureDetail.error_detail.native_error -ne 5 -or
        $guiFailureDetail.error_detail.message.Length -gt 1024) {
        throw 'GUI smoke failure details must preserve exception type and native error in a bounded record.'
    }
    $longGuiFailureDetail = [ordered]@{ error_detail = $null }
    try { throw [Exception]::new('x' * 2048) }
    catch {
        Set-GuiSmokeFailureDetail -Row $longGuiFailureDetail -ErrorRecord $_
    }
    if ($longGuiFailureDetail.error_detail.message.Length -ne 1024) {
        throw 'GUI smoke failure messages must be capped at 1024 characters.'
    }
    $languageFailureDetail = [ordered]@{ error_detail = $null }
    $languageEvidence = [ordered]@{
        schema_version = 1; stage = 'durable-preference-acknowledgement'
        target_command = 36898; expected_preference = 2
        first_post_enter = [ordered]@{ status = 'pending'; preference = 0 }
        last_post_enter = [ordered]@{ status = 'write failed'; preference = 0 }
    }
    $languageFailure = [InvalidOperationException]::new('input trace ' + ('x' * 2048))
    $languageFailure.Data['DarkReNamerLanguageMenuFailure'] = $languageEvidence
    try { throw [Exception]::new('wrapped language failure', $languageFailure) }
    catch {
        Set-GuiSmokeFailureDetail -Row $languageFailureDetail -ErrorRecord $_
    }
    if (($languageFailureDetail.error_detail.language_menu_failure | ConvertTo-Json -Depth 5 -Compress) -cne
        ($languageEvidence | ConvertTo-Json -Depth 5 -Compress) -or
        $languageFailureDetail.error_detail.message -cne 'wrapped language failure') {
        throw 'Language post-selection evidence must survive exception wrapping and message truncation.'
    }
    $directLanguageFailureDetail = [ordered]@{ error_detail = $null }
    try { throw $languageFailure }
    catch {
        Set-GuiSmokeFailureDetail -Row $directLanguageFailureDetail -ErrorRecord $_
    }
    if ($directLanguageFailureDetail.error_detail.message.Length -ne 1024 -or
        $directLanguageFailureDetail.error_detail.language_menu_failure.last_post_enter.status -cne 'write failed') {
        throw 'A long menu trace must not hide the final language save observation.'
    }
    if ($runnerText.Contains('maximumProcessIds') -or
        $runnerText.Contains('capacity = capacity * 2')) {
        throw 'The sole-process Job Object query must not retry a multi-PID snapshot with a larger buffer.'
    }
    $noCapturePaths = Resolve-JobBoundCapturePaths -BoundParameters ([ordered]@{})
    if ($null -ne $noCapturePaths.stdout_path -or $null -ne $noCapturePaths.stderr_path) {
        throw 'An unredirected process must receive null capture paths.'
    }
    $capturePathParameters = [ordered]@{
        StdoutPath = $true
        StderrPath = $true
    }
    $capturePaths = Resolve-JobBoundCapturePaths `
        -BoundParameters $capturePathParameters `
        -StdoutPath 'stdout.log' `
        -StderrPath 'stderr.log'
    if ($capturePaths.stdout_path -cne 'stdout.log' -or
        $capturePaths.stderr_path -cne 'stderr.log') {
        throw 'Redirected process capture paths were not retained.'
    }
    Assert-Fails {
        Resolve-JobBoundCapturePaths `
            -BoundParameters ([ordered]@{ StdoutPath = $true }) `
            -StdoutPath 'stdout.log'
    } 'both output paths'
    Assert-Fails {
        Resolve-JobBoundCapturePaths `
            -BoundParameters $capturePathParameters `
            -StdoutPath ' ' `
            -StderrPath 'stderr.log'
    } 'both output paths'
    $aclAwareDirectoryCalls = [regex]::Matches(
        $runnerText,
        [regex]::Escape('[System.IO.FileSystemAclExtensions]::CreateDirectory($security, $path)')
    ).Count
    if ($aclAwareDirectoryCalls -ne 2 -or
        $runnerText.IndexOf(
            '[IO.Directory]::CreateDirectory($path, $security)',
            [StringComparison]::Ordinal
        ) -ge 0) {
        throw 'Observer directories must use the .NET Core ACL-aware directory creation API.'
    }
    foreach ($flowFixtureContract in @(
        "if (`$RawEvidence -and [string]::IsNullOrWhiteSpace(`$FixtureParentRoot)) {",
        '$flowFixtureParent = if ($FixtureParentRoot) { $FixtureParentRoot } else { $caseRoot }',
        '-Parent $flowFixtureParent',
        "-Leaf 'production-flow-fixture'"
    )) {
        if ($runnerText.IndexOf($flowFixtureContract, [StringComparison]::Ordinal) -lt 0) {
            throw "The production flow fixture escaped the protected task parent: $flowFixtureContract"
        }
    }
    $tokenStatisticsStartIndex = $runnerText.IndexOf(
        'private struct TokenStatistics {',
        [StringComparison]::Ordinal
    )
    if ($tokenStatisticsStartIndex -lt 0) {
        throw 'The native TOKEN_STATISTICS structure declaration is missing.'
    }
    $tokenIdFieldIndex = $runnerText.IndexOf(
        'public Luid TokenId;',
        $tokenStatisticsStartIndex,
        [StringComparison]::Ordinal
    )
    $authenticationIdFieldIndex = $runnerText.IndexOf(
        'public Luid AuthenticationId;',
        $tokenStatisticsStartIndex,
        [StringComparison]::Ordinal
    )
    $expirationTimeFieldIndex = $runnerText.IndexOf(
        'public long ExpirationTime;',
        $tokenStatisticsStartIndex,
        [StringComparison]::Ordinal
    )
    if ($tokenIdFieldIndex -le $tokenStatisticsStartIndex -or
        $authenticationIdFieldIndex -le $tokenIdFieldIndex -or
        $expirationTimeFieldIndex -le $authenticationIdFieldIndex) {
        throw 'TOKEN_STATISTICS fields must match the native TokenId, AuthenticationId, ExpirationTime order.'
    }
    if ($runnerText.IndexOf(
        '-Parent $OutputRoot -Leaf ''production-flow-fixture''',
        [StringComparison]::Ordinal
    ) -ge 0) {
        throw 'The production flow fixture must remain outside the protected result directory.'
    }
    $assignIndex = $runnerText.IndexOf(
        'AssignProcessToJobObject(job, created.hProcess)',
        [StringComparison]::Ordinal
    )
    $createWithTokenIndex = $runnerText.IndexOf(
        'CreateProcessWithTokenW(observerToken, 0, filePath',
        [StringComparison]::Ordinal
    )
    $observerAuthenticationCaptureIndex = $runnerText.IndexOf(
        'observerAuthenticationId = ReadTokenStatistics(observerToken).AuthenticationId;',
        [StringComparison]::Ordinal
    )
    $observerDesktopCheckIndex = $runnerText.IndexOf(
        'DarkReNamerVmRunnerSecurity.AssertDefaultObserverDesktop();',
        [StringComparison]::Ordinal
    )
    $childTokenIndex = $runnerText.IndexOf(
        'RequireCreatedChild(created.hProcess, observerSession, observerUserSid, observerAuthenticationId)',
        [StringComparison]::Ordinal
    )
    $resumeIndex = $runnerText.IndexOf(
        'ResumeThread(created.hThread)',
        [StringComparison]::Ordinal
    )
    if ($observerDesktopCheckIndex -lt 0 -or
        $observerDesktopCheckIndex -ge $createWithTokenIndex -or
        $observerAuthenticationCaptureIndex -lt 0 -or
        $createWithTokenIndex -le $observerAuthenticationCaptureIndex -or
        $assignIndex -le $createWithTokenIndex -or
        $childTokenIndex -le $assignIndex -or $resumeIndex -le $childTokenIndex -or
        $runnerText.IndexOf('CREATE_BREAKAWAY_FROM_JOB', [StringComparison]::Ordinal) -ge 0 -or
        $runnerText.IndexOf('JOB_OBJECT_LIMIT_BREAKAWAY_OK', [StringComparison]::Ordinal) -ge 0 -or
        $runnerText.IndexOf('JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK', [StringComparison]::Ordinal) -ge 0) {
        throw 'The verified desktop and token must be checked before the suspended child enters its job.'
    }
    if ($runnerText.IndexOf(
        'startup.StartupInfo.lpDesktop =',
        [StringComparison]::Ordinal
    ) -ge 0) {
        throw 'The verified medium child must inherit the interactive task desktop.'
    }
    $attributeListInitIndex = $runnerText.IndexOf(
        'InitializeProcThreadAttributeList(IntPtr.Zero, 1, 0, ref attributeSize);',
        [StringComparison]::Ordinal
    )
    $attributeListGateIndex = $runnerText.LastIndexOf(
        'if (!elevatedObserver) {',
        $attributeListInitIndex,
        [StringComparison]::Ordinal
    )
    $handleListUpdateIndex = $runnerText.IndexOf(
        'new IntPtr(HANDLE_LIST_ATTRIBUTE), handleList,',
        $attributeListInitIndex,
        [StringComparison]::Ordinal
    )
    $mediumProbeStartIndex = $runnerText.IndexOf(
        'function Test-MediumObserverBoundary {',
        [StringComparison]::Ordinal
    )
    $mediumProbeEndIndex = $runnerText.IndexOf(
        'function Stop-JobBoundProcess {',
        $mediumProbeStartIndex,
        [StringComparison]::Ordinal
    )
    if ($attributeListInitIndex -lt 0 -or $attributeListGateIndex -lt 0 -or
        $attributeListInitIndex -le $attributeListGateIndex -or
        $handleListUpdateIndex -le $attributeListInitIndex -or
        $mediumProbeStartIndex -lt 0 -or $mediumProbeEndIndex -le $mediumProbeStartIndex) {
        throw 'The elevated token launch must avoid the inherited-handle attribute list.'
    }
    $mediumProbeSource = $runnerText.Substring(
        $mediumProbeStartIndex,
        $mediumProbeEndIndex - $mediumProbeStartIndex
    )
    $probeStageIndex = $mediumProbeSource.IndexOf(
        "[IO.FileMode]::CreateNew",
        [StringComparison]::Ordinal
    )
    $probeLaunchIndex = $mediumProbeSource.IndexOf(
        '-Arguments (''-NoLogo -NoProfile -NonInteractive -File "',
        [StringComparison]::Ordinal
    )
    if ($mediumProbeSource.IndexOf('-EncodedCommand', [StringComparison]::Ordinal) -ge 0 -or
        $mediumProbeSource.IndexOf("'.ps1'", [StringComparison]::Ordinal) -lt 0 -or
        $probeStageIndex -lt 0 -or $probeLaunchIndex -le $probeStageIndex) {
        throw 'The medium observer boundary script must be staged as a short -File launch.'
    }
    $shellWindowIndex = $runnerText.IndexOf(
        'IntPtr shellWindow = GetShellWindow();',
        [StringComparison]::Ordinal
    )
    $shellProcessIndex = $runnerText.IndexOf(
        'shellProcess = OpenProcess(',
        [StringComparison]::Ordinal
    )
    $shellImageIndex = $runnerText.IndexOf(
        'string imagePath = GetProcessImagePath(shellProcess);',
        [StringComparison]::Ordinal
    )
    $shellTokenIndex = $runnerText.IndexOf(
        'OpenProcessToken(shellProcess, desiredAccess, out shellToken)',
        [StringComparison]::Ordinal
    )
    $shellAuthenticationIndex = $runnerText.IndexOf(
        'SameLuid(linkedAuthenticationId, shellAuthenticationId)',
        [StringComparison]::Ordinal
    )
    $linkedAuthenticationReadIndex = $runnerText.IndexOf(
        'ReadTokenStatistics(linkedToken).AuthenticationId',
        [StringComparison]::Ordinal
    )
    $shellAuthenticationReadIndex = $runnerText.IndexOf(
        'Luid shellAuthenticationId = shellStatistics.AuthenticationId;',
        [StringComparison]::Ordinal
    )
    $duplicateShellTokenIndex = $runnerText.IndexOf(
        'DuplicateTokenEx(shellToken, desiredAccess, IntPtr.Zero,',
        [StringComparison]::Ordinal
    )
    $duplicateAuthenticationCheckIndex = $runnerText.IndexOf(
        'SameLuid(linkedAuthenticationId,',
        $duplicateShellTokenIndex,
        [StringComparison]::Ordinal
    )
    $duplicateTokenIdentityCheckIndex = $runnerText.IndexOf(
        'SameLuid(shellStatistics.TokenId, primaryStatistics.TokenId)',
        $duplicateShellTokenIndex,
        [StringComparison]::Ordinal
    )
    if ($shellWindowIndex -lt 0 -or $shellProcessIndex -le $shellWindowIndex -or
        $shellImageIndex -le $shellProcessIndex -or $shellTokenIndex -le $shellImageIndex -or
        $linkedAuthenticationReadIndex -le $shellTokenIndex -or
        $shellAuthenticationReadIndex -le $linkedAuthenticationReadIndex -or
        $shellAuthenticationIndex -le $shellAuthenticationReadIndex -or
        $duplicateShellTokenIndex -le $shellAuthenticationIndex -or
        $duplicateTokenIdentityCheckIndex -le $duplicateShellTokenIndex -or
        $duplicateAuthenticationCheckIndex -le $duplicateShellTokenIndex -or
        $runnerText.IndexOf('ReadTokenStatistics(current).AuthenticationId', [StringComparison]::Ordinal) -ge 0) {
        throw 'The medium observer must duplicate the verified interactive shell token and retain its logon binding.'
    }
    $suiteBudgetStartIndex = $runnerText.IndexOf(
        '$remainingSuiteOutputBytes = [long]$script:VmTestOutputSuiteLimitBytes',
        [StringComparison]::Ordinal
    )
    $perTestBudgetIndex = $runnerText.IndexOf(
        '$testOutputBudgetBytes = [Math]::Min(',
        $suiteBudgetStartIndex,
        [StringComparison]::Ordinal
    )
    $budgetedTestIndex = $runnerText.IndexOf(
        '-OutputBudgetBytes $testOutputBudgetBytes',
        $perTestBudgetIndex,
        [StringComparison]::Ordinal
    )
    $suiteBudgetDecreaseIndex = $runnerText.IndexOf(
        '$remainingSuiteOutputBytes -= $testOutputBytes',
        $budgetedTestIndex,
        [StringComparison]::Ordinal
    )
    if ($suiteBudgetStartIndex -lt 0 -or $perTestBudgetIndex -le $suiteBudgetStartIndex -or
        $budgetedTestIndex -le $perTestBudgetIndex -or
        $suiteBudgetDecreaseIndex -le $budgetedTestIndex) {
        throw 'Each guest test must receive and consume the remaining suite output budget before another test starts.'
    }
    if ($runnerText.IndexOf(
        'journal_after = [ordered]@{ entries = @() }',
        [StringComparison]::Ordinal
    ) -ge 0) {
        throw 'Candidate cleanup must not serialize an unobserved journal as an empty inventory.'
    }
    foreach ($requiredRawSource in @(
        'GetFileInformationByHandleEx(',
        'information.VolumeSerialNumber.ToString("x16")',
        'FormatFileIdNumeric(information.FileId.LowPart, information.FileId.HighPart)',
        'Get-VmAutomatedCanonicalRootPath -Path $FixtureRoot',
        'product_type = [int]$operatingSystem.ProductType',
        'root_identity = Get-FullFileIdentity -Path $rootPath',
        'is_elevated = [bool][DarkReNamerVmNative]::IsProcessElevated',
        'input_desktop_active = $desktopAvailable',
        'high_contrast_flags = [long][DarkReNamerVmNative]::GetHighContrastFlags()'
        "exit_method = 'normal-close'"
        "exit_method = 'forced-termination'"
        "`$result['raw_cleanup'] = [ordered]@{"
        'Get-VmAutomatedOwnedProcessCleanupObservation'
        'owned_processes_observation_error'
        "'owned_process_cleanup_observation_failed'"
        '-RawEvidence:$candidateLane'
    )) {
        if ($runnerText.IndexOf($requiredRawSource, [StringComparison]::Ordinal) -lt 0) {
            throw "The shared VM-Automated raw contract is missing '$requiredRawSource'."
        }
    }
    $guestFinalizerAst = [Management.Automation.Language.Parser]::ParseInput(
        $runnerText, [ref]$null, [ref]$null
    )
    $guestEntryFunction = $guestFinalizerAst.Find({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Invoke-DrWindowsVmGuest'
    }, $true)
    $guestPublishingFinalizers = @($guestEntryFunction.FindAll({
        param($node)
        $node -is [Management.Automation.Language.TryStatementAst] -and
            $null -ne $node.Finally -and
            $node.Finally.Extent.Text.IndexOf(
                'Write-ResultDocument', [StringComparison]::Ordinal
            ) -ge 0
    }, $true))
    if ($guestPublishingFinalizers.Count -ne 1) {
        throw 'Expected one publishing finalizer in the Windows VM guest entrypoint.'
    }
    $guestFinalizerText = $guestPublishingFinalizers[0].Finally.Extent.Text
    $guestFinalizer = [scriptblock]::Create(
        $guestFinalizerText.Substring(1, $guestFinalizerText.Length - 2)
    )
    function Invoke-CoreGuestFinalizerFixture {
        param(
            [Parameter(Mandatory)][scriptblock] $Finalizer,
            [Parameter(Mandatory)][ValidateSet('passed', 'failed')][string] $InitialStatus,
            [AllowNull()][string] $InitialFailureReason
        )

        & {
            $caseRoot = Join-Path $temporaryRoot (
                'core-finalizer-' + [Guid]::NewGuid().ToString('N')
            )
            [void](New-Item -ItemType Directory -Path $caseRoot)
            $effectiveRuntimeRoot = Join-Path $caseRoot 'retained-runtime'
            [void](New-Item -ItemType Directory -Path $effectiveRuntimeRoot)
            $retainedPath = Join-Path $effectiveRuntimeRoot 'retained.txt'
            [IO.File]::WriteAllText($retainedPath, 'retain on incomplete inventory')
            $hasInitialFailure = -not [string]::IsNullOrEmpty($InitialFailureReason)
            $result = [ordered]@{
                status = $InitialStatus
                failure_reason = if ($hasInitialFailure) { $InitialFailureReason } else { $null }
                gui = $null
                raw_cleanup = $null
            }
            $candidateLane = $true
            $verified = [pscustomobject]@{ root = $caseRoot }
            $previousExecutionState = $null
            $desktopLock = $null
            $ledgerProbe = [ordered]@{ called = $false }
            $inventoryFailureMessage = 'injected core CIM cleanup failure'
            function Get-CimInstance {
                [CmdletBinding()]
                param([Parameter(Position = 0)][string] $ClassName)
                throw $inventoryFailureMessage
            }
            function Get-VmAutomatedJournalInventory { param($LocalAppData) @() }
            function Assert-AcceptanceProcessJobLedgerClosed {
                $ledgerProbe.called = $true
            }
            function Exit-TestExecutionState { param($Previous) }
            function Exit-DesktopTestLock { param($Lock) }

            $resultPath = Join-Path $caseRoot 'result.json'
            $script:protectedResultFixturePaths.Add($resultPath)
            Initialize-TrustedResultWriter -Root $verified.root
            . $Finalizer
            $publishedResult = [IO.File]::ReadAllText($resultPath) | ConvertFrom-Json

            [pscustomobject]@{
                result = $result
                result_published = (Test-Path -LiteralPath $resultPath -PathType Leaf)
                published_result = $publishedResult
                ledger_called = $ledgerProbe.called
                runtime_retained = (Test-Path -LiteralPath $effectiveRuntimeRoot -PathType Container)
                sentinel_retained = (Test-Path -LiteralPath $retainedPath -PathType Leaf)
                inventory_failure_message = $inventoryFailureMessage
            }
        }
    }
    $coreFailedResult = Invoke-CoreGuestFinalizerFixture `
        -Finalizer $guestFinalizer `
        -InitialStatus failed `
        -InitialFailureReason original_core_failure
    if (-not $coreFailedResult.result_published -or
        $coreFailedResult.published_result.status -cne 'failed' -or
        $coreFailedResult.published_result.failure_reason -cne 'original_core_failure' -or
        $null -ne $coreFailedResult.published_result.raw_cleanup.owned_processes_after -or
        $coreFailedResult.published_result.raw_cleanup.owned_processes_observation_error.message -cne
            $coreFailedResult.inventory_failure_message -or
        -not $coreFailedResult.runtime_retained -or
        -not $coreFailedResult.sentinel_retained -or
        $coreFailedResult.ledger_called) {
        throw 'The core finalizer did not publish and retain evidence after an unobserved inventory.'
    }
    $corePassingResult = Invoke-CoreGuestFinalizerFixture `
        -Finalizer $guestFinalizer `
        -InitialStatus passed `
        -InitialFailureReason $null
    if (-not $corePassingResult.result_published -or
        $corePassingResult.published_result.status -cne 'failed' -or
        $corePassingResult.published_result.failure_reason -cne
            'owned_process_cleanup_observation_failed' -or
        $null -ne $corePassingResult.published_result.raw_cleanup.owned_processes_after -or
        $corePassingResult.published_result.raw_cleanup.owned_processes_observation_error.message -cne
            $corePassingResult.inventory_failure_message -or
        -not $corePassingResult.runtime_retained -or
        -not $corePassingResult.sentinel_retained -or
        $corePassingResult.ledger_called) {
        throw 'The core finalizer did not fail closed after an unobserved inventory.'
    }
    $accountingScript = Join-Path $valid.root 'accounting-grace.ps1'
    $accountingStdoutPath = Join-Path $valid.root 'accounting-grace.stdout.log'
    $accountingStderrPath = Join-Path $valid.root 'accounting-grace.stderr.log'
    [IO.File]::WriteAllText(
        $accountingScript,
        'Start-Sleep -Milliseconds 75',
        [Text.UTF8Encoding]::new($false)
    )
    [IO.File]::WriteAllBytes($accountingStdoutPath, [byte[]]@())
    [IO.File]::WriteAllBytes($accountingStderrPath, [byte[]]@())
    $accountingStartInfo = [Diagnostics.ProcessStartInfo]::new((Get-Process -Id $PID).Path)
    $accountingStartInfo.UseShellExecute = $false
    $accountingStartInfo.CreateNoWindow = $true
    $accountingStartInfo.WorkingDirectory = $valid.root
    [void]$accountingStartInfo.ArgumentList.Add('-NoLogo')
    [void]$accountingStartInfo.ArgumentList.Add('-NoProfile')
    [void]$accountingStartInfo.ArgumentList.Add('-NonInteractive')
    [void]$accountingStartInfo.ArgumentList.Add('-File')
    [void]$accountingStartInfo.ArgumentList.Add($accountingScript)
    $accountingProcess = $null
    try {
        $accountingProcess = [Diagnostics.Process]::Start($accountingStartInfo)
        $accountingOwner = [pscustomobject]@{
            active_processes = 1
            sole_active_process_id = [long]$accountingProcess.Id
            LastProcessListAssigned = [uint32]1
            LastProcessListListed = [uint32]1
            LastProcessListError = 0
            process_list_queries = 0
            hold_active_processes = $false
            throw_on_process_list = $false
            OutputLimitExceeded = $false
        }
        Add-Member -InputObject $accountingOwner -MemberType ScriptProperty -Name ActiveProcessCount -Value { [int]$this.active_processes } -Force
        Add-Member -InputObject $accountingOwner -MemberType ScriptMethod -Name WaitForEmpty -Value {
            param([int] $Milliseconds)
            if ($this.active_processes -gt 0 -and -not $this.hold_active_processes) {
                Start-Sleep -Milliseconds 25
                $this.active_processes = 0
            }
            return $this.active_processes -eq 0
        } -Force
        Add-Member -InputObject $accountingOwner -MemberType ScriptMethod -Name GetSoleActiveProcessId -Value {
            $this.process_list_queries++
            if ($this.throw_on_process_list) {
                $this.LastProcessListError = 5
                throw [ComponentModel.Win32Exception]::new(5)
            }
            return [long]$this.sole_active_process_id
        } -Force
        Add-Member -InputObject $accountingOwner -MemberType ScriptMethod -Name WaitForCapture -Value { param([int] $Milliseconds) } -Force
        Add-Member -InputObject $accountingOwner -MemberType ScriptMethod -Name Terminate -Value { $this.active_processes = 0 } -Force
        Add-Member -InputObject $accountingOwner -MemberType ScriptMethod -Name CloseJob -Value { return $true } -Force
        $accountingState = [pscustomobject]@{
            process = $accountingProcess
            owner = $accountingOwner
            aggregate_output_limit_bytes = [long]4096
            job_active_processes_at_primary_exit = $null
            job_process_snapshot = $null
            job_had_survivors = $false
            job_forced_termination = $false
            job_active_processes_at_close = $null
            job_empty = $false
            job_closed = $false
            job_capture_complete = $false
        }
        $accountingResult = Wait-JobBoundProcessWithOutputLimit -State $accountingState -StdoutPath $accountingStdoutPath -StderrPath $accountingStderrPath -TimeoutSeconds 10
        if ($accountingResult.failure_reason -or
            $accountingResult.active_processes_at_primary_exit -ne 1 -or
            $accountingOwner.ActiveProcessCount -ne 0 -or
            $accountingState.job_had_survivors -or
            $accountingResult.process_job_snapshot.primary_pid -ne $accountingProcess.Id -or
            $accountingResult.process_job_snapshot.sole_pid -ne $accountingProcess.Id -or
            $accountingResult.process_job_snapshot.assigned -ne 1 -or
            $accountingResult.process_job_snapshot.listed -ne 1 -or
            $accountingResult.process_job_snapshot.active_after_grace -ne 0) {
            throw 'A transient Job Object accounting delay was classified as a surviving process.'
        }
        if (-not (Close-JobBoundProcess -State $accountingState)) {
            throw 'The process job did not close cleanly after accounting settled.'
        }
        $accountingOwner.active_processes = 1
        $accountingOwner.sole_active_process_id = 0
        $accountingOwner.LastProcessListListed = [uint32]0
        $emptyListAccountingState = [pscustomobject]@{
            process = $accountingProcess
            owner = $accountingOwner
            aggregate_output_limit_bytes = [long]4096
            job_active_processes_at_primary_exit = $null
            job_process_snapshot = $null
            job_had_survivors = $false
            job_forced_termination = $false
            job_active_processes_at_close = $null
            job_empty = $false
            job_closed = $false
            job_capture_complete = $false
        }
        $emptyListAccountingResult = Wait-JobBoundProcessWithOutputLimit `
            -State $emptyListAccountingState `
            -StdoutPath $accountingStdoutPath `
            -StderrPath $accountingStderrPath `
            -TimeoutSeconds 10
        if ($emptyListAccountingResult.failure_reason -or
            $emptyListAccountingResult.active_processes_at_primary_exit -ne 1 -or
            $accountingOwner.ActiveProcessCount -ne 0 -or
            $emptyListAccountingState.job_had_survivors -or
            $emptyListAccountingResult.process_job_snapshot.sole_pid -ne 0 -or
            $emptyListAccountingResult.process_job_snapshot.assigned -ne 1 -or
            $emptyListAccountingResult.process_job_snapshot.listed -ne 0 -or
            $emptyListAccountingResult.process_job_snapshot.active_after_grace -ne 0) {
            throw 'An empty live PID snapshot during Job Object accounting lag was classified as a survivor.'
        }
        if (-not (Close-JobBoundProcess -State $emptyListAccountingState)) {
            throw 'The process job did not close cleanly after an empty accounting snapshot.'
        }
        $accountingOwner.active_processes = 1
        $accountingOwner.throw_on_process_list = $true
        $queryErrorAccountingState = [pscustomobject]@{
            process = $accountingProcess
            owner = $accountingOwner
            aggregate_output_limit_bytes = [long]4096
            job_active_processes_at_primary_exit = $null
            job_process_snapshot = $null
            job_had_survivors = $false
            job_forced_termination = $false
            job_active_processes_at_close = $null
            job_empty = $false
            job_closed = $false
            job_capture_complete = $false
        }
        $queryErrorMessage = $null
        try {
            [void](Wait-JobBoundProcessWithOutputLimit `
                -State $queryErrorAccountingState `
                -StdoutPath $accountingStdoutPath `
                -StderrPath $accountingStderrPath `
                -TimeoutSeconds 10)
        }
        catch { $queryErrorMessage = $_.Exception.Message }
        $accountingOwner.active_processes = 0
        $accountingOwner.throw_on_process_list = $false
        if (-not $queryErrorMessage -or
            $queryErrorAccountingState.job_process_snapshot.primary_pid -ne $accountingProcess.Id -or
            $queryErrorAccountingState.job_process_snapshot.sole_pid -ne $null -or
            $queryErrorAccountingState.job_process_snapshot.query_error -ne 5) {
            throw 'An unexpected Job Object query error was not retained in the process snapshot.'
        }
        if (-not (Close-JobBoundProcess -State $queryErrorAccountingState)) {
            throw 'The process job did not close after the query-error fixture settled.'
        }
        $zeroActiveAccountingState = [pscustomobject]@{
            process = $accountingProcess
            owner = $accountingOwner
            aggregate_output_limit_bytes = [long]4096
            job_active_processes_at_primary_exit = $null
            job_process_snapshot = $null
            job_had_survivors = $false
            job_forced_termination = $false
            job_active_processes_at_close = $null
            job_empty = $false
            job_closed = $false
            job_capture_complete = $false
        }
        $zeroActiveAccountingResult = Wait-JobBoundProcessWithOutputLimit `
            -State $zeroActiveAccountingState `
            -StdoutPath $accountingStdoutPath `
            -StderrPath $accountingStderrPath `
            -TimeoutSeconds 10
        if ($zeroActiveAccountingResult.failure_reason -or
            $zeroActiveAccountingResult.active_processes_at_primary_exit -ne 0 -or
            $null -ne $zeroActiveAccountingResult.process_job_snapshot -or
            $accountingOwner.process_list_queries -ne 3 -or
            $zeroActiveAccountingState.job_had_survivors) {
            throw 'A zero Job Object active count must not be treated as a missing PID snapshot.'
        }
        if (-not (Close-JobBoundProcess -State $zeroActiveAccountingState)) {
            throw 'The process job did not close cleanly after a zero active count.'
        }
        $accountingOwner.active_processes = 1
        $accountingOwner.sole_active_process_id = [long]($accountingProcess.Id + 1000000)
        $accountingOwner.LastProcessListAssigned = [uint32]1
        $accountingOwner.LastProcessListListed = [uint32]1
        $differentPidAccountingState = [pscustomobject]@{
            process = $accountingProcess
            owner = $accountingOwner
            aggregate_output_limit_bytes = [long]4096
            job_active_processes_at_primary_exit = $null
            job_process_snapshot = $null
            job_had_survivors = $false
            job_active_processes_at_stop = $null
            job_forced_termination = $false
            job_active_processes_at_close = $null
            job_empty = $false
            job_closed = $false
            job_capture_complete = $false
        }
        $differentPidAccountingResult = Wait-JobBoundProcessWithOutputLimit `
            -State $differentPidAccountingState `
            -StdoutPath $accountingStdoutPath `
            -StderrPath $accountingStderrPath `
            -TimeoutSeconds 10
        if ($differentPidAccountingResult.failure_reason -or
            $differentPidAccountingResult.active_processes_at_primary_exit -ne 1 -or
            $accountingOwner.ActiveProcessCount -ne 0 -or
            $differentPidAccountingState.job_had_survivors -or
            $differentPidAccountingResult.process_job_snapshot.primary_pid -ne $accountingProcess.Id -or
            $differentPidAccountingResult.process_job_snapshot.sole_pid -eq $accountingProcess.Id -or
            $differentPidAccountingResult.process_job_snapshot.active_after_grace -ne 0) {
            throw 'A different sole process PID that exits during accounting grace was classified as a survivor.'
        }
        if (-not (Close-JobBoundProcess -State $differentPidAccountingState)) {
            throw 'The process job did not close after a different PID settled.'
        }
        $accountingOwner.active_processes = 1
        $accountingOwner.hold_active_processes = $true
        $accountingOwner.sole_active_process_id = [long]($accountingProcess.Id + 1000001)
        $persistentPidAccountingState = [pscustomobject]@{
            process = $accountingProcess
            owner = $accountingOwner
            aggregate_output_limit_bytes = [long]4096
            job_active_processes_at_primary_exit = $null
            job_process_snapshot = $null
            job_had_survivors = $false
            job_active_processes_at_stop = $null
            job_forced_termination = $false
            job_active_processes_at_close = $null
            job_empty = $false
            job_closed = $false
            job_capture_complete = $false
        }
        $persistentPidAccountingResult = Wait-JobBoundProcessWithOutputLimit `
            -State $persistentPidAccountingState `
            -StdoutPath $accountingStdoutPath `
            -StderrPath $accountingStderrPath `
            -TimeoutSeconds 10
        $accountingOwner.hold_active_processes = $false
        if ($persistentPidAccountingResult.failure_reason -ne 'process_job_not_empty' -or
            $persistentPidAccountingResult.process_job_snapshot.primary_pid -ne $accountingProcess.Id -or
            $persistentPidAccountingResult.process_job_snapshot.sole_pid -eq $accountingProcess.Id -or
            $persistentPidAccountingResult.process_job_snapshot.active_after_grace -ne 1 -or
            -not $persistentPidAccountingState.job_had_survivors -or
            -not $persistentPidAccountingState.job_forced_termination -or
            $accountingOwner.ActiveProcessCount -ne 0) {
            throw 'A different sole process PID that survives accounting grace was not terminated and reported.'
        }
        [void](Close-JobBoundProcess -State $persistentPidAccountingState)
        if (-not $persistentPidAccountingState.job_closed -or
            -not $persistentPidAccountingState.job_empty -or
            $persistentPidAccountingState.job_active_processes_at_close -ne 0) {
            throw 'The process job did not close after the persistent PID was terminated.'
        }
    }
    finally {
        if ($null -ne $accountingProcess) {
            try {
                $accountingProcess.Refresh()
                if (-not $accountingProcess.HasExited) {
                    $accountingProcess.Kill()
                    [void]$accountingProcess.WaitForExit(5000)
                }
            }
            catch {}
            $accountingProcess.Dispose()
        }
    }
    if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
        Initialize-NativeCapture
        if (-not ('DarkReNamerVmRunnerSecurityProbe' -as [type])) {
            Add-Type @'
using System;
using System.Runtime.InteropServices;

public static class DarkReNamerVmRunnerSecurityProbe {
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern IntPtr OpenProcess(uint access, bool inherit, uint processId);
    [DllImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool CloseHandle(IntPtr handle);
    public static int LastError { get { return Marshal.GetLastWin32Error(); } }
}
'@
        }
        $securityHelperScript = Join-Path $valid.root 'runner-security-helper.ps1'
        $securityHelperPidPath = Join-Path $valid.root 'runner-security-helper.pid'
        $securityHelperReleasePath = Join-Path $valid.root 'runner-security-helper.release'
        $productionProcessModule = Join-Path $toolingScriptsRoot 'modules/powershell/guest-process.ps1'
        [IO.File]::WriteAllText(
            $securityHelperScript,
            @'
param([string] $PidPath, [string] $ReleasePath, [string] $ProcessModule)
. $ProcessModule
Protect-CurrentRunnerProcess
[IO.File]::WriteAllText($PidPath, [string]$PID)
while (-not [IO.File]::Exists($ReleasePath)) { Start-Sleep -Milliseconds 50 }
'@,
            [Text.UTF8Encoding]::new($false)
        )
        $securityHelperProcess = Start-Process `
            -FilePath (Get-Process -Id $PID).Path `
            -ArgumentList (
                '-NoLogo -NoProfile -NonInteractive -File "' + $securityHelperScript +
                '" "' + $securityHelperPidPath + '" "' + $securityHelperReleasePath +
                '" "' + $productionProcessModule + '"'
            ) `
            -PassThru
        try {
            $pidWait = [Diagnostics.Stopwatch]::StartNew()
            while (-not (Test-Path -LiteralPath $securityHelperPidPath) -and
                $pidWait.Elapsed.TotalSeconds -lt 20) {
                Start-Sleep -Milliseconds 50
            }
            if (-not (Test-Path -LiteralPath $securityHelperPidPath)) {
                throw 'The process-DACL helper did not publish its process id.'
            }
            $protectedRunnerPid = [int][IO.File]::ReadAllText($securityHelperPidPath)
            $probePrincipal = [Security.Principal.WindowsPrincipal]::new(
                [Security.Principal.WindowsIdentity]::GetCurrent()
            )
            $probeIsAdministrator = $probePrincipal.IsInRole(
                [Security.Principal.WindowsBuiltInRole]::Administrator
            )
            if ($probeIsAdministrator) {
                Write-Host 'Administrator token detected; verifying BUILTIN\Administrators grants. Same-user denial is not tested in this context.'
            }
            foreach ($requestedAccess in @(0x00000001, 0x00000010, 0x00040000)) {
                $probeHandle = [DarkReNamerVmRunnerSecurityProbe]::OpenProcess(
                    [uint32]$requestedAccess, $false, [uint32]$protectedRunnerPid
                )
                if ($probeIsAdministrator) {
                    if ($probeHandle -eq [IntPtr]::Zero) {
                        $requestedAccessHex = '{0:x}' -f $requestedAccess
                        throw "The enabled Administrator token was denied protected runner access 0x$requestedAccessHex granted to BUILTIN\Administrators."
                    }
                    [void][DarkReNamerVmRunnerSecurityProbe]::CloseHandle($probeHandle)
                    continue
                }
                if ($probeHandle -ne [IntPtr]::Zero) {
                    [void][DarkReNamerVmRunnerSecurityProbe]::CloseHandle($probeHandle)
                    $requestedAccessHex = '{0:x}' -f $requestedAccess
                    throw "The non-administrator same-user process opened protected runner access 0x$requestedAccessHex."
                }
                $probeError = [DarkReNamerVmRunnerSecurityProbe]::LastError
                if ($probeError -ne 5) {
                    throw ('The protected runner access check returned Win32 error {0}.' -f
                        $probeError)
                }
            }
        }
        finally {
            [IO.File]::WriteAllText($securityHelperReleasePath, 'release')
            if (-not $securityHelperProcess.WaitForExit(10000)) {
                $securityHelperProcess.Kill()
                [void]$securityHelperProcess.WaitForExit(10000)
                throw 'The process-DACL helper did not exit after release.'
            }
            $securityHelperProcess.Dispose()
        }

        $trustedResultRoot = Join-Path $valid.root 'trusted-result'
        $testSid = [Security.Principal.WindowsIdentity]::GetCurrent().User
        $testRootSecurity = [Security.AccessControl.DirectorySecurity]::new()
        $testRootSecurity.SetAccessRuleProtection($true, $false)
        $testRootSecurity.SetOwner($testSid)
        $testLocalRights = [Security.AccessControl.FileSystemRights]::ReadAndExecute -bor
            [Security.AccessControl.FileSystemRights]::WriteData -bor
            [Security.AccessControl.FileSystemRights]::AppendData -bor
            [Security.AccessControl.FileSystemRights]::WriteAttributes -bor
            [Security.AccessControl.FileSystemRights]::WriteExtendedAttributes
        $testRootSecurity.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
            $testSid, $testLocalRights,
            [Security.AccessControl.AccessControlType]::Allow
        ))
        $testRootSecurity.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
            $testSid,
            [Security.AccessControl.FileSystemRights]::Modify,
            [Security.AccessControl.InheritanceFlags]::ContainerInherit -bor
                [Security.AccessControl.InheritanceFlags]::ObjectInherit,
            [Security.AccessControl.PropagationFlags]::InheritOnly,
            [Security.AccessControl.AccessControlType]::Allow
        ))
        [void][System.IO.FileSystemAclExtensions]::CreateDirectory($testRootSecurity, $trustedResultRoot)
        $trustedResultPath = Join-Path $trustedResultRoot 'result.json'
        $script:protectedResultFixturePaths.Add($trustedResultPath)
        if (Test-Path -LiteralPath $trustedResultPath) {
            throw 'The direct trusted result fixture must begin without a result file.'
        }
        Initialize-TrustedResultWriter -Root $trustedResultRoot
        if (-not (Test-Path -LiteralPath $trustedResultPath -PathType Leaf)) {
            throw 'The direct trusted result writer did not atomically create its missing destination.'
        }
        $readBlockedByShare = $false
        $contendingReader = $null
        try {
            # Read is allowed by the protected DACL; exclusive sharing must fail.
            $contendingReader = [IO.File]::Open(
                $trustedResultPath, [IO.FileMode]::Open,
                [IO.FileAccess]::Read, [IO.FileShare]::None
            )
        }
        catch [IO.IOException] {
            if (($_.Exception.HResult -band 0xffff) -ne 32) { throw }
            $readBlockedByShare = $true
        }
        finally {
            if ($null -ne $contendingReader) { $contendingReader.Dispose() }
        }
        if (-not $readBlockedByShare) {
            throw 'The retained result handle allowed an exclusive same-user reader.'
        }
        Write-ResultDocument -Root $trustedResultRoot -Result ([ordered]@{
            schema_version = 1
            status = 'failed'
            failure_reason = 'security_test'
        })
        $trustedResult = [IO.File]::ReadAllText($trustedResultPath) | ConvertFrom-Json
        if ($trustedResult.status -cne 'failed' -or
            $trustedResult.failure_reason -cne 'security_test') {
            throw 'The trusted result writer did not persist its own final document.'
        }
        $writeBlockedByDacl = $false
        try {
            [IO.File]::WriteAllText($trustedResultPath, '{"status":"forged"}')
        }
        catch [UnauthorizedAccessException] {
            $writeBlockedByDacl = $true
        }
        if ($probeIsAdministrator -and $writeBlockedByDacl) {
            throw 'The enabled Administrator token was denied the trusted result file access granted to BUILTIN\Administrators.'
        }
        if (-not $probeIsAdministrator -and -not $writeBlockedByDacl) {
            throw 'The closed result file remained writable by the same user.'
        }
        $deleteBlockedByDacl = $false
        try {
            Remove-Item -LiteralPath $trustedResultPath -Force
        }
        catch [UnauthorizedAccessException] {
            $deleteBlockedByDacl = $true
        }
        if ($probeIsAdministrator -and $deleteBlockedByDacl) {
            throw 'The enabled Administrator token could not remove the trusted result file granted to BUILTIN\Administrators.'
        }
        if (-not $probeIsAdministrator -and -not $deleteBlockedByDacl) {
            throw 'The same user removed the trusted result through its bundle directory.'
        }

        $directExistingRoot = Join-Path $valid.root 'trusted-result-direct-existing'
        [void](New-Item -ItemType Directory -Path $directExistingRoot)
        $directExistingPath = Join-Path $directExistingRoot 'result.json'
        [IO.File]::WriteAllText($directExistingPath, '{}', [Text.UTF8Encoding]::new($false))
        Assert-Win32Failure -NativeErrorCode 80 `
            -Label 'Direct existing trusted result creation' `
            -Action {
            Initialize-TrustedResultWriter -Root $directExistingRoot
        }

        $managedResultRoot = Join-Path $valid.root 'trusted-result-managed'
        [void](New-Item -ItemType Directory -Path $managedResultRoot)
        $managedResultPath = Join-Path $managedResultRoot 'result.json'
        $script:protectedResultFixturePaths.Add($managedResultPath)
        [IO.File]::WriteAllText($managedResultPath, '{}', [Text.UTF8Encoding]::new($false))
        $managedIdentityBefore = Get-FullFileIdentity -Path $managedResultPath
        $missingManagedResultPath = Join-Path $managedResultRoot 'missing-result.json'
        $previousElevatedObserver = [Environment]::GetEnvironmentVariable(
            'DARKRENAMER_VM_ELEVATED_OBSERVER'
        )
        $previousTrustedResultPath = [Environment]::GetEnvironmentVariable(
            'DARKRENAMER_VM_TRUSTED_RESULT_PATH'
        )
        try {
            [Environment]::SetEnvironmentVariable('DARKRENAMER_VM_ELEVATED_OBSERVER', '1')
            [Environment]::SetEnvironmentVariable(
                'DARKRENAMER_VM_TRUSTED_RESULT_PATH', $missingManagedResultPath
            )
            Assert-Win32Failure -NativeErrorCode 2 `
                -Label 'Managed missing trusted result open' `
                -Action {
                    Initialize-TrustedResultWriter `
                        -Root $managedResultRoot `
                        -Path $missingManagedResultPath
            }
            [Environment]::SetEnvironmentVariable(
                'DARKRENAMER_VM_TRUSTED_RESULT_PATH', $managedResultPath
            )
            Initialize-TrustedResultWriter -Root $managedResultRoot
            Write-ResultDocument -Root $managedResultRoot -Result ([ordered]@{
                schema_version = 1
                status = 'failed'
                failure_reason = 'managed_security_test'
            })
            $managedResult = [IO.File]::ReadAllText($managedResultPath) | ConvertFrom-Json
            if ($managedResult.failure_reason -cne 'managed_security_test') {
                throw 'The managed trusted result writer did not use its controller-created destination.'
            }
            $managedIdentityAfter = Get-FullFileIdentity -Path $managedResultPath
            if ($managedIdentityAfter.volume_serial -cne $managedIdentityBefore.volume_serial -or
                $managedIdentityAfter.file_id -cne $managedIdentityBefore.file_id) {
                throw 'The managed trusted result writer replaced its controller-created file identity.'
            }
        }
        finally {
            [Environment]::SetEnvironmentVariable(
                'DARKRENAMER_VM_TRUSTED_RESULT_PATH', $previousTrustedResultPath
            )
            [Environment]::SetEnvironmentVariable(
                'DARKRENAMER_VM_ELEVATED_OBSERVER', $previousElevatedObserver
            )
        }

        $numericFileId = [DarkReNamerVmNative]::FormatFileIdNumeric(
            [Convert]::ToUInt64('0706050403020100', 16),
            [Convert]::ToUInt64('0f0e0d0c0b0a0908', 16)
        )
        if ($numericFileId -cne '0f0e0d0c0b0a09080706050403020100') {
            throw 'FILE_ID_128 was not encoded as the product u128 numeric value.'
        }
        $identityRoot = Join-Path $valid.root 'full-identity'
        [void](New-Item -ItemType Directory -Path $identityRoot)
        $identityFile = Join-Path $identityRoot 'fixture.txt'
        [IO.File]::WriteAllText($identityFile, 'identity fixture')
        $directoryIdentity = Get-FullFileIdentity -Path $identityRoot
        $fileIdentity = Get-FullFileIdentity -Path $identityFile
        foreach ($observed in @($directoryIdentity, $fileIdentity)) {
            if ($observed.volume_serial -cnotmatch '^[0-9a-f]{16}$' -or
                $observed.file_id -cnotmatch '^[0-9a-f]{32}$') {
                throw 'FILE_ID_INFO did not retain its full lowercase numeric width.'
            }
        }
        if ($directoryIdentity.volume_serial -cne $fileIdentity.volume_serial -or
            $directoryIdentity.file_id -ceq $fileIdentity.file_id) {
            throw 'FILE_ID_INFO did not bind distinct entries on the same fixture volume.'
        }
        $rawFixture = Join-Path $valid.root 'raw-fixture'
        [void](New-Item -ItemType Directory -Path $rawFixture)
        $rawFile = Join-Path $rawFixture 'source.txt'
        [IO.File]::WriteAllText($rawFile, 'raw fixture')
        $rawCheckpoint = Get-VmAutomatedCheckpoint `
            -Phase initial -FixtureRoot $rawFixture `
            -LocalAppData (Join-Path $valid.root 'raw-localappdata')
        if (@($rawCheckpoint.fixture_entries).Count -ne 1 -or
            $rawCheckpoint.fixture_entries[0].name -cne 'source.txt' -or
            $rawCheckpoint.fixture_entries[0].kind -cne 'file' -or
            $rawCheckpoint.fixture_entries[0].file_identity.file_id -cne
                (Get-FullFileIdentity -Path $rawFile).file_id -or
            @($rawCheckpoint.journal_entries).Count -ne 0) {
            throw 'The raw checkpoint did not preserve complete fixture identity and journal state.'
        }

        $jobPowerShell = (Get-Process -Id $PID).Path
        $outputCapScript = Join-Path $valid.root 'job-output-cap.ps1'
        $outputCapStdout = Join-Path $valid.root 'job-output-cap.stdout.txt'
        $outputCapStderr = Join-Path $valid.root 'job-output-cap.stderr.txt'
        [IO.File]::WriteAllText(
            $outputCapScript,
            "[Console]::Out.Write(('x' * 4096))`nStart-Sleep -Seconds 30`n",
            [Text.UTF8Encoding]::new($false)
        )
        $savedChannelLimit = $script:VmTestOutputChannelLimitBytes
        $savedAggregateLimit = $script:VmTestOutputAggregateLimitBytes
        $outputCapState = $null
        try {
            $script:VmTestOutputChannelLimitBytes = 1024
            $script:VmTestOutputAggregateLimitBytes = 512
            $outputCapState = Start-JobBoundProcess `
                -FilePath $jobPowerShell `
                -Arguments ('-NoLogo -NoProfile -NonInteractive -File "' + $outputCapScript + '"') `
                -WorkingDirectory $valid.root `
                -StdoutPath $outputCapStdout `
                -StderrPath $outputCapStderr
            $outputCapResult = Wait-JobBoundProcessWithOutputLimit `
                -State $outputCapState `
                -StdoutPath $outputCapStdout `
                -StderrPath $outputCapStderr `
                -TimeoutSeconds 20
            if ($outputCapResult.failure_reason -cne 'output_limit_exceeded' -or
                $outputCapResult.stdout_bytes -gt 1024 -or
                $outputCapResult.stderr_bytes -gt 1024 -or
                $outputCapResult.stdout_bytes -gt (512 - $outputCapResult.stderr_bytes)) {
                throw 'The bounded process runtime did not terminate the job at its output cap.'
            }
        }
        finally {
            $script:VmTestOutputChannelLimitBytes = $savedChannelLimit
            $script:VmTestOutputAggregateLimitBytes = $savedAggregateLimit
            if ($null -ne $outputCapState -and -not $outputCapState.job_closed) {
                if ($outputCapState.owner.ActiveProcessCount -ne 0) {
                    Stop-JobBoundProcess -State $outputCapState
                }
                if (-not (Close-JobBoundProcess -State $outputCapState)) {
                    throw 'The output-cap Job Object did not close cleanly.'
                }
            }
        }

        $suiteBudgetBytes = [long]1536
        $remainingSuiteBytes = $suiteBudgetBytes
        $suiteBytesCaptured = [long]0
        $suiteRunCount = 0
        while ($remainingSuiteBytes -gt 0) {
            $testBudgetBytes = [Math]::Min([long]1024, $remainingSuiteBytes)
            $suiteStdoutPath = Join-Path $valid.root "suite-$suiteRunCount.stdout.txt"
            $suiteStderrPath = Join-Path $valid.root "suite-$suiteRunCount.stderr.txt"
            $suiteProcess = $null
            try {
                $suiteProcess = Start-JobBoundProcess `
                    -FilePath $jobPowerShell `
                    -Arguments ('-NoLogo -NoProfile -NonInteractive -File "' + $outputCapScript + '"') `
                    -WorkingDirectory $valid.root `
                    -StdoutPath $suiteStdoutPath `
                    -StderrPath $suiteStderrPath `
                    -AggregateOutputLimitBytes $testBudgetBytes
                $suiteResult = Wait-JobBoundProcessWithOutputLimit `
                    -State $suiteProcess `
                    -StdoutPath $suiteStdoutPath `
                    -StderrPath $suiteStderrPath `
                    -TimeoutSeconds 20
                $capturedForTest = $suiteResult.stdout_bytes + $suiteResult.stderr_bytes
                if ($suiteResult.failure_reason -cne 'output_limit_exceeded' -or
                    $capturedForTest -le 0 -or $capturedForTest -gt $testBudgetBytes) {
                    throw 'A test process exceeded its shrinking suite output allowance.'
                }
                $suiteBytesCaptured += $capturedForTest
                $remainingSuiteBytes -= $capturedForTest
                $suiteRunCount++
            }
            finally {
                if ($null -ne $suiteProcess -and -not $suiteProcess.job_closed) {
                    if ($suiteProcess.owner.ActiveProcessCount -ne 0) {
                        Stop-JobBoundProcess -State $suiteProcess
                    }
                    if (-not (Close-JobBoundProcess -State $suiteProcess)) {
                        throw 'A suite-budget Job Object did not close cleanly.'
                    }
                }
            }
        }
        if ($suiteBytesCaptured -ne $suiteBudgetBytes -or $suiteRunCount -ne 2) {
            throw 'The shrinking per-test output allowance did not cap the complete guest suite.'
        }
        $jobLedgerOutputRoot = Join-Path $valid.root 'rust-job-ledger-output'
        [void](New-Item -ItemType Directory -Path $jobLedgerOutputRoot)
        $savedJobLedger = $script:AcceptanceProcessJobCleanup
        $script:AcceptanceProcessJobCleanup = [Collections.Generic.List[object]]::new()
        try {
            $jobLedgerCountBefore = $script:AcceptanceProcessJobCleanup.Count
            $jobLedgerTest = [pscustomobject]@{
                file = Split-Path -Leaf $jobPowerShell
                name = 'rust-job-ledger-fixture'
                sha256 = Get-LowerSha256 -Path $jobPowerShell
            }
            # The real child rejects libtest arguments. Even a failed test must
            # retain its exact lifecycle and closed Job in the independent ledger.
            $jobLedgerRow = Invoke-RustTestBinary `
                -Test $jobLedgerTest `
                -Root (Split-Path -Parent $jobPowerShell) `
                -OutputRoot $jobLedgerOutputRoot `
                -RuntimeRoot $runtimeObservationRoot `
                -Index 98 `
                -TimeoutSeconds 20
            if ($jobLedgerRow.status -cne 'failed' -or -not $jobLedgerRow.job_cleanup -or
                $script:AcceptanceProcessJobCleanup.Count -ne ($jobLedgerCountBefore + 1)) {
                throw 'A launched Rust test must retain exactly one closed process-job record.'
            }
            $jobLedgerRecord = $script:AcceptanceProcessJobCleanup[$jobLedgerCountBefore]
            if ($jobLedgerRecord.pid -ne $jobLedgerRow.process_lifecycle.pid -or
                $jobLedgerRecord.process_start_time_utc_ticks -cne
                    $jobLedgerRow.process_lifecycle.start_time_utc_ticks -or
                $jobLedgerRecord.status -cne 'clean' -or
                -not $jobLedgerRecord.job_empty -or -not $jobLedgerRecord.job_closed -or
                -not $jobLedgerRecord.capture_complete) {
                throw 'The Rust test job record must match its exact lifecycle and closed capture.'
            }
        }
        finally { $script:AcceptanceProcessJobCleanup = $savedJobLedger }

        $exhaustedOutputRoot = Join-Path $valid.root 'exhausted-output'
        [void](New-Item -ItemType Directory -Path $exhaustedOutputRoot)
        $exhaustedSuiteRow = Invoke-RustTestBinary `
            -Test $valid.manifest.test_binaries[0] `
            -Root $valid.root `
            -OutputRoot $exhaustedOutputRoot `
            -RuntimeRoot $runtimeObservationRoot `
            -Index 99 `
            -TimeoutSeconds 1 `
            -OutputBudgetBytes 0
        if ($exhaustedSuiteRow.status -cne 'failed' -or
            $exhaustedSuiteRow.failure_reason -cne 'suite_output_limit_exceeded' -or
            -not $exhaustedSuiteRow.job_cleanup -or
            $exhaustedSuiteRow.stdout.bytes -ne 0 -or
            $exhaustedSuiteRow.stderr.bytes -ne 0) {
            throw 'An exhausted suite budget must record the remaining test without launching it.'
        }

        $descendantPidPath = Join-Path $valid.root 'job-descendant.pid'
        $descendantScript = Join-Path $valid.root 'job-descendant.ps1'
        $descendantStdoutPath = Join-Path $valid.root 'job-descendant.stdout.txt'
        $descendantStderrPath = Join-Path $valid.root 'job-descendant.stderr.txt'
        [IO.File]::WriteAllText(
            $descendantScript,
            ('$child = Start-Process -FilePath "$env:SystemRoot\System32\ping.exe" ' +
                '-ArgumentList @("-n","60","127.0.0.1") -WindowStyle Hidden -PassThru' +
                "`n[IO.File]::WriteAllText('" + $descendantPidPath.Replace("'", "''") +
                "', [string]`$child.Id)`n"),
            [Text.UTF8Encoding]::new($false)
        )
        $descendantState = Start-JobBoundProcess `
            -FilePath $jobPowerShell `
            -Arguments ('-NoLogo -NoProfile -NonInteractive -File "' + $descendantScript + '"') `
            -WorkingDirectory $valid.root `
            -StdoutPath $descendantStdoutPath `
            -StderrPath $descendantStderrPath
        try {
            if (-not $descendantState.process.WaitForExit(20000)) {
                throw 'The descendant-launching parent did not exit.'
            }
            $descendantPid = [int][IO.File]::ReadAllText($descendantPidPath)
            if ($null -eq (Get-Process -Id $descendantPid -ErrorAction SilentlyContinue)) {
                throw 'The outside-bundle descendant fixture did not remain active.'
            }
            $descendantWait = Wait-JobBoundProcessWithOutputLimit `
                -State $descendantState `
                -StdoutPath $descendantStdoutPath `
                -StderrPath $descendantStderrPath `
                -TimeoutSeconds 20
            if ($descendantWait.failure_reason -cne 'process_job_not_empty' -or
                $descendantWait.active_processes_at_primary_exit -le 0) {
                throw 'The primary-exit check did not record and terminate its active descendant immediately.'
            }
            if (Close-JobBoundProcess -State $descendantState) {
                throw 'Job cleanup reported success while an outside-bundle descendant remained.'
            }
            if ($null -ne (Get-Process -Id $descendantPid -ErrorAction SilentlyContinue)) {
                throw 'Closing the Job Object did not terminate its outside-bundle descendant.'
            }
        }
        finally {
            if (-not $descendantState.job_closed) {
                if ($descendantState.owner.ActiveProcessCount -ne 0) {
                    Stop-JobBoundProcess -State $descendantState
                }
                [void](Close-JobBoundProcess -State $descendantState)
            }
        }
    }
    else {
        Assert-Fails {
            Get-FullFileIdentity -Path $valid.root
        } 'requires Windows'
    }
    $originalCrashEnvironment = Get-ProductionCrashChildEnvironmentSnapshot
    try {
        $names = @($originalCrashEnvironment.Keys)
        if ($names.Count -ne 8) { throw 'The crash child environment snapshot omitted a controlled variable.' }
        for ($index = 0; $index -lt $names.Count; $index++) {
            $name = $names[$index]
            switch ($index % 3) {
                0 { [Environment]::SetEnvironmentVariable($name, [NullString]::Value, 'Process') }
                1 { [Environment]::SetEnvironmentVariable($name, '', 'Process') }
                2 { [Environment]::SetEnvironmentVariable($name, "fixture-$index", 'Process') }
            }
        }
        $fixtureCrashEnvironment = Get-ProductionCrashChildEnvironmentSnapshot
        Clear-ProductionCrashChildOptionalFlags
        $cleared = [Environment]::GetEnvironmentVariables('Process')
        foreach ($name in @(
            'DARKRENAMER_TEST_FORCE_ROLLBACK', 'DARKRENAMER_TEST_FAILURE_ROLLBACK',
            'DARKRENAMER_TEST_RECOVERY_MODE'
        )) {
            if ($cleared.Contains($name)) {
                throw "The actual crash child helper left optional flag $name present."
            }
        }
        foreach ($name in $names[0..4]) {
            if ($cleared.Contains($name) -ne $fixtureCrashEnvironment[$name].present -or
                ($fixtureCrashEnvironment[$name].present -and
                    [string]$cleared[$name] -cne $fixtureCrashEnvironment[$name].value)) {
                throw "Clearing crash child optional flags changed required variable $name."
            }
        }
        Restore-ProductionCrashChildEnvironmentSnapshot -Snapshot $fixtureCrashEnvironment
        $restoredCrashEnvironment = Get-ProductionCrashChildEnvironmentSnapshot
        foreach ($name in $names) {
            if ($restoredCrashEnvironment[$name].present -ne $fixtureCrashEnvironment[$name].present -or
                $restoredCrashEnvironment[$name].value -cne $fixtureCrashEnvironment[$name].value) {
                throw "Crash child environment restoration lost the original state of $name."
            }
        }
    }
    finally {
        Restore-ProductionCrashChildEnvironmentSnapshot -Snapshot $originalCrashEnvironment
    }
    $benchNames = @(
        'DARKRENAMER_BENCH_ROOT', 'DARKRENAMER_BENCH_ROOT_PRIVATE',
        'DARKRENAMER_BENCH_EVIDENCE_CLASS', 'DARKRENAMER_BENCH_MEDIA',
        'DARKRENAMER_BENCH_VARIANT', 'DARKRENAMER_BENCH_TOPOLOGY',
        'DARKRENAMER_BENCH_COUNT', 'DARKRENAMER_BENCH_ITERATION',
        'DARKRENAMER_BENCH_SOURCE_SHA'
    )
    $originalBenchEnvironment = [Environment]::GetEnvironmentVariables('Process')
    $shellProfile = $env:USERPROFILE
    try {
        $env:DARKRENAMER_STORAGE = 'profile'

        for ($index = 0; $index -lt $benchNames.Count; $index++) {
            switch ($index % 3) {
                0 { [Environment]::SetEnvironmentVariable($benchNames[$index], [NullString]::Value, 'Process') }
                1 { [Environment]::SetEnvironmentVariable($benchNames[$index], '', 'Process') }
                2 { [Environment]::SetEnvironmentVariable($benchNames[$index], "fixture-$index", 'Process') }
            }
        }
        $fixtureBenchEnvironment = [Environment]::GetEnvironmentVariables('Process')
        if ($fixtureBenchEnvironment.Contains($benchNames[0]) -or
            -not $fixtureBenchEnvironment.Contains($benchNames[2]) -or
            $fixtureBenchEnvironment[$benchNames[2]] -cne 'fixture-2') {
            throw 'The BENCH environment fixture lacks absent and populated states.'
        }
        $emptySupported = $fixtureBenchEnvironment.Contains($benchNames[1])
        if ($emptySupported -and [string]$fixtureBenchEnvironment[$benchNames[1]] -cne '') {
            throw 'The BENCH environment fixture did not retain an empty value.'
        }
        $assertBenchRestored = {
            $restored = [Environment]::GetEnvironmentVariables('Process')
            foreach ($name in $benchNames) {
                if ($restored.Contains($name) -ne $fixtureBenchEnvironment.Contains($name) -or
                    ($fixtureBenchEnvironment.Contains($name) -and
                        [string]$restored[$name] -cne [string]$fixtureBenchEnvironment[$name])) {
                    throw "The BENCH variable $name was not restored after isolation."
                }
            }
        }
        $failureRoot = Join-Path $valid.root 'bench-env-failure'
        [void](New-Item -ItemType Directory -Path $failureRoot)
        Assert-Fails {
            Invoke-WithIsolatedEnvironment -RuntimeRoot $failureRoot -Action {
                $isolated = [Environment]::GetEnvironmentVariables('Process')
                foreach ($name in $benchNames) {
                    if ($isolated.Contains($name)) {
                        throw "BENCH variable $name leaked into an ordinary test."
                    }
                }
                if ($env:USERPROFILE -cne $shellProfile -or $isolated.Contains('DARKRENAMER_STORAGE')) {
                    throw 'Isolation must retain the shell profile and clear profile enrollment.'
                }
                throw 'intentional BENCH action failure'
            }
        } 'intentional BENCH action failure'
        & $assertBenchRestored
        if ($env:DARKRENAMER_STORAGE -cne 'profile') { throw 'Enrollment option was not restored.' }

        $virtualRoot = Join-Path $valid.root 'bench-env-virtual'
        [void](New-Item -ItemType Directory -Path $virtualRoot)
        Invoke-WithIsolatedEnvironment `
            -RuntimeRoot $virtualRoot -VirtualExecutionCount 100 -VirtualExecutionIteration 0 `
            -VirtualExecutionSourceSha ('a' * 40) -Action {
                $isolated = [Environment]::GetEnvironmentVariables('Process')
                $expected = @{
                    'DARKRENAMER_BENCH_ROOT' = (Join-Path $virtualRoot 'temp')
                    'DARKRENAMER_BENCH_ROOT_PRIVATE' = '1'
                    'DARKRENAMER_BENCH_EVIDENCE_CLASS' = 'virtual-execution'
                    'DARKRENAMER_BENCH_MEDIA' = 'virtual'
                    'DARKRENAMER_BENCH_VARIANT' = 'baseline'
                    'DARKRENAMER_BENCH_TOPOLOGY' = 'same-parent'
                    'DARKRENAMER_BENCH_COUNT' = '100'
                    'DARKRENAMER_BENCH_ITERATION' = '0'
                    'DARKRENAMER_BENCH_SOURCE_SHA' = ('a' * 40)
                }
                foreach ($name in $benchNames) {
                    if (-not $isolated.Contains($name) -or
                        [string]$isolated[$name] -cne $expected[$name]) {
                        throw "Virtual execution did not isolate BENCH variable $name."
                    }
                }
            }
        & $assertBenchRestored
    }
    finally {
        foreach ($name in ($benchNames + 'DARKRENAMER_STORAGE')) {
            $value = if ($originalBenchEnvironment.Contains($name)) {
                [string]$originalBenchEnvironment[$name]
            } else { [NullString]::Value }
            [Environment]::SetEnvironmentVariable($name, $value, 'Process')
        }
    }
    $isolatedLocalAppData = Join-Path $valid.root 'isolated-localappdata'
    $isolatedJournalRoot = Join-Path (Join-Path $isolatedLocalAppData 'DarkReNamer') 'journal'
    [void](New-Item -ItemType Directory -Path $isolatedJournalRoot)
    [IO.File]::WriteAllBytes((Join-Path $isolatedJournalRoot 'runtime.lock'), [byte[]]@())
    Assert-NoJournalResidue -LocalAppData $isolatedLocalAppData
    [IO.File]::WriteAllBytes((Join-Path $isolatedJournalRoot 'active.drj'), [byte[]](1, 2, 3))
    Assert-Fails {
        Assert-NoJournalResidue -LocalAppData $isolatedLocalAppData
    } 'rename-journal residue'
    Remove-Item -LiteralPath (Join-Path $isolatedJournalRoot 'active.drj')
    $hostRunner = Join-Path $toolingScriptsRoot 'run-windows-vm-tests.ps1'
    $hostRunnerText = Get-DrTestCombinedPowerShellSource -Kind controller
    & {
        # Exercise the registration branch without creating a Windows task.
        $start = $hostRunnerText.IndexOf('$expectedRuntimeRoot = ', [StringComparison]::Ordinal)
        $end = $hostRunnerText.IndexOf('Assert-TaskInputPath -Path $runtimeRootFull', $start)
        $admit = [scriptblock]::Create($hostRunnerText.Substring($start, $end - $start).Replace(
            '[DarkReNamerVmOwnedRootGuard]::new($guestRootFull, $false)', '$fixtureGuard').Replace(
            '$global:DrVmOwnedRootRecords.guest', '$fixtureRecord'))
        $base = $valid.root
        $TaskName = 'rescue-fixture'
        $guestRootFull = Join-Path $base $TaskName
        $RuntimeRoot = Join-Path $guestRootFull 'runtime'
        $UserSid = 'fixture'
        $fixtureRecord = @{path=$guestRootFull; base_file_id='base'; file_id='root'; owner_sid='owner'; acl_sddl='acl'}
        $fixtureGuard = [pscustomobject]@{ closed=$false }
        $fixtureGuard | Add-Member ScriptMethod Assert { param($parent,$root)
            if ($parent -cne 'base' -or $root -cne 'root') { throw 'Changed root' }
        }
        $fixtureGuard | Add-Member ScriptMethod Security { @('owner','acl') }
        $fixtureGuard | Add-Member ScriptMethod Dispose { $this.closed = $true }
        function New-DrVmGuestDirectory {
            param($ParentPath,$Leaf,$UserSid)
            if ($fixtureGuard.closed -or $ParentPath -cne $guestRootFull -or $Leaf -cne 'runtime' -or
                $UserSid -cne 'fixture') { throw 'Wrong rescue creation scope' }
            [void](New-Item -ItemType Directory -Path $RuntimeRoot -ErrorAction Stop)
        }
        $TrustedResultLeaf = 'acceptance-result.json'
        & $admit
        if (Test-Path -LiteralPath $RuntimeRoot) { throw 'Normal task repaired a missing runtime.' }
        foreach ($TrustedResultLeaf in 'text-scale-rescue-result.json','high-contrast-rescue-result.json') {
            $fixtureGuard.closed = $false
            & $admit
            if (-not $fixtureGuard.closed -or -not (Test-Path -LiteralPath $RuntimeRoot)) { throw 'Missing rescue runtime.' }
            & $admit
            Remove-Item -LiteralPath $RuntimeRoot
        }
        $fixtureRecord.file_id = 'wrong'
        Assert-Fails $admit 'Changed root'
        $fixtureRecord.file_id = 'root'
        $fixtureRecord.acl_sddl = 'changed'
        Assert-Fails $admit 'parent security changed'
        $fixtureRecord.path = 'other'
        Assert-Fails $admit 'original guest root'
        $RuntimeRoot = $guestRootFull
        Assert-Fails $admit 'controller-created guest runtime directory'
    }
    $taskRegistrationMatches = [regex]::Matches(
        $hostRunnerText,
        '(?m)^\s+(?:\$registeredTask\s+=\s+)?Register-DrVmTask\s+`\s*$'
    )
    if ($taskRegistrationMatches.Count -ne 4) {
        throw 'Every Windows VM task registration must be enumerated by the controller contract test.'
    }
    $directPowerShellActions = [regex]::Matches(
        $hostRunnerText,
        '(?m)^\s+-Execute \$powerShell `\s*$'
    )
    if ($directPowerShellActions.Count -ne 4) {
        throw 'Core, UI, recovery, and rescue tasks must launch their verified PowerShell entrypoint directly.'
    }
    $rescueSource = Join-Path $toolingScriptsRoot 'modules/powershell/controller-rescue.ps1'
    $rescueTokens = $null
    $rescueErrors = $null
    $rescueAst = [Management.Automation.Language.Parser]::ParseFile($rescueSource, [ref]$rescueTokens, [ref]$rescueErrors)
    if ($rescueErrors.Count -ne 0) { throw 'The rescue task source did not parse.' }
    $rescueFunctions = @($rescueAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst]
    }, $true))
    $sharedRescue = @($rescueFunctions | Where-Object Name -CEQ 'Invoke-AcceptanceRescueTask')
    $rescueRegistrations = @($rescueAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.CommandAst] -and $node.GetCommandName() -ceq 'Register-DrVmTask'
    }, $true))
    if ($sharedRescue.Count -ne 1 -or $rescueRegistrations.Count -ne 1 -or
        $rescueRegistrations[0].Extent.StartOffset -le $sharedRescue[0].Body.Extent.StartOffset -or
        $rescueRegistrations[0].Extent.EndOffset -ge $sharedRescue[0].Body.Extent.EndOffset) {
        throw 'Rescue task registration must use one shared site.'
    }
    foreach ($entrypoint in @{
        'Invoke-AcceptanceTextScaleRescue' = 'text-scale'
        'Invoke-AcceptanceHighContrastRescue' = 'high-contrast'
    }.GetEnumerator()) {
        $wrapper = @($rescueFunctions | Where-Object Name -CEQ $entrypoint.Key)
        if ($wrapper.Count -ne 1) { throw "Missing rescue entrypoint '$($entrypoint.Key)'." }
        $calls = @($wrapper[0].Body.FindAll({
            param($node)
            $node -is [Management.Automation.Language.CommandAst] -and
                $node.GetCommandName() -ceq 'Invoke-AcceptanceRescueTask'
        }, $true))
        if ($calls.Count -ne 1 -or $calls[0].Extent.Text -cnotmatch ('\s-Kind\s+' + $entrypoint.Value + '\b')) {
            throw "Rescue entrypoint '$($entrypoint.Key)' must select its shared task registration."
        }
    }
    foreach ($registration in $taskRegistrationMatches) {
        $nextStart = $hostRunnerText.IndexOf(
            'Start-ScheduledTask -TaskName $name',
            $registration.Index,
            [StringComparison]::Ordinal
        )
        if ($nextStart -le $registration.Index) {
            throw 'Each atomically registered Windows VM task must be verified before task start.'
        }
        $runtimeParameterIndex = $hostRunnerText.IndexOf(
            '-RuntimeRoot $',
            $registration.Index,
            [StringComparison]::Ordinal
        )
        if ($runtimeParameterIndex -lt $registration.Index -or $runtimeParameterIndex -ge $nextStart) {
            throw 'Each Windows VM task must register its protected guest runtime root.'
        }
    }
    if ([regex]::Matches(
            $hostRunnerText,
            [regex]::Escape('-RuntimeRoot "'),
            [Text.RegularExpressions.RegexOptions]::IgnoreCase
        ).Count -ne 4) {
        throw 'Each Windows VM observer command must include exactly one runtime-root argument.'
    }
    $guestEntryText = Get-Content -LiteralPath (Join-Path $toolingScriptsRoot 'modules/powershell/guest-entry.psm1') -Raw
    foreach ($requiredRuntimeRootContract in @(
        '$effectiveRuntimeRoot = $null',
        '$effectiveRuntimeRoot = if ($RuntimeRoot) {',
        '-RuntimeRoot $effectiveRuntimeRoot',
        'Join-Path $effectiveRuntimeRoot ''gui\localappdata''',
        'if (Test-Path -LiteralPath $effectiveRuntimeRoot) {',
        'Get-VmAutomatedRuntimeRootObservation -Root $effectiveRuntimeRoot',
        'Remove-Item -LiteralPath $effectiveRuntimeRoot -Recurse -Force'
    )) {
        if ($guestEntryText.IndexOf($requiredRuntimeRootContract, [StringComparison]::Ordinal) -lt 0) {
            throw "The guest runtime-root contract is missing '$requiredRuntimeRootContract'."
        }
    }
    $shadowRuntimeRootPattern = '\$runtimeRoot\s*=\s*\$null\b'
    foreach ($shadowRuntimeRootExample in @('$runtimeRoot = $null', '$RuntimeROOT=$NULL')) {
        if (-not [regex]::IsMatch(
                $shadowRuntimeRootExample,
                $shadowRuntimeRootPattern,
                [Text.RegularExpressions.RegexOptions]::IgnoreCase
            )) {
            throw 'The case-insensitive RuntimeRoot shadow-assignment pattern does not match its regression examples.'
        }
    }
    $shadowRuntimeRootAssignments = [regex]::Matches(
        $guestEntryText,
        $shadowRuntimeRootPattern,
        [Text.RegularExpressions.RegexOptions]::IgnoreCase
    )
    if ($shadowRuntimeRootAssignments.Count -ne 0) {
        throw 'The guest lifecycle sentinel must not clear the RuntimeRoot parameter.'
    }
    $runtimeRootArgumentCount = [regex]::Matches(
        $guestEntryText,
        [regex]::Escape('-RuntimeRoot $effectiveRuntimeRoot')
    ).Count
    $testInvocationIndex = $guestEntryText.IndexOf('Invoke-RustTestBinary `', [StringComparison]::Ordinal)
    $testRuntimeArgumentIndex = if ($testInvocationIndex -ge 0) {
        $guestEntryText.IndexOf(
            '-RuntimeRoot $effectiveRuntimeRoot', $testInvocationIndex, [StringComparison]::Ordinal
        )
    } else { -1 }
    $guiInvocationIndex = $guestEntryText.IndexOf('Invoke-GuiSmoke `', [StringComparison]::Ordinal)
    $guiRuntimeArgumentIndex = if ($guiInvocationIndex -ge 0) {
        $guestEntryText.IndexOf(
            '-RuntimeRoot $effectiveRuntimeRoot', $guiInvocationIndex, [StringComparison]::Ordinal
        )
    } else { -1 }
    if ($runtimeRootArgumentCount -ne 2 -or $testInvocationIndex -lt 0 -or
        $testRuntimeArgumentIndex -le $testInvocationIndex -or
        $testRuntimeArgumentIndex -ge $guiInvocationIndex -or
        $guiRuntimeArgumentIndex -le $guiInvocationIndex) {
        throw 'The verified runtime root must be passed separately to both the test binary and GUI smoke runner.'
    }
    foreach ($requiredBootstrapDiagnostic in @(
        "Join-Path `$OutputRoot 'observer-bootstrap-failure.txt'",
        'if (-not $elevatedObserver) { return }',
        '$Message.Length -gt 4096',
        'bundle-verification-failed',
        'fixture-root-validation-failed',
        'runtime-root-validation-failed',
        'execution-context-check-failed',
        'runner-protection-started',
        'trusted-result-writer-initialization-started',
        'if ($null -eq $script:VmTrustedResultWriter)',
        '[ComponentModel.Win32Exception]',
        '$exception.NativeErrorCode',
        '$errorRecord.ScriptStackTrace',
        'runner-bootstrap-failed',
        'Remove-Item -LiteralPath $bootstrapDiagnosticPath -Force -ErrorAction Stop',
        'The VM observer bootstrap diagnostic remained after result-writer initialization.'
    )) {
        if ($guestEntryText.IndexOf($requiredBootstrapDiagnostic, [StringComparison]::Ordinal) -lt 0) {
            throw "The guest bootstrap diagnostic contract is missing '$requiredBootstrapDiagnostic'."
        }
    }
    $bootstrapDiagnosticFactoryIndex = $guestEntryText.IndexOf(
        '$writeBootstrapDiagnostic = {', [StringComparison]::Ordinal
    )
    $elevatedBundleVerificationIndex = $guestEntryText.IndexOf(
        'if ($null -eq $verified)', [StringComparison]::Ordinal
    )
    if ($bootstrapDiagnosticFactoryIndex -lt 0 -or
        $elevatedBundleVerificationIndex -le $bootstrapDiagnosticFactoryIndex) {
        throw 'Elevated bundle verification must be covered by the trusted bootstrap diagnostic sink.'
    }
    $runnerProtectionIndex = $guestEntryText.LastIndexOf(
        'Protect-CurrentRunnerProcess', [StringComparison]::Ordinal
    )
    $resultWriterIndex = $guestEntryText.LastIndexOf(
        'Initialize-TrustedResultWriter -Root $verified.root', [StringComparison]::Ordinal
    )
    $processLedgerIndex = $guestEntryText.LastIndexOf(
        '[void](Assert-AcceptanceProcessJobLedgerClosed)', [StringComparison]::Ordinal
    )
    $runtimeDeleteIndex = $guestEntryText.IndexOf(
        'Remove-Item -LiteralPath $effectiveRuntimeRoot -Recurse -Force', [StringComparison]::Ordinal
    )
    if ($runnerProtectionIndex -lt 0 -or $resultWriterIndex -le $runnerProtectionIndex -or
        $processLedgerIndex -lt 0 -or $runtimeDeleteIndex -le $processLedgerIndex) {
        throw 'Core observer protection must precede the open result writer, and runtime deletion must follow closed process-job evidence.'
    }
    $directoryCalls = [regex]::Matches($hostRunnerText,
        '(?m)^\s*New-DrVmSecuredDirectory -Security (\$\w+) -Path (\$\w+)\s*$')
    $directoryPairs = @($directoryCalls | ForEach-Object { $_.Groups[1].Value + ' ' + $_.Groups[2].Value })
    $expectedPairs = @(
        '$baseSecurity $base', '$trustedTaskSecurity $trustedTaskRoot',
        '$trustedTaskSecurity $directoryPath', '$trustedTaskSecurity $trustedOutputRoot',
        '$trustedTaskSecurity $trustedPrivateRoot', '$trustedTaskSecurity $outputDirectory',
        '$security $path', '$rootSecurity $path'
    )
    if ($directoryCalls.Count -ne 8 -or ($directoryPairs -join ',') -cne ($expectedPairs -join ',') -or
        [regex]::Matches($hostRunnerText, '\[System\.IO\.FileSystemAclExtensions\]::CreateDirectory\(').Count -ne 1 -or
        -not $hostRunnerText.Contains('[System.IO.FileSystemAclExtensions]::CreateDirectory($Security, $Path)') -or
        -not $hostRunnerText.Contains('[IO.DirectoryInfo]::new($Path).Create($Security)') -or
        $hostRunnerText.IndexOf('[IO.Directory]::CreateDirectory(', [StringComparison]::Ordinal) -ge 0) {
        throw 'Every security-sensitive VM directory must be created with its explicit ACL in one operation.'
    }
    if ($hostRunnerText.IndexOf('Test-DrControllerProcessJobCleanupLedger', [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf('$requiredProcessJobsClosed = $processJobsClosed', [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf('-not $jobsClosed -or $taskPresentBeforeDelete', [StringComparison]::Ordinal) -lt 0) {
        throw 'The VM controller must bind process-job cleanup evidence before deleting guest and trusted roots.'
    }
    if ($hostRunnerText.IndexOf('for ($attempt = 1; $attempt -le 3; $attempt++)', [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf('if ($attempt -lt 3) { Start-Sleep -Milliseconds 200 }', [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf('$trustedTaskRoot = $null', [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf('trusted_task_root = Join-Path $base ($name + ''-trusted'')', [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf('$trustedTaskRoot = [string]$workspaceRoots.trusted_task_root', [StringComparison]::Ordinal) -lt 0) {
        throw 'The VM controller must retry transient process inventories and retain exact cleanup roots before baseline collection.'
    }
    $controllerLifecycle = [pscustomobject]@{
        pid = 1234
        start_time_utc_ticks = '639000000000000000'
    }
    $controllerJob = [pscustomobject][ordered]@{
        pid = 1234
        process_start_time_utc_ticks = '639000000000000000'
        job_empty = $true
        job_closed = $true
        capture_complete = $true
        active_processes_at_primary_exit = $null
        had_survivors = $false
        forced_termination = $false
        active_processes_at_close = 0
        active_processes_at_stop = $null
        active_process_ids_at_stop = @()
        total_processes_at_stop = $null
        primary_process_active_at_stop = $null
        termination_exit_code = $null
        status = 'clean'
        error = $null
    }
    $controllerResult = [pscustomobject]@{
        process_job_cleanup = @($controllerJob)
        gui = [pscustomobject]@{ process_lifecycle = $controllerLifecycle }
    }
    $controllerEntryPath = Join-Path $toolingScriptsRoot 'modules/powershell/controller-entry.psm1'
    $controllerEntryTokens = $null
    $controllerEntryErrors = $null
    $controllerEntryAst = [Management.Automation.Language.Parser]::ParseFile(
        $controllerEntryPath, [ref]$controllerEntryTokens, [ref]$controllerEntryErrors
    )
    if ($controllerEntryErrors.Count -ne 0) {
        throw 'The controller entrypoint must parse before its cleanup contract is exercised.'
    }
    $taskDefinitions = @($controllerEntryAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Complete-DrControllerV2TaskExecution'
    }, $true))
    if ($taskDefinitions.Count -ne 1) { throw 'Expected one controller task binding guard.' }
    & {
        . ([scriptblock]::Create($taskDefinitions[0].Extent.Text))
        $taskName = 'DarkReNamerTests-' + 'a' * 32
        $engine = [pscustomobject]@{ action_executable='C:\vm\pwsh.exe'
            action_arguments='-File ' + $taskName + ' -AcceptanceProfileId vm-automated-v2-owned-resources'
            registered_last_run_time_ticks=10L }
        $life = [pscustomobject]@{ pid=42; start_time_utc_ticks='100'; session_id=2
            owner_sid='S-1-5-21-1-2-3-1001'; image_path=$engine.action_executable
            command_line=$engine.action_executable + ' ' + $engine.action_arguments }
        $binding = @{Session='fixture';TaskName=$taskName;RunnerSid=$life.owner_sid;SessionId=2
            Engine=$engine;CompletedTicks=11L;TaskResult=0;Result=[pscustomobject]@{observer_lifecycle=$life}}
        $requests = [Collections.Generic.List[object]]::new()
        function Invoke-Command {
            param($Session, $ArgumentList, $ScriptBlock)
            $requests.Add($ArgumentList)
            $true
        }
        foreach ($value in @([int]42, [long]42)) {
            $life.pid = $value
            $requests.Clear()
            $observed = Complete-DrControllerV2TaskExecution @binding
            if (!$observed.observer_lifetime_absent -or $requests.Count -ne 2 -or
                $requests[0][0] -cne $life.command_line -or $requests[1] -ne 42) {
                throw 'The exact task command and PID must both be checked.'
            }
        }
        $requests.Clear()
        foreach ($invalid in @($null, $true, '42', 42.0, 0, -1, 4294967296L)) {
            $life.pid = $invalid
            Assert-Fails { Complete-DrControllerV2TaskExecution @binding } 'did not bind its original process lifetime'
        }
        if ($requests.Count) { throw 'Invalid observer PID reached a guest request.' }
    }
    $identityDefinitions = @($controllerEntryAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Assert-DrControllerGuestVmIdentity'
    }, $true))
    if ($identityDefinitions.Count -ne 1) {
        throw 'Expected one controller session identity guard.'
    }
    . ([scriptblock]::Create($identityDefinitions[0].Extent.Text))
    $expectedGuestId = [guid]'12345678-1234-5678-9abc-1234567890ab'
    $sessionTransport = [ordered]@{}
    Assert-Fails {
        Assert-DrControllerGuestVmIdentity -ExpectedGuestVmId $expectedGuestId `
            -Endpoint ([pscustomobject]@{vm_id='aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee'}) `
            -Transport $sessionTransport -Acceptance $false -AcceptanceInput $null
    } 'controller session Hyper-V VM identity differs'
    if ($sessionTransport.Count -ne 0) {
        throw 'A wrong controller session identity changed the transport receipt.'
    }
    Assert-DrControllerGuestVmIdentity -ExpectedGuestVmId $expectedGuestId `
        -Endpoint ([pscustomobject]@{vm_id=$expectedGuestId.ToString().ToUpperInvariant()}) `
        -Transport $sessionTransport -Acceptance $false -AcceptanceInput $null
    if ($sessionTransport.vm_id -cne $expectedGuestId.ToString() -or
        $sessionTransport.vm_identity_sha256 -cne (Get-LowerTextSha256 $expectedGuestId.ToString())) {
        throw 'The matching controller session identity was not recorded.'
    }
    & {
        # Extract the same recovery admission that runs in the replacement
        # session. Stub the Windows directory handles only.
        $cases = $controllerEntryAst.FindAll({
            param($node)
            $node -is [Management.Automation.Language.IfStatementAst] -and
                $node.Clauses[0].Item1.Extent.Text -ceq '$null -ne $restoreBinding'
        }, $true)
        if ($cases.Count -ne 1) { throw 'Missing SSH root admission.' }
        $check = [scriptblock]::Create($cases[0].Extent.Text.Replace(
            '[DarkReNamerVmOwnedRootGuard]::new($record.path, $false)', '(Open-FixtureGuard $record.path)').Replace(
            '$global:DrVm', '$script:FixtureDrVm'))
        $base = $valid.root
        $name = 'DarkReNamerTests-' + 'e' * 32
        $runnerSid = 'sid'
        $runnerSession = 5
        function Open-FixtureGuard {
            param($Path)
            $guard = [pscustomobject]@{ Path=$Path }
            $guard | Add-Member ScriptMethod Assert {
                param($parent,$leaf)
                if ($parent -cne 'base' -or $leaf -cne $this.Path) { throw 'Changed file identity.' }
            }
            $guard | Add-Member ScriptMethod Security { @('owner','acl') }
            $guard
        }
        function Assert-DrVmRegisteredTask {
            param($Name)
            if ($script:FixtureDrVmRescueGuards.Count -ne 2 -or
                $script:FixtureDrVmTaskBinding.name -cne $Name) { throw 'Wrong held roots or task.' }
            $events.Add('registered')
        }
        $events = [Collections.Generic.List[string]]::new()
        $roots = @{}
        foreach ($role in 'guest','trusted') {
            $path = Join-Path $base $(if ($role -ceq 'guest') { $name } else { $name+'-trusted' })
            $roots[$role] = @{path=$path; file_id=$path; base_file_id='base'; owner_sid='owner'; acl_sddl='acl'}
        }
        $binding = @{task=@{name=$name}; sid=$runnerSid; session=$runnerSession; roots=$roots}
        foreach ($role in 'guest','trusted') {
            foreach ($field in 'path','file_id','base_file_id','owner_sid','acl_sddl') {
                $value = $roots[$role][$field]
                $roots[$role][$field] = 'changed'
                $restoreBinding = $binding | ConvertTo-Json -Depth 5
                Assert-Fails $check $(if ($field -eq 'path') { 'root path changed' }
                    elseif ($field -in 'owner_sid','acl_sddl') { 'root security changed' } else { 'Changed file identity' })
                $roots[$role][$field] = $value
            }
        }
        if ($events.Count -ne 0) { throw 'Unbound root reached task admission.' }
        $restoreBinding = $binding | ConvertTo-Json -Depth 5
        & $check
        if ($events.Count -ne 1) { throw 'Matching roots never reached exact task admission.' }
    }
    # Use the production reconnect branch. All remote operations and the two
    # observer tasks are inert, so a rejected identity must perform no stop.
    & {
        $selection = $controllerEntryAst.FindAll({
            param($node)
            $node -is [Management.Automation.Language.IfStatementAst] -and
                $node.Clauses[0].Item1.Extent.Text.Contains('$acceptanceEngine.restore_binding')
        }, $true)
        if ($selection.Count -ne 1) { throw 'Missing isolated SSH restore-only selection.' }
        $select = [scriptblock]::Create($selection[0].Extent.Text)
        $transport = [ordered]@{vm_id=$expectedGuestId.ToString()}
        $session = [pscustomobject]@{State='Broken';InstanceId=[guid]::NewGuid()}
        $expectedGuestVmId = $expectedGuestId
        $acceptanceInput = @{guest_preflight=$sessionTransport}
        # The reply needs a frozen string before launch. Keep its conditional
        # pipeline outside the reply hashtable for the Direct 5.1 parser.
        $capture = @($controllerEntryAst.FindAll({
            param($node)
            $node -is [Management.Automation.Language.AssignmentStatementAst] -and
                $node.Left.Extent.Text -ceq '$observerBinding'
        }, $true))
        if ($capture.Count -ne 1) { throw 'Missing original observer binding capture.' }
        $save = [scriptblock]::Create($capture[0].Extent.Text.Replace(
            '$global:DrVm', '$fixture') + "`n" + '$observerBinding')
        $fixtureTaskBinding = @{name='original-task';xml='fixture';security='sddl'}
        $fixtureOwnedRootRecords = @{guest=@{file_id='original'}}
        $sid = 'runner'; $desktopSession = 7
        $ssh = $false; $mode = 'text-scale'; $textScale = 150; $highContrast = $false
        if ($null -ne (& $save)) { throw 'Direct copied the SSH binding.' }
        $ssh = $true
        $bindingJson = & $save
        $mode = 'appearance-pair'
        if ((& $save) -cne $bindingJson) { throw 'Text150 appearance pair lost the binding.' }
        $textScale = 100
        if ($null -ne (& $save)) { throw 'Ordinary appearance pair copied the binding.' }
        $highContrast = $true
        if ((& $save) -cne $bindingJson) { throw 'High Contrast lost the binding.' }
        $fixtureTaskBinding.xml = 'replaced'
        $fixtureOwnedRootRecords.guest.file_id = 'replaced'
        $acceptanceEngine = @{restore_binding=$bindingJson}
        $expectedAcceptanceSourceSha = '9' * 40
        $desktop = @{sid='runner';session_id=7;shell_identity='123/456'}
        $SshHost = 'fixture'
        $transportKind = 'powershell_direct'
        $reconnect = $null
        . $select
        $transportKind = 'ssh'
        $session.State = 'Opened'
        . $select
        $session.State = 'Broken'
        $acceptanceEngine.restore_binding = $null
        . $select
        if ($null -ne $reconnect) { throw 'Reconnect accepted Direct, a live session or missing registration.' }
        $acceptanceEngine.restore_binding = $bindingJson
        $readEndpoint = { 'endpoint' }
        $readDesktop = { 'desktop' }
        $initializeWorkspace = { 'workspace' }
        $verifyTransfer = { 'verify' }
        $ownedV2 = $true
        $AcceptanceProfileSha256 = 'a' * 64
        $anchorSourceSha = 'b' * 40
        $anchorBundleSha256 = 'c' * 64
        $toolingTransfer = @{manifest_sha256='f' * 64;records=@('pinned')}
        $script:DrVmV2RescueExecutions = [Collections.Generic.List[object]]::new()
        $events = [Collections.Generic.List[string]]::new()
        $other = [pscustomobject]@{InstanceId=[guid]::NewGuid()}
        function New-SshControllerSession {
            param($HostAlias,[switch]$RestoreOnly)
            if ($HostAlias -cne 'fixture' -or !$RestoreOnly) { throw 'Wrong restore target.' }
            $events.Add('open')
            if ($fault -eq 'offline') { throw 'SSH unreachable.' }
            if ($fault -eq 'reused') { return $session }
            $other
        }
        function Invoke-Command {
            param($Session, $ArgumentList, $ScriptBlock, $ErrorAction)
            if ($Session -ne $other) { throw 'Used the lost session.' }
            if ($ScriptBlock -eq $readEndpoint) {
                $events.Add('vm')
                return @{platform='Win32NT';powershell_version='7.4';is_administrator=($fault -ne 'admin')
                    vm_id=if ($fault -eq 'vm') { [guid]::NewGuid() } else { $expectedGuestId }}
            }
            if ($ScriptBlock -eq $readDesktop) {
                $events.Add('desktop')
                $seat = $desktop.Clone()
                if ($fault -in 'sid','session_id','shell_identity') { $seat[$fault] = 'different' }
                return $seat
            }
            if ($ScriptBlock -eq $initializeWorkspace) {
                $events.Add('workspace')
                if ($ArgumentList[-1] -cne $bindingJson -or $fault -eq 'workspace') { throw 'Wrong workspace.' }
            } elseif ($ScriptBlock -eq $verifyTransfer) {
                $events.Add('verify')
                if ($fault -eq 'verify') { throw 'Changed tooling.' }
            } else { $events.Add('release') }
        }
        function Stop-AcceptanceObserverTaskForRescue {
            param($Session, $TaskName, $TimeoutSeconds, [switch]$IfBound)
            if ($Session -ne $other) { throw 'Lost session used for stop.' }
            if ($IfBound) {
                $events.Add('retire')
                if ($fault -eq 'absent') { return $false }
                if ($fault -eq 'malformed') { return 'true' }
                return ([bool]::Parse('true') | Add-Member NoteProperty PSComputerName fixture -PassThru)
            }
            $events.Add('stop')
            if ($fault -eq 'stop') { throw 'Replaced task.' }
        }
        function Test-AcceptanceRestoreSnapshot { $events.Add('snapshot'); $fault -ne 'absent' }
        function Invoke-AcceptanceTextScaleRescue {
            $events.Add('restore')
            if ($fault -eq 'restore') { throw 'Failed after registration.' }
        }
        function Test-DrRestorationEvidence {
            param($Kind, $OutputRoot, $SourceSha, $ObserverSha256)
            $events.Add('receipt')
            $Kind -ceq 'text-scale' -and $SourceSha -ceq $expectedAcceptanceSourceSha -and $fault -ne 'unbound'
        }
        function Remove-PSSession {
            param($Session,$ErrorAction)
            $events.Add('close')
            if ($fault -eq 'close') { throw 'SSH close failed.' }
        }
        $params = @{
            Session=$session; GuestRoot='guest'; DesktopSid='runner'; DesktopSessionId=7
            TaskName='original-task'; TestTimeoutSeconds=60; SuiteTimeoutSeconds=120
            ObserverSha256='a' * 64; BundleRecords=@('original'); AcceptanceMode='text-scale'
            TextScalePercent=150; Appearance='light'; HighContrast=$false; HostOutputRoot=$valid.root
            OriginalFailure=[InvalidOperationException]::new('primary connection lost')
        }
        foreach ($fault in 'offline','reused','vm','admin','sid','session_id','shell_identity',
            'workspace','verify','stop','absent','restore','unbound','malformed','close','none') {
            $events.Clear()
            . $select
            Assert-Fails { Invoke-AcceptancePollFailureRescue @params -Reconnect $reconnect } 'primary connection lost'
            $expected = switch ($fault) {
                'offline' { 'open' }
                'reused' { 'open,close' }
                { $_ -in 'vm','admin' } { 'open,vm,close' }
                { $_ -in 'sid','session_id','shell_identity' } { 'open,vm,desktop,close' }
                'workspace' { 'open,vm,desktop,workspace,release,close' }
                'verify' { 'open,vm,desktop,workspace,verify,release,close' }
                'absent' { 'open,vm,desktop,workspace,verify,stop,snapshot,retire,release,close' }
                'stop' { 'open,vm,desktop,workspace,verify,stop,release,close' }
                'restore' { 'open,vm,desktop,workspace,verify,stop,snapshot,restore,retire,release,close' }
                default { 'open,vm,desktop,workspace,verify,stop,snapshot,restore,receipt,retire,release,close' }
            }
            if (($events -join ',') -cne $expected -or
                $reconnect.Evidence.session_closed -ne ($fault -notin 'offline','close') -or
                $reconnect.Evidence.restore_completed -ne ($fault -in 'none','malformed','close')) {
                throw "SSH recovery order or outcome differs for $fault ($($events -join ','))."
            }
            $receipt = $reconnect.Evidence | ConvertTo-Json -Depth 6 | ConvertFrom-Json
            if ($receipt.root_records.guest.file_id -cne 'original' -or
                $receipt.original_task.name -cne 'original-task' -or
                $receipt.original_task.xml_sha256 -cne (Get-LowerTextSha256 'fixture') -or
                $receipt.original_task.security_sha256 -cne (Get-LowerTextSha256 'sddl') -or
                ($receipt.original_task.PSObject.Properties.Name -join ',') -cne 'name,xml_sha256,security_sha256' -or
                $receipt.rescue_retired -isnot [bool] -or
                $receipt.rescue_retired -ne ($fault -in 'none','restore','unbound','close') -or
                ($fault -eq 'close' -and $receipt.close_error -cne 'SSH close failed.') -or
                ($fault -eq 'malformed' -and $receipt.retirement_error -notlike '*Invalid rescue retirement*')) {
                throw "SSH retirement was not a verified Boolean for $fault."
            }
        }
    }
    $unboundTransport = [ordered]@{}
    Assert-DrControllerGuestVmIdentity -ExpectedGuestVmId ([guid]::Empty) `
        -Endpoint ([pscustomobject]@{vm_id='not-a-guid'}) `
        -Transport $unboundTransport -Acceptance $false -AcceptanceInput $null
    if ($unboundTransport.Count -ne 0) {
        throw 'An ordinary unbound session unexpectedly required a guest identity.'
    }
    $sessionOpenOffset = $hostRunnerText.IndexOf('$session = New-SshControllerSession', [StringComparison]::Ordinal)
    $endpointOffset = $hostRunnerText.IndexOf('$endpoint = Invoke-Command -Session $session', [StringComparison]::Ordinal)
    $identityOffset = $hostRunnerText.IndexOf('Assert-DrControllerGuestVmIdentity -ExpectedGuestVmId', [StringComparison]::Ordinal)
    $desktopOffset = $hostRunnerText.IndexOf('$desktop = Invoke-Command -Session $session', [StringComparison]::Ordinal)
    $stagingOffset = $hostRunnerText.IndexOf('$guestRuntimeRoot = Invoke-Command -Session $session', [StringComparison]::Ordinal)
    if ($sessionOpenOffset -lt 0 -or $endpointOffset -le $sessionOpenOffset -or
        $identityOffset -le $endpointOffset -or $desktopOffset -le $identityOffset -or
        $stagingOffset -le $desktopOffset) {
        throw 'Controller session identity must be checked before guest staging.'
    }
    foreach ($functionName in @(
        'Add-DrControllerLifecycleIdentity'
        'Test-DrControllerProcessJobCleanupLedger'
    )) {
        $functionDefinitions = @($controllerEntryAst.FindAll({
            param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                $node.Name -ceq $functionName
        }, $true))
        if ($functionDefinitions.Count -ne 1) {
            throw "Expected one controller cleanup contract function: $functionName"
        }
        . ([scriptblock]::Create($functionDefinitions[0].Extent.Text))
    }
    if (-not (Test-DrControllerProcessJobCleanupLedger -Result $controllerResult)) {
        throw 'The controller rejected a complete lifecycle-bound process-job ledger.'
    }
    $controllerJob.pid = 1235
    if (Test-DrControllerProcessJobCleanupLedger -Result $controllerResult) {
        throw 'The controller accepted a clean process-job row for a different candidate identity.'
    }
    $unstartedGuiResult = [pscustomobject]@{
        schema_version = 2
        lane = 'candidate-gui-only'
        tests = @()
        process_job_cleanup = @()
        gui = [pscustomobject]@{
            status = 'failed'
            job_cleanup = $true
            process_id = $null
            failure_reason = 'gui_error'
            error_detail = [pscustomobject]@{
                exception_type = 'System.Exception'
                message = 'fixture initialization failed'
                native_error = $null
            }
        }
    }
    if (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult) {
        throw 'An empty process-job ledger must remain invalid outside the core GUI no-start case.'
    }
    if (-not (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty)) {
        throw 'A GUI failure before process creation must allow an empty but complete process-job ledger.'
    }
    $formattedPrelaunch = [ordered]@{ error_detail = $null }
    try { throw [InvalidOperationException]::new('candidate GUI prelaunch failed') }
    catch { Set-GuiSmokeFailureDetail -Row $formattedPrelaunch -ErrorRecord $_ }
    $unstartedGuiResult.gui.error_detail =
        ($formattedPrelaunch | ConvertTo-Json -Depth 5 | ConvertFrom-Json).error_detail
    if (-not (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty)) {
        throw 'The controller rejected a formatted schema 2 candidate GUI prelaunch failure.'
    }
    $unstartedGuiResult.gui.error_detail.category = 7
    if (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty) {
        throw 'The controller accepted a non-string error category.'
    }
    $unstartedGuiResult.gui.error_detail.category = 'UnrecognizedCategory'
    if (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty) {
        throw 'The controller accepted an unknown error category.'
    }
    $unstartedGuiResult.gui.error_detail.category = 'OperationStopped'
    $originalErrorId = $unstartedGuiResult.gui.error_detail.fully_qualified_error_id
    $unstartedGuiResult.gui.error_detail.fully_qualified_error_id = 'x' * 257
    if (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty) {
        throw 'The controller accepted an unbounded error ID.'
    }
    $unstartedGuiResult.gui.error_detail.fully_qualified_error_id = $originalErrorId
    $unstartedGuiResult.gui.error_detail.PSObject.Properties.Remove('fully_qualified_error_id')
    if (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty) {
        throw 'The controller accepted incomplete new error metadata.'
    }
    $unstartedGuiResult.gui.error_detail | Add-Member `
        -NotePropertyName fully_qualified_error_id -NotePropertyValue $originalErrorId
    $unstartedGuiResult.gui.error_detail | Add-Member -NotePropertyName unrelated -NotePropertyValue 'extra'
    if (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty) {
        throw 'The controller accepted an unrelated prelaunch error detail key.'
    }
    $unstartedGuiResult.gui.error_detail.PSObject.Properties.Remove('unrelated')
    $unstartedGuiResult.gui.process_id = 1234
    if (Test-DrControllerProcessJobCleanupLedger -Result $unstartedGuiResult -AllowEmpty) {
        throw 'An empty process-job ledger must not be accepted when a GUI process identity exists.'
    }
    $runnerProcessDefinitions = @($controllerEntryAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'global:Get-DrVmRunnerProcesses'
    }, $true))
    if ($runnerProcessDefinitions.Count -ne 1) {
        throw 'Expected one controller runner-process inventory function.'
    }
    $runnerProcessProbe = [scriptblock]::Create(@'
param([string] $FunctionText)
$script:runnerCimCalls = 0
$script:runnerOwnerCalls = 0
$script:failFirstOwner = $true
$script:failAllOwners = $false
function Get-CimInstance {
    [CmdletBinding()]
    param(
        [Parameter(Position = 0)][string] $ClassName,
        [string] $Filter,
        [uint32] $OperationTimeoutSec
    )
    $script:runnerCimCalls++
    [pscustomobject]@{
        ProcessId = 4242
        SessionId = 2
        CreationDate = [datetime]::SpecifyKind([datetime]'2026-09-27T00:00:00', [DateTimeKind]::Utc)
        ExecutablePath = 'C:\vm-test\runner.exe'
    }
}
function Invoke-CimMethod {
    [CmdletBinding()]
    param(
        [object] $InputObject,
        [string] $MethodName,
        [uint32] $OperationTimeoutSec
    )
    $script:runnerOwnerCalls++
    if ($script:failFirstOwner) {
        $script:failFirstOwner = $false
        throw 'Simulated process exit during owner inventory.'
    }
    if ($script:failAllOwners) {
        return [pscustomobject]@{ ReturnValue = 5; Sid = $null }
    }
    [pscustomobject]@{ ReturnValue = 0; Sid = 'S-1-5-21-1-2-3-1001' }
}
$localFunctionText = $FunctionText.Replace(
    'function global:Get-DrVmRunnerProcesses',
    'function Get-DrVmRunnerProcesses'
)
. ([scriptblock]::Create($localFunctionText))
$transient = Get-DrVmRunnerProcesses -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2
$transientCimCalls = $script:runnerCimCalls
$script:runnerCimCalls = 0
$script:runnerOwnerCalls = 0
$script:failAllOwners = $true
$incomplete = Get-DrVmRunnerProcesses -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2
[pscustomobject]@{
    transient_complete = $transient.complete
    transient_attempts = $transient.attempts
    transient_process_count = @($transient.processes).Count
    transient_cim_calls = $transientCimCalls
    incomplete_complete = $incomplete.complete
    incomplete_attempts = $incomplete.attempts
    incomplete_process_count = @($incomplete.processes).Count
    incomplete_cim_calls = $script:runnerCimCalls
}
'@)
    $runnerProcessProbeResult = & $runnerProcessProbe $runnerProcessDefinitions[0].Extent.Text
    if (-not $runnerProcessProbeResult.transient_complete -or
        $runnerProcessProbeResult.transient_attempts -ne 2 -or
        $runnerProcessProbeResult.transient_process_count -ne 1 -or
        $runnerProcessProbeResult.transient_cim_calls -ne 2 -or
        $runnerProcessProbeResult.incomplete_complete -or
        $runnerProcessProbeResult.incomplete_attempts -ne 3 -or
        $runnerProcessProbeResult.incomplete_process_count -ne 0 -or
        $runnerProcessProbeResult.incomplete_cim_calls -ne 3) {
        throw 'The VM process inventory must recover from one transient owner query failure and remain incomplete after the bounded retries.'
    }
    $brokerFunctionDefinitions = @($controllerEntryAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'global:Test-DrVmSmartScreenBrokerEvidence'
    }, $true))
    $commandLineFunctionDefinitions = @($controllerEntryAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'global:Get-DrVmCommandLineArguments'
    }, $true))
    $waitFunctionDefinitions = @($controllerEntryAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'global:Wait-DrVmSmartScreenNaturalExit'
    }, $true))
    if ($brokerFunctionDefinitions.Count -ne 1 -or
        $commandLineFunctionDefinitions.Count -ne 1 -or
        $waitFunctionDefinitions.Count -ne 1) {
        throw 'The controller must expose one pure broker contract and one bounded natural-exit wait.'
    }
    $commandLineProbe = [scriptblock]::Create(@'
param([string] $FunctionText)
$localFunctionText = $FunctionText.Replace(
    'function global:Get-DrVmCommandLineArguments',
    'function Get-DrVmCommandLineArguments'
)
. ([scriptblock]::Create($localFunctionText))
try {
    Get-DrVmCommandLineArguments -CommandLine 'C:\Windows\System32\smartscreen.exe -Embedding' | Out-Null
}
catch {
    # The helper reaches its P/Invoke on the non-Windows tooling host; inspect the compiled declaration below.
}
$nativeType = 'DrVmCommandLineNative' -as [type]
if ($null -eq $nativeType) { throw 'The command-line native declaration was not loaded.' }
$method = $nativeType.GetMethod('CommandLineToArgvW')
$import = $method.GetCustomAttributes([Runtime.InteropServices.DllImportAttribute], $false)[0]
[pscustomobject]@{
    unicode = $import.CharSet -eq [Runtime.InteropServices.CharSet]::Unicode
    entry_point = $import.EntryPoint
}
'@)
$commandLineProbeResult = & $commandLineProbe $commandLineFunctionDefinitions[0].Extent.Text
if (-not $commandLineProbeResult.unicode -or
    $commandLineProbeResult.entry_point -cne 'CommandLineToArgvW') {
    throw 'The SmartScreen command-line parser must marshal the Windows wide-character API as Unicode.'
}
    $brokerProbe = [scriptblock]::Create(@'
param([string] $FunctionText)
$localFunctionText = $FunctionText.Replace(
    'function global:Test-DrVmSmartScreenBrokerEvidence',
    'function Test-DrVmSmartScreenBrokerEvidence'
)
. ([scriptblock]::Create($localFunctionText))
$candidateIdentity = '4242|2026-09-27T18:34:27.0489960Z'
$processPath = 'C:\Windows\System32\smartscreen.exe'
$parentPath = 'C:\Windows\System32\svchost.exe'
$evidence = [ordered]@{
    windows_directory = 'C:\Windows'
    process_identity = $candidateIdentity
    process_pid = [int]4242
    process_creation_time_utc = '2026-09-27T18:34:27.0489960Z'
    process_session_id = [int]2
    process_owner_sid = 'S-1-5-21-1-2-3-1001'
    process_executable_path = $processPath
    process_path_verified = $true
    process_command_line_arguments = @($processPath, '-Embedding')
    process_signature_status = 'Valid'
    process_signer_subject = 'CN=Microsoft Windows, O=Microsoft Corporation, L=Redmond, S=Washington, C=US'
    process_signer_thumbprint = ('A' * 40)
    parent_identity = '2000|2026-09-27T18:00:00.0000000Z'
    parent_pid = [int]2000
    parent_creation_time_utc = '2026-09-27T18:00:00.0000000Z'
    parent_session_id = [int]0
    parent_owner_sid = 'S-1-5-18'
    parent_executable_path = $parentPath
    parent_path_verified = $true
    parent_command_line_arguments = @($parentPath, '-k', 'DcomLaunch', '-p')
    parent_signature_status = 'Valid'
    parent_signer_subject = 'CN=Microsoft Windows, O=Microsoft Corporation, L=Redmond, S=Washington, C=US'
    parent_signer_thumbprint = ('B' * 40)
    service_name = 'DcomLaunch'
    service_process_id = [int]2000
    service_state = 'Running'
}
$valid = Test-DrVmSmartScreenBrokerEvidence -Evidence $evidence `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 -CandidateIdentity $candidateIdentity
$badOwner = [ordered]@{}; foreach ($key in $evidence.Keys) { $badOwner[$key] = $evidence[$key] }
$badOwner.process_owner_sid = 'S-1-5-18'
$ownerRejected = -not (Test-DrVmSmartScreenBrokerEvidence -Evidence $badOwner `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 -CandidateIdentity $candidateIdentity)
$badSignature = [ordered]@{}; foreach ($key in $evidence.Keys) { $badSignature[$key] = $evidence[$key] }
$badSignature.process_signature_status = 'NotSigned'
$signatureRejected = -not (Test-DrVmSmartScreenBrokerEvidence -Evidence $badSignature `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 -CandidateIdentity $candidateIdentity)
$badService = [ordered]@{}; foreach ($key in $evidence.Keys) { $badService[$key] = $evidence[$key] }
$badService.service_process_id = [int]2001
$serviceRejected = -not (Test-DrVmSmartScreenBrokerEvidence -Evidence $badService `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 -CandidateIdentity $candidateIdentity)
$badArguments = [ordered]@{}; foreach ($key in $evidence.Keys) { $badArguments[$key] = $evidence[$key] }
$badArguments.process_command_line_arguments = @($processPath, '-Embedding', '-unsafe')
$argumentsRejected = -not (Test-DrVmSmartScreenBrokerEvidence -Evidence $badArguments `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 -CandidateIdentity $candidateIdentity)
[pscustomobject]@{
    valid = $valid
    owner_rejected = $ownerRejected
    signature_rejected = $signatureRejected
    service_rejected = $serviceRejected
    arguments_rejected = $argumentsRejected
}
'@)
$brokerProbeResult = & $brokerProbe $brokerFunctionDefinitions[0].Extent.Text
if (-not $brokerProbeResult.valid -or -not $brokerProbeResult.owner_rejected -or
    -not $brokerProbeResult.signature_rejected -or -not $brokerProbeResult.service_rejected -or
    -not $brokerProbeResult.arguments_rejected) {
    throw 'The SmartScreen broker contract must reject an owner, signature, service, or command-line mismatch.'
}
    $waitProbe = [scriptblock]::Create(@'
param([string] $FunctionText)
$localFunctionText = $FunctionText.Replace(
    'function global:Wait-DrVmSmartScreenNaturalExit',
    'function Wait-DrVmSmartScreenNaturalExit'
)
. ([scriptblock]::Create($localFunctionText))
$script:inventoryQueue = [Collections.Generic.Queue[object]]::new()
$script:taskRows = @()
$script:ownedPathPresent = $false
function Get-DrVmRunnerProcesses {
    param([string] $UserSid, [int] $SessionId)
    if ($script:inventoryQueue.Count -gt 0) { return $script:inventoryQueue.Dequeue() }
    throw 'Unexpected process inventory poll.'
}
function Get-DrVmRunnerTasks { return @($script:taskRows) }
function Get-CimInstance {
    [CmdletBinding()]
    param([Parameter(Position = 0)][string] $ClassName, [uint32] $OperationTimeoutSec)
    if ($script:ownedPathPresent) {
        return @([pscustomobject]@{ ExecutablePath = 'C:\owned\candidate.exe' })
    }
    return @()
}
function Test-ProcessExecutableInOwnedRoots {
    param([AllowNull()][string] $Path, [string[]] $Prefixes)
    return $script:ownedPathPresent
}
function Start-Sleep { param([int] $Milliseconds) }
$baseline = [pscustomobject]@{
    identity = '1000|2026-09-27T18:00:00.0000000Z'
    pid = [int]1000
    session_id = [int]2
    creation_time_utc = '2026-09-27T18:00:00.0000000Z'
    executable_path = 'C:\Windows\explorer.exe'
}
$candidateIdentity = '4242|2026-09-27T18:34:27.0489960Z'
$candidate = [pscustomobject]@{ identity = $candidateIdentity }
$script:inventoryQueue.Enqueue([pscustomobject]@{ complete = $true; processes = @($baseline, $candidate) })
$script:inventoryQueue.Enqueue([pscustomobject]@{ complete = $true; processes = @($baseline) })
$natural = Wait-DrVmSmartScreenNaturalExit `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 `
    -BaselineProcessIdentities @($baseline.identity) -BaselineTasks @() `
    -CandidateIdentity $candidateIdentity -OwnedRootPrefixes @('C:\owned\') `
    -TimeoutMilliseconds 360000
$script:inventoryQueue.Enqueue([pscustomobject]@{ complete = $true; processes = @($baseline, $candidate) })
$script:inventoryQueue.Enqueue([pscustomobject]@{ complete = $true; processes = @($baseline, $candidate,
    [pscustomobject]@{ identity = '4243|2026-09-27T18:34:28.0489960Z' }) })
$secondProcess = Wait-DrVmSmartScreenNaturalExit `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 `
    -BaselineProcessIdentities @($baseline.identity) -BaselineTasks @() `
    -CandidateIdentity $candidateIdentity -OwnedRootPrefixes @('C:\owned\') `
    -TimeoutMilliseconds 360000
$script:inventoryQueue.Enqueue([pscustomobject]@{ complete = $true; processes = @($baseline, $candidate) })
$deadline = Wait-DrVmSmartScreenNaturalExit `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 `
    -BaselineProcessIdentities @($baseline.identity) -BaselineTasks @() `
    -CandidateIdentity $candidateIdentity -OwnedRootPrefixes @('C:\owned\') `
    -TimeoutMilliseconds 0
$script:inventoryQueue.Enqueue([pscustomobject]@{ complete = $true; processes = @($baseline, $candidate) })
$baselineTask = [pscustomobject]@{
    identity = '\User\BaselineTask'
    definition_sha256 = ('D' * 64)
}
$missingTask = Wait-DrVmSmartScreenNaturalExit `
    -UserSid 'S-1-5-21-1-2-3-1001' -SessionId 2 `
    -BaselineProcessIdentities @($baseline.identity) -BaselineTasks @($baselineTask) `
    -CandidateIdentity $candidateIdentity -OwnedRootPrefixes @('C:\owned\') `
    -TimeoutMilliseconds 360000
$script:nativeWait=[uint32]0;$script:nativeTimes=$true
$nativeOwner=[pscustomobject]@{}
$nativeOwner|Add-Member ScriptMethod Poll { @{wait_result=$script:nativeWait;times_succeeded=$script:nativeTimes;exit_code_succeeded=$true;exit_code=[uint32]1} }
function New-NativeCapture { [pscustomobject]@{lifetimes=@{$candidateIdentity=[pscustomobject]@{owner=$nativeOwner;exit=@{wait_result=[uint32]258}}}} }
$common=@{UserSid='S-1-5-21-1-2-3-1001';SessionId=2;BaselineProcessIdentities=@($baseline.identity);BaselineTasks=@();CandidateIdentity=$candidateIdentity;OwnedRootPrefixes=@('C:\owned\');TimeoutMilliseconds=360000}
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline)})
$nativeNatural=Wait-DrVmSmartScreenNaturalExit @common -NativeCapture (New-NativeCapture)
# Native signal arriving during a slow inventory requires a fresh clean inventory.
$lateOwner=[pscustomobject]@{calls=0}
$lateOwner|Add-Member ScriptMethod Poll {$this.calls++;@{wait_result=([uint32]$(if($this.calls -eq 1){258}else{0}));times_succeeded=$true;exit_code_succeeded=$true;exit_code=[uint32]1}}
$lateCapture=[pscustomobject]@{lifetimes=@{$candidateIdentity=[pscustomobject]@{owner=$lateOwner;exit=@{wait_result=[uint32]258}}}}
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline)})
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline)})
$late=Wait-DrVmSmartScreenNaturalExit @common -NativeCapture $lateCapture
if($late.status -cne 'natural-exit' -or $late.polls.Count -ne 2 -or $script:inventoryQueue.Count -ne 0){throw 'Late signal lacked a new complete inventory or added an intermediate zero poll.'}
$lateOwner.calls=0;$lateCapture.lifetimes[$candidateIdentity].exit=@{wait_result=[uint32]258}
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline)})
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline,[pscustomobject]@{identity='extra'})})
$lateExtra=Wait-DrVmSmartScreenNaturalExit @common -NativeCapture $lateCapture
if($lateExtra.status -cne 'rejected'){throw 'A new process in the fresh inventory was washed away.'}
$lateOwner.calls=0;$lateCapture.lifetimes[$candidateIdentity].exit=@{wait_result=[uint32]258}
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline)})
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$false;processes=@()})
$lateIncomplete=Wait-DrVmSmartScreenNaturalExit @common -NativeCapture $lateCapture
if($lateIncomplete.status -cne 'inventory-failed'){throw 'An incomplete fresh inventory accepted a native signal.'}
$script:nativeWait=[uint32]258
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline)})
$nativeMissing=Wait-DrVmSmartScreenNaturalExit @common -NativeCapture (New-NativeCapture)
$script:nativeWait=[uint32]0;$script:nativeTimes=$false
$nativeFailure=Wait-DrVmSmartScreenNaturalExit @common -NativeCapture (New-NativeCapture)
$script:nativeTimes=$true
$script:inventoryQueue.Enqueue([pscustomobject]@{complete=$true;processes=@($baseline,$candidate,[pscustomobject]@{identity='extra'})})
$nativeExtra=Wait-DrVmSmartScreenNaturalExit @common -NativeCapture (New-NativeCapture)
if($nativeNatural.status -cne 'natural-exit' -or $nativeMissing.status -cne 'inventory-failed' -or
    $nativeFailure.status -cne 'inventory-failed' -or $nativeExtra.status -cne 'rejected'){throw 'Native proof weakened whole inventory or same-handle exit requirements.'}
[pscustomobject]@{
    natural_status = $natural.status
    natural_exit = $natural.natural_exit_observed
    natural_first = $natural.polls[0].process_delta_identities[0]
    natural_final_count = @($natural.final_runner_process_delta_identities).Count
    second_process_status = $secondProcess.status
    second_process_exit = $secondProcess.natural_exit_observed
    deadline_status = $deadline.status
    deadline_exit = $deadline.natural_exit_observed
    missing_task_status = $missingTask.status
    missing_task_delta = $missingTask.polls[1].task_delta_identities[0]
}
'@)
$waitProbeResult = & $waitProbe $waitFunctionDefinitions[0].Extent.Text
if ($waitProbeResult.natural_status -cne 'natural-exit' -or
    -not $waitProbeResult.natural_exit -or
    $waitProbeResult.natural_first -cne '4242|2026-09-27T18:34:27.0489960Z' -or
    $waitProbeResult.natural_final_count -ne 0 -or
    $waitProbeResult.second_process_status -cne 'rejected' -or
    $waitProbeResult.second_process_exit -or
    $waitProbeResult.deadline_status -cne 'timed-out' -or
    $waitProbeResult.deadline_exit -or
    $waitProbeResult.missing_task_status -cne 'rejected' -or
    $waitProbeResult.missing_task_delta -cne '\User\BaselineTask') {
    throw 'The SmartScreen wait must accept only natural exit, reject process/task changes, and enforce its monotonic deadline.'
}
    if ($hostRunnerText.IndexOf('Register-ScheduledTask', [StringComparison]::Ordinal) -ge 0 -or
        $hostRunnerText.IndexOf('SetSecurityDescriptor(', [StringComparison]::Ordinal) -ge 0) {
        throw 'Windows VM tasks must not expose a mutable registration before applying their protected DACL.'
    }
    foreach ($workspaceContract in @(
        "Join-Path `$env:ProgramData 'DarkReNamerVmRuns'",
        'SetAccessRuleProtection($true, $false)',
        'FileSystemRights]::Traverse',
        'PropagationFlags]::InheritOnly',
        'CreateResultFile',
        'D:P(A;;FA;;;SY)(A;;FA;;;BA)',
        '$folder.RegisterTaskDefinition(',
        '$expected = "create $TaskName $UserSid 18 3 1 0 $descriptor"',
        '[string]::Equals($NativeRegistration, $expected, [StringComparison]::Ordinal)',
        '$registeredName, $definition, [int]$flags, $principal, $null,',
        '[int]$logon, $dacl',
        '$definition.Principal.UserId = $principal',
        '$definition.Principal.LogonType = [int]$logon',
        '$definition.Actions.Create([int]$actionType)',
        '$actualDefinition.Actions.Item(1)',
        '[int]$actualPrincipal.LogonType -ne 3',
        '$definition.Principal.RunLevel = [int]$level',
        '[int]$actualPrincipal.RunLevel -ne 1',
        'D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x20089;;;',
        '$trustedTaskRoot = Join-Path $base ($TaskName + ''-trusted'')',
        '$runnerReadRights = [Security.AccessControl.FileSystemRights]::ReadAndExecute -bor',
        '[Security.AccessControl.FileSystemRights]::Synchronize',
        '[int]$_.FileSystemRights -eq [int]$runnerReadRights',
        '$trustedObserverRoot = $trustedTaskRoot',
        '$trustedBundleRoot = Join-Path $trustedTaskRoot ''bundle''',
        '$bundleSourceFull = [IO.Path]::GetFullPath($BundleSourcePath).TrimEnd(',
        '# The core runner and its verified tooling files resolve from the same directory.',
        '$cursor = if ($cursor -is [IO.FileInfo]) {',
        '$cursor = if ($pathItem -is [IO.FileInfo]) {',
        '$pathItem.Directory',
        '$pathItem.Parent',
        '$cursor.Directory',
        '$cursor.Parent',
        '$trustedOutputRoot = Join-Path $trustedTaskRoot ''out''',
        'Assert-ProtectedTaskDirectory -Path $trustedTaskRoot',
        'Assert-ProtectedTaskDirectory -Path $trustedOutputRoot',
        '$resultPath = Join-Path $trustedOutputRoot $TrustedResultLeaf',
        '[Parameter(Mandatory)][string] $RuntimeRoot,',
        '-not [IO.Path]::IsPathRooted($RuntimeRoot) -or',
        '$expectedRuntimeRoot = [IO.Path]::GetFullPath((Join-Path $guestRootFull ''runtime''))',
        'The VM runtime root must be the controller-created guest runtime directory.',
        'function Assert-ProtectedRuntimeDirectory',
        '0x001201bf',
        '0x001301bf',
        'Assert-ProtectedRuntimeDirectory -Path $runtimeRootFull',
        'function Set-QuotedVmTaskPath',
        '-SourcePath $RuntimeRoot',
        '-DestinationPath $expectedRuntimeRoot',
        '$trustedOutputArgument = ''"'' + [IO.Path]::GetFullPath($trustedOutputRoot) + ''"''',
        'FileSystemRights]::ReadAndExecute',
        'Copy-VerifiedTrustedInput',
        '-TrustedResultPath "',
        '$actualDefinition.Settings.ExecutionTimeLimit',
        'DiscretionaryAclProtected',
        'function global:Get-DrVmRunnerProcesses',
        'Get-DrVmRunnerProcesses -UserSid $sid -SessionId $sessionId',
        '$guestRoot = [string]$workspaceRoots.guest_root',
        '$trustedTaskRoot = [string]$workspaceRoots.trusted_task_root',
        '$transport[''runner_process_baseline''] = @($runnerProcessBaseline)',
        'runner_process_inventory_complete =',
        'unexpected_runner_processes =',
        'terminated_runner_processes ='
    )) {
        if ($hostRunnerText.IndexOf($workspaceContract, [StringComparison]::Ordinal) -lt 0) {
            throw "The protected Windows VM workspace contract is missing '$workspaceContract'."
        }
    }
    $baseBegin = $hostRunnerText.IndexOf('if ($ForBase) {', [StringComparison]::Ordinal)
    $baseEnd = $hostRunnerText.IndexOf('if ($ForGuestRoot) {', $baseBegin, [StringComparison]::Ordinal)
    if ($baseBegin -lt 0 -or $baseEnd -le $baseBegin) {
        throw 'The protected workspace base ACL clause is missing.'
    }
    $baseAclClause = $hostRunnerText.Substring($baseBegin, $baseEnd - $baseBegin)
    $baseRights = @([regex]::Matches(
        $baseAclClause, '\[Security\.AccessControl\.FileSystemRights\]::([A-Za-z]+)') |
        ForEach-Object { $_.Groups[1].Value } | Sort-Object)
    if (($baseRights -join ',') -cne 'ReadAttributes,ReadPermissions,Traverse' -or
        $baseAclClause.IndexOf('[Security.AccessControl.InheritanceFlags]', [StringComparison]::Ordinal) -ge 0 -or
        $baseAclClause.IndexOf('[Security.AccessControl.PropagationFlags]', [StringComparison]::Ordinal) -ge 0 -or
        $baseAclClause.IndexOf('$security.AddAccessRule($ancestorRead)', [StringComparison]::Ordinal) -lt 0) {
        throw 'The runner base ACL must grant only non-inherited traverse, attribute read, and descriptor read rights.'
    }
    if ([regex]::Matches(
            $hostRunnerText,
            [regex]::Escape('-RuntimeRoot $runtime '),
            [Text.RegularExpressions.RegexOptions]::IgnoreCase
        ).Count -ne 2 -or
        [regex]::Matches(
            $hostRunnerText,
            [regex]::Escape('-RuntimeRoot $runtimeRoot '),
            [Text.RegularExpressions.RegexOptions]::IgnoreCase
        ).Count -ne 2) {
        throw 'Acceptance, recovery, and core scheduled tasks must each bind the controller-created runtime root.'
    }
    $resultSizeIndex = $hostRunnerText.IndexOf(
        "throw 'Guest result exceeds its size bound.'",
        [StringComparison]::Ordinal
    )
    $resultCopyIndex = $hostRunnerText.IndexOf(
        "Copy-Item -LiteralPath `$guestResultPath",
        [StringComparison]::Ordinal
    )
    $outputInventoryIndex = $hostRunnerText.IndexOf(
        '$remoteOutputSizes = @{}',
        [StringComparison]::Ordinal
    )
    $outputBoundIndex = $hostRunnerText.IndexOf(
        "throw 'Guest output exceeds its host collection bound.'",
        $outputInventoryIndex,
        [StringComparison]::Ordinal
    )
    $outputCopyIndex = $hostRunnerText.IndexOf(
        'Copy-Item -LiteralPath $guestOutputPath',
        $outputInventoryIndex,
        [StringComparison]::Ordinal
    )
    $corePollParamIndex = $hostRunnerText.IndexOf(
        'param($trustedRoot,$name,$maximumResultBytes,$registeredRunTicks)',
        [StringComparison]::Ordinal
    )
    $taskCompletionIndex = $hostRunnerText.IndexOf(
        '$taskCompleted = $taskState -ceq ''Ready'' -and',
        $corePollParamIndex,
        [StringComparison]::Ordinal
    )
    $resultReadIndex = $hostRunnerText.IndexOf(
        '$data = Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json',
        $corePollParamIndex,
        [StringComparison]::Ordinal
    )
    if (-not $hostRunnerText.Contains(
            'Get-Content -LiteralPath (Join-Path $BundleRoot ''result.json'') -Raw -Encoding UTF8 | ConvertFrom-Json')) {
        throw 'The host must preserve UTF-8 in the native result on Windows PowerShell.'
    }
    $registeredRunTimeIndex = $hostRunnerText.IndexOf(
        '$registeredLastRunTimeTicks = [long]$registered.LastRunTime.Ticks',
        [StringComparison]::Ordinal
    )
    $earlyResultReturnIndex = $hostRunnerText.IndexOf(
        'if (-not $taskCompleted)',
        $corePollParamIndex,
        [StringComparison]::Ordinal
    )
    $coreResultPathIndex = $hostRunnerText.IndexOf(
        '$file = Join-Path (Join-Path $trustedRoot ''out'') ''core-result.json''',
        $corePollParamIndex,
        [StringComparison]::Ordinal
    )
    $taskStateResolverIndex = $hostRunnerText.IndexOf(
        '$pollState = Resolve-ObserverTaskPollState',
        $resultReadIndex,
        [StringComparison]::Ordinal
    )
    $collectionGuard = $hostRunnerText.IndexOf(
        'if (-not $pollState.terminal -or ($nativePoll -and $decision -cne ''collect'') -or',
        $taskStateResolverIndex,
        [StringComparison]::Ordinal
    )
    if ($collectionGuard -le $taskStateResolverIndex -or
        $collectionGuard -ge $hostRunnerText.IndexOf('$guestResultBytes = Invoke-Command', $taskStateResolverIndex)) {
        throw 'A nonterminal task or native wait can reach guest result collection.'
    }
    $terminalResultGuardIndex = $hostRunnerText.IndexOf(
        'if ($pollState.terminal) {',
        $taskStateResolverIndex,
        [StringComparison]::Ordinal
    )
    $passTaskResultGuardIndex = $hostRunnerText.IndexOf(
        'if ($pollState.result_status -ceq ''passed'' -and',
        $terminalResultGuardIndex,
        [StringComparison]::Ordinal
    )
    if ($resultSizeIndex -lt 0 -or $resultCopyIndex -le $resultSizeIndex -or
        $outputInventoryIndex -lt 0 -or $outputBoundIndex -le $outputInventoryIndex -or
        $outputCopyIndex -le $outputBoundIndex -or
        $corePollParamIndex -lt 0 -or $taskCompletionIndex -le $corePollParamIndex -or
        $resultReadIndex -le $coreResultPathIndex -or
        $registeredRunTimeIndex -lt 0 -or $earlyResultReturnIndex -le $taskCompletionIndex -or
        $coreResultPathIndex -le $earlyResultReturnIndex -or
        $taskStateResolverIndex -le $resultReadIndex -or
        $terminalResultGuardIndex -le $taskStateResolverIndex -or
        $passTaskResultGuardIndex -le $terminalResultGuardIndex -or
        $hostRunnerText.IndexOf('process_jobs_closed = [bool]$jobsClosed',
            [StringComparison]::Ordinal) -lt 0) {
        throw 'The controller must wait for the scheduled task to terminate before reading its result, bound evidence before copying, and require closed process jobs for cleanup.'
    }
    $forgedRunningResult = Resolve-ObserverTaskPollState `
        -ResultStatus 'passed' `
        -TaskState 'Running' `
        -TaskResult 0 `
        -RegisteredLastRunTimeTicks 100 `
        -LastRunTimeTicks 200
    $staleReadyResult = Resolve-ObserverTaskPollState `
        -ResultStatus 'passed' `
        -TaskState 'Ready' `
        -TaskResult 0 `
        -RegisteredLastRunTimeTicks 100 `
        -LastRunTimeTicks 100
    $completedPassResult = Resolve-ObserverTaskPollState `
        -ResultStatus 'passed' `
        -TaskState 'Ready' `
        -TaskResult 0 `
        -RegisteredLastRunTimeTicks 100 `
        -LastRunTimeTicks 200
    $completedFailureResult = Resolve-ObserverTaskPollState `
        -ResultStatus 'failed' `
        -TaskState 'Ready' `
        -TaskResult 1 `
        -RegisteredLastRunTimeTicks 100 `
        -LastRunTimeTicks 200
    if ($forgedRunningResult.terminal -or $staleReadyResult.terminal -or
        -not $completedPassResult.terminal -or -not $completedFailureResult.terminal) {
        throw 'Core result polling must ignore forged in-flight status and retain completed pass/failure results.'
    }
    if ($hostRunnerText.IndexOf('-ExecutionPolicy RemoteSigned', [StringComparison]::Ordinal) -ge 0 -or
        $hostRunnerText.IndexOf('Get-DrVmTrustedPowerShellPath', [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf('Get-Command pwsh.exe', [StringComparison]::Ordinal) -ge 0 -or
        $hostRunnerText.IndexOf("edition -cne 'Core'", [StringComparison]::Ordinal) -lt 0 -or
        $hostRunnerText.IndexOf("effective_policy -cne 'RemoteSigned'", [StringComparison]::Ordinal) -lt 0) {
        throw 'The native scheduled task must use the inspected PowerShell 7.4+ Core RemoteSigned engine without a policy override.'
    }
    Assert-Fails {
        Assert-SshPowerShellVersion -Version '7.3.9' -Context 'Fixture SSH endpoint'
    } '7.4 or newer'
    foreach ($version in @('7.4', '7.4.0', '7.5.2', '8.0.0')) {
        Assert-SshPowerShellVersion -Version $version -Context 'Fixture SSH endpoint'
    }
    foreach ($version in @('7', '7.4-preview.1', 'not-a-version', $null)) {
        Assert-Fails {
            Assert-SshPowerShellVersion -Version $version -Context 'Fixture SSH endpoint'
        } 'numeric PowerShell version'
    }
    $script:capturedSshSession = $null
    function New-PSSession {
        param(
            [string] $HostName,
            [hashtable] $Options,
            [int] $ConnectingTimeout
        )
        $script:capturedSshSession = [pscustomobject]@{
            host_name = $HostName
            timeout = $ConnectingTimeout
            options = $Options
        }
        [pscustomobject]@{ transport = 'fixture' }
    }
    try {
        $null = New-SshControllerSession -HostAlias 'darkrenamer-vm'
        $originalOptions = $script:capturedSshSession.options
        $null = New-SshControllerSession -HostAlias 'darkrenamer-vm' -RestoreOnly
        $restore = $script:capturedSshSession
        if ($restore.timeout -ne 15000 -or $restore.host_name -cne 'darkrenamer-vm' -or
            $restore.options.BatchMode -cne 'yes' -or $restore.options.StrictHostKeyChecking -cne 'yes' -or
            $restore.options.ForwardAgent -cne 'no') { throw 'SSH restore policy changed.' }
        $script:capturedSshSession = $null
        foreach ($policy in @('', 'connect other yes yes no', 'connect darkrenamer-vm yes no no',
                'connect darkrenamer-vm no yes no', 'connect darkrenamer-vm yes yes yes')) {
            Assert-Fails {
                New-SshControllerSession -HostAlias 'darkrenamer-vm' -NativePolicy $policy
            } 'Invalid native SSH policy'
        }
        if ($null -ne $script:capturedSshSession) { throw 'A rejected policy opened a session.' }
        $null = New-SshControllerSession -HostAlias 'darkrenamer-vm' -NativePolicy 'connect darkrenamer-vm yes yes no'
        if ($originalOptions.Count -ne 3 -or $originalOptions.BatchMode -cne 'yes' -or
            $originalOptions.StrictHostKeyChecking -cne 'yes' -or $originalOptions.ForwardAgent -cne 'no') {
            throw 'Compatibility SSH policy changed.'
        }
    }
    finally {
        Remove-Item Function:\New-PSSession
    }
    if ($script:capturedSshSession.host_name -cne 'darkrenamer-vm' -or
        $script:capturedSshSession.options.Count -ne 3 -or
        $script:capturedSshSession.options.BatchMode -cne 'yes' -or
        $script:capturedSshSession.options.StrictHostKeyChecking -cne 'yes' -or
        $script:capturedSshSession.options.ForwardAgent -cne 'no') {
        throw 'The SSH PowerShell session did not enforce the required non-interactive host-key and agent options.'
    }
    Assert-Fails {
        Invoke-DrTestPowerShellEntrypoint -Kind controller -EntryPointPath $hostRunner -Parameters @{ BundleRoot = $valid.root; SshHost = 'user@darkrenamer-vm'; VerifiedTooling = [pscustomobject]@{} }
    } 'SshHost'
    $script:expectedVmGuid = [guid]'12345678-1234-5678-9abc-1234567890ab'
    $script:vmMatches = @([pscustomobject]@{ Id = $script:expectedVmGuid; Name = 'Exact VM'; State = 'Running' })
    $script:queriedVmId = [guid]::Empty
    $script:connectedVmId = [guid]::Empty
    function Get-VM {
        [CmdletBinding()]
        param([guid] $Id, [string] $Name)
        $script:queriedVmId = $Id
        $script:vmMatches
    }
    function New-PSSession {
        param([guid] $VMId, [Management.Automation.PSCredential] $Credential)
        $script:connectedVmId = $VMId
        [pscustomobject]@{ transport = 'direct-fixture' }
    }
    $fixtureSecret = [Security.SecureString]::new()
    $fixtureSecret.AppendChar('x')
    $fixtureCredential = [Management.Automation.PSCredential]::new('fixture-user', $fixtureSecret)
    try {
        $resolved = Resolve-DirectControllerVm -Name 'Exact VM' -ExpectedId $script:expectedVmGuid
        if ($script:queriedVmId -ne $script:expectedVmGuid) { throw 'Direct VM resolution must query the exact expected GUID.' }
        $null = New-DirectControllerSession -VmId $resolved.Id -Credential $fixtureCredential
        if ($script:connectedVmId -ne $script:expectedVmGuid) { throw 'Direct sessions must connect using the resolved GUID.' }
        Assert-Fails { Resolve-DirectControllerVm -Name 'Another VM' -ExpectedId $script:expectedVmGuid } 'GUID and exact name'
        Assert-Fails {
            Resolve-DirectControllerVm -Name 'Exact VM' -ExpectedId ([guid]'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee')
        } 'GUID and exact name'
        $script:vmMatches = @($script:vmMatches[0], $script:vmMatches[0])
        Assert-Fails { Resolve-DirectControllerVm -Name 'Exact VM' } 'exactly one VM'
    }
    finally {
        Remove-Item Function:\Get-VM
        Remove-Item Function:\New-PSSession
        $fixtureSecret.Dispose()
    }
    $guestTransferRoot = 'C:\Users\TestUser\AppData\Local\Temp\DarkReNamerTests-0123456789abcdef0123456789abcdef'
    $copyInPath = Join-GuestWindowsPath -Root $guestTransferRoot -Leaf 'bundle.json'
    $copyOutPath = Join-GuestWindowsPath -Root ($guestTransferRoot + '\') -Leaf 'result.json'
    if ($copyInPath -cne ($guestTransferRoot + '\bundle.json') -or
        $copyOutPath -cne ($guestTransferRoot + '\result.json')) {
        throw 'Guest copy paths must use Windows separators without resolving a local PowerShell drive.'
    }
    Assert-Fails {
        Join-GuestWindowsPath -Root $guestTransferRoot -Leaf '..\result.json'
    } 'Invalid bundle file name'
    $failureDiagnostic = [pscustomobject]@{
        classification = 'sampled-grid-uniform'
        scope = 'sparse-samples-only'
        file = 'rename-preview.solid-diagnostic.png'
        sha256 = 'a' * 64
        bytes = 1234L
    }
    $diagnosticGui = [pscustomobject]@{
        flow = [pscustomobject]@{
            foreground_observations = @(
                [pscustomobject]@{ label = 'first' }
                [pscustomobject]@{
                    label = 'failed capture'
                    solid_image_diagnostic = $failureDiagnostic
                }
            )
        }
    }
    $selectedDiagnostics = @(Get-CoreGuiFailureDiagnosticOutputs -Gui $diagnosticGui)
    if ($selectedDiagnostics.Count -ne 1 -or
        $selectedDiagnostics[0].file -cne $failureDiagnostic.file -or
        $selectedDiagnostics[0].sha256 -cne $failureDiagnostic.sha256 -or
        $selectedDiagnostics[0].bytes -ne $failureDiagnostic.bytes) {
        throw 'Core GUI failure diagnostic selection changed its exact file binding.'
    }
    if (@(Get-CoreGuiFailureDiagnosticOutputs -Gui $null).Count -ne 0 -or
        @(Get-CoreGuiFailureDiagnosticOutputs -Gui ([pscustomobject]@{
            flow = [pscustomobject]@{ foreground_observations = @() }
        })).Count -ne 0) {
        throw 'Core GUI failure diagnostic selection did not remain optional.'
    }
    $duplicateDiagnosticGui = $diagnosticGui | ConvertTo-Json -Depth 8 | ConvertFrom-Json
    $duplicateDiagnosticGui.flow.foreground_observations += [pscustomobject]@{
        label = 'duplicate'
        solid_image_diagnostic = $failureDiagnostic
    }
    Assert-Fails {
        Get-CoreGuiFailureDiagnosticOutputs -Gui $duplicateDiagnosticGui
    } 'duplicate file reference'
    foreach ($mutation in @('unsafe', 'missing', 'malformed')) {
        $changedDiagnosticGui = $diagnosticGui | ConvertTo-Json -Depth 8 | ConvertFrom-Json
        $changed = $changedDiagnosticGui.flow.foreground_observations[1].solid_image_diagnostic
        switch ($mutation) {
            'unsafe' { $changed.file = '..\capture.png' }
            'missing' { $changed.PSObject.Properties.Remove('file') }
            'malformed' { $changed.sha256 = 'not-a-digest' }
        }
        Assert-Fails {
            Get-CoreGuiFailureDiagnosticOutputs -Gui $changedDiagnosticGui
        } $(if ($mutation -ceq 'unsafe') {
            'Invalid bundle file name'
        } else {
            'malformed reference'
        })
    }
    $solidSamples = Measure-ScreenshotSparseVariation `
        -Width 128 `
        -Height 128 `
        -ReadArgb { param($x, $y) 7 }
    if ($solidSamples.has_sampled_variation -or
        $solidSamples.first_argb -ne 7 -or
        $solidSamples.step_x -ne 2 -or
        $solidSamples.step_y -ne 2 -or
        $solidSamples.sample_count -ne 4096 -or
        $solidSamples.distinct_sample_count -ne 1) {
        throw 'Sparse screenshot measurement did not identify a uniform sample grid.'
    }
    $unsampledVariation = Measure-ScreenshotSparseVariation `
        -Width 128 `
        -Height 128 `
        -ReadArgb {
            param($x, $y)
            if ($x -eq 1 -and $y -eq 1) { 9 } else { 7 }
        }
    if ($unsampledVariation.has_sampled_variation -or
        $unsampledVariation.sample_count -ne 4096 -or
        $unsampledVariation.distinct_sample_count -ne 1) {
        throw 'Sparse screenshot measurement claimed knowledge of an unsampled pixel.'
    }
    $sampledVariation = Measure-ScreenshotSparseVariation `
        -Width 128 `
        -Height 128 `
        -ReadArgb {
            param($x, $y)
            if ($x -eq 2 -and $y -eq 0) { 9 } else { 7 }
        }
    if (-not $sampledVariation.has_sampled_variation -or
        $sampledVariation.first_argb -ne 7 -or
        $sampledVariation.step_x -ne 2 -or
        $sampledVariation.step_y -ne 2 -or
        $sampledVariation.sample_count -ne 2 -or
        $sampledVariation.distinct_sample_count -ne 2) {
        throw 'Sparse screenshot measurement did not identify sampled variation.'
    }
    Assert-Fails {
        Measure-ScreenshotSparseVariation `
            -Width 10001 `
            -Height 10000 `
            -ReadArgb { param($x, $y) 7 }
    } 'Screenshot sample bounds exceed the resource limit'
    $bindingTokens = $null
    $bindingErrors = $null
    $runnerAst = [Management.Automation.Language.Parser]::ParseInput(
        $runnerText, [ref]$bindingTokens, [ref]$bindingErrors)
    $captureFunction = $runnerAst.Find({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Save-WindowScreenshot'
    }, $true)
    $captureText = $captureFunction.Extent.Text
    $sampleIndex = $captureText.IndexOf(
        '$sampleObservation = Measure-ScreenshotSparseVariation',
        [StringComparison]::Ordinal
    )
    $diagnosticSaveIndex = $captureText.IndexOf(
        '$bitmap.Save($diagnosticPath, [Drawing.Imaging.ImageFormat]::Png)',
        [StringComparison]::Ordinal
    )
    $diagnosticHashIndex = $captureText.IndexOf(
        'sha256 = Get-LowerSha256 -Path $diagnosticPath',
        [StringComparison]::Ordinal
    )
    $diagnosticObservationIndex = $captureText.IndexOf(
        '-NotePropertyName solid_image_diagnostic',
        [StringComparison]::Ordinal
    )
    $solidFailureIndex = $captureText.IndexOf(
        'throw "$Label screenshot is a solid image."',
        [StringComparison]::Ordinal
    )
    if ($sampleIndex -lt 0 -or
        $diagnosticSaveIndex -le $sampleIndex -or
        $diagnosticObservationIndex -le $diagnosticSaveIndex -or
        $diagnosticHashIndex -le $diagnosticObservationIndex -or
        $solidFailureIndex -le $diagnosticHashIndex) {
        throw 'Sparse-solid capture must preserve and hash the exact failed bitmap before failing.'
    }
    $failureSelectionIndex = $hostRunnerText.IndexOf(
        '$failureDiagnostics = @(Get-CoreGuiFailureDiagnosticOutputs -Gui $result.gui)',
        [StringComparison]::Ordinal
    )
    $acceptedOutputLoopIndex = $hostRunnerText.IndexOf(
        'foreach ($output in $outputs)',
        $failureSelectionIndex,
        [StringComparison]::Ordinal
    )
    $failureOutputLoopIndex = $hostRunnerText.IndexOf(
        'foreach ($diagnosticOutput in $failureDiagnostics)',
        $acceptedOutputLoopIndex,
        [StringComparison]::Ordinal
    )
    if ($failureSelectionIndex -lt 0 -or
        $acceptedOutputLoopIndex -le $failureSelectionIndex -or
        $failureOutputLoopIndex -le $acceptedOutputLoopIndex) {
        throw 'Core GUI failure diagnostics must be collected separately from accepted screenshots.'
    }
    $collectionParameter = @($captureFunction.Body.ParamBlock.Parameters | Where-Object {
        $_.Name.VariablePath.UserPath -ceq 'ForegroundObservations'
    })
    if ($collectionParameter.Count -ne 1) { throw 'Screenshot observation parameter is missing.' }
    $bindingProbe = [scriptblock]::Create(
        'param(' + $collectionParameter[0].Extent.Text + ') $ForegroundObservations.Add("first"); $ForegroundObservations.Count')
    $emptyObservations = [Collections.Generic.List[object]]::new()
    if ((& $bindingProbe -ForegroundObservations $emptyObservations) -ne 1 -or
        $emptyObservations.Count -ne 1) {
        throw 'The first screenshot must accept and populate the initially empty observation list.'
    }
    foreach ($requiredCoreRegistrationSource in @(
        'var providerType = typeof(UIAutomationClientsideProviders.UIAutomationClientSideProviders);',
        'var providerName = providerType.Assembly.GetName();',
        'providerName.Name = providerType.Namespace;',
        'RegisterClientSideProviderAssembly(providerName);'
    )) {
        if ($runnerText.IndexOf($requiredCoreRegistrationSource, [StringComparison]::Ordinal) -lt 0) {
            throw "The UI Automation initializer is missing the Core-safe provider registration '$requiredCoreRegistrationSource'."
        }
    }
    if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
        Initialize-NativeCapture
        $initialDpiContext = [DarkReNamerVmNative]::GetThreadDpiAwarenessContext()
        $perMonitorV2 = [IntPtr](-4)
        $dpiScope = [DarkReNamerVmNative+DpiAwarenessScope]::Enter($perMonitorV2)
        try {
            if (-not [DarkReNamerVmNative]::IsCurrentThreadDpiAwarenessContext($perMonitorV2)) {
                throw 'The observer thread did not enter PerMonitorV2 DPI awareness.'
            }
        }
        finally { $dpiScope.Dispose() }
        if (-not [DarkReNamerVmNative]::IsCurrentThreadDpiAwarenessContext($initialDpiContext)) {
            throw 'The observer thread did not restore DPI awareness after success.'
        }
        Assert-Fails -Expected 'intentional DPI scope failure' -Action {
            $dpiScope = [DarkReNamerVmNative+DpiAwarenessScope]::Enter($perMonitorV2)
            try { throw 'intentional DPI scope failure' }
            finally { $dpiScope.Dispose() }
        }
        if (-not [DarkReNamerVmNative]::IsCurrentThreadDpiAwarenessContext($initialDpiContext)) {
            throw 'The observer thread did not restore DPI awareness after failure.'
        }
        Assert-Win32Failure -NativeErrorCode 87 -Label 'Invalid observer DPI context' `
            -MessageFragments @('[dpi before=0x', 'requested=0x0', 'entryReturn=0x0',
                'entered=?', 'entrySetLastError=87', 'LastError may be stale') -Action {
            [void][DarkReNamerVmNative+DpiAwarenessScope]::Enter([IntPtr]::Zero)
        }
        if (-not [DarkReNamerVmNative]::IsCurrentThreadDpiAwarenessContext($initialDpiContext)) {
            throw 'A rejected DPI context changed the observer thread.'
        }
        if ($null -eq [Windows.Automation.AutomationElement]::RootElement) {
            throw 'In-process PowerShell Core UI Automation initialization returned no root element.'
        }
        $initScript = @'
$ErrorActionPreference = 'Stop'
$runnerPath = 'GUEST_RUNNER_PATH'
$moduleLoaderPath = 'MODULE_LOADER_PATH'
& $runnerPath -BundleRoot 'GUEST_BUNDLE_PATH' -ExpectedSessionId 1 -ValidateOnly
$tokens = $null
$errors = $null
$fromFile = [Management.Automation.Language.Parser]::ParseFile($runnerPath, [ref]$tokens, [ref]$errors)
$fromUtf8 = [Management.Automation.Language.Parser]::ParseInput([IO.File]::ReadAllText($runnerPath, [Text.Encoding]::UTF8), [ref]$tokens, [ref]$errors)
$stringNode = { param($node) $node -is [Management.Automation.Language.StringConstantExpressionAst] }
$fileStrings = @($fromFile.FindAll($stringNode, $true) | ForEach-Object Value)
$utf8Strings = @($fromUtf8.FindAll($stringNode, $true) | ForEach-Object Value)
if ($fileStrings.Count -ne $utf8Strings.Count) { throw 'Guest script string decoding differs from UTF-8.' }
for ($index = 0; $index -lt $fileStrings.Count; $index++) {
    if ($fileStrings[$index] -cne $utf8Strings[$index]) { throw 'Guest script string decoding differs from UTF-8.' }
}
. $moduleLoaderPath
Invoke-DrTestPowerShellModuleScope -Kind guest -Action {
    Initialize-GuiObserverProcessDpi
    Initialize-GuiObserverProcessDpi
    Initialize-NativeCapture
}
'@
        $moduleLoaderPath = Join-Path $toolingScriptsRoot 'tests/support/windows-vm-module-loader.ps1'
        $initScript = $initScript.Replace('GUEST_RUNNER_PATH', $valid.runner.Replace("'", "''")).Replace(
            'GUEST_BUNDLE_PATH',
            $valid.root.Replace("'", "''")
        ).Replace('MODULE_LOADER_PATH', $moduleLoaderPath.Replace("'", "''"))
        $encodedInit = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($initScript))
        $initStdoutPath = Join-Path $valid.root 'uia-core-init.stdout.txt'
        $initStderrPath = Join-Path $valid.root 'uia-core-init.stderr.txt'
        $missingExecutable = Join-Path $valid.root 'missing-process-creation-fixture.exe'
        if (Test-Path -LiteralPath $missingExecutable) { throw 'Missing-process fixture is occupied.' }
        Assert-Win32Failure -NativeErrorCode 2 -Label 'Missing native process creation' -Action {
            Start-JobBoundProcess -FilePath $missingExecutable -Arguments '' -WorkingDirectory $valid.root
        }
        $launchRequestTimestamp = [Diagnostics.Stopwatch]::GetTimestamp()
        $initProcess = Start-JobBoundProcess `
            -FilePath (Join-Path $PSHOME 'pwsh.exe') `
            -Arguments "-NoLogo -NoProfile -NonInteractive -EncodedCommand $encodedInit" `
            -WorkingDirectory $valid.root `
            -StdoutPath $initStdoutPath `
            -StderrPath $initStderrPath
        try {
            $launchReturnedTimestamp = [Diagnostics.Stopwatch]::GetTimestamp()
            if ($initProcess.ProcessCreateBeginTimestamp -lt $launchRequestTimestamp -or
                $initProcess.ProcessCreateEndTimestamp -lt $initProcess.ProcessCreateBeginTimestamp -or
                $initProcess.ProcessCreateEndTimestamp -gt $launchReturnedTimestamp -or
                $initProcess.ProcessCreateBeginTimestamp -ne $initProcess.owner.ProcessCreateBeginTimestamp -or
                $initProcess.ProcessCreateEndTimestamp -ne $initProcess.owner.ProcessCreateEndTimestamp) {
                throw 'Native process creation interval is outside its monotonic launch bounds.'
            }
            $initResult = Wait-JobBoundProcessWithOutputLimit `
                -State $initProcess `
                -StdoutPath $initStdoutPath `
                -StderrPath $initStderrPath `
                -TimeoutSeconds 30
            if ($initResult.failure_reason -or $initProcess.process.ExitCode -ne 0) {
                $initError = [IO.File]::ReadAllText($initStderrPath, [Text.Encoding]::UTF8).Trim()
                throw "Fresh PowerShell Core UI Automation initialization failed: $initError"
            }
        }
        finally {
            if (-not $initProcess.job_closed) {
                if ($initProcess.owner.ActiveProcessCount -gt 0) {
                    Stop-JobBoundProcess -State $initProcess
                }
                if (-not (Close-JobBoundProcess -State $initProcess)) {
                    throw 'Fresh PowerShell Core UI Automation initialization job did not close cleanly.'
                }
            }
            $initProcess.process.Dispose()
        }

        $previousExecutionState = Enter-TestExecutionState
        if ($previousExecutionState -isnot [uint32]) {
            throw 'The execution-state helper did not return the previous Windows flags.'
        }
        Exit-TestExecutionState -Previous $previousExecutionState

        $lockProbe = Join-Path $valid.root 'desktop-lock-probe.ps1'
        $lockProbeText = @'
if ($env:DARKRENAMER_LOCK_MODE -ceq 'runner') {
    try {
        & $env:DARKRENAMER_LOCK_RUNNER `
            -BundleRoot $env:DARKRENAMER_LOCK_BUNDLE `
            -ExpectedSessionId ([int]$env:DARKRENAMER_LOCK_SESSION)
    }
    catch {
    }
    $result = Get-Content -LiteralPath (Join-Path $env:DARKRENAMER_LOCK_BUNDLE 'result.json') -Raw |
        ConvertFrom-Json
    $state = if ($result.status -ceq 'failed' -and
        $result.failure_reason -ceq 'desktop_busy' -and
        @($result.tests).Count -eq 0 -and
        $null -eq $result.gui) { 'busy-result' } else { 'unexpected-result' }
    [IO.File]::WriteAllText($env:DARKRENAMER_LOCK_OUTPUT, $state)
    return
}
. 'MODULE_LOADER_PATH'
Invoke-DrTestPowerShellModuleScope `
    -Kind guest `
    -Action {
        param($SessionId, $OutputPath)
        $lock = Enter-DesktopTestLock -SessionId $SessionId
        try {
            $state = if ($null -eq $lock) { 'busy' } else { 'acquired' }
            [IO.File]::WriteAllText($OutputPath, $state)
        }
        finally {
            Exit-DesktopTestLock -Lock $lock
        }
    } `
    -ArgumentList @([int]$env:DARKRENAMER_LOCK_SESSION, $env:DARKRENAMER_LOCK_OUTPUT)
'@
        $lockProbeText = $lockProbeText.Replace(
            'MODULE_LOADER_PATH',
            $moduleLoaderPath.Replace("'", "''")
        )
        [IO.File]::WriteAllText($lockProbe, $lockProbeText)
        function Invoke-DesktopLockProbe {
            param(
                [Parameter(Mandatory)][string] $OutputPath,
                [switch] $RunGuest
            )

            $names = @(
                'DARKRENAMER_LOCK_RUNNER'
                'DARKRENAMER_LOCK_BUNDLE'
                'DARKRENAMER_LOCK_SESSION'
                'DARKRENAMER_LOCK_OUTPUT'
                'DARKRENAMER_LOCK_MODE'
            )
            $original = @{}
            foreach ($name in $names) {
                $original[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
            }
            try {
                [Environment]::SetEnvironmentVariable('DARKRENAMER_LOCK_RUNNER', $valid.runner, 'Process')
                [Environment]::SetEnvironmentVariable('DARKRENAMER_LOCK_BUNDLE', $valid.root, 'Process')
                [Environment]::SetEnvironmentVariable('DARKRENAMER_LOCK_SESSION', [string][Diagnostics.Process]::GetCurrentProcess().SessionId, 'Process')
                [Environment]::SetEnvironmentVariable('DARKRENAMER_LOCK_OUTPUT', $OutputPath, 'Process')
                $mode = if ($RunGuest) { 'runner' } else { 'probe' }
                [Environment]::SetEnvironmentVariable('DARKRENAMER_LOCK_MODE', $mode, 'Process')
                & (Get-Process -Id $PID).Path -NoLogo -NoProfile -NonInteractive -File $lockProbe
                if ($LASTEXITCODE -ne 0) {
                    throw "Desktop lock probe failed with exit code $LASTEXITCODE."
                }
            }
            finally {
                foreach ($name in $names) {
                    [Environment]::SetEnvironmentVariable($name, $original[$name], 'Process')
                }
            }
            [IO.File]::ReadAllText($OutputPath)
        }

        $currentSession = [Diagnostics.Process]::GetCurrentProcess().SessionId
        $parentLock = Enter-DesktopTestLock -SessionId $currentSession
        if ($null -eq $parentLock) {
            throw 'The desktop lock fixture could not acquire its initial lock.'
        }
        try {
            $busyState = Invoke-DesktopLockProbe -OutputPath (Join-Path $valid.root 'desktop-lock-busy.txt')
            if ($busyState -cne 'busy') {
                throw 'A concurrent guest process acquired the occupied desktop lock.'
            }
            $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
            $principal = [Security.Principal.WindowsPrincipal]::new($identity)
            if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
                $script:protectedResultFixturePaths.Add((Join-Path $valid.root 'result.json'))
                $busyResultState = Invoke-DesktopLockProbe `
                    -OutputPath (Join-Path $valid.root 'desktop-lock-result.txt') `
                    -RunGuest
                if ($busyResultState -cne 'busy-result') {
                    throw 'A busy guest runner did not write the expected fail-closed result.'
                }
            }
        }
        finally {
            Exit-DesktopTestLock -Lock $parentLock
        }
        $releasedState = Invoke-DesktopLockProbe -OutputPath (Join-Path $valid.root 'desktop-lock-released.txt')
        if ($releasedState -cne 'acquired') {
            throw 'The desktop lock remained occupied after its owner released it.'
        }

        foreach ($expectedExitCode in @(0, 7)) {
            $nativeStdout = Join-Path $valid.root "native-exit-$expectedExitCode.stdout.txt"
            $nativeStderr = Join-Path $valid.root "native-exit-$expectedExitCode.stderr.txt"
            $ownedProcess = Start-JobBoundProcess `
                -FilePath (Join-Path $env:SystemRoot 'System32\cmd.exe') `
                -Arguments "/d /c `"echo synthetic-exit-$expectedExitCode & exit /b $expectedExitCode`"" `
                -WorkingDirectory $valid.root `
                -StdoutPath $nativeStdout `
                -StderrPath $nativeStderr
            try {
                $ownedResult = Wait-JobBoundProcessWithOutputLimit `
                    -State $ownedProcess `
                    -StdoutPath $nativeStdout `
                    -StderrPath $nativeStderr `
                    -TimeoutSeconds 10
                if ($ownedResult.failure_reason) {
                    throw "Synthetic exit-$expectedExitCode child failed ($($ownedResult.failure_reason))."
                }
                if ($ownedProcess.process.ExitCode -ne $expectedExitCode) {
                    throw "Synthetic child exit code was $($ownedProcess.process.ExitCode), expected $expectedExitCode."
                }
                if ([IO.File]::ReadAllText($nativeStdout).IndexOf(
                    "synthetic-exit-$expectedExitCode",
                    [StringComparison]::Ordinal
                ) -lt 0) {
                    throw "Synthetic exit-$expectedExitCode stdout was not captured."
                }
            }
            catch {
                # Cleanup can fail too. Keep the primary failure in the job log.
                [Console]::Error.WriteLine($_.Exception.Message)
                throw
            }
            finally {
                try {
                    if (-not $ownedProcess.job_closed) {
                        if ($ownedProcess.owner.ActiveProcessCount -gt 0) {
                            Stop-JobBoundProcess -State $ownedProcess
                        }
                        if (-not (Close-JobBoundProcess -State $ownedProcess)) {
                            $detail = $ownedProcess | Select-Object job_active_processes_at_primary_exit,
                                job_process_snapshot, job_active_processes_at_close, job_had_survivors,
                                job_forced_termination, job_empty, job_closed, job_capture_complete |
                                ConvertTo-Json -Depth 3 -Compress
                            throw "Synthetic exit-$expectedExitCode child job did not close cleanly. $detail"
                        }
                    }
                }
                finally {
                    $ownedProcess.process.Dispose()
                }
            }
        }
    }
    $summary = Read-RustTestSummary `
        -Stdout "running 2 tests`ntest alpha ... ok`ntest beta ... ignored`ntest result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s`n" `
        -Stderr ''
    if ($summary.outcome -cne 'ok' -or
        $summary.passed -ne 1 -or
        $summary.failed -ne 0 -or
        $summary.ignored -ne 1) {
        throw 'Rust test result summary was parsed incorrectly.'
    }
    Assert-Fails {
        Read-RustTestSummary -Stdout 'no summary' -Stderr ''
    } 'stdout must contain a test result summary'
    $nestedSummary = Read-RustTestSummary `
        -Stdout "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s`ntest result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s`n" `
        -Stderr 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out'
    if ($nestedSummary.passed -ne 3 -or $nestedSummary.failed -ne 0 -or
        $nestedSummary.ignored -ne 1 -or $nestedSummary.filtered -ne 0) {
        throw 'The final parent libtest summary was not selected from stdout.'
    }
    Assert-Fails {
        Read-RustTestSummary `
            -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out;' `
            -Stderr ''
    } 'must not filter tests'
    # Exercise the real optional binding while a zero budget prevents native launch.
    foreach ($order in @($null, '', 'hidden-visible', 'visible-hidden')) {
        $bindingRoot = Join-Path $temporaryRoot ('refresh-binding-' + [Guid]::NewGuid().ToString('N'))
        [void](New-Item -ItemType Directory -Path $bindingRoot)
        $bindingResult = Invoke-RustTestBinary -Test ([pscustomobject]@{
            file = 'not-launched.exe'; sha256 = ('0' * 64)
        }) -Root $bindingRoot -OutputRoot $bindingRoot -RuntimeRoot $bindingRoot `
            -Index 1 -TimeoutSeconds 600 -OutputBudgetBytes 0 -RefreshProfileOrder $order
        if ($bindingResult.failure_reason -cne 'suite_output_limit_exceeded') {
            throw 'Empty/default and declared diagnostic orders must bind without launching.'
        }
    }
    $modelBindingRoot = Join-Path $temporaryRoot ('model-binding-' + [Guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $modelBindingRoot)
    $modelBinding = Invoke-RustTestBinary -Test ([pscustomobject]@{
        name = 'darknamer_app'; file = 'not-launched.exe'; sha256 = ('0' * 64)
    }) -Root $modelBindingRoot -OutputRoot $modelBindingRoot -RuntimeRoot $modelBindingRoot `
        -Index 1 -TimeoutSeconds 1200 -OutputBudgetBytes 0 -ProfileRuntimeModel
    if ($modelBinding.failure_reason -cne 'suite_output_limit_exceeded' -or
        $modelBinding.test_name -cne
            'windows::list_view::native_tests::profile_runtime_model_baseline') {
        throw 'Runtime model selector did not bind one exact ignored app test.'
    }
    Assert-Fails {
        Invoke-RustTestBinary -Test ([pscustomobject]@{
            name = 'wrong_binary'; file = 'not-launched.exe'; sha256 = ('0' * 64)
        }) -Root $modelBindingRoot -OutputRoot $modelBindingRoot `
            -RuntimeRoot $modelBindingRoot -Index 2 -TimeoutSeconds 1200 `
            -OutputBudgetBytes 0 -ProfileRuntimeModel
    } 'one fixed exact case'
    $focusedBindingRoot = Join-Path $temporaryRoot ('focused-binding-' + [Guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $focusedBindingRoot)
    Assert-Fails {
        Invoke-RustTestBinary -Test ([pscustomobject]@{
            file = 'not-launched.exe'; sha256 = ('0' * 64)
        }) -Root $focusedBindingRoot -OutputRoot $focusedBindingRoot `
            -RuntimeRoot $focusedBindingRoot -Index 1 -TimeoutSeconds 600 `
            -OutputBudgetBytes 0 -FocusedIconTests
    } 'requires one fixed exact case'
    $singleBindingResult = Invoke-RustTestBinary -Test ([pscustomobject]@{
        file = 'not-launched.exe'; sha256 = ('0' * 64)
    }) -Root $focusedBindingRoot -OutputRoot $focusedBindingRoot `
        -RuntimeRoot $focusedBindingRoot -Index 2 -TimeoutSeconds 600 `
        -OutputBudgetBytes 0 -FocusedIconTests `
        -FocusedIconCase close_and_forced_destroy_retire
    if ($singleBindingResult.failure_reason -cne 'suite_output_limit_exceeded' -or
        $singleBindingResult.test_name -cne
            'windows::list_view::native_tests::icon_worker_close_and_forced_destroy_retire') {
        throw 'Single focused icon selector did not bind without launching.'
    }
    Assert-Fails {
        Invoke-RustTestBinary -Test ([pscustomobject]@{
            file = 'not-launched.exe'; sha256 = ('0' * 64)
        }) -Root $focusedBindingRoot -OutputRoot $focusedBindingRoot `
            -RuntimeRoot $focusedBindingRoot -Index 3 -TimeoutSeconds 600 `
            -OutputBudgetBytes 0 -FocusedRefreshTests
    } 'requires one fixed exact case'
    $refreshBindingResult = Invoke-RustTestBinary -Test ([pscustomobject]@{
        file = 'not-launched.exe'; sha256 = ('0' * 64)
    }) -Root $focusedBindingRoot -OutputRoot $focusedBindingRoot `
        -RuntimeRoot $focusedBindingRoot -Index 4 -TimeoutSeconds 600 `
        -OutputBudgetBytes 0 -FocusedRefreshTests `
        -FocusedRefreshCase native_dates_follow_locale_and_timezone
    if ($refreshBindingResult.failure_reason -cne 'suite_output_limit_exceeded' -or
        $refreshBindingResult.test_name -cne
            'windows::list_view::native_tests::full_refresh_native_dates_follow_locale_and_timezone') {
        throw 'Single focused refresh selector did not bind without launching.'
    }
    # The guest entrypoint must pass one fixed case at the actual helper call.
    $guestEntryPath = (Get-DrTestPowerShellModuleSpec -Kind guest).entry
    $guestEntryAst = [Management.Automation.Language.Parser]::ParseFile(
        $guestEntryPath, [ref]$null, [ref]$null)
    $guestCalls = @($guestEntryAst.FindAll({
        param($node)
        $node -is [Management.Automation.Language.CommandAst] -and
        $node.GetCommandName() -ceq 'Invoke-RustTestBinary'
    }, $true))
    if ($guestCalls.Count -ne 1) {
        throw 'Expected one guest invocation of the native test helper.'
    }
    $guestCall = [scriptblock]::Create($guestCalls[0].Extent.Text)
    $savedNativeHelper = (Get-Command Invoke-RustTestBinary).ScriptBlock
    try {
        function Invoke-RustTestBinary {
            param(
                [object] $Test, [string] $Root, [string] $OutputRoot,
                [string] $RuntimeRoot, [int] $Index, [int] $TimeoutSeconds,
                [string] $RefreshProfileOrder, [switch] $ProfileRuntimeModel,
                [switch] $FocusedIconTests,
                [switch] $FocusedRefreshTests,
                [ValidateSet('bootstrap_and_miss_keep_ui_responsive', 'bounds_eviction_and_stale_results',
                    'close_and_forced_destroy_retire', 'failures_and_message_loop_retire')]
                [string] $FocusedIconCase,
                [ValidateSet('native_rows_and_proposals', 'native_fallback_and_apply_lock',
                    'native_dates_follow_locale_and_timezone', 'native_viewport_focus_and_close')]
                [string] $FocusedRefreshCase, [long] $OutputBudgetBytes,
                [int] $VirtualExecutionCount, [int] $VirtualExecutionIteration,
                [string] $VirtualExecutionSourceSha
            )
            [pscustomobject]@{
                focused = [bool]$FocusedIconTests
                has_case = $PSBoundParameters.ContainsKey('FocusedIconCase')
                case = $FocusedIconCase
                runtime_model = [bool]$ProfileRuntimeModel
                virtual_count = $VirtualExecutionCount
                virtual_iteration = $VirtualExecutionIteration
                virtual_source = $VirtualExecutionSourceSha
            }
        }
        $verified = [pscustomobject]@{
            root = $focusedBindingRoot
            tests = @([pscustomobject]@{ file = 'not-launched.exe' })
            manifest = [pscustomobject]@{ source_sha = ('a' * 40) }
        }
        $testInvocations = @([pscustomobject]@{
            test = $verified.tests[0]
            case = 'close_and_forced_destroy_retire'
        })
        $index = 0
        $OutputRoot = $focusedBindingRoot
        $effectiveRuntimeRoot = $focusedBindingRoot
        $TestTimeoutSeconds = 600
        $RefreshProfileOrder = ''
        $ProfileRuntimeModel = $false
        $FocusedIconTests = $true
        $FocusedRefreshTests = $false
        $VirtualExecutionCount = 0
        $VirtualExecutionIteration = 0
        $testOutputBudgetBytes = [long]0
        $caseTimeoutSeconds = 600
        $focusedCaseArguments = @{ FocusedIconCase = 'close_and_forced_destroy_retire' }
        $selectedCall = & $guestCall
        if (-not $selectedCall.has_case -or
            $selectedCall.case -cne 'close_and_forced_destroy_retire') {
            throw 'The guest failed to bind its selected fixed focused case.'
        }
        $focusedCaseArguments = @{ FocusedIconCase = 'arbitrary_test' }
        Assert-Fails { & $guestCall } 'Cannot validate argument'
        $focusedCaseArguments = @{}
        $FocusedIconTests = $false
        $VirtualExecutionCount = 100
        $virtualCall = & $guestCall
        if ($virtualCall.virtual_count -ne 100 -or $virtualCall.virtual_iteration -ne 0 -or
            $virtualCall.virtual_source -cne ('a' * 40)) {
            throw 'The actual guest call must bind count, warmup iteration zero and frozen source.'
        }
        $VirtualExecutionCount = 0
    }
    finally {
        Set-Item Function:\Invoke-RustTestBinary $savedNativeHelper
    }
    $guestEntryText = [IO.File]::ReadAllText($guestEntryPath, [Text.Encoding]::UTF8)
    $completionText = $guestEntryText.Replace("`r`n", "`n")
    $completionStart = $completionText.IndexOf(
        '    $applicationArtifact = if ($candidateLane)', [StringComparison]::Ordinal)
    $completionEnd = $completionText.IndexOf("`n}`ncatch {", $completionStart,
        [StringComparison]::Ordinal)
    if ($completionStart -lt 0 -or $completionEnd -le $completionStart) {
        throw 'The actual guest completion path could not be isolated.'
    }
    $guestCompletion = [scriptblock]::Create(
        $completionText.Substring($completionStart, $completionEnd - $completionStart))
    $savedGuiSmoke = (Get-Command Invoke-GuiSmoke).ScriptBlock
    try {
        function Invoke-GuiSmoke {
            param($Application, $Root, $OutputRoot, $RuntimeRoot, $FixtureParentRoot,
                $ExpectedSession, $TimeoutSeconds, [switch]$RawEvidence)
            $script:completionGuiCalls++
            [pscustomobject]@{ status = 'passed' }
        }
        & {
            foreach ($selection in @('ordinary', 'refresh', 'runtime-model', 'focused', 'virtual')) {
                foreach ($outcome in @('passed', 'failed', 'missing')) {
                    $refreshProfile = $selection -ceq 'refresh'
                    $runtimeModel = $selection -ceq 'runtime-model'
                    $focusedTests = $selection -ceq 'focused'
                    $virtualExecution = $selection -ceq 'virtual'
                    $candidateLane = $false
                    $verified = [pscustomobject]@{
                        root = $focusedBindingRoot
                        manifest = [pscustomobject]@{ application = [pscustomobject]@{ file = 'not-launched.exe' } }
                    }
                    $testInvocations = @(1)
                    $result = [ordered]@{
                        tests = @(if ($outcome -cne 'missing') { [pscustomobject]@{ status = $outcome } })
                        gui = $null; status = 'running'; failure_reason = $null
                    }
                    $fixtureParentRoot = $focusedBindingRoot
                    $ExpectedSessionId = 1
                    $script:completionGuiCalls = 0
                    & $guestCompletion
                    $expectedGuiCalls = if ($selection -ceq 'ordinary') { 1 } else { 0 }
                    if ($script:completionGuiCalls -ne $expectedGuiCalls -or
                        ($selection -cne 'ordinary' -and $null -ne $result.gui) -or
                        (($result.status -ceq 'passed') -ne ($outcome -ceq 'passed'))) {
                        throw "Guest completion mixed diagnostic/GUI success: $selection/$outcome."
                    }
                }
            }
        }
    }
    finally {
        Set-Item Function:\Invoke-GuiSmoke $savedGuiSmoke
    }
    $loopStart = $guestEntryText.IndexOf(
        '    $testInvocations = [Collections.Generic.List[object]]::new()',
        [StringComparison]::Ordinal)
    $loopEnd = $guestEntryText.IndexOf(
        '    $applicationArtifact = if ($candidateLane)', $loopStart,
        [StringComparison]::Ordinal)
    if ($loopStart -lt 0 -or $loopEnd -le $loopStart) {
        throw 'The guest native execution loop could not be isolated for contract testing.'
    }
    $guestLoopText = $guestEntryText.Substring($loopStart, $loopEnd - $loopStart)
    $guestLoop = [scriptblock]::Create(
        'param([long] $remainingSuiteOutputBytes)' + "`n" + $guestLoopText)
    try {
        function Invoke-RustTestBinary {
            param(
                [object] $Test, [string] $Root, [string] $OutputRoot,
                [string] $RuntimeRoot, [int] $Index, [int] $TimeoutSeconds,
                [string] $RefreshProfileOrder, [switch] $ProfileRuntimeModel,
                [switch] $FocusedIconTests,
                [switch] $FocusedRefreshTests,
                [ValidateSet('bootstrap_and_miss_keep_ui_responsive', 'bounds_eviction_and_stale_results',
                    'close_and_forced_destroy_retire', 'failures_and_message_loop_retire')]
                [string] $FocusedIconCase,
                [ValidateSet('native_rows_and_proposals', 'native_fallback_and_apply_lock',
                    'native_dates_follow_locale_and_timezone', 'native_viewport_focus_and_close')]
                [string] $FocusedRefreshCase, [long] $OutputBudgetBytes,
                [int] $VirtualExecutionCount, [int] $VirtualExecutionIteration,
                [string] $VirtualExecutionSourceSha
            )
            $script:focusedLoopCalls.Add([pscustomobject]@{
                index = $Index
                case = if ($FocusedIconTests) { $FocusedIconCase } else { $FocusedRefreshCase }
                file = $Test.file
                sha256 = $Test.sha256
                timeout = $TimeoutSeconds
                budget = $OutputBudgetBytes
            })
            $malformed = $Index -eq -$script:focusedLoopFailAt
            $failed = $Index -eq $script:focusedLoopFailAt -or $malformed
            [pscustomobject]@{
                status = if ($failed) { 'failed' } else { 'passed' }
                test_name = $focusedFilter + $(if ($FocusedIconTests) { $FocusedIconCase } else { $FocusedRefreshCase })
                file = $Test.file
                sha256 = $Test.sha256
                job_cleanup = $true
                passed = if ($failed) { 0 } else { 1 }
                failed = if ($malformed) { $null } elseif ($failed) { 1 } else { 0 }
                stdout = [pscustomobject]@{ bytes = 1 }
                stderr = [pscustomobject]@{ bytes = 1 }
            }
        }
        $focusedNames = @(
            'windows::list_view::native_tests::icon_worker_bootstrap_and_miss_keep_ui_responsive',
            'windows::list_view::native_tests::icon_worker_bounds_eviction_and_stale_results',
            'windows::list_view::native_tests::icon_worker_close_and_forced_destroy_retire',
            'windows::list_view::native_tests::icon_worker_failures_and_message_loop_retire'
        )
        $verified = [pscustomobject]@{
            root = $focusedBindingRoot
            tests = @([pscustomobject]@{ file = 'one-frozen.exe'; sha256 = ('a' * 64) })
            manifest = [pscustomobject]@{
                source_sha = ('a' * 40)
                diagnostic = [pscustomobject]@{ test_names = $focusedNames }
            }
        }
        $OutputRoot = $focusedBindingRoot
        $effectiveRuntimeRoot = $focusedBindingRoot
        $TestTimeoutSeconds = 600
        $RefreshProfileOrder = ''
        $ProfileRuntimeModel = $false
        $FocusedIconTests = $true
        $FocusedIconCase = ''
        $FocusedRefreshTests = $false
        $FocusedRefreshCase = ''
        $focusedTests = $true
        $focusedCase = ''
        $focusedFilter = 'windows::list_view::native_tests::icon_worker_'
        foreach ($failureAt in @(0, 2, -2)) {
            $script:focusedLoopFailAt = $failureAt
            $script:focusedLoopCalls = [Collections.Generic.List[object]]::new()
            $result = [ordered]@{ tests = @(); failure_reason = $null }
            $testResults = [Collections.Generic.List[object]]::new()
            & $guestLoop ([long](8MB + 3))
            $expectedCount = if ($failureAt -eq 0) { 4 } else { 2 }
            if ($result.tests.Count -ne $expectedCount -or
                $script:focusedLoopCalls.Count -ne $expectedCount) {
                throw 'The guest did not execute the exact focused case prefix.'
            }
            if ($failureAt -eq -2 -and $null -ne $result.tests[1].failed) {
                throw 'The malformed first failure fixture lost its null count.'
            }
            for ($caseIndex = 0; $caseIndex -lt $expectedCount; $caseIndex++) {
                $call = $script:focusedLoopCalls[$caseIndex]
                if ($call.case -cne $focusedNames[$caseIndex].Substring(
                    'windows::list_view::native_tests::icon_worker_'.Length) -or
                    $call.index -ne ($caseIndex + 1) -or
                    $call.file -cne 'one-frozen.exe' -or $call.sha256 -cne ('a' * 64) -or
                    $call.timeout -lt 1 -or $call.timeout -gt 600 -or
                    $result.tests[$caseIndex].test_name -cne $focusedNames[$caseIndex]) {
                    throw 'The guest case process does not match its frozen inventory.'
                }
            }
            if ($script:focusedLoopCalls[0].budget -ne 8MB -or
                $script:focusedLoopCalls[1].budget -ne 8MB -or
                ($failureAt -eq 0 -and $script:focusedLoopCalls[2].budget -ne (8MB - 1))) {
                throw 'The guest did not share its remaining suite output budget.'
            }
        }
        $clockStatement = '$suiteClock = [Diagnostics.Stopwatch]::StartNew()'
        if ($guestLoopText.IndexOf($clockStatement, [StringComparison]::Ordinal) -lt 0) {
            throw 'The guest shared suite deadline is missing.'
        }
        foreach ($elapsedSeconds in @(599, 600)) {
            $clockedLoop = [scriptblock]::Create(
                'param([long] $remainingSuiteOutputBytes)' + "`n" +
                $guestLoopText.Replace($clockStatement,
                    ('$suiteClock = [pscustomobject]@{ Elapsed = [timespan]::FromSeconds(' +
                        $elapsedSeconds + ') }')))
            $script:focusedLoopFailAt = 0
            $script:focusedLoopCalls = [Collections.Generic.List[object]]::new()
            $result = [ordered]@{ tests = @(); failure_reason = $null }
            $testResults = [Collections.Generic.List[object]]::new()
            & $clockedLoop ([long](8MB + 3))
            if ($elapsedSeconds -eq 599) {
                if ($script:focusedLoopCalls.Count -ne 4 -or
                    @($script:focusedLoopCalls | Where-Object timeout -ne 1).Count -ne 0) {
                    throw 'The guest did not cap every case by the remaining suite deadline.'
                }
            }
            elseif ($script:focusedLoopCalls.Count -ne 0 -or
                $result.failure_reason -cne 'suite_timeout') {
                throw 'The guest started a case after the shared suite deadline.'
            }
        }
        $focusedNames = @(
            'windows::list_view::native_tests::full_refresh_native_rows_and_proposals',
            'windows::list_view::native_tests::full_refresh_native_fallback_and_apply_lock',
            'windows::list_view::native_tests::full_refresh_native_dates_follow_locale_and_timezone',
            'windows::list_view::native_tests::full_refresh_native_viewport_focus_and_close'
        )
        $verified.manifest.diagnostic.test_names = $focusedNames
        $focusedFilter = 'windows::list_view::native_tests::full_refresh_'
        $FocusedIconTests = $false
        $FocusedRefreshTests = $true
        foreach ($failureAt in @(0, 2)) {
            $script:focusedLoopFailAt = $failureAt
            $script:focusedLoopCalls = [Collections.Generic.List[object]]::new()
            $result = [ordered]@{ tests = @(); failure_reason = $null }
            $testResults = [Collections.Generic.List[object]]::new()
            & $guestLoop ([long](32MB))
            $expectedCount = if ($failureAt -eq 0) { 4 } else { 2 }
            if ($script:focusedLoopCalls.Count -ne $expectedCount -or
                $result.tests.Count -ne $expectedCount) {
                throw 'The refresh cases did not stop at their first failure.'
            }
            for ($caseIndex = 0; $caseIndex -lt $expectedCount; $caseIndex++) {
                $call = $script:focusedLoopCalls[$caseIndex]
                if ($call.case -cne $focusedNames[$caseIndex].Substring($focusedFilter.Length) -or
                    $call.index -ne ($caseIndex + 1) -or
                    $call.timeout -lt 1 -or $call.timeout -gt 600 -or
                    $call.budget -ne 8MB -or
                    $result.tests[$caseIndex].test_name -cne $focusedNames[$caseIndex]) {
                    throw 'The refresh case process differs from its fixed inventory or bound.'
                }
            }
        }
    }
    finally {
        Set-Item Function:\Invoke-RustTestBinary $savedNativeHelper
    }

    $refreshSummary = Read-RustTestSummary `
        -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out;' `
        -Stderr '' -RefreshProfile
    $modelSummary = Read-RustTestSummary `
        -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 401 filtered out;' `
        -Stderr '' -ProfileRuntimeModel
    if ($modelSummary.passed -ne 1 -or $modelSummary.filtered -ne 401) {
        throw 'Runtime model baseline did not accept the exact ignored test summary.'
    }
    foreach ($invalidModel in @(
        'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 401 filtered out;',
        'test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 401 filtered out;',
        'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;'
    )) {
        Assert-Fails {
            Read-RustTestSummary -Stdout $invalidModel -Stderr '' -ProfileRuntimeModel
        } 'must select exactly one ignored test'
    }
    $virtualSummary = Read-RustTestSummary `
        -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 350 filtered out;' `
        -Stderr '' -VirtualExecution
    if ($virtualSummary.passed -ne 1 -or $virtualSummary.filtered -ne 350) {
        throw 'Virtual execution did not accept the exact ignored test summary.'
    }
    foreach ($invalid in @(
        'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 350 filtered out;',
        'test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 350 filtered out;',
        'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;'
    )) {
        Assert-Fails {
            Read-RustTestSummary -Stdout $invalid -Stderr '' -VirtualExecution
        } 'must select exactly one ignored test'
    }
    if ($refreshSummary.passed -ne 1 -or $refreshSummary.filtered -ne 2) {
        throw 'The fixed refresh diagnostic did not accept its exact filtered summary.'
    }
    $failedRefreshSummary = Read-RustTestSummary `
        -Stdout 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 2 filtered out;' `
        -Stderr '' -RefreshProfile
    if ($failedRefreshSummary.outcome -cne 'FAILED' -or
        $failedRefreshSummary.passed -ne 0 -or $failedRefreshSummary.failed -ne 1 -or
        $failedRefreshSummary.ignored -ne 0 -or $failedRefreshSummary.filtered -ne 2) {
        throw 'The fixed refresh diagnostic lost parseable failed-test counts.'
    }
    Assert-Fails {
        Read-RustTestSummary `
            -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 357 filtered out;' `
            -Stderr '' -FocusedIconTests
    } 'requires one fixed exact case'
    $singleSummary = Read-RustTestSummary `
        -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 357 filtered out;' `
        -Stderr '' -FocusedIconTests `
        -FocusedIconCase close_and_forced_destroy_retire
    if ($singleSummary.passed -ne 1 -or $singleSummary.filtered -ne 357) {
        throw 'Single focused icon summary did not retain exact counts.'
    }
    $singleFailedSummary = Read-RustTestSummary `
        -Stdout 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 357 filtered out;' `
        -Stderr '' -FocusedIconTests `
        -FocusedIconCase close_and_forced_destroy_retire
    if ($singleFailedSummary.outcome -cne 'FAILED' -or $singleFailedSummary.failed -ne 1) {
        throw 'Single focused icon failed summary lost its actual count.'
    }
    $refreshSummary = Read-RustTestSummary `
        -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 357 filtered out;' `
        -Stderr '' -FocusedRefreshTests `
        -FocusedRefreshCase native_dates_follow_locale_and_timezone
    if ($refreshSummary.passed -ne 1 -or $refreshSummary.filtered -ne 357) {
        throw 'Single focused refresh summary did not retain exact counts.'
    }
    Assert-Fails {
        Read-RustTestSummary `
            -Stdout 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 356 filtered out;' `
            -Stderr '' -FocusedRefreshTests `
            -FocusedRefreshCase native_dates_follow_locale_and_timezone
    } 'exactly one unignored test'
    Assert-Fails {
        Read-RustTestSummary `
            -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 357 filtered out;' `
            -Stderr '' -FocusedRefreshCase native_dates_follow_locale_and_timezone
    } 'requires its fixed selector'
    Assert-Fails {
        Read-RustTestSummary `
            -Stdout 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 356 filtered out;' `
            -Stderr '' -FocusedIconTests `
            -FocusedIconCase close_and_forced_destroy_retire
    } 'exactly one unignored test'
    Assert-Fails {
        Read-RustTestSummary `
            -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 357 filtered out;' `
            -Stderr '' -FocusedIconCase close_and_forced_destroy_retire
    } 'requires its fixed selector'
    foreach ($invalid in @(
        'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 350 filtered out;',
        'test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 350 filtered out;',
        'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;',
        'test result: FAILED. 1 passed; 0 failed; 0 ignored; 0 measured; 350 filtered out;'
    )) {
        Assert-Fails {
            Read-RustTestSummary -Stdout $invalid -Stderr '' -FocusedIconTests `
                -FocusedIconCase close_and_forced_destroy_retire
        } 'exactly one unignored test'
    }
    Assert-Fails {
        Read-RustTestSummary -Stdout 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 350 filtered out;' `
            -Stderr '' -RefreshProfile -FocusedIconTests
    } 'cannot use two selectors'
    foreach ($invalid in @(
        'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out;',
        'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;',
        'test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 2 filtered out;',
        'test result: FAILED. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out;'
    )) {
        Assert-Fails {
            Read-RustTestSummary -Stdout $invalid -Stderr '' -RefreshProfile
        } 'must select exactly one ignored test'
    }
    Assert-Fails {
        Read-RustTestSummary -Stdout 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' -Stderr ''
    } 'reported zero tests'
    $zeroMain = Read-RustTestSummary `
        -Stdout 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' `
        -Stderr '' `
        -AllowZeroTests
    if ($zeroMain.passed -ne 0 -or $zeroMain.failed -ne 0 -or $zeroMain.ignored -ne 0) {
        throw 'The explicitly allowed zero-test main harness was parsed incorrectly.'
    }

    $parsePaths = @($runner)
    if (Test-Path -LiteralPath $hostRunner -PathType Leaf) {
        $parsePaths += $hostRunner
    }
    foreach ($parsePath in $parsePaths) {
        $tokens = $null
        $parseErrors = $null
        [Management.Automation.Language.Parser]::ParseFile($parsePath, [ref]$tokens, [ref]$parseErrors) | Out-Null
        if ($parseErrors.Count -ne 0) {
            throw "PowerShell parse failed: $(($parseErrors | ForEach-Object Message) -join '; ')"
        }
    }

}
catch {
    $testFailure = $_
    throw
}
finally {
    try {
        if ($null -ne $script:VmTrustedResultWriter) {
            $script:VmTrustedResultWriter.Dispose()
            $script:VmTrustedResultWriter = $null
        }
        if (Test-Path -LiteralPath $temporaryRoot) {
            Remove-ProtectedResultFixtures `
                -Root $temporaryRoot -Paths $script:protectedResultFixturePaths.ToArray()
            # PowerShell removes reparse links themselves without recursing into targets.
            Remove-Item -LiteralPath $temporaryRoot -Recurse -Force
        }
        if (Test-Path -LiteralPath $temporaryRoot) {
            throw 'The Windows VM guest test did not remove its owned fixture root.'
        }
    }
    catch {
        if ($null -eq $testFailure) { throw }
        Write-Warning "Fixture cleanup also failed: $($_.Exception.Message)"
    }
}

# Exercise the actual early capture seam without invoking Windows APIs on Linux.
& {
    $errors=$null;$tokens=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile(
        (Join-Path $toolingScriptsRoot 'modules/powershell/controller-entry.psm1'),[ref]$tokens,[ref]$errors)
    if($errors.Count){throw $errors}
    $names=@('Initialize-DrVmSpotlightNative','New-DrVmSpotlightCaptureContext','Test-DrVmSpotlightNativeIdentity',
        'Add-DrVmSpotlightInitialObservation','Close-DrVmSpotlightCaptureContext','Get-DrVmRunnerProcesses',
        'Test-DrVmSpotlightManifestIdentity','Get-DrVmSpotlightBrokerEvidence','Test-DrVmSpotlightRegistration',
        'Test-DrVmSmartScreenBrokerEvidence','Get-DrVmCommandLineArguments','Test-DrVmCanonicalSystemBinaryPath',
        'Read-DrVmVerifiedPreflightLoaderBytes','Read-DrVmBoundedOrdinaryBytes')
    foreach($name in $names){
        $definitions=@($ast.FindAll({param($node)$node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq ('global:'+$name)}.GetNewClosure(),$true))
        if($definitions.Count -ne 1){throw "Missing actual Spotlight function $name"}
        . ([scriptblock]::Create($definitions[0].Extent.Text.Replace('function global:','function ')))
    }
    $byteRoot=Join-Path ([IO.Path]::GetTempPath()) ('darkrenamer-preflight-bytes-'+[guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $byteRoot)
    try {
        $path=Join-Path $byteRoot 'loader.ps1';$data=[Text.Encoding]::UTF8.GetBytes('$safe=1')
        [IO.File]::WriteAllBytes($path,$data)
        $record=[pscustomobject]@{bytes=$data.Length;sha256=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()}
        $checked=Read-DrVmVerifiedPreflightLoaderBytes $path $record
        [IO.File]::WriteAllBytes($path,[Text.Encoding]::UTF8.GetBytes('$evil=1'))
        if([Text.Encoding]::UTF8.GetString($checked) -cne '$safe=1'){throw 'Checked loader bytes changed after pathname replacement.'}
        Assert-Fails {Read-DrVmVerifiedPreflightLoaderBytes $path $record} 'hash mismatch'
        [IO.File]::WriteAllBytes($path,[byte[]]::new(65537))
        Assert-Fails {Read-DrVmBoundedOrdinaryBytes $path 65536} 'byte length'
        Assert-Fails {Read-DrVmBoundedOrdinaryBytes $path 0} 'byte length'
        [IO.File]::WriteAllBytes($path,[byte[]]::new(0))
        if((Read-DrVmBoundedOrdinaryBytes $path 0).Length -ne 0){throw 'Exact empty stderr was not preserved.'}
    } finally {Remove-Item -LiteralPath $byteRoot -Recurse -Force}
    # Run the actual child command in an isolated runspace with a package-query
    # fixture. Progress must be suppressed before the query; real errors stop it.
    $queryLiterals=@($ast.FindAll({param($node)
        $node -is [Management.Automation.Language.StringConstantExpressionAst] -and
        $node.Value.Contains('$items=@(Get-AppxPackage -Name MicrosoftWindows.Client.CBS)')
    },$true))
    if($queryLiterals.Count -ne 1){throw 'Expected one actual CBS child query command.'}
    $queryFixture=@'
$ProgressPreference='Continue'
function Get-AppxPackage {
    Write-Progress -Activity 'Preparing modules for first use.' -Completed
    [pscustomobject]@{Name='MicrosoftWindows.Client.CBS';PackageFullName='fixture';
        PackageFamilyName='fixture';Publisher='fixture';PublisherId='fixture';Version='1.0.0.0';
        Architecture='X64';ResourceId='';InstallLocation='fixture';SignatureKind='System';
        Status='Ok';IsDevelopmentMode=$false}
}
'@
    $queryShell=[PowerShell]::Create()
    try {
        [void]$queryShell.AddScript($queryFixture+"`n"+$queryLiterals[0].Value)
        $queryOutput=@($queryShell.Invoke())
        if($queryShell.HadErrors -or $queryShell.Streams.Progress.Count -ne 0 -or $queryOutput.Count -ne 1){
            throw 'CBS child query emitted progress or lost its single JSON result.'
        }
        $queryRecord=[string]$queryOutput[0]|ConvertFrom-Json
        if($queryRecord.name -cne 'MicrosoftWindows.Client.CBS' -or $queryRecord.architecture -cne 'x64'){
            throw 'CBS child query result was changed by progress suppression.'
        }
    } finally {$queryShell.Dispose()}
    $queryShell=[PowerShell]::Create()
    try {
        [void]$queryShell.AddScript("function Get-AppxPackage { Write-Error 'fixture registration failure' }`n"+$queryLiterals[0].Value)
        $queryOutput=@();$queryFailure=$null
        try {$queryOutput=@($queryShell.Invoke())} catch {$queryFailure=$_}
        if(-not $queryShell.HadErrors -or $queryShell.InvocationStateInfo.State -ne 'Failed' -or
            $null -eq $queryFailure -or $queryOutput.Count -ne 0 -or
            $queryFailure.Exception.Message -cnotlike '*fixture registration failure*'){
            throw 'CBS child query suppressed a real registration error.'
        }
    } finally {$queryShell.Dispose()}
    Initialize-DrVmSpotlightNative
    if([Runtime.InteropServices.Marshal]::SizeOf([type][DrVmSpotlightNative+PackageInfo]) -ne 80 -or
        [Runtime.InteropServices.Marshal]::SizeOf([type][DrVmSpotlightNative+PackageId]) -ne 48 -or
        [DrVmSpotlightNative]::ProcessAccess -ne 0x101000 -or [DrVmSpotlightNative]::TokenAccess -ne 8){throw 'Native ABI/access boundary changed.'}
    # Exercise the effective-write guard from the actual raw-ACL producer.
    $manifestAst=$ast.Find({param($n)$n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -ceq 'global:Get-DrVmSpotlightManifest'},$true)
    $riskAst=$manifestAst.Find({param($n)$n -is [Management.Automation.Language.AssignmentStatementAst] -and $n.Left.Extent.Text -ceq '$risk'},$true)
    $rootRisk=$manifestAst.Find({param($n)$n -is [Management.Automation.Language.AssignmentStatementAst] -and $n.Left.Extent.Text -ceq '$effectiveRisk' -and $n.Right.Extent.Text -like '*-bnot*'},$true)
    $guard=$manifestAst.Find({param($n)$n -is [Management.Automation.Language.IfStatementAst] -and $n.Extent.Text.StartsWith('if ($type -in @(0,9)')},$true)
    $aclCheck=[scriptblock]::Create('param($type,$flags,$sid,$mask,$isRoot) $trusted=@("S-1-5-18","S-1-5-32-544"); '+$riskAst.Extent.Text+'; $effectiveRisk=$risk; if($isRoot){'+$rootRisk.Extent.Text+'}; '+$guard.Extent.Text)
    foreach($case in @(@(0,0,'S-1-5-32-545',4,$true),@(9,0,'S-1-5-32-545',0x1200a9,$false),
        @(0,8,'S-1-5-32-545',0x500D0156,$false),@(0,0,'S-1-5-18',0x500D0156,$false))){& $aclCheck @case}
    foreach($case in @(@(0,0,'S-1-5-32-545',2,$true),@(0,0,'S-1-5-32-545',0x40,$true),
        @(9,0,'S-1-5-32-545',4,$false),@(0,0,'S-1-5-32-545',0x40000,$false))){
        Assert-Fails {& $aclCheck @case} 'effective write'
    }
    $registration=[pscustomobject]@{name='MicrosoftWindows.Client.CBS';publisher='CN=Microsoft Windows, O=Microsoft Corporation, L=Redmond, S=Washington, C=US';version='1000.26100.372.0';architecture='x64'}
    $xml='<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10" xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"><Identity Name="MicrosoftWindows.Client.CBS" Publisher="CN=Microsoft Windows, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="1000.26100.372.0" ProcessorArchitecture="x64"/><Applications><Application Id="Global.DesktopSpotlight"><Extensions>'
    foreach($entry in @('UpdateTimer','RegistrationStatusCheck','OnlineIdChange','Maintenance')){
        $kind=if($entry -ceq 'UpdateTimer'){'timer'}else{'systemEvent'}
        $xml+='<Extension Category="windows.backgroundTasks" EntryPoint="DesktopSpotlight.BackgroundTask.'+$entry+'"><BackgroundTasks><Task Type="'+$kind+'"/></BackgroundTasks></Extension>'
    }
    $xml+='<uap:Extension Category="windows.appService" EntryPoint="DesktopSpotlight.BackgroundTask.AppService"><uap3:AppService Name="com.microsoft.desktopspotlight"/></uap:Extension></Extensions></Application></Applications></Package>'
    function New-ManifestFixture([string]$Text){[pscustomobject]@{data_base64=[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($Text))}}
    if(-not(Test-DrVmSpotlightManifestIdentity (New-ManifestFixture $xml) $registration)){throw 'Synthetic declared application manifest rejected.'}
    foreach($mutated in @($xml.Replace('Global.DesktopSpotlight','Wrong.Application'),
        $xml.Replace('Type="timer"','Type="systemEvent"'),$xml.Replace('com.microsoft.desktopspotlight','unrelated.service'),
        $xml.Replace('foundation/windows10','foundation/unknown'),$xml.Replace('<Applications>','<Applications><Application Id="Global.DesktopSpotlight"/>'),
        $xml.Replace('Version="1000.26100.372.0"','Version="999.1.1.1"'))){
        if(Test-DrVmSpotlightManifestIdentity (New-ManifestFixture $mutated) $registration){throw 'Manifest application/declaration mismatch accepted.'}
    }
    Assert-Fails {Test-DrVmSpotlightManifestIdentity (New-ManifestFixture ('<!DOCTYPE Package [<!ENTITY bad "unsafe">]>'+$xml)) $registration} 'DTD'
    # Use the depth actually selected by the final producer command.
    $jsonCommand=$ast.FindAll({param($node)$node -is [Management.Automation.Language.CommandAst] -and
        $node.Extent.Text -ceq 'ConvertTo-Json -Depth 16'},$true)
    if($jsonCommand.Count -ne 1){throw 'Final transport serialization depth is ambiguous.'}
    $deep=[ordered]@{raw_cleanup=[ordered]@{runner_process_natural_exit=[ordered]@{broker=[ordered]@{
        manifest=[ordered]@{path_objects=@([ordered]@{aces=@([ordered]@{ace_type=9;ace_flags=0;access_mask=[uint32]0x1200a9;sid='S-1-5-32-545'})})}
        registration=[ordered]@{preflight=[ordered]@{child_lifecycle=[ordered]@{process_job_closed=$true}}}
    }}}}
    $roundtrip=(& ([scriptblock]::Create('param($value) $value | '+$jsonCommand[0].Extent.Text)) $deep)|ConvertFrom-Json
    if($roundtrip.raw_cleanup.runner_process_natural_exit.broker.manifest.path_objects[0].aces[0].access_mask -ne 0x1200a9 -or
        -not $roundtrip.raw_cleanup.runner_process_natural_exit.broker.registration.preflight.child_lifecycle.process_job_closed){throw 'Transport truncated nested authentication evidence.'}
    $candidate=[pscustomobject]@{pid=4242;session_id=2;creation_time_utc='2026-09-29T00:00:00.0000000Z';executable_path='C:\Windows\System32\backgroundTaskHost.exe'}
    $ticks=[datetime]::Parse($candidate.creation_time_utc).ToFileTimeUtc()
    $native=@{pid=[uint32]4242;owner_sid='S-1-5-21-1-2-3-1001';session_id=[uint32]2;image_path=$candidate.executable_path
        creation_filetime_100ns=([long]($ticks+3)).ToString();open_error=0;pid_error=0;times_error=0;image_error=0
        token_error=0;token_sid_error=0;token_session_error=0}
    foreach($difference in @(0,3,9)){
        $native.creation_filetime_100ns=([long]($ticks+$difference)).ToString()
        if(-not(Test-DrVmSpotlightNativeIdentity $native $candidate $native.owner_sid 2)){throw 'Exact integer CIM normalization rejected.'}
    }
    foreach($difference in @(-1,10)){
        $native.creation_filetime_100ns=([long]($ticks+$difference)).ToString()
        if(Test-DrVmSpotlightNativeIdentity $native $candidate $native.owner_sid 2){throw 'Out-of-precision native creation accepted.'}
    }
    $native.creation_filetime_100ns=([long]($ticks+3)).ToString()
    foreach($field in @('open_error','pid_error','times_error','image_error','token_error','token_sid_error','token_session_error')){
        $native[$field]=5
        if(Test-DrVmSpotlightNativeIdentity $native $candidate $native.owner_sid 2){throw "Native failure $field accepted."}
        $native[$field]=0
    }
    $native.pid=4243
    if(Test-DrVmSpotlightNativeIdentity $native $candidate $native.owner_sid 2){throw 'Reused PID accepted.'}
    $native.pid=[uint32]4242
    $native['package_first_status']=122;$native['package_status']=0;$native['aumid_first_status']=122;$native['aumid_status']=0
    $native['package_full_name']='MicrosoftWindows.Client.CBS_1000.26100.372.0_x64__cw5n1h2txyewy'
    $native['aumid']='MicrosoftWindows.Client.CBS_cw5n1h2txyewy!Global.DesktopSpotlight'
    # Exercise the actual classifier and leaf binder; native argv parsing is mocked on Linux.
    & {
        $saved=$env:windir;$env:windir='C:\Windows'
        $candidate|Add-Member NoteProperty identity ('4242|'+$candidate.creation_time_utc)
        $preflight=[pscustomobject]@{runner_sid=$native.owner_sid;name=$registration.name;publisher=$registration.publisher
            version=$registration.version;architecture=$registration.architecture;package_full_name=$native.package_full_name
            package_family_name='MicrosoftWindows.Client.CBS_cw5n1h2txyewy';publisher_id='cw5n1h2txyewy'
            resource_id='';install_location='C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy'
            signature_kind='System';status='Ok';is_development_mode=$false
            child_lifecycle=[pscustomobject]@{pid=10;start_time_utc_ticks=([long]($ticks+504911232000000000-100)).ToString()
                exit_code=0;exited=$true;streams_complete=$true;exact_lifetime_absent=$true;process_job_closed=$true}}
        $current=@{open_status=0;first_status=122;second_status=0;close_status=0;required_bytes=658;returned_bytes=658
            count=1;request_flags=0x110;property_flags=16;caller_sid=$native.owner_sid;resource_id=$null;path=$preflight.install_location}
        foreach($key in @('name','publisher','version','architecture','package_full_name','package_family_name','publisher_id')){$current[$key]=$preflight.$key}
        $parent=[pscustomobject]@{ProcessId=1336;SessionId=0;CreationDate=[datetime]::Parse('2026-09-28T00:00:00.0000000Z')
            ExecutablePath='C:\Windows\System32\svchost.exe';CommandLine='"C:\Windows\System32\svchost.exe" -k DcomLaunch -p'}
        $parent.ExecutablePath=[IO.Path]::GetFullPath($env:windir).TrimEnd('\')+'\System32\svchost.exe'
        $parent.CommandLine='"'+$parent.ExecutablePath+'" -k DcomLaunch -p'
        $parentOwner=[pscustomobject]@{Identity=$native.Clone();Closed=$false;CloseError=0}
        foreach($key in @('package_first_status','package_status','aumid_first_status','aumid_status','package_full_name','aumid')){$parentOwner.Identity.Remove($key)}
        $parentOwner.Identity.pid=[uint32]1336;$parentOwner.Identity.owner_sid='S-1-5-18';$parentOwner.Identity.session_id=[uint32]0
        $parentOwner.Identity.creation_filetime_100ns=$parent.CreationDate.ToFileTimeUtc().ToString();$parentOwner.Identity.image_path=$parent.ExecutablePath
        $parentOwner|Add-Member ScriptMethod Poll {@{wait_result=[uint32]258}}
        $parentOwner|Add-Member ScriptMethod Dispose {$this.Closed=$true}
        $targetOwner=[pscustomobject]@{Identity=$native}
        $childMetadata=[pscustomobject]@{ProcessId=4242;SessionId=2;CreationDate=[datetime]::Parse($candidate.creation_time_utc);ParentProcessId=1336;CommandLine=$null}
        $capture=[pscustomobject]@{failed=$false;observations=@([ordered]@{attempt=1});lifetimes=@{$candidate.identity=[pscustomobject]@{owner=$targetOwner;process=$childMetadata}}}
        $token='-ServerName:Global.DesktopSpotlight.AppXz2j21w56bgxkgsjhtn7zkjsepq96erz2.mca'
        $script:command='"C:\Windows\System32\backgroundTaskHost.exe" '+$token
        $childMetadata.CommandLine=$script:command
        function Get-CimInstance {
            param($ClassName,$Filter,$OperationTimeoutSec)
            if($ClassName -ceq 'Win32_Service'){return [pscustomobject]@{Name='DcomLaunch';State='Running';ProcessId=1336}}
            if($Filter -ceq 'ProcessId=1336'){return $parent}
            throw 'A short-lived child must not be reopened by CIM during classification.'
        }
        function Open-DrVmSpotlightLifetime {param($ProcessId,[switch]$Parent) $parentOwner}
        function Get-DrVmSpotlightCurrentRegistration {param($PackageFullName) $current}
        function Get-DrVmCommandLineArguments {
            param($CommandLine)
            if($CommandLine -cnotmatch '^"([^"]+)" (.+)$'){throw 'Unexpected command fixture.'}
            ,([string[]](@($Matches[1])+@($Matches[2].Split(' '))))
        }
        function Get-DrVmSpotlightManifest {param($InstallLocation) New-ManifestFixture $xml}
        function Get-DrVmAuthenticodeEvidence {param($Path)[pscustomobject]@{status='Valid';signer_subject='CN=Microsoft Windows, O=Microsoft Corporation';signer_thumbprint='A'*40}}
        # Preserve the real ValidateSet so omitting the new leaf is a test failure.
        $pathDefinition=$ast.Find({param($n)$n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -ceq 'global:Test-DrVmCanonicalSystemBinaryPath'},$true)
        $pathParameters=$pathDefinition.Body.ParamBlock.Extent.Text
        . ([scriptblock]::Create('function Test-DrVmCanonicalSystemBinaryPath {'+$pathParameters+' $true }'))
        try {
            $broker=Get-DrVmSpotlightBrokerEvidence $candidate $capture $preflight $native.owner_sid 2
            if($broker.process_command_line_arguments.Count -ne 2 -or $broker.process_command_line_arguments[1] -cne $token -or -not $parentOwner.Closed){throw 'Actual classifier lost native two-argument command or parent closure.'}
            $script:command='"C:\Windows\System32\backgroundTaskHost.exe" -ServerName '+$token.Substring(12)
            $childMetadata.CommandLine=$script:command
            Assert-Fails {Get-DrVmSpotlightBrokerEvidence $candidate $capture $preflight $native.owner_sid 2} 'command identity'
            $current.resource_id=''
            if(Test-DrVmSpotlightRegistration $preflight $current $native $native.owner_sid){throw 'Native resource NULL was coerced into an empty string.'}
        } finally {$env:windir=$saved}
    }
    $script:cimCalls=0;$script:ownerCalls=0;$script:openCalls=0;$script:disposeCalls=0;$script:failOpen=$false
    $savedWindir=$env:windir;$env:windir='C:\Windows'
    function Open-DrVmSpotlightLifetime {
        param($ProcessId)
        $script:openCalls++
        if($script:failOpen){throw 'fixture Open failed'}
        $owner=[pscustomobject]@{Identity=$native.Clone();Closed=$false;CloseError=0}
        $owner|Add-Member ScriptMethod Poll { @{wait_result=[uint32]258;handle_closed=$false;close_win32_error=0} }
        $owner|Add-Member ScriptMethod Dispose {$script:disposeCalls++;$this.Closed=$true}
        $owner
    }
    function Get-CimInstance {
        param($ClassName,$Filter,$OperationTimeoutSec)
        $script:cimCalls++
        if($script:cimCalls -eq 1){
            [pscustomobject]@{ProcessId=4242;SessionId=2;CreationDate=[datetime]::Parse($candidate.creation_time_utc);ExecutablePath=$candidate.executable_path}
            [pscustomobject]@{ProcessId=5000;SessionId=2;CreationDate=[datetime]::Parse($candidate.creation_time_utc);ExecutablePath='C:\unrelated.exe'}
        }
    }
    function Invoke-CimMethod {
        param($InputObject,$MethodName,$OperationTimeoutSec)
        $script:ownerCalls++
        if($script:openCalls -ne 1){throw 'Owner lookup ran before native capture.'}
        throw 'Simulated unrelated owner failure forces a retry.'
    }
    function Start-Sleep { param($Milliseconds) }
    try {
        $context=New-DrVmSpotlightCaptureContext @()
        $snapshot=Get-DrVmRunnerProcesses -UserSid $native.owner_sid -SessionId 2 -CaptureContext $context
        if(-not $snapshot.complete -or $snapshot.attempts -ne 2 -or $snapshot.processes.Count -ne 1 -or
            $context.observations.Count -ne 1 -or $context.observations[0].attempt -ne 1 -or
            $script:openCalls -ne 1 -or $script:ownerCalls -ne 1){throw 'Early captured lifetime was lost on the empty retry.'}
        Close-DrVmSpotlightCaptureContext $context
        if($script:disposeCalls -ne 1 -or -not $context.lifetimes[$candidate.pid.ToString()+'|'+$candidate.creation_time_utc].exit.handle_closed){throw 'Held lifetime did not close.'}
        $script:cimCalls=0;$script:openCalls=0;$script:failOpen=$true
        $failed=New-DrVmSpotlightCaptureContext @()
        $snapshot=Get-DrVmRunnerProcesses -UserSid $native.owner_sid -SessionId 2 -CaptureContext $failed
        if(-not $failed.failed -or $failed.observations.Count -ne 1 -or $null -eq $failed.observations[0].capture_error){throw 'Capture error disappeared during inventory retries.'}
    } finally {$env:windir=$savedWindir}
}

function Test-DrControllerSpotlightPreflightTransport {
    $tokens=$null;$errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile(
        (Join-Path $toolingScriptsRoot 'modules/powershell/controller-entry.psm1'),[ref]$tokens,[ref]$errors)
    if($errors.Count){throw $errors}
    # Extract the actual final guest-module expression, not a duplicate serializer.
    $boundaries=@($ast.FindAll({param($node)
        $node -is [Management.Automation.Language.ScriptBlockAst] -and
        $null -ne $node.EndBlock -and $node.EndBlock.Statements.Count -gt 0 -and
        $node.EndBlock.Statements[-1].Extent.Text -match '^if \(\$v2\)' -and
        $node.Extent.Text.Contains('Start-JobBoundProcess -FilePath $ps5')
    },$true))
    if($boundaries.Count -ne 1){throw 'Expected one actual registration return boundary.'}
    $serializer=$boundaries[0].EndBlock.Statements[-1].Extent.Text
    $job=$null
    try {
        # Start-Job/Receive-Job uses the real remoting serializer on both hosts.
        $job=Start-Job -ArgumentList $serializer -ScriptBlock {
            param($serializer)
            $record=[pscustomobject]@{
                name='MicrosoftWindows.Client.CBS';resource_id='';is_development_mode=$false
                runner_sid='S-1-5-21-1';unknown_field='retain for strict verification'
                child_lifecycle=[ordered]@{pid=4242;start_time_utc_ticks='639262682600000000'
                    exited=$true;streams_complete=$true;exact_lifetime_absent=$true;process_job_closed=$true;exit_code=0}
            }
            $presentRecord=$record
            $childLifecycle=$record.child_lifecycle
            $engineRecord=[ordered]@{version='7.4.19';edition='Core';effective_policy='RemoteSigned'}
            $engineChild=[ordered]@{pid=4343;start_time_utc_ticks='639262682600000001'
                exited=$true;streams_complete=$true;exact_lifetime_absent=$true;process_job_closed=$true;exit_code=0}
            $record
            $v2=$false
            & ([scriptblock]::Create($serializer))
            $record=$null
            & ([scriptblock]::Create($serializer))
            $v2=$true
            & ([scriptblock]::Create($serializer))
            $record=$presentRecord
            & ([scriptblock]::Create($serializer))
        }
        if($null -eq (Wait-Job -Job $job -Timeout 30)){throw 'Registration transport regression timed out.'}
        $received=@(Receive-Job -Job $job -ErrorAction Stop)
        if($job.State -ne 'Completed'){throw 'Registration transport regression job failed.'}
    } finally {
        if($null -ne $job){
            if($job.State -notin @('Completed','Failed','Stopped')){Stop-Job -Job $job}
            Remove-Job -Job $job -Force
        }
    }
    if($received.Count -lt 1 -or $received[0].PSObject.Properties.Name -notcontains 'PSComputerName' -or
        $received[0].PSObject.Properties.Name -notcontains 'RunspaceId' -or
        $received[0].PSObject.Properties.Name -notcontains 'PSShowComputerName'){
        throw 'Direct object regression did not reproduce remoting metadata.'
    }
    if($received.Count -ne 5 -or @($received[1..4] | Where-Object {$_ -isnot [string]}).Count -ne 0){
        throw 'Actual registration boundary leaked an object or lost JSON null.'
    }
    $decoder=@($ast.FindAll({param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
        $node.Name -ceq 'ConvertFrom-DrControllerSpotlightPreflightJson'
    },$true))
    if($decoder.Count -ne 1){throw 'Expected one actual registration transport decoder.'}
    . ([scriptblock]::Create($decoder[0].Extent.Text))
    $decoded=ConvertFrom-DrControllerSpotlightPreflightJson -Values @($received[1])
    $expected=$received[0].PSObject.Properties.Name|Where-Object {$_ -notin @('PSComputerName','PSShowComputerName','RunspaceId')}
    if((@($decoded.PSObject.Properties.Name|Sort-Object) -join '|') -cne (@($expected|Sort-Object) -join '|') -or
        $decoded.name -cne 'MicrosoftWindows.Client.CBS' -or $decoded.resource_id -cne '' -or
        $decoded.is_development_mode -ne $false -or $decoded.runner_sid -cne 'S-1-5-21-1' -or
        $decoded.unknown_field -cne 'retain for strict verification' -or
        -not $decoded.child_lifecycle.process_job_closed -or $decoded.child_lifecycle.pid -ne 4242 -or
        $decoded.child_lifecycle.start_time_utc_ticks -cne '639262682600000000'){
        throw 'Registration JSON changed fields, nested lifecycle, or retained unknown fields.'
    }
    if(($decoded.child_lifecycle|ConvertTo-Json -Depth 8 -Compress) -cne
        ($received[0].child_lifecycle|ConvertTo-Json -Depth 8 -Compress)){
        throw 'Registration transport changed an exact child lifecycle value.'
    }
    $unknown=ConvertFrom-DrControllerSpotlightPreflightJson -Values @(
        '{"PSComputerName":"unknown data","nested":{"null_value":null,"items":[1,false,""]}}')
    if($unknown.PSComputerName -cne 'unknown data' -or $null -ne $unknown.nested.null_value -or
        ($unknown.nested.items|ConvertTo-Json -Compress) -cne '[1,false,""]'){
        throw 'Registration decoder silently removed unknown data or changed nested values.'
    }
    if($null -ne (ConvertFrom-DrControllerSpotlightPreflightJson -Values @($received[2]))){throw 'Missing CBS registration lost JSON null.'}
    foreach($index in @(3,4)) {
        $envelope=ConvertFrom-DrControllerSpotlightPreflightJson -Values @($received[$index])
        if (($envelope.PSObject.Properties.Name | Sort-Object) -join '|' -cne
            'child_lifecycle|engine|engine_child|registration|schema_version' -or
            $envelope.schema_version -ne 2 -or
            $envelope.child_lifecycle.pid -ne 4242 -or
            $envelope.engine_child.pid -ne 4343 -or
            -not $envelope.engine_child.process_job_closed -or
            $envelope.engine.edition -cne 'Core' -or
            $envelope.engine.effective_policy -cne 'RemoteSigned' -or
            ($index -eq 3 -and $null -ne $envelope.registration) -or
            ($index -eq 4 -and $envelope.registration.name -cne 'MicrosoftWindows.Client.CBS')) {
            throw 'V2 preflight envelope lost registration availability or exact helper lifetimes.'
        }
        if (($envelope.child_lifecycle | ConvertTo-Json -Depth 8 -Compress) -cne
            ($decoded.child_lifecycle | ConvertTo-Json -Depth 8 -Compress)) {
            throw 'V2 preflight envelope changed the registration-query child lifetime.'
        }
    }
    Assert-Fails {ConvertFrom-DrControllerSpotlightPreflightJson -Values @($received[0])} 'one nonempty JSON string'
    foreach($invalid in @(@(),@(''),@(' '),@('null','null'),@(42),@($null))){
        Assert-Fails {ConvertFrom-DrControllerSpotlightPreflightJson -Values $invalid} 'one nonempty JSON string'
    }
    Assert-Fails {ConvertFrom-DrControllerSpotlightPreflightJson -Values @('{bad')} 'invalid JSON'
    foreach($invalid in @('[]','1','true','"text"')){
        Assert-Fails {ConvertFrom-DrControllerSpotlightPreflightJson -Values @($invalid)} 'object or null'
    }
    Assert-Fails {ConvertFrom-DrControllerSpotlightPreflightJson -Values @(('x'*65537))} '65536 UTF-8 bytes'
    Assert-Fails {ConvertFrom-DrControllerSpotlightPreflightJson -Values @(('é'*32769))} '65536 UTF-8 bytes'
    $limit='{"value":"'+('x'*65524)+'"}'
    if([Text.Encoding]::UTF8.GetByteCount($limit) -ne 65536 -or
        (ConvertFrom-DrControllerSpotlightPreflightJson -Values @($limit)).value.Length -ne 65524){
        throw 'Exact registration transport byte limit was not accepted.'
    }
}

Test-DrControllerSpotlightPreflightTransport

function Test-DrValidActiveLanguageCrashContract {
    $source = Get-Content -LiteralPath (Join-Path $toolingScriptsRoot 'modules/powershell/guest-scenario.ps1') -Raw
    $tokens = $null
    $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseInput($source, [ref]$tokens, [ref]$errors)
    if ($errors.Count -ne 0) { throw 'Valid-active language scenario must parse.' }
    $crash = @($ast.FindAll({ param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Invoke-ProductionValidActiveRecoveryCheck'
    }, $true))
    if ($crash.Count -ne 1) { throw 'Valid-active language crash scenario is missing.' }
    foreach ($fragment in @(
        "`$TestBinary.name -cne 'darknamer_app'",
        'Get-LowerSha256 -Path $binaryPath',
        'DARKRENAMER_TEST_CHILD_ROOT',
        'DARKRENAMER_TEST_FIXTURE_NONCE',
        'forward-completed-0',
        '--exact windows::tests::crash_recovery_child --nocapture --test-threads=1',
        'Clear-ProductionCrashChildOptionalFlags',
        '-SingleProcessOnly -AggregateOutputLimitBytes 65536',
        '$child.process.ExitCode -ne 86',
        'expected-abrupt-crash-point',
        'Restore-ProductionCrashChildEnvironmentSnapshot -Snapshot $originalChildVariables',
        '$env:LOCALAPPDATA = $originalLocalAppData',
        'Complete-AcceptanceOwnedProcessJob -Owned $child',
        'cancel.Current.HasKeyboardFocus',
        'Invoke-AutomationControl -Element $cancel',
        'Assert-ProductionValidActiveLiveCheckpoint -Expected $partial -Actual $afterCancel',
        'Assert-ProductionValidActiveCheckpoint -Expected $partial -Actual $afterClose',
        'if ($fullyVerified -and (Test-Path -LiteralPath $fixtureRoot))'
    )) {
        if ($crash[0].Extent.Text.IndexOf($fragment, [StringComparison]::Ordinal) -lt 0) {
            throw "Valid-active language crash contract lost $fragment"
        }
    }
    $gui = @($ast.FindAll({ param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Invoke-GuiSmoke'
    }, $true))
    if ($gui.Count -ne 1 -or
        $gui[0].Extent.Text.IndexOf('Resolve-VerifiedBundle -Root $Root', [StringComparison]::Ordinal) -lt 0 -or
        $gui[0].Extent.Text.IndexOf('-TestBinary $appTests[0]', [StringComparison]::Ordinal) -lt 0) {
        throw 'GUI language cycle lost the manifest-verified source test binary.'
    }
    foreach ($expected in @(
        @{ name='Invoke-ProductionBlockedRecoveryCheck'; calls=1 },
        @{ name='Invoke-ProductionLanguageCycle'; calls=1 },
        @{ name='Invoke-ProductionValidActiveRecoveryCheck'; calls=2 }
    )) {
        $functions = @($ast.FindAll({ param($node)
            $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
                $node.Name -ceq $expected.name
        }, $true))
        if ($functions.Count -ne 1 -or
            [regex]::Matches($functions[0].Extent.Text,
                'process_lifecycle = Get-ProductionOwnedProcessLifecycle -Owned \$(?:owned|child)').Count -ne
                $expected.calls) {
            throw "Language process lifecycle binding is missing from $($expected.name)."
        }
    }
}

Test-DrValidActiveLanguageCrashContract

function Test-DrLanguageFailureDiagnosticContract {
    # guest-scenario is in the guest loader; ui-native is not. Compile the
    # pointer-free observer here so a missing type or invalid C# fails locally.
    Initialize-ProductionLanguageDiagnosticReader
    if (-not ('DarkReNamerLanguageDiagnosticReader' -as [type])) {
        throw 'The guest language diagnostic reader is unavailable.'
    }
    $frame = [uint32[]]::new(18)
    $frame[0] = 1; $frame[1] = 3; $frame[3] = 1
    $frame[7] = 1; $frame[9] = 1; $frame[10] = 7
    $frame[11] = 2; $frame[12] = 1; $frame[13] = 5; $frame[14] = 1; $frame[17] = 1
    [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3)
    Assert-Fails { [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]4) } 'revision'
    $frame[10] = 0
    Assert-Fails { [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3) } 'generation'
    $frame[10] = 7; $frame[3] = 0
    Assert-Fails { [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3) } 'generation'
    $frame[3] = 1; $frame[0] = 2
    Assert-Fails { [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3) } 'schema'
    $frame[0] = 1; $frame[12] = 0; $frame[13] = 0; $frame[17] = 1
    [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3)
    foreach ($kind in @(9, 20, 26, 28, 39, 255)) {
        $frame[11] = [uint32]$kind
        [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3)
    }
    foreach ($kind in @(0, 40, 254, 256)) {
        $frame[11] = [uint32]$kind
        Assert-Fails { [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3) } 'generation'
    }
    $frame[11] = 2
    $frame[17] = 0
    Assert-Fails { [DarkReNamerLanguageDiagnosticReader]::ValidateFrame($frame, [uint64]3) } 'generation'
    $frame[17] = 1
    $prior = [ordered]@{ revision = 1; requested_generation = 1 }
    $observerError = [InvalidOperationException]::new('observer-path-failed')
    try {
        Invoke-ProductionLanguageObserved -Observe { throw $observerError } `
            -ReadDiagnostic { [ordered]@{ revision = 2; first_failure = [ordered]@{
                file_kind = 'language'; stage = 7 } } } `
            -TargetCommand 0x9021 -DiagnosticBefore $prior
        throw 'The observer failure was swallowed.'
    }
    catch {
        if ($_.Exception.Message -cne 'observer-path-failed' -or
            $_.Exception.Data['DarkReNamerLanguageMenuFailure'].diagnostic_before.revision -ne 1 -or
            $_.Exception.Data['DarkReNamerLanguageMenuFailure'].diagnostic_after.first_failure.file_kind -cne 'language') {
            throw 'Thrown observer path replaced the original error or lost diagnostic identity.'
        }
    }
    $readerError = [InvalidOperationException]::new('observer-unavailable')
    try {
        Invoke-ProductionLanguageObserved -Observe { throw $readerError } `
            -ReadDiagnostic { throw 'diagnostic-query-failed' } `
            -TargetCommand 0x9021 -DiagnosticBefore $prior
        throw 'The observer failure was swallowed.'
    }
    catch {
        if ($_.Exception.Message -cne 'observer-unavailable' -or
            $_.Exception.Data['DarkReNamerLanguageMenuFailure'].diagnostic_read_error.message -cne 'diagnostic-query-failed') {
            throw 'Observer query failure replaced the original error.'
        }
    }
    $timeout = [InvalidOperationException]::new('durable-timeout')
    $timeout.Data['DarkReNamerLanguageMenuFailure'] = [ordered]@{ stage = 'durable-preference-acknowledgement' }
    try {
        Invoke-ProductionLanguageObserved -Observe { throw $timeout } `
            -ReadDiagnostic { throw 'must-not-read' } `
            -TargetCommand 0x9021 -DiagnosticBefore $prior
        throw 'The timeout was swallowed.'
    }
    catch {
        if ($_.Exception.Message -cne 'durable-timeout' -or
            $_.Exception.Data['DarkReNamerLanguageMenuFailure'].stage -cne 'durable-preference-acknowledgement') {
            throw 'Existing timeout diagnostics were replaced.'
        }
    }
    $source = Get-Content -LiteralPath (Join-Path $toolingScriptsRoot 'modules/powershell/guest-scenario.ps1') -Raw
    $tokens = $null
    $errors = $null
    $ast = [Management.Automation.Language.Parser]::ParseInput($source, [ref]$tokens, [ref]$errors)
    if ($errors.Count -ne 0) { throw 'The guest language diagnostic source must parse.' }
    $choice = @($ast.FindAll({ param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $node.Name -ceq 'Invoke-ProductionLanguageMenuChoice'
    }, $true))
    if ($choice.Count -ne 1) { throw 'The maintained language menu selection is missing.' }
    $body = $choice[0].Extent.Text
    $before = $body.IndexOf('$diagnosticBefore = Get-ProductionLanguageDiagnostic', [StringComparison]::Ordinal)
    $enter = $body.IndexOf("-Action 'enter'", [StringComparison]::Ordinal)
    $after = $body.IndexOf('$diagnosticAfter = Get-ProductionLanguageDiagnostic', [StringComparison]::Ordinal)
    $throw = $body.IndexOf('throw $failure', [StringComparison]::Ordinal)
    if ($before -lt 0 -or $enter -le $before -or $after -le $enter -or $throw -le $after) {
        throw 'Language diagnostic must be read before Enter and before failure retirement.'
    }
    $row = [ordered]@{}
    $original = [InvalidOperationException]::new('x' * 1500)
    $original.Data['DarkReNamerLanguageMenuFailure'] = [ordered]@{
        schema_version = 1
        diagnostic_before = [ordered]@{ revision = 1 }
        diagnostic_after = [ordered]@{ revision = 2; first_failure = [ordered]@{ stage = 7 } }
    }
    try { throw $original } catch { Set-GuiSmokeFailureDetail -Row $row -ErrorRecord $_ }
    if ($row.error_detail.message.Length -ne 1024 -or
        $row.error_detail.language_menu_failure.diagnostic_after.first_failure.stage -ne 7) {
        throw 'Truncated exception text lost the structured language diagnostic.'
    }
}

Test-DrLanguageFailureDiagnosticContract

function Test-DrProductionLanguageCycleCleanupDiagnostics {
    foreach ($case in @(
        @{ name = 'primary-job-throw'; primary_step = 2; cleanup = 'job-throw'; fault_step = 2 }
        @{ name = 'primary-job-rejected'; primary_step = 2; cleanup = 'job-rejected'; fault_step = 2 }
        @{ name = 'primary-job-and-dispose'; primary_step = 2; cleanup = 'job-and-dispose'; fault_step = 2 }
        @{ name = 'primary-dispose'; primary_step = 2; cleanup = 'dispose'; fault_step = 2 }
        @{ name = 'primary-fixture'; primary_step = 2; cleanup = 'fixture'; fault_step = 2 }
        @{ name = 'primary-clean'; primary_step = 1; cleanup = 'none'; fault_step = 0 }
        @{ name = 'cleanup-only'; primary_step = 0; cleanup = 'dispose'; fault_step = 1 }
        @{ name = 'dispose-retains-fixture'; primary_step = 0; cleanup = 'dispose'; fault_step = 2 }
        @{ name = 'success'; primary_step = 0; cleanup = 'none'; fault_step = 0 }
    )) {
        $primary = [InvalidOperationException]::new('language-primary-' + ('x' * 1500))
        $diagnostic = [ordered]@{
            schema_version = 1
            stage = 'enter-or-post-enter-exception'
            target_command = 0x9023
            diagnostic_before = [ordered]@{
                revision = 7; requested_generation = 3; saved_generation = 2
                first_failure = [ordered]@{ file_kind = 'language'; stage = 7; error_kind = 26 }
            }
            diagnostic_after = [ordered]@{
                revision = 8; requested_generation = 4; saved_generation = 2
                first_failure = [ordered]@{ file_kind = 'language'; stage = 9; error_kind = 26 }
            }
            diagnostic_read_error = [ordered]@{
                exception_type = 'System.InvalidOperationException'; message = 'observer-read-unavailable'
            }
        }
        $primary.Data['DarkReNamerLanguageMenuFailure'] = $diagnostic
        $state = [pscustomobject]@{
            case = $case; primary = $primary; diagnostic = $diagnostic
            preference = 0; started = 0; job_calls = [Collections.Generic.List[object]]::new()
            dispose_calls = [Collections.Generic.List[int]]::new()
            remove_calls = [Collections.Generic.List[string]]::new()
            fixtures = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
            cleanup_error = [InvalidOperationException]::new('mock-job-cleanup-error')
            dispose_error = [InvalidOperationException]::new('mock-dispose-error')
            fixture_error = [InvalidOperationException]::new('mock-fixture-error')
        }

        # These local definitions shadow only the external/native dependencies;
        # the production cycle, cleanup branches, and receipt formatter execute.
        function Get-ProductionPreferredLanguageTags { 'ko-KR' }
        function Get-LowerSha256 { param($Path) 'mock-sha' }
        function Get-LowerTextSha256 { param($Value) 'mock-text-sha' }
        function Get-ProductionLanguagePendingFileIdentity { param($Path) 'mock-identity' }
        function Invoke-ProductionBlockedRecoveryCheck { [ordered]@{ status = 'passed' } }
        function New-PrivateDirectory {
            param($Parent, $Leaf)
            $path = Join-Path $Parent $Leaf
            [void]$state.fixtures.Add($path)
            $path
        }
        function Initialize-ProductionRenameFlowFixture { [ordered]@{ source = 'mock' } }
        function Start-JobBoundProcess {
            $state.started++
            $process = [pscustomobject]@{
                Id = 7000 + $state.started; ExitCode = 0
                state = $state; step = $state.started
            }
            $process | Add-Member -MemberType ScriptMethod -Name WaitForExit -Value {
                param($timeout) $true
            }
            $process | Add-Member -MemberType ScriptMethod -Name Dispose -Value {
                $this.state.dispose_calls.Add([int]$this.step)
                if ($this.step -eq $this.state.case.fault_step -and
                    $this.state.case.cleanup -cin @('dispose', 'job-and-dispose')) {
                    throw $this.state.dispose_error
                }
            }
            [pscustomobject]@{
                process = $process; job_closed = $false
                process_start_time_utc_ticks = [string](638975000000000000L + $state.started)
            }
        }
        function Wait-ExactApplicationMainWindow {
            [ordered]@{ element = [pscustomobject]@{}; handle = [long]42 }
        }
        function Read-ProductionLanguagePreference {
            [ordered]@{ value = [int]$state.preference; sha256 = 'mock-preference' }
        }
        function Read-ProductionLanguageMenu {
            [ordered]@{ checked_command = [int](0x9020 + $state.preference); parent = 'Language' }
        }
        function Get-ProductionLanguageRail { [ordered]@{ name = 'mock-rail' } }
        function Save-WindowScreenshot {
            param($Window, $Process, $ExpectedSession, $Root, $Leaf, $Label, $ForegroundObservations)
            $ForegroundObservations.Add([ordered]@{ hwnd = 42 })
            [ordered]@{ path = $Leaf }
        }
        function Set-ProductionCaptureByteCount { param($Capture, $Root) }
        function Invoke-ProductionRenameFlow {
            [ordered]@{ status = 'passed'; checkpoints = @() }
        }
        function Set-ProductionPendingPrefix { [ordered]@{ prefix = 'mock' } }
        function Get-FlowCheckpoint { [ordered]@{ phase = 'post_close' } }
        function Assert-NoJournalResidue { param($LocalAppData) }
        function Get-ProductionOwnedProcessLifecycle {
            param($Owned)
            [ordered]@{ pid = $Owned.process.Id; start_time_utc_ticks = $Owned.process_start_time_utc_ticks }
        }
        function Invoke-ProductionLanguageMenuChoice {
            param($Process, $NextPreference)
            if ($state.started -eq $state.case.primary_step) { throw $state.primary }
            $state.preference = switch ($NextPreference) {
                'en' { 2 }; 'ja' { 3 }; 'ko' { 1 }; 'system' { 0 }
            }
            [ordered]@{ target = $NextPreference }
        }
        function Close-ExactApplicationMainWindow { }
        function Complete-AcceptanceOwnedProcessJob {
            param($Owned, [switch]$StopActive)
            $state.job_calls.Add([ordered]@{ step = $Owned.process.step; stop_active = [bool]$StopActive })
            if ($StopActive -and $Owned.process.step -eq $state.case.fault_step) {
                if ($state.case.cleanup -cin @('job-throw', 'job-and-dispose')) { throw $state.cleanup_error }
                if ($state.case.cleanup -ceq 'job-rejected') {
                    return [ordered]@{ status = 'incomplete'; job_empty = $false; job_closed = $false }
                }
            }
            $Owned.job_closed = $true
            [ordered]@{ status = 'clean'; job_empty = $true; job_closed = $true }
        }
        function Test-Path { param($LiteralPath) $state.fixtures.Contains($LiteralPath) }
        function Assert-OrdinaryDirectoryTree { param($Path) }
        function Remove-Item {
            param($LiteralPath, [switch]$Recurse, [switch]$Force)
            $state.remove_calls.Add([string]$LiteralPath)
            if ($state.started -eq $state.case.fault_step -and
                $state.case.cleanup -ceq 'fixture') { throw $state.fixture_error }
            [void]$state.fixtures.Remove($LiteralPath)
        }
        function Invoke-ProductionValidActiveRecoveryCheck { [ordered]@{ status = 'passed' } }

        $row = [ordered]@{ error_detail = $null }
        $result = $null
        $caught = $null
        try {
            $result = Invoke-ProductionLanguageCycle `
                -Application ([pscustomobject]@{ file = 'mock.exe'; sha256 = 'mock-sha' }) `
                -TestBinary ([pscustomobject]@{}) -Root '/mock-bundle' `
                -CaseRoot '/mock-case' -OutputRoot '/mock-output' -Session 1 -TimeoutSeconds 1
        }
        catch {
            $caught = $_
            Set-GuiSmokeFailureDetail -Row $row -ErrorRecord $_
        }
        $expectedFailure = $case.name -cne 'success'
        if ($expectedFailure -eq ($null -eq $caught)) {
            throw "$($case.name): language cycle failure status changed."
        }
        if ($case.primary_step -gt 0) {
            if (-not [object]::ReferenceEquals($caught.Exception, $primary) -or
                $row.error_detail.exception_type -cne 'System.InvalidOperationException' -or
                $row.error_detail.message.Length -ne 1024 -or
                ($row.error_detail.language_menu_failure | ConvertTo-Json -Depth 8 -Compress) -cne
                ($diagnostic | ConvertTo-Json -Depth 8 -Compress) -or
                $row.error_detail.fully_qualified_error_id -notlike 'language-primary-*' -or
                $row.error_detail.category -cne 'OperationStopped') {
                throw "$($case.name): primary language error identity or complete diagnostic was lost."
            }
        }
        $expectedBoundary = switch ($case.cleanup) {
            'job-throw' { 'job_cleanup' }; 'job-rejected' { 'job_cleanup' }
            'dispose' { 'process_dispose' }; 'fixture' { 'fixture_cleanup' }
            'job-and-dispose' { 'job_cleanup' }
            default { $null }
        }
        if ($null -ne $expectedBoundary) {
            $details = @($row.error_detail.language_cycle_cleanup_failures)
            $expectedCount = if ($case.cleanup -ceq 'job-and-dispose') { 2 } else { 1 }
            $expectedType = switch ($case.cleanup) {
                'dispose' { 'System.Management.Automation.MethodInvocationException' }
                'job-rejected' { 'System.Management.Automation.RuntimeException' }
                default { 'System.InvalidOperationException' }
            }
            if ($details.Count -ne $expectedCount -or $details[0].boundary -cne $expectedBoundary -or
                $details[0].exception_type -cne $expectedType -or
                $details[0].fully_qualified_error_id.Length -eq 0 -or
                $details[0].category.Length -eq 0) {
                throw "$($case.name): cleanup boundary or error metadata was lost: $($details | ConvertTo-Json -Depth 8 -Compress)"
            }
            if ($case.cleanup -ceq 'job-and-dispose' -and
                ($details[1].boundary -cne 'process_dispose' -or
                 $details[1].exception_type -cne 'System.Management.Automation.MethodInvocationException' -or
                 $details[1].fully_qualified_error_id -cne 'ScriptMethodRuntimeException' -or
                 $details[1].message -notlike '*mock-dispose-error*')) {
                throw 'The second cleanup failure was lost or reordered.'
            }
            $expectedMessage = switch ($case.cleanup) {
                'job-throw' { 'mock-job-cleanup-error' }
                'job-and-dispose' { 'mock-job-cleanup-error' }
                'job-rejected' { 'Language acceptance process job cleanup failed.' }
                'dispose' { 'mock-dispose-error' }
                'fixture' { 'mock-fixture-error' }
            }
            if ($details[0].message -notlike "*$expectedMessage*") {
                throw "$($case.name): cleanup error message was lost."
            }
        }
        elseif ($null -ne $caught -and $row.error_detail.Contains('language_cycle_cleanup_failures')) {
            throw "$($case.name): clean teardown reported a cleanup error."
        }
        if ($state.job_calls.Count -ne $state.started -or
            $state.dispose_calls.Count -ne $state.started) {
            throw "$($case.name): process job or disposal was repeated or skipped."
        }
        for ($index = 0; $index -lt $state.started; $index++) {
            if ($state.job_calls[$index].step -ne ($index + 1) -or
                $state.dispose_calls[$index] -ne ($index + 1)) {
                throw "$($case.name): process job or disposal order changed."
            }
        }
        if ($case.cleanup -cin @('job-throw', 'job-rejected', 'job-and-dispose', 'dispose') -and
            $case.fault_step -eq 2 -and $state.remove_calls.Count -ne 0 -or
            $case.cleanup -ceq 'fixture' -and $state.remove_calls.Count -ne 1) {
            throw "$($case.name): fixture deletion ignored job/disposal authority or retried failure."
        }
        if ($case.cleanup -ceq 'fixture' -and
            -not $state.fixtures.Contains((Join-Path '/mock-case' 'language-en'))) {
            throw 'Failed authorized fixture cleanup did not retain the evidence root.'
        }
        if ($case.cleanup -cin @('job-throw', 'job-rejected', 'job-and-dispose', 'dispose') -and
            $case.fault_step -eq 2 -and
            -not $state.fixtures.Contains((Join-Path '/mock-case' 'language-en'))) {
            throw 'Rejected job or process disposal removed the fixture.'
        }
        if ($case.name -ceq 'success' -and
            ($result.status -cne 'passed' -or $result.selections.Count -ne 5 -or
             $result.flows.Count -ne 2 -or $state.fixtures.Count -ne 0 -or
             $state.remove_calls.Count -ne 2)) {
            throw 'A clean mocked language cycle did not retain the existing success behavior.'
        }
    }
}

Test-DrProductionLanguageCycleCleanupDiagnostics

function Test-DrProductionLanguageJobLedgerBinding {
    $lifecycles = @(
        for ($index = 1; $index -le 33; $index++) {
            $owned = [pscustomobject]@{
                process = [pscustomobject]@{ Id = [int](5000 + $index) }
                process_start_time_utc_ticks = [string](638975000000000000L + $index)
            }
            $lifecycle = Get-ProductionOwnedProcessLifecycle -Owned $owned
            if ($lifecycle.pid -ne $owned.process.Id -or
                $lifecycle.start_time_utc_ticks -cne $owned.process_start_time_utc_ticks) {
                throw 'The actual production lifecycle factory detached from its owned process.'
            }
            $lifecycle
        }
    )
    Assert-Fails {
        Get-ProductionOwnedProcessLifecycle -Owned ([pscustomobject]@{
            process = [pscustomobject]@{ Id = 5000 }
            process_start_time_utc_ticks = 'invalid'
        })
    } 'lacks its owned PID or start time'
    $jobs = @($lifecycles | ForEach-Object {
        [ordered]@{
            pid = $_.pid; process_start_time_utc_ticks = $_.start_time_utc_ticks
            status = 'clean'; job_empty = $true; job_closed = $true
            capture_complete = $true; had_survivors = $false
            forced_termination = $false; error = $null
            active_processes_at_primary_exit = 0; active_processes_at_close = 0
            active_processes_at_stop = 0; active_process_ids_at_stop = @()
            total_processes_at_stop = 1; primary_process_active_at_stop = $false
            termination_exit_code = $null
        }
    })
    $selections = @(
        for ($index = 0; $index -lt 5; $index++) {
            $row = [ordered]@{ process_lifecycle = $lifecycles[21 + $index] }
            if ($index -lt 3) {
                $row['blocked_recovery'] = [ordered]@{
                    process_lifecycle = $lifecycles[26 + $index]
                }
            }
            $row
        }
    )
    $shape = [ordered]@{
        tests = @(0..19 | ForEach-Object { [ordered]@{ process_lifecycle = $lifecycles[$_] } })
        gui = [ordered]@{
            process_lifecycle = $lifecycles[20]
            language_checks = [ordered]@{
                selections = $selections
                valid_active_recovery = [ordered]@{
                    child = [ordered]@{ process_lifecycle = $lifecycles[29] }
                    observations = @(0..2 | ForEach-Object {
                        [ordered]@{ process_lifecycle = $lifecycles[30 + $_] }
                    })
                }
            }
        }
        process_job_cleanup = $jobs
    }
    $json = $shape | ConvertTo-Json -Depth 12 -Compress
    $result = $json | ConvertFrom-Json -Depth 12
    if (-not (Test-DrControllerProcessJobCleanupLedger -Result $result)) {
        throw 'The actual controller rejected 33 clean source-bound language Jobs.'
    }
    foreach ($mutation in @('missing-reference', 'wrong-ticks', 'extra-row', 'forced')) {
        $changed = $json | ConvertFrom-Json -Depth 12
        switch ($mutation) {
            missing-reference {
                $changed.gui.language_checks.selections[0].PSObject.Properties.Remove('process_lifecycle')
            }
            wrong-ticks {
                $changed.gui.language_checks.valid_active_recovery.child.process_lifecycle.start_time_utc_ticks =
                    '638975000000000099'
            }
            extra-row {
                $newRow = $changed.process_job_cleanup[0] | ConvertTo-Json -Depth 8 | ConvertFrom-Json
                $newRow.pid = 5999
                $newRow.process_start_time_utc_ticks = '638975000000000099'
                $changed.process_job_cleanup = @($changed.process_job_cleanup) + @($newRow)
            }
            forced { $changed.process_job_cleanup[0].forced_termination = $true }
        }
        if (Test-DrControllerProcessJobCleanupLedger -Result $changed) {
            throw "The actual controller accepted $mutation in the language Job ledger."
        }
    }
}

Test-DrProductionLanguageJobLedgerBinding

Write-Host 'Windows VM guest runner tests passed.'
