# Exploratory disposable hosted guest only. Offline or one exclusive Private switch.
[CmdletBinding()]
param([switch]$HostedExperiment, [switch]$SelfTest, [switch]$PrivateNic, [string]$Media)
$ErrorActionPreference = "Stop"
$timingPatterns = (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot "ubuntu-boot-timing-patterns.json") | ConvertFrom-Json).PSObject.Properties
function Observe-BootTiming([string]$Text, [long]$ElapsedMs, [hashtable]$First) {
    $cleanText = [regex]::Replace($Text, ([string][char]27 + '\[[0-?]*[ -/]*[@-~]'), "")
    foreach ($pattern in $timingPatterns) {
        if (-not $First.ContainsKey($pattern.Name) -and $cleanText -match $pattern.Value) {
            $First[$pattern.Name] = $ElapsedMs
        }
    }
}
function Write-BootTiming([hashtable]$First) {
    foreach ($label in @($First.Keys | Sort-Object)) {
        Write-Output ("boot_timing stage=" + $label + " host_elapsed_ms=" + $First[$label])
    }
    $missing = @($timingPatterns | Where-Object { -not $First.ContainsKey($_.Name) } | ForEach-Object Name | Sort-Object)
    Write-Output ("boot_timing_unobserved=" + ($missing -join ","))
}
if ($SelfTest) {
    $first = @{}
    $esc = [string][char]27
    Observe-BootTiming ("private unrelated text" + "`nStarting " + $esc + "[1msystemd-networkd-wait-online.service" + $esc + "[0m") 500 $first
    Observe-BootTiming "Starting systemd-networkd-wait-online.service" 900 $first
    Observe-BootTiming ("Failed to start Wait for Network to be Configured." + "`nCloud-init v. 24 running 'init' at time") 120500 $first
    if ($first.Count -ne 3 -or $first["network_wait_start"] -ne 500 -or $first["network_wait_failed"] -ne 120500 -or $first["cloud_init_network_running"] -ne 120500) {
        throw "Boot timing self-test failed"
    }
    Write-Output "[PASS] Boot timing allowlist and first observation self-test"
    exit 0
}
if (-not $HostedExperiment -or -not $Media -or $env:GITHUB_ACTIONS -ne "true" -or
    $env:LANLINK_RUNNER_ENVIRONMENT -ne "github-hosted" -or
    $env:RUNNER_OS -ne "Windows" -or -not $env:RUNNER_TEMP -or
    $env:GITHUB_RUN_ID -notmatch '^[0-9]+$' -or $env:GITHUB_RUN_ATTEMPT -notmatch '^[0-9]+$') {
    throw "Refusing guest boot outside explicitly authorized hosted Windows CI"
}
function Require([bool]$Condition, [string]$Reason) {
    if (-not $Condition) {
        throw $Reason
    }
}
function Assert-PrivateLink([string]$Guest, [string]$SwitchName) {
    $switch = @(Get-VMSwitch | Where-Object { $_.Name -eq $SwitchName })
    Require ($switch.Count -eq 1 -and $switch[0].SwitchType -eq "Private") "Private switch required"
    Require (@(Get-VMNetworkAdapter -ManagementOS | Where-Object { $_.SwitchName -eq $SwitchName }).Count -eq 0) "Host vNIC refused"
    $attached = @(Get-VM | Get-VMNetworkAdapter | Where-Object { $_.SwitchName -eq $SwitchName })
    Require ($attached.Count -eq 1 -and $attached[0].VMName -eq $Guest) "Unexpected private switch attachment"
    $nic = @(Get-VMNetworkAdapter -VMName $Guest)
    Require ($nic.Count -eq 1 -and $nic[0].SwitchName -eq $SwitchName -and $nic[0].MacAddress -eq "020000000201") "Unexpected private guest NIC"
}
$timer = [Diagnostics.Stopwatch]::StartNew()
$name = "lanlink-boot-" + [Guid]::NewGuid().ToString("N")
$root = Join-Path $env:RUNNER_TEMP $name
$switchName = $name + "-private"
$ownSwitch = $false
$diskName = "guest.vhdx"
$seedName = "seed.iso"
if ($PrivateNic) {
    $diskName = "private-guest.vhdx"
    $seedName = "private-seed.iso"
}
$owned = $false
$pipe = $null
$booted = $false
$rc = 1
$clean = $true
$stage = "preflight"
Write-Output ("[START] " + [DateTime]::UtcNow.ToString("o"))
try {
    Import-Module Hyper-V -ErrorAction Stop
    Require ((Get-Service vmms).Status -eq "Running") "Hyper-V unavailable"
    $os = Get-CimInstance Win32_OperatingSystem
    $disk = Get-PSDrive -Name ([IO.Path]::GetPathRoot($env:RUNNER_TEMP).Substring(0,1))
    Write-Output ("host_free_memory_mib=" + [math]::Floor($os.FreePhysicalMemory / 1024))
    Write-Output ("host_free_disk_mib=" + [math]::Floor($disk.Free / 1MB))
    Require ($os.FreePhysicalMemory -ge 2 * 1024 * 1024) "Insufficient free host memory"
    Require ($disk.Free -ge 3GB) "Insufficient free host disk"
    Require (-not (Test-Path -LiteralPath $root)) "Unexpected directory collision"
    Require (@(Get-VM | Where-Object Name -eq $name).Count -eq 0) "Unexpected guest collision"
    Require (@(Get-VMSwitch | Where-Object { $_.Name -eq $switchName }).Count -eq 0) "Unexpected switch collision"
    $stage = "media_verification"
    $mediaPath = (Resolve-Path -LiteralPath $Media).Path
    $items = @(Get-ChildItem -LiteralPath $mediaPath -Force)
    Require ($items.Count -eq 3 -and @($items | Where-Object { $_.PSIsContainer -or $_.Name -notin @($diskName,$seedName,"SHA256SUMS") }).Count -eq 0) "Unexpected media entries"
    $lines = @(Get-Content -LiteralPath (Join-Path $mediaPath "SHA256SUMS"))
    Require ($lines.Count -eq 2) "Invalid media manifest"
    foreach ($file in @($diskName,$seedName)) {
        $matching = @($lines | Where-Object { $_ -match ("^[a-f0-9]{64}  " + [regex]::Escape($file) + "$") })
        Require ($matching.Count -eq 1) "Missing or duplicate checksum"
        $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $mediaPath $file)).Hash
        Require ($actual -eq $matching[0].Substring(0,64)) "Media digest mismatch"
    }
    $vhd = Join-Path $mediaPath $diskName
    $iso = Join-Path $mediaPath $seedName
    $info = Get-VHD -Path $vhd
    Require ($info.VhdType -eq "Dynamic" -and $info.Size -le 16GB -and $info.FileSize -lt 2GB) "Invalid VHD bound"
    Write-Output "[PASS] media digests and VHD limits"
    $stage = "guest_creation"
    New-Item -ItemType Directory -Path $root | Out-Null
    $owned = $true
    New-VM -Name $name -Path $root -Generation 2 -MemoryStartupBytes 1GB -VHDPath $vhd | Out-Null
    Set-VM -Name $name -ProcessorCount 1 -AutomaticStartAction Nothing -AutomaticStopAction TurnOff
    Set-VMMemory -VMName $name -DynamicMemoryEnabled $false
    Get-VMNetworkAdapter -VMName $name | Remove-VMNetworkAdapter
    Require (@(Get-VMNetworkAdapter -VMName $name).Count -eq 0) "Guest network adapter refused"
    if ($PrivateNic) {
        $stage = "private_switch_creation"
        $ownSwitch = $true
        New-VMSwitch -Name $switchName -SwitchType Private | Out-Null
        Require (@(Get-VMSwitch | Where-Object { $_.Name -eq $switchName -and $_.SwitchType -eq "Private" }).Count -eq 1) "Private switch required"
        Require (@(Get-VMNetworkAdapter -ManagementOS | Where-Object { $_.SwitchName -eq $switchName }).Count -eq 0) "Host vNIC refused"
        Add-VMNetworkAdapter -VMName $name -Name "private-fixture" -SwitchName $switchName -StaticMacAddress "020000000201"
        Assert-PrivateLink $name $switchName
        Write-Output "[PASS] one exclusive Private switch, one guest NIC, no host vNIC"
    }
    Add-VMDvdDrive -VMName $name -Path $iso
    Set-VMFirmware -VMName $name -EnableSecureBoot Off -FirstBootDevice (Get-VMHardDiskDrive -VMName $name)
    Set-VMComPort -VMName $name -Number 1 -Path ("\\.\pipe\" + $name)
    if (-not $PrivateNic) {
        Write-Output "[PASS] isolated Gen2 guest created without any NIC"
    }
    $stage = "guest_start"
    Start-VM -Name $name
    $stage = "serial_read"
    $bootTimer = [Diagnostics.Stopwatch]::StartNew()
    $first = @{}
    $deadline = [DateTime]::UtcNow.AddSeconds(180)
    $expected = "LANLINK_GUEST_BOOT nonce=" + $env:GITHUB_RUN_ID + "-" + $env:GITHUB_RUN_ATTEMPT + " os=ubuntu-24.04 kernel=Linux nic=loopback-only"
    if ($PrivateNic) {
        $expected = "LANLINK_PRIVATE_NIC nonce=" + $env:GITHUB_RUN_ID + "-" + $env:GITHUB_RUN_ATTEMPT + " os=ubuntu-24.04 nic=one-static no-default-route wait-online=success"
    }
    $buffer = New-Object byte[] 4096
    $tail = ""
    $total = 0
    $connectAttempts = 0
    $disconnects = 0
    $signals = [ordered]@{
        kernel = "Linux version"
        panic = "Kernel panic"
        root_wait = "Waiting for root device"
        initramfs = "(initramfs)"
        systemd = "systemd[1]"
        cloud_init = "cloud-init"
        nocloud = "DataSourceNoCloud"
        panic_vfs = "VFS: Unable to mount root fs"
        panic_init = "Attempted to kill init"
        no_init = "No working init found"
        oom = "Out of memory"
        root_unknown_block = "unknown-block("
        storage = "hv_storvsc"
        vmbus = "hv_vmbus"
        systemd_failed = "Failed to start"
        systemd_dependency = "Dependency failed"
        emergency = "emergency mode"
        systemd_wait = "A start job is running"
        cloud_local = "cloud-init-local.service"
        cloud_failed = "Failed to start cloud-init"
        cloud_disabled = "cloud-init is disabled"
        private_check_failed = "LANLINK_PRIVATE_NIC_CHECK_FAILED"
    }
    $observed = @{}
    foreach ($key in $signals.Keys) {
        $observed[$key] = $false
    }
    $readEnd = "budget"
    while ([DateTime]::UtcNow -lt $deadline -and $total -lt 4194304) {
        if (-not $pipe) {
            if ($connectAttempts -ge 12) {
                $readEnd = "connect_limit"
                break
            }
            $connectAttempts++
            $tail = ""
            $pipe = New-Object System.IO.Pipes.NamedPipeClientStream(".", $name, [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::Asynchronous)
            $remaining = [Math]::Max(1, [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds)
            try {
                $pipe.Connect([Math]::Min(10000, $remaining))
                if ($connectAttempts -eq 1) {
                    Write-Output "[PASS] COM1 pipe connected"
                }
            } catch {
                $pipe.Dispose()
                $pipe = $null
                Start-Sleep -Milliseconds 500
                continue
            }
        }
        try {
            $read = $pipe.ReadAsync($buffer, 0, $buffer.Length)
            $remaining = [Math]::Max(1, [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds)
            if (-not $read.Wait($remaining)) {
                $readEnd = "timeout"
                break
            }
            $count = $read.Result
        } catch {
            # Only known pipe I/O disconnection is retryable; unexpected errors fail.
            if ($_.Exception.GetBaseException() -isnot [System.IO.IOException]) {
                throw
            }
            $count = 0
        }
        if ($count -eq 0) {
            $disconnects++
            $pipe.Dispose()
            $pipe = $null
            Start-Sleep -Milliseconds 500
            continue
        }
        $total += $count
        $tail += [Text.Encoding]::ASCII.GetString($buffer, 0, $count)
        foreach ($key in $signals.Keys) {
            $observed[$key] = $observed[$key] -or $tail.Contains($signals[$key])
        }
        Observe-BootTiming $tail $bootTimer.ElapsedMilliseconds $first
        if ($tail -match ("(?:^|[\r\n])" + [regex]::Escape($expected) + "[\r\n]")) {
            $first["runtime_marker"] = $bootTimer.ElapsedMilliseconds
            $booted = $true
            $readEnd = "marker"
            break
        }
        if ($tail.Length -gt 8192) {
            $tail = $tail.Substring($tail.Length - 4096)
        }
    }
    Write-BootTiming $first
    $state = (Get-VM -Name $name).State
    $heartbeat = (Get-VM -Name $name).Heartbeat
    $summary = @($signals.Keys | ForEach-Object { $_ + "_text=" + $observed[$_].ToString().ToLowerInvariant() }) -join " "
    Write-Output ("serial_bytes=" + $total + " serial_end=" + $readEnd + " connect_attempts=" + $connectAttempts + " disconnects=" + $disconnects + " vm_state=" + $state + " heartbeat=" + $heartbeat + " " + $summary)
    Require $booted "Guest OS runtime marker not observed"
    if ($PrivateNic) {
        Assert-PrivateLink $name $switchName
        Write-Output "[PASS] Ubuntu 24.04 private static NIC, no default route, actual wait-online success via COM1"
    } else {
        Require (@(Get-VMNetworkAdapter -VMName $name).Count -eq 0) "Unexpected network adapter after boot"
        Write-Output "[PASS] Ubuntu 24.04 guest runtime marker via COM1; no guest NIC"
    }
    $rc = 0
} catch {
    Write-Output ("[FAIL] stage=" + $stage + " category=" + $_.CategoryInfo.Category + " error_type=" + $_.Exception.GetType().Name + " hresult=" + $_.Exception.HResult)
} finally {
    if ($pipe) {
        $pipe.Dispose()
    }
    if ($owned) {
        try {
            foreach ($vm in @(Get-VM | Where-Object Name -eq $name)) {
                if ($vm.State -ne "Off") {
                    Stop-VM -VM $vm -TurnOff -Force
                }
                Remove-VM -VM $vm -Force
            }
            Require (@(Get-VM | Where-Object Name -eq $name).Count -eq 0) "VM remains"
            Remove-Item -LiteralPath $root -Recurse -Force
            Require (-not (Test-Path -LiteralPath $root)) "Temporary guest directory remains"
            # Media is disposable and is exclusively downloaded for this job.
            Remove-Item -LiteralPath $vhd, $iso -Force
            Write-Output "[PASS] guest and temporary boot media removed"
        } catch {
            $clean = $false
            Write-Output "[FAIL] cleanup"
        }
    }
    if ($ownSwitch) {
        try {
            $switches = @(Get-VMSwitch | Where-Object { $_.Name -eq $switchName })
            foreach ($switch in $switches) {
                Require ($switch.SwitchType -eq "Private") "Refusing non-private switch cleanup"
                Require (@(Get-VM | Get-VMNetworkAdapter | Where-Object { $_.SwitchName -eq $switchName }).Count -eq 0) "Switch still attached"
                Require (@(Get-VMNetworkAdapter -ManagementOS | Where-Object { $_.SwitchName -eq $switchName }).Count -eq 0) "Management adapter refused"
                Remove-VMSwitch -VMSwitch $switch -Force
            }
            Require (@(Get-VMSwitch | Where-Object { $_.Name -eq $switchName }).Count -eq 0) "Switch remains"
            Write-Output "[PASS] exclusive private switch removed"
        } catch {
            $clean = $false
            Write-Output "[FAIL] private switch cleanup"
        }
    }
    if (-not $clean) {
        $rc = 1
    }
    Write-Output ("ubuntu_guest_os_booted=" + $booted.ToString().ToLowerInvariant())
    Write-Output ("private_nic_proven=" + ($PrivateNic -and $booted -and $rc -eq 0).ToString().ToLowerInvariant())
    Write-Output "windows_guest_os_booted=false"
    Write-Output "lan_test_executed=false"
    $timer.Stop()
    Write-Output ("[END] " + [DateTime]::UtcNow.ToString("o") + " elapsed=" + $timer.Elapsed.TotalSeconds.ToString("F3", [Globalization.CultureInfo]::InvariantCulture) + "s exit=" + $rc)
}
exit $rc
