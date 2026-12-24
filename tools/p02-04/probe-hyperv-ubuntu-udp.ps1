# Synchronized UDP experiment on three disposable Ubuntu guests and two exclusively owned Private switches.
[CmdletBinding()]
param([switch]$HostedExperiment, [switch]$SelfTest, [string]$Media)
$ErrorActionPreference = "Stop"
function Require([bool]$Condition, [string]$Reason) {
    if (-not $Condition) { throw $Reason }
}
function Assert-Layout($Expected, $Observed, $Management, $Types) {
    Require ($Types.Count -eq 2 -and @($Types.Values | Where-Object { $_ -ne "Private" }).Count -eq 0) "Wrong switch type"
    Require ($Management.Count -eq 0) "Host vNIC refused"
    Require ($Observed.Count -eq $Expected.Count) "Unexpected attachment count"
    foreach ($spec in $Expected) {
        $match = @($Observed | Where-Object {
            $_.VMName -eq $spec.Name -and $_.SwitchName -eq $spec.Switch -and $_.MacAddress -eq $spec.Mac
        })
        Require ($match.Count -eq 1) "Wrong guest, switch or MAC"
    }
}
function Assert-Result([string]$Role, [string]$Detail) {
    $wanted = " tx=10 a=10 b=10 c=0 rejected=0 duplicates=0"
    if ($Role -eq "c") { $wanted = " tx=10 a=0 b=0 c=10 rejected=0 duplicates=0" }
    Require ($Role -in @("a","b","c") -and $Detail -ceq $wanted) ("UDP inventory mismatch role=" + $Role)
}
if ($SelfTest) {
    $expected = @(
        @{ Name="a"; Switch="x"; Mac="01" },
        @{ Name="b"; Switch="x"; Mac="02" },
        @{ Name="c"; Switch="y"; Mac="03" }
    )
    $observed = @($expected | ForEach-Object { [pscustomobject]@{ VMName=$_.Name; SwitchName=$_.Switch; MacAddress=$_.Mac } })
    Assert-Layout $expected $observed @() @{x="Private"; y="Private"}
    $rejected = 0
    foreach ($case in 1..4) {
        try {
            switch ($case) {
                1 { Assert-Layout $expected @($observed[0],$observed[1]) @() @{x="Private";y="Private"} }
                2 { Assert-Layout $expected $observed @("host") @{x="Private";y="Private"} }
                3 { Assert-Layout $expected $observed @() @{x="Internal";y="Private"} }
                4 { Assert-Layout $expected @($observed[0],$observed[1],$observed[1]) @() @{x="Private";y="Private"} }
            }
        } catch { $rejected++ }
    }
    Require ($rejected -eq 4) "Layout negative cases not rejected"
    Assert-Result "a" " tx=10 a=10 b=10 c=0 rejected=0 duplicates=0"
    Assert-Result "b" " tx=10 a=10 b=10 c=0 rejected=0 duplicates=0"
    Assert-Result "c" " tx=10 a=0 b=0 c=10 rejected=0 duplicates=0"
    $badResults = 0
    foreach ($detail in @(" tx=10 a=10 b=9 c=0 rejected=0 duplicates=0",
                          " tx=10 a=10 b=10 c=1 rejected=0 duplicates=0",
                          " tx=9 a=10 b=10 c=0 rejected=0 duplicates=0",
                          " tx=10 a=10 b=10 c=0 rejected=1 duplicates=0",
                          " tx=10 a=10 b=10 c=0 rejected=0 duplicates=1")) {
        try { Assert-Result "a" $detail } catch { $badResults++ }
    }
    Require ($badResults -eq 5) "UDP result negative cases not rejected"
    Write-Output "[PASS] topology and UDP result guard self-tests"
    exit 0
}
Require ($HostedExperiment -and $Media -and $env:GITHUB_ACTIONS -eq "true" -and
    $env:LANLINK_RUNNER_ENVIRONMENT -eq "github-hosted" -and $env:RUNNER_OS -eq "Windows" -and
    $env:RUNNER_TEMP -and $env:GITHUB_RUN_ID -match '^[0-9]+$' -and
    $env:GITHUB_RUN_ATTEMPT -match '^[0-9]+$') "Refusing non-hosted experiment"
