# Experimental, disposable GitHub-hosted Windows runner only.
# No OS image, VHD, host adapter, external/internal switch, NAT or LAN socket.
[CmdletBinding()]
param([switch]$HostedExperiment)

$ErrorActionPreference = "Stop"
if (-not $HostedExperiment -or $env:GITHUB_ACTIONS -ne "true" -or
    $env:LANLINK_RUNNER_ENVIRONMENT -ne "github-hosted" -or
    $env:RUNNER_OS -ne "Windows" -or -not $env:RUNNER_TEMP) {
    throw "Refusing Hyper-V experiment outside explicitly authorized hosted Windows CI"
}

function Require([bool]$Condition, [string]$Reason) {
    if (-not $Condition) {
        throw $Reason
    }
}

function Assert-Links([string]$Name, [string[]]$Expected) {
    $actual = @(Get-VMNetworkAdapter -VMName $Name | ForEach-Object { [string]$_.SwitchName })
    Require ($actual.Count -eq $Expected.Count) "Unexpected virtual adapter count"
    Require (@(Compare-Object ($Expected | Sort-Object) ($actual | Sort-Object)).Count -eq 0) "Unexpected switch attachment"
}

$timer = [Diagnostics.Stopwatch]::StartNew()
$token = "lanlink-p02-" + [Guid]::NewGuid().ToString("N")
$allowed = $token + "-a"
$excluded = $token + "-b"
$controller = $token + "-controller"
$peerA = $token + "-peer-a"
$peerB = $token + "-peer-b"
$vmNames = @($controller, $peerA, $peerB)
$switchNames = @($allowed, $excluded)
$root = Join-Path $env:RUNNER_TEMP $token
$ownRoot = $false
$cleanupArmed = $false
$clean = $true
$rc = 1
$stage = "preflight"

