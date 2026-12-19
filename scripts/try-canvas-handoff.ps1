# Disposable end-to-end preview. Only this process uses the test profile and
# local website interception. Close the preview window to stop both fixtures.
[CmdletBinding()]
param(
    [switch]$Check,
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\ternlet.exe')
)
$ErrorActionPreference = 'Stop'
$tests=Join-Path $PSScriptRoot '..\tests\canvas'
if (!(Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw 'Build Ternlet first with cargo build --locked --release --bin ternlet.'
}
if (!(Test-Path -LiteralPath (Join-Path $tests 'node_modules\@playwright\test'))) {
    throw 'Install the local test dependencies with npm --prefix tests/canvas ci.'
}
Write-Output 'Starting Ternlet with a disposable profile, local sample data and a scripted chat provider.'
Write-Output 'Keep this terminal open. The preview uses a temporary loopback debugging port. Use sample data only.'
$hold=if ($Check) {1} else {0}
& (Join-Path $tests 'living.ps1') -Phases handoffPreview -Exe $Exe -Interactive -HoldPreview $hold
