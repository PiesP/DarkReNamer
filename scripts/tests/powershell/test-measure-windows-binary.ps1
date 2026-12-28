[CmdletBinding()]
param([switch] $UseBuildVerifier)

. (Join-Path $PSScriptRoot '../support/paths.ps1')
$toolingTestPaths = Get-ToolingTestPaths
$toolingScriptsRoot = $toolingTestPaths.ScriptsRoot

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$options = @{ UseBuildVerifier = $UseBuildVerifier }
$measurer = Join-Path $toolingScriptsRoot 'measure-windows-binary.ps1'
if (-not (Test-Path -LiteralPath $measurer -PathType Leaf)) {
    throw "Windows binary measurer is missing: $measurer"
}
. (Join-Path $toolingScriptsRoot 'tests/support/windows-binary-fixture.ps1')

function Assert-MeasurerFails {
    param(
        [Parameter(Mandatory)][string] $ExpectedFragment,
        [Parameter(Mandatory)][string] $ExecutablePath,
        [Parameter(Mandatory)][string] $PdbPath,
        [Parameter(Mandatory)][string] $SymbolsPath,
        [Parameter(Mandatory)][string] $OutputPath
    )
    try {
        & $measurer @options `
            -ExecutablePath $ExecutablePath `
            -PdbPath $PdbPath `
            -DebugSymbolsZipPath $SymbolsPath `
            -OutputPath $OutputPath
    }
    catch {
        if ($_.Exception.Message -notlike "*$ExpectedFragment*") {
            throw "Expected measurer failure containing '$ExpectedFragment', got: $($_.Exception.Message)"
        }
        return
    }
    throw "Expected measurer failure containing '$ExpectedFragment', but measurement succeeded."
}

