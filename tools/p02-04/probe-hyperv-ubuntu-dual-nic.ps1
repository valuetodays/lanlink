# Three disposable Ubuntu guests, four attachments on two exclusively owned Private switches; no traffic probe.
[CmdletBinding()]
param([switch]$HostedExperiment, [switch]$SelfTest, [string]$Media)
$ErrorActionPreference = "Stop"
function Require([bool]$Condition, [string]$Reason) {
    if (-not $Condition) { throw $Reason }
}
function Get-GuestFailure([string]$Tail, [string]$Role, [string]$Nonce) {
    $prefix = "LANLINK_DUAL_TOPOLOGY_CHECK_FAILED role=" + $Role + " nonce=" + $Nonce + " reason="
    $allowed = "interfaces|links|address_interfaces|link|addresses|default_route|route_interface|connected_routes|forwarding|wait_online|os|runtime_error"
    $result = [regex]::Match($Tail, "(?:^|[\r\n])" + [regex]::Escape($prefix) + "(" + $allowed + ")[\r\n]")
    if ($result.Success) { return $result.Groups[1].Value }
    return $null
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
if ($SelfTest) {
    $expected = @(
        @{ Name="a"; Switch="x"; Mac="01" },
        @{ Name="a"; Switch="y"; Mac="02" },
        @{ Name="b"; Switch="x"; Mac="03" },
        @{ Name="c"; Switch="y"; Mac="04" }
    )
    $observed = @($expected | ForEach-Object { [pscustomobject]@{ VMName=$_.Name; SwitchName=$_.Switch; MacAddress=$_.Mac } })
    Assert-Layout $expected $observed @() @{x="Private"; y="Private"}
    $rejected = 0
    foreach ($case in 1..5) {
        try {
            switch ($case) {
                1 { Assert-Layout $expected @($observed[0],$observed[1]) @() @{x="Private";y="Private"} }
                2 { Assert-Layout $expected $observed @("host") @{x="Private";y="Private"} }
                3 { Assert-Layout $expected $observed @() @{x="Internal";y="Private"} }
                4 { Assert-Layout $expected @($observed[0],$observed[1],$observed[1],$observed[3]) @() @{x="Private";y="Private"} }
                5 { Assert-Layout $expected @($observed[0],$observed[1],$observed[2],@{VMName="c";SwitchName="x";MacAddress="04"}) @() @{x="Private";y="Private"} }
            }
        } catch { $rejected++ }
    }
    Require ($rejected -eq 5) "Layout negative cases not rejected"
    $failure = "LANLINK_DUAL_TOPOLOGY_CHECK_FAILED role=a nonce=123-1 reason=connected_routes"
    Require ((Get-GuestFailure ("`n" + $failure + "`n") "a" "123-1") -eq "connected_routes") "Failure marker not parsed"
    Require (-not (Get-GuestFailure ($failure + "`n") "b" "123-1")) "Wrong role accepted"
    Require (-not (Get-GuestFailure ($failure + "`n") "a" "123-2")) "Wrong nonce accepted"
    Require (-not (Get-GuestFailure ($failure + "-raw" + "`n") "a" "123-1")) "Unapproved failure reason accepted"
    Write-Output "[PASS] topology and diagnostic guard self-test"
    exit 0
}
Require ($HostedExperiment -and $Media -and $env:GITHUB_ACTIONS -eq "true" -and
    $env:LANLINK_RUNNER_ENVIRONMENT -eq "github-hosted" -and $env:RUNNER_OS -eq "Windows" -and
    $env:RUNNER_TEMP -and $env:GITHUB_RUN_ID -match '^[0-9]+$' -and
    $env:GITHUB_RUN_ATTEMPT -match '^[0-9]+$') "Refusing non-hosted experiment"
$timer = [Diagnostics.Stopwatch]::StartNew()
$prefix = "lanlink-dual-" + [Guid]::NewGuid().ToString("N")
$root = Join-Path $env:RUNNER_TEMP $prefix
$switchNames = @("$prefix-x", "$prefix-y")
$guests = @(
    @{ Role="a"; Name="$prefix-a"; NicMarker="two-static" },
    @{ Role="b"; Name="$prefix-b"; NicMarker="one-static" },
    @{ Role="c"; Name="$prefix-c"; NicMarker="one-static" }
)
$links = @(
    @{ Name="$prefix-a"; Switch=$switchNames[0]; Mac="020000000401"; Adapter="private-fixture-x" },
    @{ Name="$prefix-a"; Switch=$switchNames[1]; Mac="020000000402"; Adapter="private-fixture-y" },
    @{ Name="$prefix-b"; Switch=$switchNames[0]; Mac="020000000403"; Adapter="private-fixture-x" },
    @{ Name="$prefix-c"; Switch=$switchNames[1]; Mac="020000000404"; Adapter="private-fixture-y" }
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
    Assert-Layout $links $attached $hostNics $types
    foreach ($g in $guests) {
        Require (@(Get-VMNetworkAdapter -VMName $g.Name).Count -eq @($links | Where-Object { $_.Name -eq $g.Name }).Count) "Wrong guest NIC count"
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
    $files = @("dual-source.vhdx","dual-a.iso","dual-b.iso","dual-c.iso")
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
    $source = Join-Path $mediaPath "dual-source.vhdx"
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
        Require ((Get-FileHash -Algorithm SHA256 -LiteralPath $vhd).Hash -eq $hashes["dual-source.vhdx"]) "Guest copy hash mismatch"
        $ownedGuests += $g.Name
        New-VM -Name $g.Name -Path $root -Generation 2 -MemoryStartupBytes 1GB -VHDPath $vhd | Out-Null
        Set-VM -Name $g.Name -ProcessorCount 1 -AutomaticStartAction Nothing -AutomaticStopAction TurnOff
        Set-VMMemory -VMName $g.Name -DynamicMemoryEnabled $false
        Get-VMNetworkAdapter -VMName $g.Name | Remove-VMNetworkAdapter
        Require (@(Get-VMNetworkAdapter -VMName $g.Name).Count -eq 0) "Default NIC remains"
        foreach ($link in @($links | Where-Object { $_.Name -eq $g.Name })) {
            Add-VMNetworkAdapter -VMName $g.Name -Name $link.Adapter -SwitchName $link.Switch -StaticMacAddress $link.Mac
        }
        Add-VMDvdDrive -VMName $g.Name -Path (Join-Path $mediaPath ("dual-" + $g.Role + ".iso"))
        Set-VMFirmware -VMName $g.Name -EnableSecureBoot Off -FirstBootDevice (Get-VMHardDiskDrive -VMName $g.Name)
        Set-VMComPort -VMName $g.Name -Number 1 -Path ("\\.\pipe\" + $g.Name)
    }
    Assert-ActualLayout
    Write-Output "[PASS] two exclusive Private switches, four attachments: A on X/Y, B on X, C on Y, no host vNIC"
    $stage = "start_guests"
    foreach ($g in $guests) {
        Start-VM -Name $g.Name
        $g.Clock = [Diagnostics.Stopwatch]::StartNew()
        $g.Pipe = New-Object System.IO.Pipes.NamedPipeClientStream(".", $g.Name, [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::Asynchronous)
        $g.Pipe.Connect(10000)
        $g.Buffer = New-Object byte[] 4096
        $g.Read = $g.Pipe.ReadAsync($g.Buffer, 0, $g.Buffer.Length)
        $g.Tail = ""
        $g.Total = 0
        $g.Proven = $false
    }
    $stage = "read_markers"
    $nonce = $env:GITHUB_RUN_ID + "-" + $env:GITHUB_RUN_ATTEMPT
    while (@($guests | Where-Object { -not $_.Proven }).Count -gt 0) {
        foreach ($g in $guests) {
            if ($g.Proven) { continue }
            if ($g.Clock.Elapsed.TotalSeconds -ge 180 -or $g.Total -ge 4194304) {
                Write-Output ("[FAIL] serial_budget role=" + $g.Role)
                throw "Serial budget exceeded"
            }
            if (-not $g.Read.IsCompleted) { continue }
            $count = $g.Read.GetAwaiter().GetResult()
            if ($count -le 0) {
                Write-Output ("[FAIL] serial_disconnected role=" + $g.Role)
                throw "Serial disconnected"
            }
            $g.Total += $count
            Require ($g.Total -le 4194304) "Serial byte budget exceeded"
            $g.Tail += [Text.Encoding]::ASCII.GetString($g.Buffer, 0, $count)
            $failure = Get-GuestFailure $g.Tail $g.Role $nonce
            if ($failure) {
                Write-Output ("[FAIL] guest_check role=" + $g.Role + " reason=" + $failure + " elapsed_ms=" + $g.Clock.ElapsedMilliseconds + " serial_bytes=" + $g.Total)
                throw "Guest check failed"
            }
            $expected = "LANLINK_DUAL_TOPOLOGY role=" + $g.Role + " nonce=" + $env:GITHUB_RUN_ID + "-" + $env:GITHUB_RUN_ATTEMPT + " os=ubuntu-24.04 nics=" + $g.NicMarker + " no-default-route forwarding=off wait-online=success"
            if ($g.Tail -match ("(?:^|[\r\n])" + [regex]::Escape($expected) + "[\r\n]")) {
                $g.Proven = $true
                Write-Output ("[PASS] role=" + $g.Role + " runtime_marker host_elapsed_ms=" + $g.Clock.ElapsedMilliseconds + " serial_bytes=" + $g.Total)
                continue
            }
            if ($g.Tail.Length -gt 8192) { $g.Tail = $g.Tail.Substring($g.Tail.Length - 4096) }
            $g.Read = $g.Pipe.ReadAsync($g.Buffer, 0, $g.Buffer.Length)
        }
        Start-Sleep -Milliseconds 50
    }
    $stage = "final_layout"
    Assert-ActualLayout
    foreach ($g in $guests) {
        Require ((Get-VM -Name $g.Name).State -eq "Running") "Guest no longer running"
    }
    Require ((Get-FileHash -Algorithm SHA256 -LiteralPath $source).Hash -eq $hashes["dual-source.vhdx"]) "Source changed"
    Write-Output "[PASS] all three guests running concurrently, exact topology retained and source unchanged"
    $rc = 0
} catch {
    foreach ($g in $guests) {
        if ($g.Clock) {
            Write-Output ("[INFO] role=" + $g.Role + " elapsed_ms=" + $g.Clock.ElapsedMilliseconds + " serial_bytes=" + $g.Total + " proven=" + [bool]$g.Proven)
        }
    }
    Write-Output ("[FAIL] stage=" + $stage + " category=" + $_.CategoryInfo.Category + " error_type=" + $_.Exception.GetType().Name)
} finally {
    foreach ($g in $guests) {
        if ($g.Pipe) { $g.Pipe.Dispose() }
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
    Write-Output ("dual_nic_topology_proven=" + ($rc -eq 0).ToString().ToLowerInvariant())
    Write-Output "udp_test_executed=false"
    Write-Output "windows_guest_os_booted=false"
    $timer.Stop()
    Write-Output ("[END] " + [DateTime]::UtcNow.ToString("o") + " elapsed=" + $timer.Elapsed.TotalSeconds.ToString("F3", [Globalization.CultureInfo]::InvariantCulture) + "s exit=" + $rc)
}
exit $rc
