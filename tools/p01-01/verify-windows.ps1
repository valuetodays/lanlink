$ErrorActionPreference = 'Stop'
$timer = [Diagnostics.Stopwatch]::StartNew()
$rc = 1
Write-Output "[START] $([DateTime]::UtcNow.ToString('o'))"
try {
    Add-Type -Path (Join-Path $PSScriptRoot 'NamedPipeProbe.cs')
    [LanLinkPipeProbe]::Run()
    $rc = 0
} catch {
    Write-Output "[FAIL] $($_.Exception.Message)"
} finally {
    $timer.Stop()
    Write-Output "[END] $([DateTime]::UtcNow.ToString('o')) elapsed=$($timer.Elapsed.TotalSeconds.ToString('F3'))s exit=$rc"
}
exit $rc
