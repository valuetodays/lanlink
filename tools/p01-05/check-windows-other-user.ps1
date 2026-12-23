# Disposable GitHub-hosted Windows runner only. Never run on a user's machine.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Requires a disposable GitHub-hosted Windows runner'
}
$account = $null
$secret = $null
$name = 'lltest-' + [Guid]::NewGuid().ToString('N').Substring(0,12)
$phase = 'prepare'
$rc = 1
try {
    if (Get-LocalUser -Name $name -ErrorAction SilentlyContinue) {
        throw 'Fixture account already exists'
    }
    $secret = ConvertTo-SecureString ('Lx!9-' + [Guid]::NewGuid().ToString('N')) -AsPlainText -Force
    $phase = 'create'
    $account = New-LocalUser -Name $name -Password $secret -Description 'Temporary LanLink CI access isolation fixture'
    $phase = 'ordinary-users-group'
    $users = [System.Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
    if (-not (Get-LocalGroupMember -SID $users | Where-Object { $_.SID -eq $account.SID })) {
        Add-LocalGroupMember -SID $users -Member $account
    }
    $phase = 'native-probe'
    Add-Type -Path (Join-Path $PSScriptRoot '..\p01-01\NamedPipeProbe.cs')
    [LanLinkPipeProbe]::CheckOtherLocalUser($name, $account.SID.Value, $secret)
    $rc = 0
} catch {
    # No random credential or real SID in CI output.
    Write-Output "[FAIL] permission fixture phase=$phase type=$($_.Exception.GetType().Name)"
    $inner = $_.Exception.InnerException
    if ($inner -is [System.ComponentModel.Win32Exception]) {
        Write-Output "[FAIL] native_error=$($inner.NativeErrorCode)"
    }
} finally {
    if ($null -ne $secret) { $secret.Dispose() }
    if ($null -ne $account) {
        Remove-LocalUser -SID $account.SID
        if (Get-LocalUser -SID $account.SID -ErrorAction SilentlyContinue) {
            throw 'Temporary account cleanup failed'
        }
        Write-Output '[PASS] temporary local user removed'
    }
}
exit $rc
