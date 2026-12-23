; The Windows installer, made with Inno Setup.   usage: iscc /DVersion=0.2.0 packaging\windows\nyckel.iss
#ifndef Version
  #error Pass the version with /DVersion=
#endif
[Setup]
AppId={{A9EB3920-9017-456F-8CC8-B9A9660C7212}
AppName=Nyckel
AppVersion={#Version}
AppVerName=Nyckel {#Version}
AppPublisher=luxenux
AppPublisherURL=https://github.com/luxenux/nyckel
AppSupportURL=https://github.com/luxenux/nyckel/issues
VersionInfoVersion={#Version}
SourceDir=..\..
OutputDir=out
OutputBaseFilename=Nyckel-Setup
SetupIconFile=packaging\windows\nyckel.ico
UninstallDisplayIcon={app}\nyckel.exe
UninstallDisplayName=Nyckel
DefaultDirName={autopf}\Nyckel
DisableProgramGroupPage=yes
DisableDirPage=auto
; Installs for the person running it, so no administrator is needed. The first window offers everyone instead.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "target\release\nyckel.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; DestName: "License.txt"; Flags: ignoreversion
Source: "target\THIRD-PARTY.txt"; DestDir: "{app}"; DestName: "Third-party licenses.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Nyckel"; Filename: "{app}\nyckel.exe"; Comment: "Play the music on your own server"
Name: "{autodesktop}\Nyckel"; Filename: "{app}\nyckel.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\nyckel.exe"; Description: "{cm:LaunchProgram,Nyckel}"; Flags: nowait postinstall skipifsilent
; Nyckel passes /relaunch=1 when an update has to close it first.
Filename: "{app}\nyckel.exe"; Flags: nowait runasoriginaluser; Check: Relaunch

[UninstallDelete]
; The program an update replaced while it was running. Nyckel removes it at the next start; this is for when there is none.
Type: files; Name: "{app}\nyckel.old-*.exe"

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;
