; SPDX-License-Identifier: Apache-2.0
; Inno Setup installer template for flx on Windows 10/11 (x64 / ARM64).
; Registers Wintun driver + FlxDaemon Windows Service ONCE during installation so
; daily desktop operation requires ZERO UAC prompts.

[Setup]
AppId={{8D6B2A1E-9C4F-4E21-9A11-7F63D80A1088}}
AppName=flx
AppVersion=0.1.0
AppPublisher=flx Contributors
LicenseFile=..\..\..\LICENSE
DefaultDirName={autopf}\flx
DefaultGroupName=flx
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputBaseFilename=flx-windows-setup
Compression=lzma2/ultra64
SolidCompression=yes

[Files]
Source: "dist\flx.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\flx-service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\flx_core.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\wintun.dll"; DestDir: "{app}"; Flags: ignoreversion

[Run]
Filename: "{sys}\sc.exe"; Parameters: "create FlxDaemon binPath= ""\""{app}\flx-service.exe\"""" start= auto obj= LocalSystem DisplayName= ""flx Network Tunnel Service"""; Flags: runhidden
Filename: "{sys}\sc.exe"; Parameters: "description FlxDaemon ""Zero-UAC Wintun packet tunnel and ACL-hardened Named Pipe control plane for flx."""; Flags: runhidden
Filename: "{sys}\sc.exe"; Parameters: "start FlxDaemon"; Flags: runhidden

[UninstallRun]
Filename: "{sys}\sc.exe"; Parameters: "stop FlxDaemon"; Flags: runhidden
Filename: "{sys}\sc.exe"; Parameters: "delete FlxDaemon"; Flags: runhidden
