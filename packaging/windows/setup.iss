#ifndef AppVersion
  #error Pass the Cargo workspace version as /DAppVersion=...
#endif

[Setup]
AppId=DayZWorldCraft
AppName=DayZ World Craft
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\DayZWorldCraft
DefaultGroupName=DayZ World Craft
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=DayZWorldCraft-Setup
SetupIconFile=..\..\assets\app-icon.ico
UninstallDisplayIcon={app}\DayZWorldCraft.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Files]
Source: "..\..\dist\DayZWorldCraft\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\DayZ World Craft"; Filename: "{app}\DayZWorldCraft.exe"; WorkingDir: "{app}"
Name: "{group}\Uninstall DayZ World Craft"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\DayZWorldCraft.exe"; Description: "{cm:LaunchProgram,DayZ World Craft}"; Flags: nowait postinstall skipifsilent
