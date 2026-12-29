; Setup für Windows, ohne Administratorrechte. Updates aus der App starten es mit /SILENT.
; Aufruf: iscc /DVersion=1.2.3 packaging\setup.iss, die Dateien liegen in dist\windows.
#define Name "WyrmVault"
#define Exe "wyrmvault.exe"
[Setup]
AppId={{9F005725-60AE-50D7-8B6A-75FE06B52E82}
AppName={#Name}
AppVersion={#Version}
AppPublisher=patimweb
AppPublisherURL=https://github.com/patimweb-labs/wyrmvault
DefaultDirName={localappdata}\Programs\{#Name}
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\crates\desktop\assets\icon.ico
UninstallDisplayIcon={app}\icon.ico
OutputDir=..\dist
OutputBaseFilename={#Name}-Windows-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no
[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "pt"; MessagesFile: "compiler:Languages\Portuguese.isl"
Name: "nl"; MessagesFile: "compiler:Languages\Dutch.isl"
Name: "pl"; MessagesFile: "compiler:Languages\Polish.isl"
Name: "cs"; MessagesFile: "compiler:Languages\Czech.isl"
Name: "sv"; MessagesFile: "compiler:Languages\Swedish.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"
[Files]
Source: "..\dist\windows\*"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\desktop\assets\icon.ico"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Exe}"; IconFilename: "{app}\icon.ico"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Exe}"; IconFilename: "{app}\icon.ico"; Tasks: desktopicon
[Run]
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent
; Nach einem Update aus der App.
Filename: "{app}\{#Exe}"; Flags: nowait; Check: WizardSilent
