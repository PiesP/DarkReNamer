#Requires -Version 7.4.6
param(
    [Parameter(Mandatory, Position = 0)][string] $Manifest,
    [Parameter(Mandatory, Position = 1, ValueFromRemainingArguments)][string[]] $Files
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Import-Module -Name $Manifest -ErrorAction Stop
$rules = @(
    'PSMisleadingBacktick'
    'PSPossibleIncorrectUsageOfAssignmentOperator'
    'PSPossibleIncorrectUsageOfRedirectionOperator'
    'PSAvoidDefaultValueForMandatoryParameter'
)
foreach ($rule in $rules) {
    if (-not (Get-ScriptAnalyzerRule -Name $rule)) { throw "Missing analyzer rule $rule" }
}
$findings = @(
    foreach ($file in $Files) {
        Invoke-ScriptAnalyzer -Path $file -IncludeRule $rules -IncludeSuppressed
    }
)
foreach ($finding in $findings) {
    Write-Output ('{0}:{1}: {2} {3}' -f $finding.ScriptName, $finding.Line, $finding.RuleName, $finding.Message)
}
if ($findings.Count) { exit 1 }
