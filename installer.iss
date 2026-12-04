[Setup]
AppName=memreduct-rs
AppVersion=0.1.2
AppPublisher=Roc Wang
DefaultDirName={autopf}\memreduct-rs
DefaultGroupName=memreduct-rs
OutputDir=dist
OutputBaseFilename=memreduct-rs-setup-0.1.2
SetupIconFile=icon\icon.ico
UninstallDisplayIcon={app}\memreduct-rs.exe
LicenseFile=LICENSE
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
Compression=lzma2
SolidCompression=yes

[Files]
Source: "target\release\memreduct-rs.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\memreduct-rs"; Filename: "{app}\memreduct-rs.exe"
Name: "{autodesktop}\memreduct-rs"; Filename: "{app}\memreduct-rs.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Run]
Filename: "{app}\memreduct-rs.exe"; Description: "Launch memreduct-rs"; Flags: nowait postinstall skipifsilent
