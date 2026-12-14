#define AppVersion "0.1.0"
#define AppExe "..\target\release\kaptur.exe"

[Setup]
AppId={{A4F5C45A-76AE-4A01-8D41-3A16F179D5B4}
AppName=Kaptur
AppVersion={#AppVersion}
AppPublisher=Kaptur
DefaultDirName={autopf}\Kaptur
DefaultGroupName=Kaptur
DisableProgramGroupPage=yes
DisableDirPage=no
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=Kaptur-Setup-{#AppVersion}
SetupIconFile=..\ui\kaptur.ico
UninstallDisplayIcon={app}\kaptur.exe
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: checkedonce

[Dirs]
Name: "{app}\Data"; Permissions: users-modify

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Kaptur\Kaptur"; Filename: "{app}\kaptur.exe"; WorkingDir: "{app}"; AppUserModelID: "Kaptur.ScreenRecorder"
Name: "{autodesktop}\Kaptur"; Filename: "{app}\kaptur.exe"; WorkingDir: "{app}"; AppUserModelID: "Kaptur.ScreenRecorder"; Tasks: desktopicon

[Run]
Filename: "{app}\kaptur.exe"; Description: "Launch Kaptur"; Flags: postinstall nowait skipifsilent
