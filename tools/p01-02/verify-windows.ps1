# Authorized disposable Windows CI runner only. Actual Release daemon.
$ErrorActionPreference = 'Stop'
$timer = [Diagnostics.Stopwatch]::StartNew()
$rc = 1
$root = Join-Path ([IO.Path]::GetTempPath()) ("lanlink-daemon-" + [Guid]::NewGuid().ToString('N'))
$daemon = $null
$duplicate = $null
$bin = (Resolve-Path 'target\release\lanlink-daemon.exe').Path
function Require($condition, $message) {
    if (-not $condition) { throw $message }
}
function Start-Daemon {
    $stdout = Join-Path $root ("ready-" + [Guid]::NewGuid().ToString('N') + ".txt")
    $stderr = "$stdout.err"
    $script:daemon = Start-Process -FilePath $bin -ArgumentList '--foreground' -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    $null = $daemon.Handle
    $wait = [Diagnostics.Stopwatch]::StartNew()
    while ($wait.ElapsedMilliseconds -lt 5000) {
        if ($daemon.HasExited) { throw 'daemon exited before readiness' }
        if ((Test-Path $stdout) -and ((Get-Content $stdout -Raw) -match '(?m)^READY\r?$')) { return }
        Start-Sleep -Milliseconds 50
    }
    throw 'daemon readiness deadline exceeded'
}
function Stop-Forced($process) {
    if ($null -ne $process -and -not $process.HasExited) {
        $process.Kill()
        Require ($process.WaitForExit(5000)) 'daemon did not exit after forced termination'
    }
}
Write-Output "[START] $([DateTime]::UtcNow.ToString('o'))"
try {
    New-Item -ItemType Directory -Path $root | Out-Null
    $env:LANLINK_LOG_DIR = $root
    $env:LANLINK_LOG_LEVEL = 'INFO'
    Add-Type -Path (Join-Path $PSScriptRoot '..\p01-01\NamedPipeProbe.cs')
    Start-Daemon
    # Process.Start retains the process handle even when the child exits
    # immediately, unlike Start-Process -PassThru on some PowerShell hosts.
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $bin
    $info.Arguments = '--foreground'
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $duplicate = [Diagnostics.Process]::Start($info)
    Require ($duplicate.WaitForExit(5000)) 'duplicate daemon did not exit'
    $duplicateError = $duplicate.StandardError.ReadToEnd()
    $duplicateOutput = $duplicate.StandardOutput.ReadToEnd()
    Write-Output "[INFO] duplicate exit=$($duplicate.ExitCode) stderr=$($duplicateError.Trim())"
    Require ($duplicate.ExitCode -eq 1) 'duplicate unexpected exit code'
    Require ($duplicateError -match 'ownership unavailable') 'duplicate error missing'
    Require ([string]::IsNullOrWhiteSpace($duplicateOutput)) 'duplicate unexpected readiness output'
    Require (-not $daemon.HasExited) 'original daemon stopped unexpectedly'
    Write-Output '[PASS] actual daemon duplicate rejected'
    [LanLinkPipeProbe]::CheckProductionEndpoint()
    Stop-Forced $daemon
    $daemon = $null
    Start-Daemon
    [LanLinkPipeProbe]::CheckProductionEndpoint()
    Write-Output '[PASS] actual daemon forced termination and recovery'
    [LanLinkPipeProbe]::CheckProductionStop()
    Require ($daemon.WaitForExit(7000)) 'IPC stop did not exit'
    Require ($daemon.ExitCode -eq 0) 'IPC stop unexpected exit code'
    $daemon = $null
    Require ((Get-ChildItem $root -File -Recurse | Select-String -SimpleMatch 'event=stopped' -Quiet) -contains $true) 'stop log missing'
    Start-Daemon
    [LanLinkPipeProbe]::CheckProductionStop()
    Require ($daemon.WaitForExit(7000)) 'recovered daemon did not stop'
    Require ($daemon.ExitCode -eq 0) 'recovered daemon unexpected exit code'
    Write-Output '[PASS] IPC stop and endpoint recovery'
    $rc = 0
} catch {
    Write-Output "[FAIL] $($_.Exception.Message)"
} finally {
    Stop-Forced $duplicate
    Stop-Forced $daemon
    Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
    $timer.Stop()
    Write-Output "[END] $([DateTime]::UtcNow.ToString('o')) elapsed=$($timer.Elapsed.TotalSeconds.ToString('F3'))s exit=$rc"
}
exit $rc