$timer = [Diagnostics.Stopwatch]::StartNew()
$prefix = "lanlink-udp-" + [Guid]::NewGuid().ToString("N")
$root = Join-Path $env:RUNNER_TEMP $prefix
$switchNames = @("$prefix-x", "$prefix-y")
$guests = @(
    @{ Role="a"; Name="$prefix-a"; Switch=$switchNames[0]; Mac="020000000301" },
    @{ Role="b"; Name="$prefix-b"; Switch=$switchNames[0]; Mac="020000000302" },
    @{ Role="c"; Name="$prefix-c"; Switch=$switchNames[1]; Mac="020000000303" }
)
$ownedGuests = @()
$ownedSwitches = @()
$ownedRoot = $false
$rc = 1
$clean = $true
$stage = "preflight"
function Assert-ActualLayout {
    $types = @{}
    foreach ($name in $switchNames) {
        $found = @(Get-VMSwitch | Where-Object Name -eq $name)
        Require ($found.Count -eq 1) "Missing private switch"
        $types[$name] = [string]$found[0].SwitchType
    }
    $all = @(Get-VM | Get-VMNetworkAdapter)
    $attached = @($all | Where-Object { $_.SwitchName -in $switchNames })
    $hostNics = @(Get-VMNetworkAdapter -ManagementOS | Where-Object { $_.SwitchName -in $switchNames })
    Assert-Layout $guests $attached $hostNics $types
    foreach ($g in $guests) {
        Require (@(Get-VMNetworkAdapter -VMName $g.Name).Count -eq 1) "Extra guest NIC"
    }
}
function Send-UdpControl([string]$Command) {
    foreach ($g in $guests) {
        Require ($g.Control.IsConnected) ("Control disconnected role=" + $g.Role)
        $bytes = [Text.Encoding]::ASCII.GetBytes("LLUDP1 " + $nonce + " " + $g.Role + " " + $Command + [char]10)
        $write = $g.Control.WriteAsync($bytes, 0, $bytes.Length)
        Require ($write.Wait(5000)) ("Control write timeout role=" + $g.Role)
        Write-Output ("[PASS] control=" + $Command + " role=" + $g.Role)
    }
}
function Wait-UdpPhase([string]$Phase, [int]$Budget) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    foreach ($g in $guests) { $g.Proven = $false }
    while (@($guests | Where-Object { -not $_.Proven }).Count -gt 0) {
        Require ($clock.Elapsed.TotalSeconds -lt $Budget) ("Phase deadline " + $Phase)
        foreach ($g in $guests) {
            if ($g.Proven) { continue }
            if ($Phase -eq "READY") {
                Require ($g.Clock.Elapsed.TotalSeconds -lt 180) ("Boot deadline role=" + $g.Role)
            }
            Require ($g.Total -lt 4194304) "Serial byte budget exceeded"
            if (-not $g.Read.IsCompleted) { continue }
            $count = $g.Read.GetAwaiter().GetResult()
            Require ($count -gt 0) ("Serial disconnected role=" + $g.Role)
            $g.Total += $count
            Require ($g.Total -le 4194304) "Serial byte budget exceeded"
            $g.Tail += [Text.Encoding]::ASCII.GetString($g.Buffer, 0, $count)
            Require (-not $g.Tail.Contains("LANLINK_PRIVATE_NIC_CHECK_FAILED") -and -not $g.Tail.Contains("LANLINK_UDP_FAILED")) ("Guest check failed role=" + $g.Role)
            $boot = "LANLINK_PRIVATE_TOPOLOGY role=" + $g.Role + " nonce=" + $nonce + " os=ubuntu-24.04 nic=one-static no-default-route wait-online=success"
            if ($g.Tail -cmatch ("(?:^|[\r\n])" + [regex]::Escape($boot) + "[\r\n]")) { $g.BootSeen = $true }
            $prefix = "LANLINK_UDP_" + $Phase + " role=" + $g.Role + " nonce=" + $nonce
            $suffix = ""
            if ($Phase -eq "SENT") { $suffix = " tx=10" }
            if ($Phase -eq "RESULT") { $suffix = "(?<detail> tx=[0-9]{1,3} a=[0-9]{1,3} b=[0-9]{1,3} c=[0-9]{1,3} rejected=[0-9]{1,3} duplicates=[0-9]{1,3})" }
            $match = [regex]::Match($g.Tail, "(?:^|[\r\n])" + [regex]::Escape($prefix) + $suffix + "[\r\n]")
            if ($match.Success) {
                Require $g.BootSeen ("Missing topology marker role=" + $g.Role)
                if ($Phase -eq "RESULT") {
                    $detail = $match.Groups["detail"].Value
                    Write-Output ("udp_inventory role=" + $g.Role + $detail)
                    Assert-Result $g.Role $detail
                }
                $g.Proven = $true
                Write-Output ("[PASS] phase=" + $Phase + " role=" + $g.Role + " host_elapsed_ms=" + $g.Clock.ElapsedMilliseconds)
                $g.Tail = $g.Tail.Substring($match.Index + $match.Length)
            }
            if ($g.Tail.Length -gt 8192) { $g.Tail = $g.Tail.Substring($g.Tail.Length - 4096) }
            $g.Read = $g.Pipe.ReadAsync($g.Buffer, 0, $g.Buffer.Length)
        }
        Start-Sleep -Milliseconds 50
    }
}
Write-Output ("[START] " + [DateTime]::UtcNow.ToString("o"))
try {
    Import-Module Hyper-V -ErrorAction Stop
    Require ((Get-Service vmms).Status -eq "Running") "Hyper-V unavailable"
    $os = Get-CimInstance Win32_OperatingSystem
    $drive = Get-PSDrive -Name ([IO.Path]::GetPathRoot($env:RUNNER_TEMP).Substring(0,1))
    Write-Output ("host_free_memory_mib=" + [math]::Floor($os.FreePhysicalMemory / 1024))
    Write-Output ("host_free_disk_mib=" + [math]::Floor($drive.Free / 1MB))
    Require ($os.FreePhysicalMemory -ge 4 * 1024 * 1024) "Insufficient free memory for three guests"
    Require ($drive.Free -ge 8GB) "Insufficient free disk"
    Require (-not (Test-Path -LiteralPath $root)) "Directory collision"
    Require (@(Get-VM | Where-Object { $_.Name -in @($guests | ForEach-Object { $_.Name }) }).Count -eq 0) "Guest collision"
    Require (@(Get-VMSwitch | Where-Object { $_.Name -in $switchNames }).Count -eq 0) "Switch collision"
    $stage = "media"
    $mediaPath = (Resolve-Path -LiteralPath $Media).Path
    $files = @("udp-source.vhdx","udp-a.iso","udp-b.iso","udp-c.iso")
    $items = @(Get-ChildItem -LiteralPath $mediaPath -Force)
    Require ($items.Count -eq 5 -and @($items | Where-Object { $_.PSIsContainer -or $_.Name -notin ($files + "SHA256SUMS") }).Count -eq 0) "Unexpected media entries"
    $lines = @(Get-Content -LiteralPath (Join-Path $mediaPath "SHA256SUMS"))
    Require ($lines.Count -eq 4) "Invalid manifest"
    $hashes = @{}
    foreach ($file in $files) {
        $matching = @($lines | Where-Object { $_ -match ("^[a-f0-9]{64}  " + [regex]::Escape($file) + "$") })
        Require ($matching.Count -eq 1) "Invalid checksum entry"
        $hashes[$file] = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $mediaPath $file)).Hash
        Require ($hashes[$file] -eq $matching[0].Substring(0,64)) "Media hash mismatch"
    }
    $source = Join-Path $mediaPath "udp-source.vhdx"
    $info = Get-VHD -Path $source
    Require ($info.VhdType -eq "Dynamic" -and $info.Size -gt 0 -and $info.Size -le 16GB -and $info.FileSize -lt 2GB) "Invalid disk bound"
    New-Item -ItemType Directory -Path $root | Out-Null
    $ownedRoot = $true
    $stage = "create_switches"
    foreach ($name in $switchNames) {
        New-VMSwitch -Name $name -SwitchType Private | Out-Null
        $ownedSwitches += $name
        Require (@(Get-VMSwitch | Where-Object { $_.Name -eq $name -and $_.SwitchType -eq "Private" }).Count -eq 1) "Private switch required"
        Require (@(Get-VMNetworkAdapter -ManagementOS | Where-Object SwitchName -eq $name).Count -eq 0) "Host vNIC refused"
    }
    $stage = "create_guests"
    foreach ($g in $guests) {
        $vhd = Join-Path $root ($g.Role + ".vhdx")
        Copy-Item -LiteralPath $source -Destination $vhd
        Require ((Get-FileHash -Algorithm SHA256 -LiteralPath $vhd).Hash -eq $hashes["udp-source.vhdx"]) "Guest copy hash mismatch"
        $ownedGuests += $g.Name
        New-VM -Name $g.Name -Path $root -Generation 2 -MemoryStartupBytes 1GB -VHDPath $vhd | Out-Null
        Set-VM -Name $g.Name -ProcessorCount 1 -AutomaticStartAction Nothing -AutomaticStopAction TurnOff
        Set-VMMemory -VMName $g.Name -DynamicMemoryEnabled $false
        Get-VMNetworkAdapter -VMName $g.Name | Remove-VMNetworkAdapter
        Require (@(Get-VMNetworkAdapter -VMName $g.Name).Count -eq 0) "Default NIC remains"
        Add-VMNetworkAdapter -VMName $g.Name -Name "private-fixture" -SwitchName $g.Switch -StaticMacAddress $g.Mac
        Add-VMDvdDrive -VMName $g.Name -Path (Join-Path $mediaPath ("udp-" + $g.Role + ".iso"))
        Set-VMFirmware -VMName $g.Name -EnableSecureBoot Off -FirstBootDevice (Get-VMHardDiskDrive -VMName $g.Name)
        Set-VMComPort -VMName $g.Name -Number 1 -Path ("\\.\pipe\" + $g.Name)
        Set-VMComPort -VMName $g.Name -Number 2 -Path ("\\.\pipe\" + $g.Name + "-control")
    }
    Assert-ActualLayout
    Write-Output "[PASS] two exclusive Private switches, attachments A/B and C, one NIC each, no host vNIC"
    $stage = "start_guests"
    foreach ($g in $guests) {
        Start-VM -Name $g.Name
        $g.Clock = [Diagnostics.Stopwatch]::StartNew()
        $g.Pipe = New-Object System.IO.Pipes.NamedPipeClientStream(".", $g.Name, [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::Asynchronous)
        $g.Pipe.Connect(10000)
        $g.Control = New-Object System.IO.Pipes.NamedPipeClientStream(".", ($g.Name + "-control"), [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::Asynchronous)
        $g.Control.Connect(10000)
        $g.Buffer = New-Object byte[] 4096
        $g.Read = $g.Pipe.ReadAsync($g.Buffer, 0, $g.Buffer.Length)
        $g.Tail = ""
        $g.Total = 0
        $g.BootSeen = $false
    }
    $nonce = $env:GITHUB_RUN_ID + "-" + $env:GITHUB_RUN_ATTEMPT
    $stage = "await_ready"
    Wait-UdpPhase "READY" 180
    $stage = "validate_before_go"
    Assert-ActualLayout
    Write-Output "[PASS] all three receivers ready before GO"
    $stage = "send_go"
    Send-UdpControl "GO"
    $stage = "await_sent"
    Wait-UdpPhase "SENT" 15
    $stage = "quiet_window"
    # Guests keep listening while the host waits after all SENT markers.
    Start-Sleep -Seconds 2
    Assert-ActualLayout
    $stage = "send_stop"
    Send-UdpControl "STOP"
    $stage = "await_result"
    Wait-UdpPhase "RESULT" 10
    Write-Output "[PASS] A/B reciprocal UDP broadcasts; C cross-switch zero in both directions; all self receives complete"
    $stage = "final_layout"
    Assert-ActualLayout
    foreach ($g in $guests) {
        Require ((Get-VM -Name $g.Name).State -eq "Running") "Guest no longer running"
    }
    Require ((Get-FileHash -Algorithm SHA256 -LiteralPath $source).Hash -eq $hashes["udp-source.vhdx"]) "Source changed"
    Write-Output "[PASS] all three guests running concurrently, exact topology retained and source unchanged"
    $rc = 0
} catch {
    Write-Output ("[FAIL] stage=" + $stage + " category=" + $_.CategoryInfo.Category + " error_type=" + $_.Exception.GetType().Name)
} finally {
    foreach ($g in $guests) {
        if ($g.Pipe) { $g.Pipe.Dispose() }
        if ($g.Control) { $g.Control.Dispose() }
    }
    foreach ($name in $ownedGuests) {
        try {
            foreach ($vm in @(Get-VM | Where-Object Name -eq $name)) {
                if ($vm.State -ne "Off") { Stop-VM -VM $vm -TurnOff -Force }
                Remove-VM -VM $vm -Force
            }
            Require (@(Get-VM | Where-Object Name -eq $name).Count -eq 0) "Guest remains"
        } catch { $clean = $false; Write-Output "[FAIL] guest cleanup" }
    }
    foreach ($name in $ownedSwitches) {
        try {
            foreach ($switch in @(Get-VMSwitch | Where-Object Name -eq $name)) {
                Require ($switch.SwitchType -eq "Private") "Refusing non-private switch cleanup"
                Require (@(Get-VM | Get-VMNetworkAdapter | Where-Object SwitchName -eq $name).Count -eq 0) "Switch attached"
                Require (@(Get-VMNetworkAdapter -ManagementOS | Where-Object SwitchName -eq $name).Count -eq 0) "Host adapter attached"
                Remove-VMSwitch -VMSwitch $switch -Force
            }
            Require (@(Get-VMSwitch | Where-Object Name -eq $name).Count -eq 0) "Switch remains"
        } catch { $clean = $false; Write-Output "[FAIL] switch cleanup" }
    }
    if ($ownedRoot -and $clean) {
        try {
            Remove-Item -LiteralPath $root -Recurse -Force
            Require (-not (Test-Path -LiteralPath $root)) "Guest directory remains"
        } catch { $clean = $false; Write-Output "[FAIL] media cleanup" }
    }
    if (-not $clean) { $rc = 1 } else { Write-Output "[PASS] owned guests, switches and temporary copies removed" }
    Write-Output ("private_topology_proven=" + ($rc -eq 0).ToString().ToLowerInvariant())
    Write-Output ("udp_isolation_proven=" + ($rc -eq 0).ToString().ToLowerInvariant())
    Write-Output "windows_guest_os_booted=false"
    $timer.Stop()
    Write-Output ("[END] " + [DateTime]::UtcNow.ToString("o") + " elapsed=" + $timer.Elapsed.TotalSeconds.ToString("F3", [Globalization.CultureInfo]::InvariantCulture) + "s exit=" + $rc)
}
exit $rc