Write-Output ("[START] " + [DateTime]::UtcNow.ToString("o"))
try {
    Import-Module Hyper-V -ErrorAction Stop
    Require ((Get-Service vmms).Status -eq "Running") "Hyper-V management service not running"
    Require (-not (Test-Path -LiteralPath $root)) "Unexpected workspace collision"
    Require (@(Get-VM | Where-Object { $_.Name -in $vmNames }).Count -eq 0) "Unexpected VM collision"
    Require (@(Get-VMSwitch | Where-Object { $_.Name -in $switchNames }).Count -eq 0) "Unexpected switch collision"
    New-Item -ItemType Directory -Path $root | Out-Null
    $ownRoot = $true
    $cleanupArmed = $true

    $stage = "private_switch_creation"
    foreach ($name in $switchNames) {
        New-VMSwitch -Name $name -SwitchType Private | Out-Null
    }
    $switches = @(Get-VMSwitch | Where-Object { $_.Name -in $switchNames })
    Require ($switches.Count -eq 2) "Expected two private switches"
    Require (@($switches | Where-Object { $_.SwitchType -ne "Private" }).Count -eq 0) "Non-private switch refused"
    Require (@(Get-VMNetworkAdapter -ManagementOS | Where-Object { $_.SwitchName -in $switchNames }).Count -eq 0) "Host vNIC on private switch"
    Write-Output "[PASS] two actual Private switches and no management OS vNIC"

    $stage = "diskless_vm_creation"
    foreach ($name in $vmNames) {
        $switch = $allowed
        if ($name -eq $peerB) {
            $switch = $excluded
        }
        New-VM -Name $name -Path $root -Generation 2 -MemoryStartupBytes 256MB -NoVHD -SwitchName $switch | Out-Null
        Set-VM -Name $name -ProcessorCount 1 -AutomaticStartAction Nothing -AutomaticStopAction TurnOff
        Set-VMMemory -VMName $name -DynamicMemoryEnabled $false
        Require (@(Get-VMHardDiskDrive -VMName $name).Count -eq 0) "Unexpected guest disk"
        Require (@(Get-VMDvdDrive -VMName $name | Where-Object { $_.Path }).Count -eq 0) "Unexpected boot media"
        Assert-Links $name @($switch)
    }
    Add-VMNetworkAdapter -VMName $controller -Name "excluded-fixture" -SwitchName $excluded
    Assert-Links $controller @($allowed, $excluded)

    $attached = @(Get-VM | Get-VMNetworkAdapter | Where-Object { $_.SwitchName -in $switchNames })
    Require ($attached.Count -eq 4) "Unexpected private switch attachment count"
    Require (@($attached | Where-Object { $_.VMName -notin $vmNames }).Count -eq 0) "Unexpected guest attachment"
    Write-Output "[PASS] three diskless guests wired to two exclusive private links"

    $stage = "nested_start"
    foreach ($name in $vmNames) {
        Start-VM -Name $name
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        $running = @(Get-VM | Where-Object { $_.Name -in $vmNames -and $_.State -eq "Running" }).Count
        if ($running -eq 3) {
            break
        }
        Start-Sleep -Milliseconds 250
    } while ([DateTime]::UtcNow -lt $deadline)
    Require ($running -eq 3) "Three simultaneous firmware-only VMs did not reach Running"
    Write-Output "[PASS] three simultaneous nested diskless VMs Running"

    $stage = "virtual_link_toggle"
    $selected = @(Get-VMNetworkAdapter -VMName $controller | Where-Object { $_.SwitchName -eq $allowed })
    Require ($selected.Count -eq 1) "Expected one selected virtual adapter"
    $selected[0] | Disconnect-VMNetworkAdapter
    $after = @(Get-VMNetworkAdapter -VMName $controller)
    Require ($after.Count -eq 2) "Unexpected adapter count after disconnect"
    Require (@($after | Where-Object { -not $_.SwitchName }).Count -eq 1) "Selected virtual adapter did not disconnect"
    Require (@($after | Where-Object { $_.SwitchName -eq $excluded }).Count -eq 1) "Excluded virtual link changed"
    $after | Where-Object { -not $_.SwitchName } | Connect-VMNetworkAdapter -SwitchName $allowed
    Assert-Links $controller @($allowed, $excluded)
    Assert-Links $peerA @($allowed)
    Assert-Links $peerB @($excluded)
    Require (@(Get-VMSwitch | Where-Object { $_.Name -in $switchNames -and $_.SwitchType -eq "Private" }).Count -eq 2) "Private switch changed"
    Require (@(Get-VMNetworkAdapter -ManagementOS | Where-Object { $_.SwitchName -in $switchNames }).Count -eq 0) "Unexpected host adapter"
    Write-Output "[PASS] selected virtual link disconnected and reconnected; excluded link unchanged"
    $rc = 0
} catch {
    # Report the failing stage and error category, not host-specific names/paths.
    Write-Output ("[FAIL] stage=" + $stage + " category=" + $_.CategoryInfo.Category +
        " error_type=" + $_.Exception.GetType().Name + " hresult=" + $_.Exception.HResult)
} finally {
    # Only names with the newly generated token, checked absent before creation.
    if ($cleanupArmed) {
        foreach ($name in $vmNames) {
            try {
                $owned = @(Get-VM | Where-Object { $_.Name -eq $name })
                foreach ($vm in $owned) {
                    if ($vm.State -ne "Off") {
                        Stop-VM -VM $vm -TurnOff -Force
                    }
                    Remove-VM -VM $vm -Force
                }
                Require (@(Get-VM | Where-Object { $_.Name -eq $name }).Count -eq 0) "VM remains after cleanup"
            } catch {
                $clean = $false
                Write-Output "[FAIL] VM cleanup"
            }
        }
        foreach ($name in $switchNames) {
            try {
                $owned = @(Get-VMSwitch | Where-Object { $_.Name -eq $name })
                foreach ($switch in $owned) {
                    Require ($switch.SwitchType -eq "Private") "Refusing change to non-private switch"
                    Remove-VMSwitch -VMSwitch $switch -Force
                }
                Require (@(Get-VMSwitch | Where-Object { $_.Name -eq $name }).Count -eq 0) "Switch remains after cleanup"
            } catch {
                $clean = $false
                Write-Output "[FAIL] switch cleanup"
            }
        }
    }
    if ($ownRoot -and $clean) {
        try {
            Remove-Item -LiteralPath $root -Recurse -Force
            Require (-not (Test-Path -LiteralPath $root)) "Temporary files remain"
        } catch {
            $clean = $false
            Write-Output "[FAIL] temporary directory cleanup"
        }
    }
    if (-not $clean) {
        $rc = 1
    } elseif ($cleanupArmed) {
        Write-Output "[PASS] temporary VMs, private switches and directory removed"
    }
    Write-Output "guest_os_booted=false"
    Write-Output "lan_test_executed=false"
    $timer.Stop()
    Write-Output ("[END] " + [DateTime]::UtcNow.ToString("o") +
        " elapsed=" + $timer.Elapsed.TotalSeconds.ToString("F3", [Globalization.CultureInfo]::InvariantCulture) +
        "s exit=" + $rc)
}
exit $rc
