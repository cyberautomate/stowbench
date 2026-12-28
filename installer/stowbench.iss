; The StowBench installer, built with Inno Setup 6 (https://jrsoftware.org).
; scripts/package.ps1 builds it; see docs/release.md.
;
; It installs for the person who runs it, without asking for administrator
; rights, into their own programs folder. It adds StowBench to the Start menu
; and to Apps in Settings, from where it can be uninstalled. Uninstalling
; removes only what was installed: models and settings are left alone.

#ifndef Version
  #error Pass the version, as in ISCC /DVersion=0.1.0
#endif
#ifndef Source
  #define Source "..\dist\StowBench"
#endif

[Setup]
; Stays the same in every version, so a new version replaces the old one.
AppId={{52CD2593-138E-4C9D-9B0F-6F15BE732D7D}
AppName=StowBench
AppVersion={#Version}
AppVerName=StowBench {#Version}
AppPublisher=The StowBench contributors
AppPublisherURL=https://github.com/cyberautomate/stowbench
AppSupportURL=https://github.com/cyberautomate/stowbench/issues
AppUpdatesURL=https://github.com/cyberautomate/stowbench/releases
DefaultDirName={autopf}\StowBench
DefaultGroupName=StowBench
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
LicenseFile={#Source}\LICENSE.txt
OutputDir=..\dist
OutputBaseFilename=StowBench-{#Version}-setup
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\stowbench.exe
UninstallDisplayName=StowBench

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\StowBench"; Filename: "{app}\stowbench.exe"
Name: "{autodesktop}\StowBench"; Filename: "{app}\stowbench.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\stowbench.exe"; Description: "{cm:LaunchProgram,StowBench}"; Flags: nowait postinstall skipifsilent
