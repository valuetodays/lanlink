# Read-only capability evidence; never enables features, starts services or
# creates networks/VMs. Presence of tooling is not proof of nested Hyper-V.
$ErrorActionPreference = "Stop"
$started = [DateTime]::UtcNow
$timer = [Diagnostics.Stopwatch]::StartNew()
$rc = 1
try {
    Write-Output ("[START] " + $started.ToString("o"))
    $feature = Get-Command Get-WindowsFeature -ErrorAction SilentlyContinue
    $installed = "unknown"
    if ($null -ne $feature) {
        $installed = [string](Get-WindowsFeature -Name Hyper-V).Installed
    }
    $switchCmd = $null -ne (Get-Command New-VMSwitch -ErrorAction SilentlyContinue)
    $vmCmd = $null -ne (Get-Command New-VM -ErrorAction SilentlyContinue)
    $manager = Get-Service -Name vmms -ErrorAction SilentlyContinue
    $managerStatus = "absent"
    if ($null -ne $manager) {
        $managerStatus = [string]$manager.Status
    }
    $docker = $null -ne (Get-Command docker -ErrorAction SilentlyContinue)
    Write-Output ("hyper_v_feature_installed=" + $installed)
    Write-Output ("private_switch_cmdlet_present=" + $switchCmd)
    Write-Output ("vm_cmdlet_present=" + $vmCmd)
    Write-Output ("vmms_service=" + $managerStatus)
    Write-Output ("docker_cli_present=" + $docker)
    Write-Output "private_lab_proven=false"
    Write-Output "[PASS] read-only capability inventory (not LAN validation)"
    $rc = 0
} finally {
    $timer.Stop()
    Write-Output ("[END] " + [DateTime]::UtcNow.ToString("o") +
        " elapsed=" + $timer.Elapsed.TotalSeconds.ToString("F3", [Globalization.CultureInfo]::InvariantCulture) +
        "s exit=" + $rc)
}
exit $rc
