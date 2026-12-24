# Disposable Windows 11-class Hyper-V hardware fixture; no Windows OS or network.
[CmdletBinding()]
param([switch]$HostedExperiment, [switch]$SelfTest)
$ErrorActionPreference = "Stop"
function Require([bool]$Condition, [string]$Reason) {
    if (-not $Condition) { throw $Reason }
}
function Assert-Configuration($Actual) {
    Require ($Actual.Generation -eq 2) "Generation"
    Require ($Actual.Memory -eq 4GB -and -not $Actual.DynamicMemory) "Memory"
    Require ($Actual.Cpus -eq 2) "Processor"
    Require ($Actual.SecureBoot -eq "On" -and $Actual.Template -eq "MicrosoftWindows") "Secure Boot"
    Require ($Actual.TpmEnabled -eq $true) "Virtual TPM"
    Require ($Actual.DiskCount -eq 1 -and $Actual.OwnedDisk -and $Actual.DiskSize -eq 64GB -and
             $Actual.DiskType -eq "Dynamic" -and $Actual.DiskFileSize -lt 1GB) "Blank disk"
    Require ($Actual.NicCount -eq 0 -and $Actual.DvdCount -eq 0) "No network or installation media"
}
if ($SelfTest) {
    $good = @{ Generation=2; Memory=4GB; DynamicMemory=$false; Cpus=2; SecureBoot="On"; Template="MicrosoftWindows";
               TpmEnabled=$true; DiskCount=1; OwnedDisk=$true; DiskSize=64GB; DiskType="Dynamic"; DiskFileSize=4MB;
               NicCount=0; DvdCount=0 }
    Assert-Configuration $good
    $negative = @{Generation=1; Memory=2GB; DynamicMemory=$true; Cpus=1; SecureBoot="Off";
                  Template="MicrosoftUEFICertificateAuthority"; TpmEnabled=$false; DiskCount=2; OwnedDisk=$false;
                  DiskSize=32GB; DiskType="Fixed"; DiskFileSize=2GB; NicCount=1; DvdCount=1}
    $rejected = 0
    foreach ($key in $negative.Keys) {
        $bad = $good.Clone()
        $bad[$key] = $negative[$key]
        try { Assert-Configuration $bad } catch { $rejected++ }
    }
    Require ($rejected -eq $negative.Count) "Configuration negative cases not rejected"
    Write-Output ("[PASS] hardware guard self-test negative_cases=" + $rejected)
    exit 0
}
Require ($HostedExperiment -and $env:GITHUB_ACTIONS -eq "true" -and
    $env:LANLINK_RUNNER_ENVIRONMENT -eq "github-hosted" -and $env:RUNNER_OS -eq "Windows" -and
    $env:RUNNER_TEMP -and $env:GITHUB_RUN_ID -match '^[0-9]+$' -and
    $env:GITHUB_RUN_ATTEMPT -match '^[0-9]+$') "Refusing non-hosted experiment"
