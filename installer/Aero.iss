#define AeroExe "..\target\release\aero.exe"
#define AeroVersion GetStringFileInfo(AeroExe, "ProductVersion")

[Setup]
AppId=Aero.Desktop
AppName=Aero
AppVersion={#AeroVersion}
DefaultDirName={localappdata}\Programs\Aero
DefaultGroupName=Aero
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\aero.ico
UninstallDisplayIcon={app}\aero.exe
OutputDir=..\target\installer
OutputBaseFilename=Aero-{#AeroVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Files]
Source: "{#AeroExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\LICENSE-TinyASR.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\assets\fonts\OFL-Inter.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\assets\fonts\OFL-JetBrainsMono.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\assets\fonts\LICENSE-Lucide.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{group}\Aero"; Filename: "{app}\aero.exe"; WorkingDir: "{app}"; AppUserModelID: "Aero.Desktop"

[Run]
Filename: "{app}\aero.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,Aero}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\aero.exe.aero-previous"
