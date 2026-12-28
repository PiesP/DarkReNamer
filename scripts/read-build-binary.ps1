# Only the unprivileged candidate builder and tooling tests compile this helper.
# The signing job, promotion and frozen VM validators use the independent reader.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Executable,
    [Parameter(Mandatory)][string] $Pdb,
    [string] $Symbols
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Send-DeflatedSymbols {
    param([IO.Stream] $Destination, [string] $Request)

    if (-not $Symbols -or $Request -cnotmatch '^inflate ([0-9]+) ([0-9]+) ([0-9]+)$') {
        throw 'Unexpected binary verifier decoder request.'
    }
    $offset = [long]$Matches[1]
    $compressed = [long]$Matches[2]
    $expected = [long]$Matches[3]
    . (Join-Path $PSScriptRoot 'expand-bounded-candidate-archive.ps1') -LibraryOnly
    Initialize-CandidateSliceStream
    $file = [IO.File]::OpenRead($Symbols)
    try {
        if ($file.Length -gt 134217728 -or $offset -gt $file.Length -or
            $compressed -gt $file.Length - $offset -or $expected -gt 134217728 -or
            $expected -ne [IO.FileInfo]::new($Pdb).Length) {
            throw 'Invalid binary verifier decoder range.'
        }
        $slice = [DarkReNamer.Tooling.CandidateSliceStream]::new($file, $offset, $compressed, $true)
        $stream = [IO.Compression.DeflateStream]::new($slice, [IO.Compression.CompressionMode]::Decompress)
        try {
            # Give Rust one extra byte to detect a dishonest ZIP length.
            $buffer = [byte[]]::new(65536)
            $remaining = $expected + 1
            while ($remaining -gt 0) {
                $count = $stream.Read($buffer, 0, [int][Math]::Min([long]$buffer.Length, $remaining))
                if ($count -eq 0) { break }
                $Destination.Write($buffer, 0, $count)
                $remaining -= $count
            }
        }
        finally { $stream.Dispose() }
    }
    finally { $file.Dispose() }
}

$compiler = (Get-Command rustc -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
$root = [IO.Directory]::CreateTempSubdirectory('darkrenamer-verifier-')
try {
    $binary = Join-Path $root.FullName 'measure.exe'
    & $compiler --edition=2024 -D warnings (Join-Path $PSScriptRoot 'binary_measurement/main.rs') -o $binary
    if ($LASTEXITCODE -ne 0) { throw 'Binary verifier compilation failed.' }
    $start = [Diagnostics.ProcessStartInfo]::new($binary)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $start.ArgumentList.Add($Executable)
    $start.ArgumentList.Add($Pdb)
    if ($Symbols) { $start.ArgumentList.Add($Symbols) }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $errors = $process.StandardError.ReadToEndAsync()
        $reader = $process.StandardOutput
        $header = $reader.ReadLine()
        if ($header -clike 'inflate *') {
            Send-DeflatedSymbols -Destination $process.StandardInput.BaseStream -Request $header
            $process.StandardInput.Close()
            $header = $reader.ReadLine()
        }
        $rows = $reader.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw $errors.GetAwaiter().GetResult().TrimEnd() }
        if ($header -cnotmatch '^(windows-gui|windows-console)\t([0-9a-f]{40})\t([1-9][0-9]?)$') {
            throw 'Invalid binary measurement response.'
        }
        $subsystem = if ($Matches[1] -ceq 'windows-gui') { 2 } else { 3 }
        $identity = [Convert]::FromHexString($Matches[2])
        $count = [int]$Matches[3]
        $sections = foreach ($line in ($rows.TrimEnd() -split '\r?\n')) {
            if ($line -cnotmatch '^([!-~]{1,8})\t([0-9]+)\t([0-9]+)$') { throw 'Invalid PE section response.' }
            [pscustomobject][ordered]@{
                name = $Matches[1]
                virtual_bytes = [uint32]$Matches[2]
                raw_bytes = [uint32]$Matches[3]
            }
        }
        if (@($sections).Count -ne $count) { throw 'Incomplete PE section response.' }
        [pscustomobject]@{
            Subsystem = $subsystem
            Sections = @($sections)
            Identity = [pscustomobject]@{
                guid = [Guid]::new([byte[]]$identity[0..15]).ToString('D')
                age = [BitConverter]::ToUInt32($identity, 16)
            }
        }
    }
    finally {
        if (-not $process.HasExited) {
            $process.Kill($true)
            $process.WaitForExit()
        }
        $process.Dispose()
    }
}
finally { $root.Delete($true) }