$testRoot = Join-Path ([IO.Path]::GetTempPath()) "darkrenamer-binary-measurement-$([Guid]::NewGuid())"
try {
    New-Item -ItemType Directory -Path $testRoot | Out-Null
    if (-not $UseBuildVerifier -and $env:DARKRENAMER_VERIFY_BUILT_BINARY -ceq '1') {
        $releaseRoot = Join-Path (Split-Path -Parent $toolingScriptsRoot) 'target/release'
        $realExe = Join-Path $releaseRoot 'DarkReNamer.exe'
        $realPdb = Join-Path $releaseRoot 'DarkReNamer.pdb'
        $realZip = Join-Path $testRoot 'symbols.zip'
        Compress-Archive -LiteralPath $realPdb -DestinationPath $realZip
        foreach ($identityOnly in $false, $true) {
            $arguments = @{ ExecutablePath = $realExe; PdbPath = $realPdb; IdentityOnly = $identityOnly }
            if (-not $identityOnly) { $arguments.DebugSymbolsZipPath = $realZip }
            $reference = Join-Path $testRoot "reference-$identityOnly.json"
            $rust = Join-Path $testRoot "rust-$identityOnly.json"
            & $measurer @arguments -OutputPath $reference
            & $measurer @arguments -OutputPath $rust -UseBuildVerifier
            if ((Get-FileHash -LiteralPath $reference).Hash -cne (Get-FileHash -LiteralPath $rust).Hash) {
                throw "Built Windows binary measurement differs (IdentityOnly=$identityOnly)."
            }
            Write-Host "Built Windows binary measurements match (IdentityOnly=$identityOnly)."
        }
    }

    if ($UseBuildVerifier) {
        $source = Join-Path $toolingScriptsRoot 'binary_measurement/main.rs'
        $tests = Join-Path $testRoot 'binary-tests.exe'
        & rustc --edition=2024 -D warnings --test $source -o $tests
        if ($LASTEXITCODE -ne 0) { throw 'Binary verifier test compilation failed.' }
        & $tests
        if ($LASTEXITCODE -ne 0) { throw 'Binary verifier tests failed.' }
    }
    $executable = Join-Path $testRoot 'DarkReNamer.exe'
    $pdb = Join-Path $testRoot 'DarkReNamer.pdb'
    $symbols = Join-Path $testRoot 'DarkReNamer-debug-symbols.zip'
    $output = Join-Path $testRoot 'measurement.json'
    Write-Bytes -Path $executable -Bytes (New-PeFixture)
    Write-Bytes -Path $pdb -Bytes (New-PdbFixture)
    Compress-Archive -LiteralPath $pdb -DestinationPath $symbols

    & $measurer @options `
        -ExecutablePath $executable `
        -PdbPath $pdb `
        -DebugSymbolsZipPath $symbols `
        -OutputPath $output
    $measurement = Get-Content -LiteralPath $output -Raw | ConvertFrom-Json
    $providerPrefix = 'Microsoft.PowerShell.Core\FileSystem::'
    $providerOutput = Join-Path $testRoot 'provider-measurement.json'
    & $measurer @options `
        -ExecutablePath ($providerPrefix + $executable) `
        -PdbPath ($providerPrefix + $pdb) `
        -DebugSymbolsZipPath ($providerPrefix + $symbols) `
        -OutputPath $providerOutput
    $providerMeasurement = Get-Content -LiteralPath $providerOutput -Raw | ConvertFrom-Json
    if ($providerMeasurement.executable.sha256 -cne $measurement.executable.sha256 -or
        $providerMeasurement.debug_symbols.pdb_sha256 -cne $measurement.debug_symbols.pdb_sha256) {
        throw 'Provider-qualified binary paths changed the measured inputs.'
    }
    $outputBytes = [IO.File]::ReadAllBytes($output)
    $expectedExecutableHash = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash.ToLowerInvariant()
    $expectedPdbHash = (Get-FileHash -LiteralPath $pdb -Algorithm SHA256).Hash.ToLowerInvariant()
    $expectedSymbolsHash = (Get-FileHash -LiteralPath $symbols -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($measurement.schema_version -ne 1 -or
        $measurement.executable.filename -cne 'DarkReNamer.exe' -or
        $measurement.executable.bytes -ne 0x500 -or
        $measurement.executable.sha256 -cne $expectedExecutableHash -or
        $measurement.pe.format -cne 'pe32-plus' -or
        $measurement.pe.machine -cne 'x86_64' -or
        $measurement.pe.subsystem -cne 'windows-gui' -or
        $measurement.pe.text_raw_bytes -ne 0x200 -or
        $measurement.pe.text_virtual_bytes -ne 0x180 -or
        @($measurement.pe.sections).Count -ne 2 -or
        $measurement.pe.sections[0].name -cne '.text' -or
        $measurement.pe.sections[0].raw_bytes -ne 0x200 -or
        $measurement.pe.sections[1].name -cne '.rdata' -or
        $measurement.pe.sections[1].raw_bytes -ne 0x100 -or
        $measurement.debug_symbols.guid -cne '4f7eddc7-cf33-b9e9-4c4c-44205044422e' -or
        $measurement.debug_symbols.age -ne 1 -or
        $measurement.debug_symbols.pdb_bytes -ne 0xa00 -or
        $measurement.debug_symbols.pdb_sha256 -cne $expectedPdbHash -or
        $measurement.debug_symbols.zip_sha256 -cne $expectedSymbolsHash -or
        $measurement.debug_symbols.zip_bytes -le 0 -or
        $outputBytes[0] -eq 0xef -or
        $outputBytes[$outputBytes.Length - 1] -ne 0x0a) {
        throw 'Measured fixture fields do not match the exact PE and symbol inputs.'
    }

    $identityOutput = Join-Path $testRoot 'identity.json'
    & $measurer @options -ExecutablePath $executable -PdbPath $pdb `
        -OutputPath $identityOutput -IdentityOnly
    $identity = Get-Content -LiteralPath $identityOutput -Raw | ConvertFrom-Json
    if ($identity.executable.sha256 -cne $expectedExecutableHash -or
        $identity.debug_symbols.pdb_sha256 -cne $expectedPdbHash -or
        $identity.debug_symbols.guid -cne $measurement.debug_symbols.guid -or
        $identity.debug_symbols.age -ne $measurement.debug_symbols.age -or
        $identity.pe.subsystem -cne 'windows-gui' -or
        $identity.debug_symbols.PSObject.Properties.Name -contains 'zip_sha256') {
        throw 'Identity-only measurement differs from matching PE/PDB fixture.'
    }
    $consoleExecutable = Join-Path $testRoot 'suite.exe'
    $consoleBytes = New-PeFixture
    Set-UInt16LittleEndian -Bytes $consoleBytes -Offset 0xdc -Value 3
    Write-Bytes -Path $consoleExecutable -Bytes $consoleBytes
    $consoleOutput = Join-Path $testRoot 'console-identity.json'
    & $measurer @options -ExecutablePath $consoleExecutable -PdbPath $pdb `
        -OutputPath $consoleOutput -IdentityOnly
    if ((Get-Content -LiteralPath $consoleOutput -Raw | ConvertFrom-Json).pe.subsystem -cne 'windows-console') {
        throw 'Identity-only measurement rejected the matching console test binary.'
    }
    $mismatchedIdentity = Join-Path $testRoot 'identity-mismatch.json'
    $differentIdentityPdb = Join-Path $testRoot 'identity-different.pdb'
    Write-Bytes -Path $differentIdentityPdb -Bytes (New-PdbFixture -Age 2)
    try {
        & $measurer @options -ExecutablePath $consoleExecutable -PdbPath $differentIdentityPdb `
            -OutputPath $mismatchedIdentity -IdentityOnly
        throw 'Identity-only measurement accepted mismatched PE/PDB GUID and age.'
    }
    catch {
        if ($_.Exception.Message -notlike '*PDB GUID and age do not match*') { throw }
    }
    if (Test-Path -LiteralPath $mismatchedIdentity) {
        throw 'Mismatched PE/PDB identity emitted a receipt.'
    }

    Assert-MeasurerFails `
        -ExpectedFragment 'OutputPath already exists' `
        -ExecutablePath $executable -PdbPath $pdb -SymbolsPath $symbols -OutputPath $output

    $badMz = Join-Path $testRoot 'bad-mz.exe'
    $badMzBytes = New-PeFixture
    $badMzBytes[0] = 0
    Write-Bytes -Path $badMz -Bytes $badMzBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'MZ header' `
        -ExecutablePath $badMz -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'bad-mz.json')

    $wrongMachine = Join-Path $testRoot 'wrong-machine.exe'
    $wrongMachineBytes = New-PeFixture
    Set-UInt16LittleEndian -Bytes $wrongMachineBytes -Offset 0x84 -Value 0x14c
    Write-Bytes -Path $wrongMachine -Bytes $wrongMachineBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'machine must be x86_64' `
        -ExecutablePath $wrongMachine -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'wrong-machine.json')

    $wrongMagic = Join-Path $testRoot 'wrong-magic.exe'
    $wrongMagicBytes = New-PeFixture
    Set-UInt16LittleEndian -Bytes $wrongMagicBytes -Offset 0x98 -Value 0x10b
    Write-Bytes -Path $wrongMagic -Bytes $wrongMagicBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'optional header must be PE32+' `
        -ExecutablePath $wrongMagic -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'wrong-magic.json')

    $shortOptional = Join-Path $testRoot 'short-optional.exe'
    $shortOptionalBytes = New-PeFixture
    Set-UInt16LittleEndian -Bytes $shortOptionalBytes -Offset 0x94 -Value 100
    Write-Bytes -Path $shortOptional -Bytes $shortOptionalBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'too small for the fixed PE32+ fields' `
        -ExecutablePath $shortOptional -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'short-optional.json')

    $wrongSubsystem = Join-Path $testRoot 'wrong-subsystem.exe'
    $wrongSubsystemBytes = New-PeFixture
    Set-UInt16LittleEndian -Bytes $wrongSubsystemBytes -Offset 0xdc -Value 3
    Write-Bytes -Path $wrongSubsystem -Bytes $wrongSubsystemBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'subsystem must be Windows GUI' `
        -ExecutablePath $wrongSubsystem -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'wrong-subsystem.json')

    $virtualTailDebug = Join-Path $testRoot 'virtual-tail-debug.exe'
    $baseVirtualTailBytes = New-PeFixture
    $virtualTailBytes = [byte[]]::new(0x600)
    [Array]::Copy($baseVirtualTailBytes, 0, $virtualTailBytes, 0, $baseVirtualTailBytes.Length)
    Set-UInt32LittleEndian -Bytes $virtualTailBytes -Offset (0x1b0 + 8) -Value 0x200
    Set-UInt32LittleEndian -Bytes $virtualTailBytes -Offset 0x138 -Value 0x2100
    Write-Bytes -Path $virtualTailDebug -Bytes $virtualTailBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'debug directory is not backed by executable section data' `
        -ExecutablePath $virtualTailDebug -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'virtual-tail-debug.json')

    $duplicateText = Join-Path $testRoot 'duplicate-text.exe'
    $duplicateTextBytes = New-PeFixture
    [Array]::Clear($duplicateTextBytes, 0x1b0, 8)
    Set-Section -Bytes $duplicateTextBytes -Offset 0x1b0 -Name '.text' -VirtualBytes 0x100 -VirtualAddress 0x2000 -RawBytes 0x100 -RawOffset 0x400
    Write-Bytes -Path $duplicateText -Bytes $duplicateTextBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'section names must be unique' `
        -ExecutablePath $duplicateText -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'duplicate-text.json')

    $missingText = Join-Path $testRoot 'missing-text.exe'
    $missingTextBytes = New-PeFixture
    [Array]::Clear($missingTextBytes, 0x188, 8)
    Set-Section -Bytes $missingTextBytes -Offset 0x188 -Name '.code' -VirtualBytes 0x180 -VirtualAddress 0x1000 -RawBytes 0x200 -RawOffset 0x200
    Write-Bytes -Path $missingText -Bytes $missingTextBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'exactly one .text section' `
        -ExecutablePath $missingText -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'missing-text.json')

    $emptyText = Join-Path $testRoot 'empty-text.exe'
    $emptyTextBytes = New-PeFixture
    Set-UInt32LittleEndian -Bytes $emptyTextBytes -Offset (0x188 + 16) -Value 0
    Set-UInt32LittleEndian -Bytes $emptyTextBytes -Offset (0x188 + 20) -Value 0
    Write-Bytes -Path $emptyText -Bytes $emptyTextBytes
    Assert-MeasurerFails `
        -ExpectedFragment '.text section must contain raw data' `
        -ExecutablePath $emptyText -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'empty-text.json')

    $rawOverrun = Join-Path $testRoot 'raw-overrun.exe'
    $rawOverrunBytes = New-PeFixture
    Set-UInt32LittleEndian -Bytes $rawOverrunBytes -Offset (0x188 + 16) -Value 0x400
    Write-Bytes -Path $rawOverrun -Bytes $rawOverrunBytes
    Assert-MeasurerFails `
        -ExpectedFragment 'raw data is outside' `
        -ExecutablePath $rawOverrun -PdbPath $pdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'raw-overrun.json')

    $differentPdb = Join-Path $testRoot 'different.pdb'
    $differentSymbols = Join-Path $testRoot 'different-symbols.zip'
    Write-Bytes `
        -Path $differentPdb `
        -Bytes (New-PdbFixture -Guid ([Guid]'11111111-2222-3333-4444-555555555555'))
    Compress-Archive -LiteralPath $differentPdb -DestinationPath $differentSymbols
    Assert-MeasurerFails `
        -ExpectedFragment 'PDB GUID and age do not match' `
        -ExecutablePath $executable -PdbPath $differentPdb -SymbolsPath $differentSymbols `
        -OutputPath (Join-Path $testRoot 'different-pdb.json')

    $oversizedPdb = Join-Path $testRoot 'oversized.pdb'
    $expandedSymbols = Join-Path $testRoot 'expanded-symbols.zip'
    Write-SymbolArchiveFixture -Path $expandedSymbols -Bytes ([byte[]]::new(64 * 1024))
    Assert-MeasurerFails -ExpectedFragment 'archive PDB length does not match PdbPath' `
        -ExecutablePath $executable -PdbPath $pdb -SymbolsPath $expandedSymbols `
        -OutputPath (Join-Path $testRoot 'expanded.json')
    foreach ($length in @(128, (64 * 1024))) {
        Write-SymbolArchiveFixture -Path $expandedSymbols -Bytes ([byte[]]::new($length)) `
            -DeclaredLength (Get-Item -LiteralPath $pdb).Length
        Assert-MeasurerFails -ExpectedFragment 'archive expanded PDB' `
            -ExecutablePath $executable -PdbPath $pdb -SymbolsPath $expandedSymbols `
            -OutputPath (Join-Path $testRoot 'forged-length.json')
    }

    # A length-limited decoder can expose just the correct prefix and CRC.
    $original = [IO.File]::ReadAllBytes($pdb)
    Write-SymbolArchiveFixture -Path $expandedSymbols -Bytes $original
    $validArchive = [IO.File]::ReadAllBytes($expandedSymbols)
    $crc = [BitConverter]::ToUInt32($validArchive, 14)
    Write-SymbolArchiveFixture -Path $expandedSymbols -Bytes ([byte[]]($original + 42)) -DeclaredLength $original.Length
    $forged = [IO.File]::ReadAllBytes($expandedSymbols)
    $central = [BitConverter]::ToUInt32($forged, $forged.Length - 6)
    Set-UInt32LittleEndian -Bytes $forged -Offset 14 -Value $crc
    Set-UInt32LittleEndian -Bytes $forged -Offset ($central + 16) -Value $crc
    Write-Bytes -Path $expandedSymbols -Bytes $forged
    Assert-MeasurerFails -ExpectedFragment 'expanded PDB exceeds' `
        -ExecutablePath $executable -PdbPath $pdb -SymbolsPath $expandedSymbols `
        -OutputPath (Join-Path $testRoot 'forged-prefix.json')

    # Preserve the declared PDB bytes but truncate the final DEFLATE block.
    $central = [int][BitConverter]::ToUInt32($validArchive, $validArchive.Length - 6)
    $short = [byte[]]($validArchive[0..($central - 2)] + $validArchive[$central..($validArchive.Length - 1)])
    $compressed = [BitConverter]::ToUInt32($validArchive, 18) - 1
    Set-UInt32LittleEndian -Bytes $short -Offset 18 -Value $compressed
    Set-UInt32LittleEndian -Bytes $short -Offset ($central - 1 + 20) -Value $compressed
    Set-UInt32LittleEndian -Bytes $short -Offset ($short.Length - 6) -Value ($central - 1)
    Write-Bytes -Path $expandedSymbols -Bytes $short
    Assert-MeasurerFails -ExpectedFragment 'compressed data ended' `
        -ExecutablePath $executable -PdbPath $pdb -SymbolsPath $expandedSymbols `
        -OutputPath (Join-Path $testRoot 'truncated-deflate.json')

    $oversizedPdbStream = [IO.File]::Open(
        $oversizedPdb,
        [IO.FileMode]::CreateNew,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $oversizedPdbStream.SetLength(134217729)
    }
    finally {
        $oversizedPdbStream.Dispose()
    }
    Assert-MeasurerFails `
        -ExpectedFragment 'PdbPath must not exceed 134217728 bytes' `
        -ExecutablePath $executable -PdbPath $oversizedPdb -SymbolsPath $symbols `
        -OutputPath (Join-Path $testRoot 'oversized-pdb.json')

    $oversizedSymbols = Join-Path $testRoot 'oversized-symbols.zip'
    $oversizedSymbolsStream = [IO.File]::Open(
        $oversizedSymbols,
        [IO.FileMode]::CreateNew,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $oversizedSymbolsStream.SetLength(134217729)
    }
    finally {
        $oversizedSymbolsStream.Dispose()
    }
    Assert-MeasurerFails `
        -ExpectedFragment 'DebugSymbolsZipPath must not exceed 134217728 bytes' `
        -ExecutablePath $executable -PdbPath $pdb -SymbolsPath $oversizedSymbols `
        -OutputPath (Join-Path $testRoot 'oversized-symbols.json')
}
finally {
    if (Test-Path -LiteralPath $testRoot) {
        Remove-Item -LiteralPath $testRoot -Recurse -Force
    }
}

if (-not $UseBuildVerifier) {
    & $PSCommandPath -UseBuildVerifier
}
Write-Host "Windows binary measurement tests passed (UseBuildVerifier=$UseBuildVerifier)."
