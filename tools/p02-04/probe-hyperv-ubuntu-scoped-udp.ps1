# Three-phase scoped UDP qualification on the verified four-attachment private topology.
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
function Get-Endpoints([string]$Role) {
    switch ($Role) {
        "a" { return @("ax", "ay") }
        "b" { return @("b") }
        "c" { return @("c") }
        default { throw "Unknown role" }
    }
}
function Assert-ScopeResult([string]$Role, [string]$Endpoint, [string]$Detail) {
    Require ($Endpoint -cin @(Get-Endpoints $Role)) "Wrong result endpoint"
    $wanted = " tx=10 ax=10 ay=0 b=10 c=0 rejected=0 duplicates=0"
    if ($Endpoint -in @("ay", "c")) { $wanted = " tx=10 ax=0 ay=10 b=0 c=10 rejected=0 duplicates=0" }
    Require ($Detail -ceq $wanted) "Scoped UDP inventory mismatch"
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
    Assert-ScopeResult "a" "ax" " tx=10 ax=10 ay=0 b=10 c=0 rejected=0 duplicates=0"
    Assert-ScopeResult "a" "ay" " tx=10 ax=0 ay=10 b=0 c=10 rejected=0 duplicates=0"
    Assert-ScopeResult "b" "b" " tx=10 ax=10 ay=0 b=10 c=0 rejected=0 duplicates=0"
    Assert-ScopeResult "c" "c" " tx=10 ax=0 ay=10 b=0 c=10 rejected=0 duplicates=0"
    $badResults = 0
    foreach ($detail in @(" tx=10 ax=10 ay=1 b=10 c=0 rejected=0 duplicates=0",
                          " tx=10 ax=10 ay=0 b=9 c=0 rejected=0 duplicates=0",
                          " tx=9 ax=10 ay=0 b=10 c=0 rejected=0 duplicates=0",
                          " tx=10 ax=10 ay=0 b=10 c=0 rejected=1 duplicates=0",
                          " tx=10 ax=10 ay=0 b=10 c=0 rejected=0 duplicates=1")) {
        try { Assert-ScopeResult "a" "ax" $detail } catch { $badResults++ }
    }
    Require ($badResults -eq 5) "Scope result negative cases not rejected"
    Write-Output "[PASS] topology, diagnostic and scoped inventory guard self-tests"
    exit 0
}
Require ($HostedExperiment -and $Media -and $env:GITHUB_ACTIONS -eq "true" -and
    $env:LANLINK_RUNNER_ENVIRONMENT -eq "github-hosted" -and $env:RUNNER_OS -eq "Windows" -and
    $env:RUNNER_TEMP -and $env:GITHUB_RUN_ID -match '^[0-9]+$' -and
    $env:GITHUB_RUN_ATTEMPT -match '^[0-9]+$') "Refusing non-hosted experiment"
