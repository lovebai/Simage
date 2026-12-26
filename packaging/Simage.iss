; Inno Setup script for Simage (Windows x64 / ARM64 Installer with Context Menu & File Associations)
#define MyAppName "Simage"
#ifndef MyAppVersion
  #define MyAppVersion "0.4.0"
#endif
#ifndef MyAppArch
  #define MyAppArch "win64"
#endif
#ifndef MyAppExePath
  #define MyAppExePath "..\target\release\simage.exe"
#endif
#ifndef MyAppCodecsDir
  #define MyAppCodecsDir "..\codecs"
#endif
#define MyAppPublisher "Simage"
#define MyAppExeName "simage.exe"

[Setup]
AppId={{8F54B89B-6F41-4A7C-9D38-4E0A6A9B2F01}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
#if MyAppArch == "win-arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#elif VER >= 0x06030000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#else
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
#endif
OutputDir=..\dist
OutputBaseFilename=Simage-Setup-{#MyAppVersion}-{#MyAppArch}
SetupIconFile=..\assets\simage.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"
Name: "contextmenu"; Description: "Add 'Open with Simage' to Windows Explorer context menu & file associations"; GroupDescription: "Windows Integration:"

[Files]
Source: "{#MyAppExePath}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyAppCodecsDir}\*.dll"; DestDir: "{app}\codecs"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "register_associations.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "unregister_associations.ps1"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--register"; Flags: runhidden; Tasks: contextmenu
Filename: "{app}\{#MyAppExeName}"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--unregister"; Flags: runhidden; RunOnceId: "UnregisterSimage"