$timer = [Diagnostics.Stopwatch]::StartNew()
$name = "lanlink-win11-hardware-" + [Guid]::NewGuid().ToString("N")
$root = Join-Path $env:RUNNER_TEMP $name
$disk = Join-Path $root "blank.vhdx"
$ownedRoot = $false
$ownedVm = $false
$clean = $true
$rc = 1
$stage = "preflight"
function Get-Configuration {
    $vm = Get-VM -Name $name
    $memory = Get-VMMemory -VMName $name
    $cpu = Get-VMProcessor -VMName $name
    $firmware = Get-VMFirmware -VMName $name
    $security = Get-VMSecurity -VMName $name
    $drives = @(Get-VMHardDiskDrive -VMName $name)
    $vhd = Get-VHD -Path $disk
    return @{
        Generation=$vm.Generation; Memory=$memory.Startup; DynamicMemory=$memory.DynamicMemoryEnabled;
        Cpus=$cpu.Count; SecureBoot=[string]$firmware.SecureBoot; Template=[string]$firmware.SecureBootTemplate;
        TpmEnabled=$security.TpmEnabled; DiskCount=$drives.Count;
        OwnedDisk=($drives.Count -eq 1 -and $drives[0].Path -eq $disk);
        DiskSize=$vhd.Size; DiskType=[string]$vhd.VhdType; DiskFileSize=$vhd.FileSize;
        NicCount=@(Get-VMNetworkAdapter -VMName $name).Count;
        DvdCount=@(Get-VMDvdDrive -VMName $name).Count
    }
}
Write-Output ("[START] " + [DateTime]::UtcNow.ToString("o"))
try {
    Import-Module Hyper-V -ErrorAction Stop
    Require ((Get-Service vmms).Status -eq "Running") "VMMS unavailable"
    $os = Get-CimInstance Win32_OperatingSystem
    $drive = Get-PSDrive -Name ([IO.Path]::GetPathRoot($env:RUNNER_TEMP).Substring(0,1))
    Write-Output ("host_free_memory_mib=" + [math]::Floor($os.FreePhysicalMemory / 1024))
    Write-Output ("host_free_disk_mib=" + [math]::Floor($drive.Free / 1MB))
    Require ($os.FreePhysicalMemory -ge 6 * 1024 * 1024 -and $drive.Free -ge 70GB) "Insufficient host headroom"
    Require (-not (Test-Path -LiteralPath $root)) "Directory collision"
    Require (@(Get-VM | Where-Object Name -eq $name).Count -eq 0) "VM collision"
    $stage = "blank_disk"
    New-Item -ItemType Directory -Path $root | Out-Null
    $ownedRoot = $true
    New-VHD -Path $disk -SizeBytes 64GB -Dynamic | Out-Null
    $stage = "create_vm"
    $ownedVm = $true
    New-VM -Name $name -Path $root -Generation 2 -MemoryStartupBytes 4GB -VHDPath $disk | Out-Null
    Set-VM -Name $name -ProcessorCount 2 -AutomaticStartAction Nothing -AutomaticStopAction TurnOff
    Set-VMMemory -VMName $name -DynamicMemoryEnabled $false
    Get-VMNetworkAdapter -VMName $name | Remove-VMNetworkAdapter
    Get-VMDvdDrive -VMName $name | Remove-VMDvdDrive
    Require (@(Get-VMNetworkAdapter -VMName $name).Count -eq 0) "Unexpected NIC"
    $stage = "secure_boot"
    Set-VMFirmware -VMName $name -EnableSecureBoot On -SecureBootTemplate MicrosoftWindows -FirstBootDevice (Get-VMHardDiskDrive -VMName $name)
    $stage = "local_key_protector"
    Set-VMKeyProtector -VMName $name -NewLocalKeyProtector
    $stage = "vtpm"
    Enable-VMTPM -VMName $name
    $stage = "configuration"
    Assert-Configuration (Get-Configuration)
    Write-Output "[PASS] configured Generation 2, 4GiB, 2 vCPU, Secure Boot, vTPM, 64GiB blank dynamic VHDX, zero NIC/DVD"
    $stage = "start_blank_vm"
    Start-VM -Name $name | Out-Null
    Start-Sleep -Seconds 5
    Require ((Get-VM -Name $name).State -eq "Running") "Blank VM not running"
    Assert-Configuration (Get-Configuration)
    Write-Output "[PASS] blank VM running with exact configuration; no OS installed or booted"
    $rc = 0
} catch {
    $reason = "runtime_error"
    $allowed = @("Generation","Memory","Processor","Secure Boot","Virtual TPM","Blank disk","No network or installation media",
                 "VMMS unavailable","Insufficient host headroom","Directory collision","VM collision","Unexpected NIC","Blank VM not running")
    if ($_.Exception.Message -cin $allowed) { $reason = $_.Exception.Message }
    Write-Output ("[FAIL] stage=" + $stage + " reason=" + $reason + " category=" + $_.CategoryInfo.Category + " error_type=" + $_.Exception.GetType().Name)
} finally {
    if ($ownedVm) {
        try {
            foreach ($vm in @(Get-VM | Where-Object Name -eq $name)) {
                if ($vm.State -ne "Off") { Stop-VM -VM $vm -TurnOff -Force }
                Remove-VM -VM $vm -Force
            }
            Require (@(Get-VM | Where-Object Name -eq $name).Count -eq 0) "VM remains"
        } catch { $clean = $false; Write-Output "[FAIL] VM cleanup" }
    }
    if ($ownedRoot -and $clean) {
        try {
            Remove-Item -LiteralPath $root -Recurse -Force
            Require (-not (Test-Path -LiteralPath $root)) "Directory remains"
        } catch { $clean = $false; Write-Output "[FAIL] disk cleanup" }
    }
    if (-not $clean) { $rc = 1 } else { Write-Output "[PASS] owned VM and blank disk resources removed" }
    Write-Output ("windows_guest_hardware_fixture_proven=" + ($rc -eq 0).ToString().ToLowerInvariant())
    Write-Output "windows_guest_os_booted=false"
    Write-Output "windows_media_downloaded=false"
    Write-Output "udp_test_executed=false"
    $timer.Stop()
    Write-Output ("[END] " + [DateTime]::UtcNow.ToString("o") + " elapsed=" + $timer.Elapsed.TotalSeconds.ToString("F3", [Globalization.CultureInfo]::InvariantCulture) + "s exit=" + $rc)
}
exit $rc
