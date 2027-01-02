; The installer for Windows, for one account and without asking for rights. See package-windows.ps1.
[Setup]
; Never change it: Windows tells by it that a newer version is the same app.
AppId={{6C0B3D0E-5B1F-4E0B-9B55-3E1B7C9D6A41}
AppName=Karas
AppVersion={#Version}
AppPublisher=Karas
AppPublisherURL=https://github.com/Rinai-R/karas
AppSupportURL=https://github.com/Rinai-R/karas/issues
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Karas
DisableDirPage=auto
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputBaseFilename=Karas-Windows-x86_64
SetupIconFile=..\assets\app-icon\Karas.ico
UninstallDisplayIcon={app}\Karas.exe
UninstallDisplayName=Karas
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; A Karas that is open is asked to close, as its files can't be replaced while it runs.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
; Not every version of Inno Setup has it.
#if FileExists(CompilerPath + "Languages\ChineseSimplified.isl")
Name: "zh"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
#endif

[Files]
Source: "{#Built}\Karas.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Built}\karas-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\syntaxes\LICENSE-TypeScript.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Icons]
; Windows only shows notifications of an app whose shortcut has its name.
Name: "{autoprograms}\Karas"; Filename: "{app}\Karas.exe"; AppUserModelID: "cn.rinai.karas.gpui"
Name: "{autodesktop}\Karas"; Filename: "{app}\Karas.exe"; AppUserModelID: "cn.rinai.karas.gpui"; Tasks: desktop

[Registry]
Root: HKCU; Subkey: "Software\Classes\karas"; ValueType: string; ValueData: "URL:Karas"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\karas"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\karas\DefaultIcon"; ValueType: string; ValueData: "{app}\Karas.exe,0"
Root: HKCU; Subkey: "Software\Classes\karas\shell\open\command"; ValueType: string; ValueData: """{app}\Karas.exe"" ""%1"""

[Run]
Filename: "{app}\Karas.exe"; Description: "{cm:LaunchProgram,Karas}"; Flags: nowait postinstall skipifsilent
