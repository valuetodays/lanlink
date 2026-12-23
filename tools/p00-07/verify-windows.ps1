param(
    [Parameter(Mandatory=$true)][string]$ArtifactRoot,
    [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-f]{40}$')][string]$ExpectedCommit
)
$ErrorActionPreference = 'Stop'
$start = [DateTime]::UtcNow
$timer = [Diagnostics.Stopwatch]::StartNew()
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('lanlink-p00-' + [Guid]::NewGuid().ToString('N'))
$rc = 1
function Assert-Check([bool]$Condition, [string]$Label) {
    if (-not $Condition) { throw "FAIL: $Label" }
}
try {
    New-Item -ItemType Directory -Path $tmp | Out-Null
    Write-Output "[START] $($start.ToString('o'))"
    Write-Output "expected_commit=$ExpectedCommit"
    $os = Get-CimInstance Win32_OperatingSystem
    Write-Output "os=$($os.Caption) version=$($os.Version) build=$($os.BuildNumber) architecture=$($os.OSArchitecture)"
    foreach ($tool in @('rustc','cargo')) {
        if (Get-Command $tool -ErrorAction SilentlyContinue) {
            Write-Output "$tool=present-on-PATH"
        } else {
            Write-Output "$tool=not-on-PATH"
        }
    }
    $root = (Resolve-Path -LiteralPath $ArtifactRoot).Path
    $bin = Join-Path $root 'release/lanlink.exe'
    $expectedPaths = @('BUILD-MANIFEST.txt','LICENSE','debug/build-info.txt','debug/lanlink.exe','release/build-info.txt','release/lanlink.exe')
    $manifest = Get-Content -LiteralPath (Join-Path $root 'BUILD-MANIFEST.txt')
    if ($manifest -ccontains 'artifact_schema=2') {
        $expectedPaths += @('debug/daemon-build-info.txt','debug/lanlink-daemon.exe','release/daemon-build-info.txt','release/lanlink-daemon.exe')
    }
    $seen = @()
    foreach ($line in (Get-Content -LiteralPath (Join-Path $root 'SHA256SUMS'))) {
        Assert-Check ($line -cmatch '^([0-9a-f]{64}) [ *]([A-Za-z0-9_./-]+)$') 'checksum line'
        # GNU checksum format uses a space (text) or '*' (binary) marker.
        $digest = $line.Substring(0, 64)
        $path = $line.Substring(66)
        Assert-Check (($expectedPaths -ccontains $path) -and ($seen -cnotcontains $path)) 'checksum path'
        $seen += $path
        $actual = (Get-FileHash -LiteralPath (Join-Path $root $path) -Algorithm SHA256).Hash
        Assert-Check ($actual -ieq $digest) "SHA256 $path"
        Write-Output "SHA256 PASS: $path"
    }
    Assert-Check ($seen.Count -eq $expectedPaths.Count) 'exact checksum files'
    Assert-Check ($manifest -ccontains "git_commit=$ExpectedCommit") 'manifest commit'
    Assert-Check ($manifest -ccontains 'target=x86_64-pc-windows-msvc') 'manifest target'
    foreach ($name in @('LANLINK_LOG_MAX_FILE_BYTES','LANLINK_LOG_MAX_TOTAL_BYTES','LANLINK_LOG_RETENTION_DAYS')) {
        Remove-Item -Path "Env:$name" -ErrorAction SilentlyContinue
    }
    $env:LANLINK_LOG_DIR = Join-Path $tmp 'logs'
    $env:LANLINK_LOG_LEVEL = 'INFO'
    function Invoke-Cli([int]$ExpectedExit, [string[]]$Arguments) {
        # Use an owned process handle, not Start-Process's potentially detached handle.
        $info = New-Object Diagnostics.ProcessStartInfo
        $info.FileName = $bin
        $info.Arguments = $Arguments -join ' ' # All arguments in this smoke test are fixed, space-free tokens.
        $info.UseShellExecute = $false
        $info.RedirectStandardOutput = $true
        $info.RedirectStandardError = $true
        $info.CreateNoWindow = $true
        $proc = New-Object Diagnostics.Process
        $proc.StartInfo = $info
        try {
            Assert-Check ($proc.Start()) 'start CLI'
            $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
            $stderrTask = $proc.StandardError.ReadToEndAsync()
            if (-not $proc.WaitForExit(10000)) {
                $proc.Kill()
                $proc.WaitForExit()
                throw 'CLI timeout'
            }
            Assert-Check ($proc.ExitCode -eq $ExpectedExit) "CLI exit $ExpectedExit (actual $($proc.ExitCode))"
            $stdout = $stdoutTask.GetAwaiter().GetResult()
            $stderr = $stderrTask.GetAwaiter().GetResult()
        } finally {
            $proc.Dispose()
        }
        if ($ExpectedExit -eq 0) {
            Assert-Check ($stderr.Length -eq 0) 'empty stderr'
        } else {
            Assert-Check (($stdout.Length -eq 0) -and ($stderr.Length -gt 0)) 'error stream separation'
        }
        return @{Out=$stdout; Err=$stderr}
    }
    $result = Invoke-Cli 0 @('/help')
    Assert-Check ($result.Out.Contains('Usage: lanlink')) 'help'
    $result = Invoke-Cli 0 @('/version')
    Assert-Check ($result.Out.TrimEnd() -ceq 'lanlink 0.1.0-dev') 'version'
    Write-Output $result.Out.TrimEnd()
    $result = Invoke-Cli 0 @('/buildinfo')
    $saved = [string](Get-Content -Raw -LiteralPath (Join-Path $root 'release/build-info.txt'))
    Assert-Check ($result.Out -ceq $saved) 'build-info exact'
    $lines = $result.Out -split '\r?\n'
    Assert-Check ($lines -ccontains "git_commit=$ExpectedCommit") 'build commit'
    Assert-Check ($lines -ccontains 'target=x86_64-pc-windows-msvc') 'target'
    Assert-Check ($lines -ccontains 'profile=release') 'profile'
    Write-Output $result.Out.TrimEnd()
    Write-Output '[PASS] CLI and build provenance'
    $result = Invoke-Cli 2 @('/sendtext','/to:example','synthetic-private-message')
    Assert-Check ($result.Err.Contains('unsupported command') -and -not $result.Err.Contains('synthetic-private-message')) 'rejected input'
    $logs = (Get-ChildItem -LiteralPath $env:LANLINK_LOG_DIR -Filter '*.log' -File | ForEach-Object { Get-Content -Raw -LiteralPath $_.FullName }) -join "\n"
    foreach ($field in @('event=started','event=command_completed','event=command_rejected',"commit=$ExpectedCommit")) {
        Assert-Check ($logs.Contains($field)) "log field $field"
    }
    Assert-Check (-not $logs.Contains('synthetic-private-message')) 'log privacy'
    Write-Output '[PASS] rejection, file logging, privacy'
    $env:LANLINK_LOG_DIR = Join-Path $tmp 'not-a-directory'
    Set-Content -LiteralPath $env:LANLINK_LOG_DIR -Value 'synthetic'
    $result = Invoke-Cli 1 @('/version')
    Assert-Check ($result.Err.Contains('initialize file logging')) 'log failure'
    $env:LANLINK_LOG_LEVEL = 'OFF'
    $result = Invoke-Cli 0 @('/version')
    Assert-Check ($result.Out.TrimEnd() -ceq 'lanlink 0.1.0-dev') 'OFF'
    Write-Output '[PASS] log failure and OFF'
    Write-Output '[PASS] P00.07 binary smoke'
    $rc = 0
} catch {
    Write-Output "[FAIL] $($_.Exception.Message)"
} finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    $timer.Stop()
    Write-Output "[END] $([DateTime]::UtcNow.ToString('o')) elapsed=$($timer.Elapsed.TotalSeconds.ToString('F3'))s exit=$rc"
}
exit $rc
