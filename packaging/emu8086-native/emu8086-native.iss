[Setup]
AppName=emu8086 Native (v4.08)
AppVersion=0.1.9
DefaultDirName={autopf}\emu8086-native
DefaultGroupName=emu8086 Native
OutputDir=Output
OutputBaseFilename=emu8086-native-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\bin\emu8086-native.exe

[Files]
Source: "..\..\dist\win-bundle\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\emu8086 Native (v4.08)"; Filename: "{app}\bin\emu8086-native.exe"; WorkingDir: "{app}\bin"
Name: "{autodesktop}\emu8086 Native"; Filename: "{app}\bin\emu8086-native.exe"; WorkingDir: "{app}\bin"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional icons:"