$timer = [Diagnostics.Stopwatch]::StartNew()
$prefix = "lanlink-scope-" + [Guid]::NewGuid().ToString("N")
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
function Send-ScopeControl([string]$Phase, [string]$Command) {
    foreach ($g in $guests) {
        Require ($g.Control.IsConnected) "Control disconnected"
        $bytes = [Text.Encoding]::ASCII.GetBytes("LLSCOPE1 " + $nonce + " " + $g.Role + " " + $Phase + " " + $Command + [char]10)
        $write = $g.Control.WriteAsync($bytes, 0, $bytes.Length)
        Require ($write.Wait(5000)) "Control write timeout"
        Write-Output ("[PASS] phase=" + $Phase + " control=" + $Command + " role=" + $g.Role)
    }
}
function Wait-ScopePhase([string]$Phase, [string]$State, [int]$Budget) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    foreach ($g in $guests) { $g.Proven = $false; $g.Results = @{} }
    while (@($guests | Where-Object { -not $_.Proven }).Count -gt 0) {
        Require ($clock.Elapsed.TotalSeconds -lt $Budget) ("Phase deadline " + $Phase + " " + $State)
        foreach ($g in $guests) {
            if ($g.Proven) { continue }
            if ($Phase -eq "both" -and $State -eq "READY") {
                Require ($g.Clock.Elapsed.TotalSeconds -lt 180) "Guest boot deadline"
            }
            Require ($g.Total -lt 4194304) "Serial byte budget exceeded"
            if ($g.Read.IsCompleted) {
                $count = $g.Read.GetAwaiter().GetResult()
                Require ($count -gt 0) "Serial disconnected"
                $g.Total += $count
                Require ($g.Total -le 4194304) "Serial byte budget exceeded"
                $g.Tail += [Text.Encoding]::ASCII.GetString($g.Buffer, 0, $count)
                $g.Read = $g.Pipe.ReadAsync($g.Buffer, 0, $g.Buffer.Length)
            }
            # Parse already-buffered complete lines first; preserve later phase markers.
            while (-not $g.Proven) {
                $separator = [regex]::Match($g.Tail, "[\r\n]")
                if (-not $separator.Success) { break }
                $line = $g.Tail.Substring(0, $separator.Index)
                $g.Tail = $g.Tail.Substring($separator.Index + 1)
                $failure = Get-GuestFailure ($line + [char]10) $g.Role $nonce
                if ($failure) {
                    Write-Output ("[FAIL] guest_check role=" + $g.Role + " reason=" + $failure)
                    throw "Guest topology check failed"
                }
                $boot = "LANLINK_DUAL_TOPOLOGY role=" + $g.Role + " nonce=" + $nonce + " os=ubuntu-24.04 nics=" + $g.NicMarker + " no-default-route forwarding=off wait-online=success"
                if ($line -ceq $boot) { $g.BootCount++; continue }
                if (-not $line.StartsWith("LANLINK_SCOPE_")) { continue }
                $identity = " role=" + $g.Role + " nonce=" + $nonce + " phase=" + $Phase
                $failureMatch = [regex]::Match($line, "^" + [regex]::Escape("LANLINK_SCOPE_FAILED" + $identity) + " reason=(identity|binding|receive_budget|receive_inventory|invalid_inventory|control_disconnected|control_budget|extra_control|control_order|send_phase|control_deadline|short_send|runtime_error)$")
                if ($failureMatch.Success) {
                    Write-Output ("[FAIL] scope role=" + $g.Role + " phase=" + $Phase + " reason=" + $failureMatch.Groups[1].Value)
                    throw "Guest scope check failed"
                }
                Require ($g.BootCount -ge 1) "Missing initial topology marker"
                $prefix = "LANLINK_SCOPE_" + $State + $identity
                if ($State -eq "RESULT") {
                    $match = [regex]::Match($line, "^" + [regex]::Escape($prefix) + " endpoint=(ax|ay|b|c)( tx=[0-9]{1,3} ax=[0-9]{1,3} ay=[0-9]{1,3} b=[0-9]{1,3} c=[0-9]{1,3} rejected=[0-9]{1,3} duplicates=[0-9]{1,3})$")
                    Require $match.Success "Unexpected scope result marker"
                    $endpoint = $match.Groups[1].Value
                    $detail = $match.Groups[2].Value
                    Require (-not $g.Results.ContainsKey($endpoint)) "Duplicate result marker"
                    Write-Output ("scope_inventory phase=" + $Phase + " role=" + $g.Role + " endpoint=" + $endpoint + $detail)
                    Assert-ScopeResult $g.Role $endpoint $detail
                    $g.Results[$endpoint] = $true
                    $g.Proven = $g.Results.Count -eq @(Get-Endpoints $g.Role).Count
                    if ($Phase -eq "y") { Require ($g.BootCount -ge 2) "Missing final topology marker" }
                } else {
                    if ($State -eq "SENT") { $prefix += " tx=" + (10 * @(Get-Endpoints $g.Role).Count) }
                    Require ($line -ceq $prefix) "Unexpected scope control marker"
                    $g.Proven = $true
                }
                if ($g.Proven) {
                    Write-Output ("[PASS] phase=" + $Phase + " state=" + $State + " role=" + $g.Role + " host_elapsed_ms=" + $g.Clock.ElapsedMilliseconds)
                }
            }
            if ($g.Tail.Length -gt 8192) { $g.Tail = $g.Tail.Substring($g.Tail.Length - 4096) }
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
    $files = @("scope-source.vhdx","scope-a.iso","scope-b.iso","scope-c.iso")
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
    $source = Join-Path $mediaPath "scope-source.vhdx"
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
        Require ((Get-FileHash -Algorithm SHA256 -LiteralPath $vhd).Hash -eq $hashes["scope-source.vhdx"]) "Guest copy hash mismatch"
        $ownedGuests += $g.Name
        New-VM -Name $g.Name -Path $root -Generation 2 -MemoryStartupBytes 1GB -VHDPath $vhd | Out-Null
        Set-VM -Name $g.Name -ProcessorCount 1 -AutomaticStartAction Nothing -AutomaticStopAction TurnOff
        Set-VMMemory -VMName $g.Name -DynamicMemoryEnabled $false
        Get-VMNetworkAdapter -VMName $g.Name | Remove-VMNetworkAdapter
        Require (@(Get-VMNetworkAdapter -VMName $g.Name).Count -eq 0) "Default NIC remains"
        foreach ($link in @($links | Where-Object { $_.Name -eq $g.Name })) {
            Add-VMNetworkAdapter -VMName $g.Name -Name $link.Adapter -SwitchName $link.Switch -StaticMacAddress $link.Mac
        }
        Add-VMDvdDrive -VMName $g.Name -Path (Join-Path $mediaPath ("scope-" + $g.Role + ".iso"))
        Set-VMFirmware -VMName $g.Name -EnableSecureBoot Off -FirstBootDevice (Get-VMHardDiskDrive -VMName $g.Name)
        Set-VMComPort -VMName $g.Name -Number 1 -Path ("\\.\pipe\" + $g.Name)
        Set-VMComPort -VMName $g.Name -Number 2 -Path ("\\.\pipe\" + $g.Name + "-control")
    }
    Assert-ActualLayout
    Write-Output "[PASS] two exclusive Private switches, four attachments: A on X/Y, B on X, C on Y, no host vNIC"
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
        $g.Proven = $false
        $g.BootCount = 0
    }
    $nonce = $env:GITHUB_RUN_ID + "-" + $env:GITHUB_RUN_ATTEMPT
    foreach ($phase in @("both", "x", "y")) {
        $stage = "await_ready_" + $phase
        $readyBudget = 15
        if ($phase -eq "both") { $readyBudget = 180 }
        Wait-ScopePhase $phase "READY" $readyBudget
        Assert-ActualLayout
        $stage = "send_go_" + $phase
        Send-ScopeControl $phase "GO"
        $stage = "await_sent_" + $phase
        Wait-ScopePhase $phase "SENT" 15
        Start-Sleep -Seconds 2
        Assert-ActualLayout
        $stage = "send_stop_" + $phase
        Send-ScopeControl $phase "STOP"
        $stage = "await_result_" + $phase
        Wait-ScopePhase $phase "RESULT" 10
        Write-Output ("[PASS] scope matrix phase=" + $phase)
    }
    $stage = "final_layout"
    Assert-ActualLayout
    foreach ($g in $guests) {
        Require ((Get-VM -Name $g.Name).State -eq "Running") "Guest no longer running"
    }
    Require ((Get-FileHash -Algorithm SHA256 -LiteralPath $source).Hash -eq $hashes["scope-source.vhdx"]) "Source changed"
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
    Write-Output ("dual_nic_topology_proven=" + ($rc -eq 0).ToString().ToLowerInvariant())
    Write-Output ("scoped_udp_proven=" + ($rc -eq 0).ToString().ToLowerInvariant())
    Write-Output "windows_guest_os_booted=false"
    $timer.Stop()
    Write-Output ("[END] " + [DateTime]::UtcNow.ToString("o") + " elapsed=" + $timer.Elapsed.TotalSeconds.ToString("F3", [Globalization.CultureInfo]::InvariantCulture) + "s exit=" + $rc)
}
exit $rc
