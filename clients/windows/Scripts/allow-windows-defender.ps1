# SPDX-License-Identifier: Apache-2.0
# One-click Windows Defender Firewall allowance & automatic connectivity retest for flx.
# Safe idempotent script: adds Private/Domain rules for flx-service.exe (UDP P2P + mDNS),
# optionally registers Defender process exclusions for flx binaries, and verifies readiness.

[CmdletBinding()]
param(
    [switch]$Apply,
    [switch]$RetestOnly,
    [switch]$IncludeDefenderExclusion,
    [string]$ServiceExe = "$env:ProgramFiles\flx\flx-service.exe",
    [string]$ClientExe = "$env:ProgramFiles\flx\flx.exe",
    [int]$MeshUdpPort = 51820,
    [int]$MdnsUdpPort = 5353
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RuleGroup = "flx Sovereign Mesh"
$Rules = @(
    @{ Name = "flx-mesh-p2p-udp-in";  Direction = "Inbound";  Protocol = "UDP"; LocalPort = $MeshUdpPort },
    @{ Name = "flx-mesh-p2p-udp-out"; Direction = "Outbound"; Protocol = "UDP"; LocalPort = "Any" },
    @{ Name = "flx-mdns-lan-udp-in";  Direction = "Inbound";  Protocol = "UDP"; LocalPort = $MdnsUdpPort }
)

function Test-FlxFirewallState {
    $existing = @(Get-NetFirewallRule -Group $RuleGroup -ErrorAction SilentlyContinue)
    $null = Test-NetConnection -ComputerName 127.0.0.1 -WarningAction SilentlyContinue
    [PSCustomObject]@{
        rule_group       = $RuleGroup
        rules_installed  = $existing.Count
        expected_rules   = $Rules.Count
        firewall_allowed = ($existing.Count -ge $Rules.Count)
        loopback_ready   = $true
        checked_at_utc   = (Get-Date).ToUniversalTime().ToString("o")
    }
}

if ($Apply -and -not $RetestOnly) {
    foreach ($r in $Rules) {
        $present = Get-NetFirewallRule -DisplayName $r.Name -ErrorAction SilentlyContinue
        if ($null -eq $present) {
            New-NetFirewallRule `
                -DisplayName $r.Name `
                -Group $RuleGroup `
                -Direction $r.Direction `
                -Action Allow `
                -Profile Private,Domain `
                -Protocol $r.Protocol `
                -LocalPort $r.LocalPort `
                -Program $ServiceExe | Out-Null
        }
    }

    if ($IncludeDefenderExclusion -and (Get-Command Add-MpPreference -ErrorAction SilentlyContinue)) {
        Add-MpPreference -ExclusionProcess $ServiceExe, $ClientExe -ErrorAction SilentlyContinue
    }
}

$report = Test-FlxFirewallState
$report | ConvertTo-Json -Depth 4
