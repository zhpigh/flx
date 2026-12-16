# SPDX-License-Identifier: Apache-2.0
# One-click Windows real packaging pipeline for flx (MSIX + Inno Setup + SHA-256 verification).
# Stages flx.exe, flx-service.exe, flx_core.dll, wintun.dll, and allow-windows-defender.ps1.

[CmdletBinding()]
param(
    [ValidateSet("All", "Msix", "Inno")]
    [string]$Format = "All",
    [ValidateSet("x64", "arm64")]
    [string]$Arch = "x64",
    [string]$Version = "0.1.0",
    [string]$BinDir = "",
    [string]$OutDir = "",
    [string]$SignCertPath = "",
    [string]$SignCertPassword = "",
    [switch]$CheckOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$WinRoot = Split-Path -Parent $ScriptDir
$InstallerDir = Join-Path $WinRoot "Installer"
$AppxManifest = Join-Path $InstallerDir "AppxManifest.xml"
$InnoScript = Join-Path $InstallerDir "flx-setup.iss"
$FirewallScript = Join-Path $ScriptDir "allow-windows-defender.ps1"
$WintunBridge = Join-Path $WinRoot "FlxService\FlxWintunBridge.cs"

if ([string]::IsNullOrWhiteSpace($BinDir)) {
    $BinDir = Join-Path $WinRoot "dist\bin-$Arch"
}
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $WinRoot "dist\packages-$Arch"
}

function Assert-PathExists {
    param([string]$TargetPath, [string]$Label)
    if (-not (Test-Path -LiteralPath $TargetPath)) {
        throw "Missing required $Label at $TargetPath"
    }
}

function Test-PackagingInputs {
    Assert-PathExists -TargetPath $AppxManifest -Label "MSIX AppxManifest.xml"
    Assert-PathExists -TargetPath $InnoScript -Label "Inno Setup script"
    Assert-PathExists -TargetPath $FirewallScript -Label "Windows Defender script"
    Assert-PathExists -TargetPath $WintunBridge -Label "WinTUN bridge declaration"

    [xml]$manifestXml = Get-Content -LiteralPath $AppxManifest -Raw
    if ($null -eq $manifestXml.Package.Identity.Name) {
        throw "Invalid AppxManifest.xml: missing Package.Identity.Name"
    }
    $issContent = Get-Content -LiteralPath $InnoScript -Raw
    foreach ($requiredToken in @("[Setup]", "[Files]", "[Run]", "wintun.dll", "FlxDaemon")) {
        if (-not $issContent.Contains($requiredToken)) {
            throw "Invalid flx-setup.iss: missing token $requiredToken"
        }
    }
}

function Write-AndVerifyChecksums {
    param([string[]]$ArtifactPaths, [string]$ChecksumFile)
    $lines = New-Object System.Collections.Generic.List[string]
    foreach ($artifact in $ArtifactPaths) {
        if (-not (Test-Path -LiteralPath $artifact)) {
            continue
        }
        $hashObj = Get-FileHash -LiteralPath $artifact -Algorithm SHA256
        $leaf = Split-Path -Leaf $artifact
        $lines.Add("$($hashObj.Hash.ToLowerInvariant())  $leaf")
    }
    Set-Content -LiteralPath $ChecksumFile -Value $lines -Encoding ascii

    # Immediate SHA-256 read-back verification
    foreach ($line in (Get-Content -LiteralPath $ChecksumFile)) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        $parts = $line -split "\s+", 2
        $expected = $parts[0].ToLowerInvariant()
        $filePath = Join-Path (Split-Path -Parent $ChecksumFile) $parts[1]
        $actual = (Get-FileHash -LiteralPath $filePath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -ne $expected) {
            throw "SHA-256 mismatch for $($parts[1]): expected $expected got $actual"
        }
    }
}

Test-PackagingInputs

if ($CheckOnly) {
    [PSCustomObject]@{
        ok              = $true
        mode            = "check_only"
        format          = $Format
        arch            = $Arch
        version         = $Version
        appx_manifest   = $AppxManifest
        inno_script     = $InnoScript
        firewall_script = $FirewallScript
        wintun_bridge   = $WintunBridge
    } | ConvertTo-Json -Depth 4
    exit 0
}

$RequiredBins = @("flx.exe", "flx-service.exe", "flx_core.dll", "wintun.dll")
foreach ($bin in $RequiredBins) {
    Assert-PathExists -TargetPath (Join-Path $BinDir $bin) -Label "Windows binary $bin"
}

$StageDir = Join-Path $OutDir "stage"
if (Test-Path -LiteralPath $StageDir) {
    Remove-Item -LiteralPath $StageDir -Recurse -Force
}
New-Item -ItemType Directory -Path $StageDir -Force | Out-Null
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

foreach ($bin in $RequiredBins) {
    Copy-Item -LiteralPath (Join-Path $BinDir $bin) -Destination (Join-Path $StageDir $bin) -Force
}
Copy-Item -LiteralPath $AppxManifest -Destination (Join-Path $StageDir "AppxManifest.xml") -Force
Copy-Item -LiteralPath $FirewallScript -Destination (Join-Path $StageDir "allow-windows-defender.ps1") -Force

$Produced = New-Object System.Collections.Generic.List[string]

if ($Format -eq "All" -or $Format -eq "Msix") {
    $MakeAppx = Get-Command MakeAppx.exe -ErrorAction SilentlyContinue
    if ($null -eq $MakeAppx) {
        throw "MakeAppx.exe not found on PATH (install Windows 11 SDK)"
    }
    $MsixOut = Join-Path $OutDir "flx-$Version-windows-$Arch.msix"
    & $MakeAppx.Source pack /d $StageDir /p $MsixOut /o | Out-Null
    $Produced.Add($MsixOut)
}

if ($Format -eq "All" -or $Format -eq "Inno") {
    $Iscc = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($null -eq $Iscc) {
        throw "ISCC.exe not found on PATH (install Inno Setup 6)"
    }
    & $Iscc.Source "/DMyAppVersion=$Version" "/DMyAppArch=$Arch" "/O$OutDir" $InnoScript | Out-Null
    $SetupOut = Join-Path $OutDir "flx-windows-setup.exe"
    if (Test-Path -LiteralPath $SetupOut) {
        $Produced.Add($SetupOut)
    }
}

if (-not [string]::IsNullOrWhiteSpace($SignCertPath)) {
    $SignTool = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($null -eq $SignTool) {
        throw "signtool.exe not found on PATH"
    }
    foreach ($pkg in $Produced) {
        & $SignTool.Source sign /fd SHA256 /f $SignCertPath /p $SignCertPassword /tr "http://timestamp.digicert.com" /td SHA256 $pkg | Out-Null
    }
}

$ChecksumPath = Join-Path $OutDir "SHA256SUMS.txt"
Write-AndVerifyChecksums -ArtifactPaths $Produced.ToArray() -ChecksumFile $ChecksumPath

Remove-Item -LiteralPath $StageDir -Recurse -Force
[PSCustomObject]@{
    ok        = $true
    format    = $Format
    arch      = $Arch
    version   = $Version
    artifacts = $Produced
    checksums = $ChecksumPath
} | ConvertTo-Json -Depth 4
