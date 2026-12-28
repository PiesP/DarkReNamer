[CmdletBinding()]
param(
    [string] $SourceRoot,
    [string] $HandoffRoot,
    [string] $SourceSha,
    [string] $RunId,
    [string] $RunAttempt,
    [string] $TemporaryRoot,
    [string] $DetailOutputPath
)

function Write-DarkReNamerReleaseFiles {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string] $SourceRoot,
        [Parameter(Mandatory)][string] $HandoffRoot,
        [Parameter(Mandatory)][string] $SourceSha,
        [Parameter(Mandatory)][string] $RunId,
        [Parameter(Mandatory)][string] $RunAttempt,
        [Parameter(Mandatory)][string] $TemporaryRoot,
        [string] $DetailOutputPath
    )

    function Write-ReleasePackage {
        param([string] $Path, [string[]] $Names, [string] $HandoffRoot,
            [string] $InstructionsPath)
        $stream = [IO.FileStream]::new($Path, [IO.FileMode]::Create,
            [IO.FileAccess]::Write, [IO.FileShare]::None)
        try {
            $archive = [IO.Compression.ZipArchive]::new(
                $stream, [IO.Compression.ZipArchiveMode]::Create, $true)
            try {
                foreach ($name in $Names) {
                    $source = if ($name -ceq 'RUN.txt') { $InstructionsPath }
                        else { Join-Path $HandoffRoot $name }
                    $entry = $archive.CreateEntry($name, [IO.Compression.CompressionLevel]::Optimal)
                    $entry.LastWriteTime = [DateTimeOffset]::new(1980, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
                    $inputStream = [IO.File]::OpenRead($source)
                    $entryStream = $entry.Open()
                    try { $inputStream.CopyTo($entryStream) }
                    finally { $entryStream.Dispose(); $inputStream.Dispose() }
                }
            }
            finally { $archive.Dispose() }
        }
        finally { $stream.Dispose() }
    }

    Set-StrictMode -Version Latest
    $ErrorActionPreference = 'Stop'

    if ($DetailOutputPath) {
        $sourceHead = (& git -C $SourceRoot rev-parse HEAD).Trim()
        if ($LASTEXITCODE -ne 0 -or $sourceHead -cne $SourceSha) {
            throw 'Footprint detail source SHA does not match the checked-out source.'
        }
        $detailPath = [IO.Path]::GetFullPath($DetailOutputPath)
        $handoffPath = [IO.Path]::GetFullPath($HandoffRoot)
        if ($detailPath.StartsWith(
                ($handoffPath.TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar),
                [StringComparison]::OrdinalIgnoreCase
            ) -or [string]::Equals($detailPath, $handoffPath, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Footprint detail must be outside the authenticated handoff.'
        }
        if (Test-Path -LiteralPath $detailPath) {
            throw 'Footprint detail output already exists.'
        }
        if (-not (Test-Path -LiteralPath (Split-Path -Parent $detailPath) -PathType Container)) {
            throw 'Footprint detail output parent directory is missing.'
        }
    }

    $executablePath = Join-Path $HandoffRoot 'DarkReNamer.exe'
    $pdbPath = Join-Path $HandoffRoot 'DarkReNamer.pdb'
    $symbolsPath = Join-Path $HandoffRoot 'DarkReNamer-debug-symbols.zip'
    $sbomPath = Join-Path $HandoffRoot 'DarkReNamer.cdx.json'
    $binaryMeasurementPath = Join-Path `
        $TemporaryRoot `
        "darkrenamer-release-binary-$RunId-$RunAttempt.json"
    if (Test-Path -LiteralPath $binaryMeasurementPath) {
        throw 'OutputPath already exists; binary measurement never overwrites a destination.'
    }
    # Only the unprivileged build compiles a verifier. Keep both receipts
    # outside the handoff and require identical bytes before using the result.
    $work = Join-Path $TemporaryRoot ("darkrenamer-release-binary-" + [Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $work -ErrorAction Stop
    $inputs = @()
    try {
        foreach ($source in $executablePath, $pdbPath, $symbolsPath) {
            $inputs += [IO.File]::OpenRead($source)
        }
        $rustPath = Join-Path $work 'darkrenamer-release-binary.json'
        $referencePath = Join-Path $work 'independent.json'
        $measure = Join-Path $PSScriptRoot 'measure-windows-binary.ps1'
        $files = @{
            ExecutablePath = $executablePath
            PdbPath = $pdbPath
            DebugSymbolsZipPath = $symbolsPath
        }
        & $measure @files -OutputPath $rustPath -UseBuildVerifier
        $binaryMeasurement = Get-Content -LiteralPath $rustPath -Raw | ConvertFrom-Json
        & $measure @files -OutputPath $referencePath
        if ((Get-FileHash -LiteralPath $rustPath -Algorithm SHA256).Hash -cne
            (Get-FileHash -LiteralPath $referencePath -Algorithm SHA256).Hash) {
            throw 'Rust and independent binary measurements disagree.'
        }
        Write-Host 'Rust and independent PE, PDB and ZIP measurements match.'
    }
    finally {
        foreach ($stream in $inputs) { $stream.Dispose() }
        Remove-Item -LiteralPath $work -Recurse -Force
    }
    $rustcVersion = (& rustc --version).Trim()
    if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($rustcVersion)) {
        throw 'The release rustc version could not be resolved.'
    }
    $cargoLockPackageCount = [regex]::Matches(
        (Get-Content -LiteralPath (Join-Path $SourceRoot 'Cargo.lock') -Raw),
        '(?m)^\[\[package\]\]\s*$'
    ).Count
    if ($cargoLockPackageCount -le 0) {
        throw 'Cargo.lock did not contain any package tables.'
    }
    $metrics = [ordered]@{
        schema_version = 2
        source_sha = $SourceSha
        rustc_version = $rustcVersion
        target_triple = 'x86_64-pc-windows-msvc'
        darkrenamer_exe_bytes = (Get-Item -LiteralPath $executablePath).Length
        darkrenamer_text_raw_bytes = $binaryMeasurement.pe.text_raw_bytes
        debug_symbols_pdb_bytes = $binaryMeasurement.debug_symbols.pdb_bytes
        debug_symbols_zip_bytes = (Get-Item -LiteralPath $symbolsPath).Length
        sbom_bytes = (Get-Item -LiteralPath $sbomPath).Length
        cargo_lock_package_count = $cargoLockPackageCount
    }
    [IO.File]::WriteAllText(
        (Join-Path $HandoffRoot 'release-metrics.json'),
        (($metrics | ConvertTo-Json -Depth 3) + "`n"),
        [Text.UTF8Encoding]::new($false)
    )
    $executableHash = (Get-FileHash `
            -Algorithm SHA256 `
            -LiteralPath $executablePath).Hash.ToLowerInvariant()
    $handoff = [ordered]@{
        schema_version = 2
        source_sha = $SourceSha
        workflow_run = $RunId
        workflow_attempt = $RunAttempt
        package_layout = 'portable-windows-x64-v1'
        executable = [ordered]@{
            filename = 'DarkReNamer.exe'
            sha256 = $executableHash
        }
    }
    [IO.File]::WriteAllText(
        (Join-Path $HandoffRoot 'release-handoff.json'),
        (($handoff | ConvertTo-Json -Depth 4) + "`n"),
        [Text.UTF8Encoding]::new($false)
    )
    $instructionsPath = Join-Path $SourceRoot 'scripts/release-run-instructions.txt'
    if (-not (Test-Path -LiteralPath $instructionsPath -PathType Leaf)) {
        throw 'Release run instructions are missing from the source.'
    }
    $userPackage = 'DarkReNamer-windows-x64.zip'
    $supportPackage = 'DarkReNamer-support-windows-x64.zip'
    Write-ReleasePackage -Path (Join-Path $HandoffRoot $userPackage) -HandoffRoot $HandoffRoot `
        -InstructionsPath $instructionsPath -Names @('DarkReNamer.exe', 'LICENSE',
            'release-handoff.json', 'RUN.txt', 'THIRD_PARTY_LICENSES.html',
            'THIRD_PARTY_NOTICES.md')
    Write-ReleasePackage -Path (Join-Path $HandoffRoot $supportPackage) -HandoffRoot $HandoffRoot `
        -InstructionsPath $instructionsPath -Names @('DarkReNamer-debug-symbols.zip',
            'DarkReNamer.cdx.json', 'DISTRIBUTION.md', 'release-handoff.json',
            'release-metrics.json')
    $lines = foreach ($name in @($supportPackage, $userPackage)) {
        $file = Get-Item -LiteralPath (Join-Path $HandoffRoot $name)
        $hash = (Get-FileHash -Algorithm SHA256 $file.FullName).Hash.ToLowerInvariant()
        "$hash *$name"
    }
    [IO.File]::WriteAllText(
        (Join-Path $HandoffRoot 'SHA256SUMS.txt'),
        (($lines -join "`n") + "`n"),
        [Text.UTF8Encoding]::new($false)
    )

    if ($DetailOutputPath) {
        $rustcVerbose = @(& rustc --version --verbose)
        if ($LASTEXITCODE -ne 0 -or $rustcVerbose.Count -eq 0) {
            throw 'Footprint detail rustc identity could not be resolved.'
        }
        $llvmVersion = @($rustcVerbose | Where-Object { $_ -match '^LLVM version: ' })
        $hostTriple = @($rustcVerbose | Where-Object { $_ -match '^host: ' })
        if ($llvmVersion.Count -ne 1 -or $hostTriple.Count -ne 1) {
            throw 'Footprint detail rustc identity is incomplete.'
        }
        $manifest = Get-Content -LiteralPath (Join-Path $SourceRoot 'Cargo.toml') -Raw
        $profile = [ordered]@{}
        $section = $null
        foreach ($line in ($manifest -split "`n")) {
            if ($line -match '^\[(profile\.release(?:\.package\.[\w-]+)?)\]\s*$') {
                $section = $Matches[1]
                $profile[$section] = [ordered]@{}
            }
            elseif ($line -match '^\[') {
                $section = $null
            }
            elseif ($null -ne $section -and $line -match '^([\w-]+)\s*=\s*(\S.*?)\s*$') {
                $profile[$section][$Matches[1]] = $Matches[2].Trim()
            }
        }
        if (-not $profile.Contains('profile.release')) {
            throw 'Footprint detail release profile is missing.'
        }
        $linkerCommand = Get-Command link.exe -CommandType Application -ErrorAction SilentlyContinue
        $linkerVersion = if ($null -ne $linkerCommand) {
            [Diagnostics.FileVersionInfo]::GetVersionInfo($linkerCommand.Source).ProductVersion
        } else { $null }
        $sdkVersion = [Environment]::GetEnvironmentVariable('WindowsSDKVersion')
        $msvcVersion = [Environment]::GetEnvironmentVariable('VCToolsVersion')
        $overrides = [ordered]@{}
        foreach ($name in 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_PROFILE_RELEASE_OPT_LEVEL',
            'CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS',
            'CARGO_PROFILE_RELEASE_PANIC', 'CARGO_PROFILE_RELEASE_STRIP', 'CARGO_PROFILE_RELEASE_DEBUG') {
            $value = [Environment]::GetEnvironmentVariable($name)
            $overrides[$name] = if ($null -eq $value) { $null } else {
                [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
                        [Text.Encoding]::UTF8.GetBytes($value))).ToLowerInvariant()
            }
        }
        $detail = [ordered]@{
            schema_version = 1
            source_sha = $SourceSha
            workflow_run = $RunId
            workflow_attempt = $RunAttempt
            target_triple = 'x86_64-pc-windows-msvc'
            executable = $binaryMeasurement.executable
            pe = $binaryMeasurement.pe
            debug_symbols = $binaryMeasurement.debug_symbols
            rustc_version = $rustcVersion
            rustc_host = ($hostTriple[0] -replace '^host: ', '')
            llvm_version = ($llvmVersion[0] -replace '^LLVM version: ', '')
            cargo_lock_sha256 = (Get-FileHash -LiteralPath (Join-Path $SourceRoot 'Cargo.lock') -Algorithm SHA256).Hash.ToLowerInvariant()
            cargo_manifest_sha256 = (Get-FileHash -LiteralPath (Join-Path $SourceRoot 'Cargo.toml') -Algorithm SHA256).Hash.ToLowerInvariant()
            release_profile = $profile
            flag_override_sha256 = $overrides
            linker_version = if ($linkerVersion) { $linkerVersion } else { $null }
            msvc_tools_version = if ($msvcVersion) { $msvcVersion } else { $null }
            windows_sdk_version = if ($sdkVersion) { $sdkVersion.TrimEnd('\') } else { $null }
            runner_image = if ($env:ImageOS) { $env:ImageOS } else { $null }
            runner_image_version = if ($env:ImageVersion) { $env:ImageVersion } else { $null }
        }
        $bytes = [Text.UTF8Encoding]::new($false).GetBytes(($detail | ConvertTo-Json -Depth 10) + "`n")
        $stream = [IO.File]::Open($detailPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        try { $stream.Write($bytes, 0, $bytes.Length) }
        finally { $stream.Dispose() }
    }
}

if ($MyInvocation.InvocationName -ne '.') {
    Write-DarkReNamerReleaseFiles @PSBoundParameters
}
