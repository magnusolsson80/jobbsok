; Inno Setup script. Build with: iscc /DAppVersion=2.0.0 /DBinary=..\..\target\release\jobbsok.exe packaging\windows\jobbsok.iss
; Installs per user (no administrator rights needed) and puts a Start menu entry. The installer is not code signed,
; so Windows SmartScreen shows a warning the first time ("More info" > "Run anyway").
#ifndef AppVersion
  #define AppVersion "2.0.0"
#endif
#ifndef Binary
  #define Binary "..\..\target\release\jobbsok.exe"
#endif
[Setup]
AppId={{B3F1B9C2-7A52-4E0E-9B7D-5C1E0A5D3B11}
AppName=Jobbsök
AppVersion={#AppVersion}
AppPublisher=Magnus Olsson
DefaultDirName={localappdata}\Programs\Jobbsok
DefaultGroupName=Jobbsök
PrivilegesRequired=lowest
OutputDir=..\..\dist\windows
OutputBaseFilename=Jobbsok-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
SetupIconFile=..\icons\jobbsok.ico
UninstallDisplayIcon={app}\jobbsok.exe
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
[Languages]
Name: "swedish"; MessagesFile: "compiler:Languages\Swedish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"
[Files]
Source: "{#Binary}"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{group}\Jobbsök"; Filename: "{app}\jobbsok.exe"
Name: "{autodesktop}\Jobbsök"; Filename: "{app}\jobbsok.exe"; Tasks: desktopicon
[Tasks]
Name: "desktopicon"; Description: "Skapa en genväg på skrivbordet"; Flags: unchecked
[Run]
Filename: "{app}\jobbsok.exe"; Description: "Starta Jobbsök"; Flags: nowait postinstall skipifsilent
[UninstallRun]
Filename: "schtasks.exe"; Parameters: "/Delete /F /TN ""Jobbsok daglig sökning"""; Flags: runhidden; RunOnceId: "RemoveDailySearch"
