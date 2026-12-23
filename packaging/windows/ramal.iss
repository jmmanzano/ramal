; Inno Setup script for ramal's Windows installer. Built by the release workflow:
;   iscc packaging\windows\ramal.iss
; Installs per user (no administrator rights needed) unless the user picks "all users".

#ifndef AppVersion
  #define AppVersion "2.0.0-rc.1"
#endif
#ifndef AppNumericVersion
  #define AppNumericVersion "2.0.0.0"
#endif
#ifndef OutputName
  #define OutputName "ramal-setup"
#endif
#define Root "..\.."

[Setup]
AppId={{E18E691E-0A42-4A7A-9490-B1DF75CF8074}
AppName=ramal
AppVersion={#AppVersion}
AppVerName=ramal {#AppVersion}
AppPublisher=José Miguel Manzano
AppPublisherURL=https://github.com/jmmanzano/ramal
AppSupportURL=https://github.com/jmmanzano/ramal/issues
AppUpdatesURL=https://github.com/jmmanzano/ramal/releases
VersionInfoCompany=José Miguel Manzano
VersionInfoProductName=ramal
VersionInfoDescription=Instalador de ramal
VersionInfoVersion={#AppNumericVersion}
DefaultDirName={autopf}\ramal
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#Root}\dist
OutputBaseFilename={#OutputName}
SetupIconFile={#Root}\assets\app-icon\ramal.ico
UninstallDisplayIcon={app}\ramal.exe
UninstallDisplayName=ramal
LicenseFile=installer-license.txt
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "foldermenu"; Description: "Add ""Open in ramal"" to the right-click menu of folders"; GroupDescription: "Explorer:"

[Files]
Source: "{#Root}\target\release\ramal.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\README.en.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\docs\manual-usuario.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Root}\docs\modo-empresa.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Root}\docs\generador-empresa.html"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Root}\scripts\enterprise-policy.py"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Root}\scripts\verify-enterprise-audit.py"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Root}\docs\verificador-auditoria.html"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Root}\ATTRIBUTION.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\assets\fonts\OFL-Inter.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Root}\assets\fonts\OFL-JetBrainsMono.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Root}\assets\icons\LICENSE-lucide.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\ramal"; Filename: "{app}\ramal.exe"
Name: "{autodesktop}\ramal"; Filename: "{app}\ramal.exe"; Tasks: desktopicon

[Registry]
; "Open in ramal" on a folder and on a folder's background (HKCU or HKLM, per install mode).
Root: HKA; Subkey: "Software\Classes\Directory\shell\ramal"; ValueType: string; ValueName: ""; ValueData: "Open in ramal"; Tasks: foldermenu; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Directory\shell\ramal"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\ramal.exe"""; Tasks: foldermenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\ramal\command"; ValueType: string; ValueName: ""; ValueData: """{app}\ramal.exe"" ""%1"""; Tasks: foldermenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\ramal"; ValueType: string; ValueName: ""; ValueData: "Open in ramal"; Tasks: foldermenu; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\ramal"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\ramal.exe"""; Tasks: foldermenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\ramal\command"; ValueType: string; ValueName: ""; ValueData: """{app}\ramal.exe"" ""%V"""; Tasks: foldermenu

[Run]
Filename: "{app}\ramal.exe"; Description: "{cm:LaunchProgram,ramal}"; Flags: nowait postinstall skipifsilent
