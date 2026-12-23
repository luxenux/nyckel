; The Windows installer, made with Inno Setup 6.7 or later.   usage: iscc /DVersion=0.2.0 [/DCommit=SHA] packaging\windows\nyckel.iss
; It looks and asks like the app's own welcome: one question per screen, in type big enough to be the interface.
; packaging/installer.py draws the pictures. Where they can't be shown, such as in high contrast, Setup's own pages are.
#ifndef Version
  #error Pass the version with /DVersion=
#endif
#ifndef Commit
  #define Commit ""
#endif
#define Site "https://github.com/luxenux/nyckel"
#define Size Int((FileSize("..\..\target\release\nyckel.exe") + FileSize("..\..\target\THIRD-PARTY.txt")) / 1048576) + 8 ; with the uninstaller, rounded up
[Setup]
AppId={{A9EB3920-9017-456F-8CC8-B9A9660C7212}
AppName=Nyckel
AppVersion={#Version}
AppVerName=Nyckel {#Version}
AppPublisher=luxenux
AppPublisherURL={#Site}
AppSupportURL={#Site}/issues
AppUpdatesURL={#Site}/releases
AppCopyright=GPL-3.0-or-later
; What Windows shows under Properties, Details, before anyone runs it.
VersionInfoVersion={#Version}
VersionInfoDescription=Nyckel installer
VersionInfoOriginalFileName=Nyckel-Setup.exe
SourceDir=..\..
OutputDir=out
OutputBaseFilename=Nyckel-Setup
SetupIconFile=packaging\windows\nyckel.ico
UninstallDisplayIcon={app}\nyckel.exe
UninstallDisplayName=Nyckel
DefaultDirName={autopf}\Nyckel
DisableWelcomePage=no
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
; The first question, asked by Windows itself: just me, which needs no administrator, or everyone. A Nyckel that is already
; there is updated for whoever it was installed for, without asking.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dynamic
WizardImageFile=
WizardSmallImageFile=
WizardBackImageFile=packaging\windows\art\surface-light.png
WizardBackImageFileDynamicDark=packaging\windows\art\surface-dark.png

[Messages]
SetupWindowTitle=Install %1
PrivilegesRequiredOverrideTitle=Install Nyckel
PrivilegesRequiredOverrideInstruction=Who is it for?
PrivilegesRequiredOverrideText2=%1 can be yours alone, or for everyone who uses this computer. For everyone, Windows asks for an administrator.
PrivilegesRequiredOverrideCurrentUserRecommended=Just &me
PrivilegesRequiredOverrideAllUsers=&Everyone on this computer

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; First, because Setup has to unpack everything before a file to get at it.
Source: "packaging\windows\art\*"; Excludes: "surface-*"; Flags: dontcopy noencryption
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
const
  Edge = 48; { where every screen's text starts }

var
  Moulded: Boolean; { our own screens are up, rather than Setup's }
  Choosing, HasFont: Boolean;
  Shown: array of TControl; ShownOn: array of Integer; { every control of ours, and its page }
  Install, Choose, Back, Browse, Open, Shut: TBitmapButton;
  Shortcut: TNewCheckBox;
  Bars: array [0..2] of TBitmapImage; { the progress, drawn at three lengths so its ends stay round }

function AddFontResourceEx(Name: String; Flags, Reserved: Cardinal): Integer; external 'AddFontResourceExW@gdi32.dll stdcall setuponly';
function RemoveFontResourceEx(Name: String; Flags, Reserved: Cardinal): Boolean; external 'RemoveFontResourceExW@gdi32.dll stdcall setuponly';

function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;

function Asked(Name: String): Boolean;
var I: Integer;
begin
  Result := False; for I := 1 to ParamCount do if CompareText(ParamStr(I), Name) = 0 then Result := True;
end;

{ ---- the screens ---------------------------------------------------------------------------------- }
function Tone: String;
begin
  if IsDarkInstallMode then Result := 'dark' else Result := 'light';
end;

procedure Picture(Png: TPngImage; Name: String);
begin
  Name := Name + '-' + Tone + '.png'; ExtractTemporaryFile(Name); Png.LoadFromFile(ExpandConstant('{tmp}\') + Name);
end;

procedure Add(Page: Integer; C: TControl; X, Y: Integer);
var N: Integer;
begin
  C.Left := ScaleX(X); C.Top := ScaleY(Y); C.Visible := False;
  N := GetArrayLength(Shown); SetArrayLength(Shown, N + 1); SetArrayLength(ShownOn, N + 1); Shown[N] := C; ShownOn[N] := Page;
end;

{ Pictures are drawn at twice their size, with room around them for the shadow. }
function Image(Page: Integer; Name: String; X, Y, Room: Integer): TBitmapImage;
begin
  Result := TBitmapImage.Create(WizardForm); Result.Parent := WizardForm; Result.BackColor := clNone; Picture(Result.PngImage, Name);
  Result.Stretch := True; Result.Width := ScaleX(Result.PngImage.Width div 2); Result.Height := ScaleY(Result.PngImage.Height div 2); Add(Page, Result, X - Room, Y - Room);
end;

function Pill(Page: Integer; Name, Says: String; X, Y: Integer; Click: TNotifyEvent): TBitmapButton;
begin
  Result := TBitmapButton.Create(WizardForm); Result.Parent := WizardForm; Picture(Result.PngImage, Name); Result.Caption := Says;
  { Two pixels on each side belong to the frame that shows the keyboard's place. }
  Result.Stretch := True; Result.Width := ScaleX(Result.PngImage.Width div 2) + 4; Result.Height := ScaleY(Result.PngImage.Height div 2) + 4; Result.Cursor := crHand; Result.OnClick := Click; Add(Page, Result, X - 14, Y - 14);
end;

{ Where the next pill goes. Their shadows may not overlap, or one would paint over the other's. }
function After(B: TBitmapButton; X: Integer): Integer;
begin
  Result := X + B.PngImage.Width div 2 + 4;
end;

procedure Write(F: TFont; Size: Integer; Dark, Light: TColor);
begin
  if HasFont then F.Name := 'Nyckel Text'; F.Size := Size; if IsDarkInstallMode then F.Color := Dark else F.Color := Light;
end;

function Text(Page: Integer; Says: String; X, Y, Wide, Size: Integer): TNewStaticText;
begin
  Result := TNewStaticText.Create(WizardForm); Result.Parent := WizardForm; Result.AutoSize := False; Result.WordWrap := True; Result.Caption := Says; Result.Width := ScaleX(Wide);
  if Size > 10 then Write(Result.Font, Size, $FBF7F2, $221B11) else Write(Result.Font, Size, $D5CBC0, $53483E); Result.AdjustHeight; Add(Page, Result, X, Y);
end;

function Link(Page: Integer; Says: String; X, Y: Integer; Click: TNotifyEvent): TNewStaticText;
begin
  Result := Text(Page, Says, X, Y, 400, 9); Result.WordWrap := False; Result.AutoSize := True; Result.Cursor := crHand; Result.Font.Style := [fsUnderline]; Result.OnClick := Click;
end;

procedure GoNext(Sender: TObject);
begin
  WizardForm.NextButton.OnClick(WizardForm.NextButton);
end;
procedure GoInstall(Sender: TObject);
begin
  Choosing := WizardForm.CurPageID <> wpWelcome; GoNext(Sender);
end;
procedure GoChoose(Sender: TObject);
begin
  Choosing := True; GoNext(Sender);
end;
procedure GoBack(Sender: TObject);
begin
  WizardForm.BackButton.OnClick(WizardForm.BackButton);
end;
procedure GoBrowse(Sender: TObject);
begin
  WizardForm.DirBrowseButton.OnClick(WizardForm.DirBrowseButton);
end;
procedure GoShut(Sender: TObject);
begin
  WizardForm.RunList.Checked[0] := False; GoNext(Sender);
end;
procedure GoCheck(Sender: TObject);
var E: Integer;
begin
  ShellExecAsOriginalUser('open', '{#Site}#check-your-download', '', '', SW_SHOWNORMAL, ewNoWait, E);
end;

procedure Mould;
var Again: Boolean; I, X: Integer; Built: String;
begin
  ExtractTemporaryFile('text.ttf'); HasFont := AddFontResourceEx(ExpandConstant('{tmp}\text.ttf'), $10, 0) > 0;
  WizardForm.ClientWidth := ScaleX(700); WizardForm.ClientHeight := ScaleY(440); Again := WizardForm.PrevAppDir <> '';

  Image(wpWelcome, 'nyckel', Edge, 40, 34);
  Text(wpWelcome, 'Your own music, from your own server.', Edge, 262, 600, 14);
  if Again then Install := Pill(wpWelcome, 'update', 'Update', Edge, 306, @GoInstall) else Install := Pill(wpWelcome, 'install', 'Install', Edge, 306, @GoInstall);
  if not Again then Choose := Pill(wpWelcome, 'choose', 'Choose where', After(Install, Edge), 306, @GoChoose);
  Built := 'Version {#Version}'; if '{#Commit}' <> '' then Built := Built + ', built by GitHub from public code ({#Copy(Commit, 1, 7)}).' else Built := Built + ', a build of your own.';
  Text(wpWelcome, Built, Edge, 396, 440, 9); Link(wpWelcome, 'Check your download', 500, 396, @GoCheck);

  Image(wpSelectDir, 'where', Edge, 42, 26);
  WizardForm.DirEdit.Parent := WizardForm; WizardForm.DirEdit.Width := ScaleX(440); Write(WizardForm.DirEdit.Font, 11, $FBF7F2, $221B11); Add(wpSelectDir, WizardForm.DirEdit, Edge, 164);
  Browse := Pill(wpSelectDir, 'browse', 'Browse', 506, 157, @GoBrowse);
  Shortcut := TNewCheckBox.Create(WizardForm); Shortcut.Parent := WizardForm; Shortcut.Caption := 'Put a shortcut on the desktop'; Shortcut.Width := ScaleX(400); Shortcut.Height := ScaleY(24); Write(Shortcut.Font, 11, $FBF7F2, $221B11); Add(wpSelectDir, Shortcut, Edge, 212);
  Text(wpSelectDir, 'Needs {#Size} MB, all of it in this folder. You can remove it any time under Settings, Apps.', Edge, 252, 600, 9);

  Image(wpInstalling, 'working', Edge, 42, 26);
  Text(wpInstalling, 'Putting Nyckel in its place.', Edge, 262, 600, 14);
  Image(wpInstalling, 'groove', Edge, 312, 10); for I := 0 to 2 do Bars[I] := Image(wpInstalling, 'bar' + IntToStr(I), Edge, 312, 10);

  Image(wpFinished, 'done', Edge, 42, 26);
  if Again then Text(wpFinished, 'This is Nyckel {#Version} now.', Edge, 262, 600, 14) else Text(wpFinished, 'Open Nyckel and tell it where your music is.', Edge, 262, 600, 14);
  Open := Pill(wpFinished, 'open', 'Open Nyckel', Edge, 306, @GoNext); Shut := Pill(wpFinished, 'close', 'Close', After(Open, Edge), 306, @GoShut);
  X := After(Pill(wpSelectDir, 'install', 'Install', Edge, 306, @GoInstall), Edge); Back := Pill(wpSelectDir, 'back', 'Back', X, 306, @GoBack);
  Moulded := True;
end;

procedure InitializeWizard;
begin
  { Updates that nobody sees need no pictures. In high contrast and with /NOSTYLE Setup's own pages are easier to read. }
  if Asked('/VERYSILENT') or HighContrastActive or Asked('/NOSTYLE') then Exit;
  try Mould except Log('Setup''s own pages instead: ' + GetExceptionMessage) end;
end;

function Ours(Page: Integer): Boolean;
begin
  Result := Moulded and ((Page = wpWelcome) or (Page = wpSelectDir) or (Page = wpInstalling) or (Page = wpFinished) and not WizardForm.YesRadio.Visible);
end;

{ Setup's page for getting ready passes in a blink, unless it has something to say, such as which programs are in the way. }
function InPassing(Page: Integer): Boolean;
begin
  Result := Moulded and not WizardSilent and (Page = wpPreparing) and not WizardForm.PreparingLabel.Visible;
end;

function ShouldSkipPage(Page: Integer): Boolean;
begin
  { Setup only has a list of tasks to tick once it gets to their page, which "Where to?" stands in for. }
  if Moulded and Choosing and (Page = wpSelectTasks) and Shortcut.Checked then WizardSelectTasks('desktopicon');
  Result := Moulded and not WizardSilent and ((Page = wpSelectDir) and not Choosing or (Page = wpSelectTasks));
end;

procedure Aside(B: TNewButton; Away: Boolean);
begin
  { They still answer Enter and Esc from out there. }
  B.TabStop := not Away; if Away and (B.Top < 10000) then B.Top := B.Top + 20000 else if not Away and (B.Top > 10000) then B.Top := B.Top - 20000;
end;

procedure CurPageChanged(Page: Integer);
var I: Integer; O: Boolean;
begin
  if not Moulded or InPassing(Page) then Exit; O := Ours(Page);
  if Page = wpWelcome then Choosing := False; { also for who looked at "Where to?" and went back }
  WizardForm.OuterNotebook.Visible := not O; Aside(WizardForm.NextButton, O); Aside(WizardForm.BackButton, O); Aside(WizardForm.CancelButton, O);
  for I := 0 to GetArrayLength(Shown) - 1 do Shown[I].Visible := O and (ShownOn[I] = Page);
  if O and (Page = wpInstalling) then for I := 0 to 2 do Bars[I].Visible := False;
  if O then case Page of wpWelcome: WizardForm.ActiveControl := Install; wpSelectDir: WizardForm.ActiveControl := WizardForm.DirEdit; wpFinished: WizardForm.ActiveControl := Open; end;
end;

{ Enter always lands here. If another pill has the keyboard, it is that one's turn. }
function NextButtonClick(Page: Integer): Boolean;
begin
  Result := True; if not Ours(Page) or WizardSilent then Exit;
  case Page of
    wpWelcome: if (Choose <> nil) and Choose.Focused then Choosing := True;
    wpSelectDir: if Browse.Focused then begin Result := False; GoBrowse(nil) end else if Back.Focused then begin Result := False; GoBack(nil) end;
    wpFinished: if Shut.Focused then WizardForm.RunList.Checked[0] := False;
  end;
end;

procedure CancelButtonClick(Page: Integer; var Cancel, Confirm: Boolean);
begin
  { Nothing has happened yet on the first screens, so there is nothing to be sure about. }
  Confirm := not ((Page = wpWelcome) or (Page = wpSelectDir));
end;

procedure CurInstallProgressChanged(Now, All: Integer);
var I, W: Integer; Full: array [0..2] of Integer;
begin
  if not Moulded or (All <= 0) or (WizardForm.CurPageID <> wpInstalling) then Exit;
  for I := 0 to 2 do Full[I] := ScaleX(Bars[I].PngImage.Width div 2);
  W := Full[0] + Round((Full[2] - Full[0]) * (Now / All)); for I := 0 to 2 do begin Bars[I].Visible := (W <= Full[I]) and ((I = 0) or (W > Full[I - 1])); if Bars[I].Visible then Bars[I].Width := W end;
end;

{ Nyckel may still be open with nothing but its icon by the clock to show for it, and Windows keeps the files of an open program. }
procedure CurUninstallStepChanged(Step: TUninstallStep);
var W: HWND; I: Integer; Exe: String;
begin
  Exe := ExpandConstant('{app}\nyckel.exe'); if (Step <> usUninstall) or not FileExists(Exe) or DeleteFile(Exe) then Exit;
  W := FindWindowByClassName('NyckelTray'); if W = 0 then Exit; PostMessage(W, $10, 0, 0); { WM_CLOSE }
  for I := 1 to 60 do begin Sleep(100); if DeleteFile(Exe) then Exit end;
end;

procedure DeinitializeSetup;
begin
  if HasFont then RemoveFontResourceEx(ExpandConstant('{tmp}\text.ttf'), $10, 0);
end;
