; Installateur Windows de Git Medulla (Inno Setup 6), construit par .github/workflows/compilation.yml :
;   iscc /DAppVersion=0.1.0 installateur\GitMedulla.iss
; Par utilisateur, sans droits d'administrateur : la mise à jour depuis l'app fonctionne alors.
; Les réglages et les copies de secours sont ailleurs (%APPDATA% et %LOCALAPPDATA%\Git Medulla) : ni une mise à jour
; ni une désinstallation n'y touchent.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{C0A3F6D2-5B1E-4E0B-9C57-7D2E8F41A6B3}
AppName=Git Medulla
AppVersion={#AppVersion}
AppVerName=Git Medulla {#AppVersion}
AppPublisher=NOIREL Dorian
AppPublisherURL=https://github.com/RustyGithubb/Git-Medulla
DefaultDirName={autopf}\Git Medulla
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\sortie
OutputBaseFilename=git-medulla-{#AppVersion}-installateur
SetupIconFile=..\crates\hub-app\assets\logo.ico
UninstallDisplayIcon={app}\git-medulla.exe
UninstallDisplayName=Git Medulla
LicenseFile=..\LICENSE
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ShowLanguageDialog=auto

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\git-medulla\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Git Medulla"; Filename: "{app}\git-medulla.exe"
Name: "{autodesktop}\Git Medulla"; Filename: "{app}\git-medulla.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\git-medulla.exe"; Description: "{cm:LaunchProgram,Git Medulla}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Laissés par une mise à jour depuis l'app.
Type: files; Name: "{app}\.*.ancien"
