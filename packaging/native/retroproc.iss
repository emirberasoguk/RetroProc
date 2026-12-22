[Setup]
AppName=RetroProc
AppVersion=0.5.0
DefaultDirName={autopf}\retroproc
DefaultGroupName=RetroProc
OutputDir=Output
OutputBaseFilename=retroproc-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\bin\retroproc.exe

[Files]
Source: "..\..\dist\win-bundle\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\RetroProc"; Filename: "{app}\bin\retroproc.exe"; WorkingDir: "{app}\bin"
Name: "{autodesktop}\RetroProc"; Filename: "{app}\bin\retroproc.exe"; WorkingDir: "{app}\bin"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional icons:"
