; SendForge installer (Inno Setup 6). Installs for the current user; no administrator rights needed.
; No file associations, services, firewall rules or startup entries are registered. SendForge itself
; asks before it adds its firewall rule.

#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
; Where cargo put the build (scripts\package.ps1 passes CARGO_TARGET_DIR when it is set).
#ifndef TargetDir
  #define TargetDir "..\target"
#endif

[Setup]
AppId={{31475284-60B4-4380-BE61-7832437DA989}
AppName=SendForge
AppVersion={#AppVersion}
AppVerName=SendForge {#AppVersion}
AppPublisher=Zheer Khalid
AppPublisherURL=https://zheer.dev
AppSupportURL=https://github.com/zheerkhalid/sendforge
AppUpdatesURL=https://github.com/zheerkhalid/sendforge/releases
DefaultDirName={autopf}\SendForge
DefaultGroupName=SendForge
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=SendForge-Setup
SetupIconFile={#TargetDir}\sendforge.ico
UninstallDisplayIcon={app}\SendForge.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
LicenseFile=..\LICENSE
VersionInfoVersion={#AppVersion}
VersionInfoCompany=Zheer Khalid (zheer.dev)
VersionInfoDescription=SendForge Setup

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "sendto"; Description: "Add SendForge to the ""Send to"" menu of File Explorer"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#TargetDir}\release\SendForge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{group}\SendForge"; Filename: "{app}\SendForge.exe"
Name: "{group}\Uninstall SendForge"; Filename: "{uninstallexe}"
Name: "{autodesktop}\SendForge"; Filename: "{app}\SendForge.exe"; Tasks: desktopicon
Name: "{usersendto}\SendForge (phone)"; Filename: "{app}\SendForge.exe"; Tasks: sendto

[Run]
Filename: "{app}\SendForge.exe"; Description: "{cm:LaunchProgram,SendForge}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; %LOCALAPPDATA%\SendForge (settings, remembered phones, the list of received files) is
; deliberately left in place, so a reinstall keeps them. Delete that folder to remove them.
; Received files stay where they are. The firewall rule can be removed in Settings before uninstalling.
