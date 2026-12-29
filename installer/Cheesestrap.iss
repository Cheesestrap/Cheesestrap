; Cheesestrap installer. Build with: iscc installer\Cheesestrap.iss

#define MyAppName "Cheesestrap"
#define MyAppExe "Cheesestrap.exe"

; The version lives in Cargo.toml and is passed in as /DMyAppVersion=<v>.
#ifndef MyAppVersion
  #error no version given, run installer\build-release.ps1 instead of calling iscc by hand
#endif

[Setup]
AppId={{4C4F7B38-F25B-4B4C-8D62-11543D6A8F5D}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoVersion={#MyAppVersion}
AppPublisher=nenquen
DefaultDirName={autopf}\Cheesestrap
; roblox itself only comes as 64 bit, so there is nothing to launch elsewhere
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputDir=output
OutputBaseFilename=Cheesestrap-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; The self update runs this over the top of a live Cheesestrap, so let the
; installer close us instead of failing on a locked exe.
CloseApplications=yes
RestartApplications=no
WizardImageFile=wizard.bmp
WizardSmallImageFile=wizard-small.bmp
UninstallDisplayName=Cheesestrap
UninstallDisplayIcon={app}\{#MyAppExe}
AppPublisherURL=https://github.com/Cheesestrap/Cheesestrap
SetupIconFile=..\assets\icon.ico
DisableProgramGroupPage=yes

[Messages]
; what inno shows when ArchitecturesAllowed says no
WindowsVersionNotSupported=Cheesestrap needs 64-bit Windows, because Roblox no longer runs on 32-bit.

[Files]
Source: "..\target\release\{#MyAppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Cheesestrap"; Filename: "{app}\{#MyAppExe}"
Name: "{autodesktop}\Cheesestrap"; Filename: "{app}\{#MyAppExe}"; Tasks: desktopicon

[InstallDelete]
; the entry used to be spelled in lower case, and windows keeps the old spelling
; when a file is only written over
Type: files; Name: "{autoprograms}\cheesestrap.lnk"
; two early builds added a second entry for studio, it has its own page
Type: files; Name: "{autoprograms}\cheesestrap studio.lnk"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\clients"
Type: filesandordirs; Name: "{app}\logs"
Type: files; Name: "{app}\settings.json"
Type: filesandordirs; Name: "{localappdata}\Cheesestrap"
Type: files; Name: "{%TEMP}\cheesestrap-*"
Type: dirifempty; Name: "{app}"

[Tasks]
Name: desktopicon; Description: "Create a &desktop icon"; Flags: unchecked

[Run]
; The self update runs this silently, and skipifsilent would have swallowed
; the relaunch, so the app would stay closed after updating. No runas verb
; either, the installer is already elevated and it would only add a prompt.
Filename: "{app}\{#MyAppExe}"; Description: "Launch Cheesestrap"; Flags: nowait runascurrentuser

[Code]
procedure ForgetPlaceType(const Ext: String);
var
  Cls: String;
begin
  if RegQueryStringValue(HKCU, 'SOFTWARE\Classes\' + Ext, '', Cls) and (Cls = 'Roblox.Place') then
    RegDeleteKeyIncludingSubkeys(HKCU, 'SOFTWARE\Classes\' + Ext);
end;

function ProtoPointsToUs(const Proto: String): Boolean;
var
  Cmd: String;
begin
  Result := False;
  if RegQueryStringValue(
    HKCU, 'SOFTWARE\Classes\' + Proto + '\shell\open\command', '', Cmd)
  then
    Result := Pos(Lowercase(ExpandConstant('{app}')), Lowercase(Cmd)) = 2;
end;

procedure KillProcess(const Exe: String);
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM ' + Exe, '',
    SW_HIDE, ewWaitUntilTerminated, Code);
end;

{ After a game was started Cheesestrap stays around without a window for the
  discord presence. Nothing would close that one, and its exe would be locked. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  KillProcess('{#MyAppExe}');
  Sleep(500);
  Result := '';
end;

{ The clients live in our folder, so a running game would keep half of it on
  disk. Ask before closing one, a silent uninstall just goes ahead. }
function StudioRuns(): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{cmd}'),
    '/C tasklist /FI "IMAGENAME eq RobloxStudioBeta.exe" | find /I "RobloxStudioBeta"',
    '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ Studio may hold unsaved work, so that one is never closed for the user. }
function InitializeUninstall(): Boolean;
begin
  Result := True;
  while StudioRuns() do
    if SuppressibleMsgBox(
      'Roblox Studio is open. Save your work, close it and try again.',
      mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
    begin
      Result := False;
      Exit;
    end;
  if FindWindowByWindowName('Roblox') <> 0 then
    Result := SuppressibleMsgBox(
      'Roblox is running and has to be closed first. Close it and continue?',
      mbConfirmation, MB_YESNO, IDYES) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    KillProcess('{#MyAppExe}');
    KillProcess('RobloxPlayerBeta.exe');
    KillProcess('RobloxCrashHandler.exe');
    { a killed process lets go of its files a moment later }
    Sleep(1000);
  end;
  if CurUninstallStep = usPostUninstall then
  begin
    if ProtoPointsToUs('roblox') then
      RegDeleteKeyIncludingSubkeys(HKCU, 'SOFTWARE\Classes\roblox');
    if ProtoPointsToUs('roblox-player') then
      RegDeleteKeyIncludingSubkeys(HKCU, 'SOFTWARE\Classes\roblox-player');
    if ProtoPointsToUs('roblox-studio') then
      RegDeleteKeyIncludingSubkeys(HKCU, 'SOFTWARE\Classes\roblox-studio');
    if ProtoPointsToUs('roblox-studio-auth') then
      RegDeleteKeyIncludingSubkeys(HKCU, 'SOFTWARE\Classes\roblox-studio-auth');
    if ProtoPointsToUs('Roblox.Place') then
    begin
      ForgetPlaceType('.rbxl');
      ForgetPlaceType('.rbxlx');
      RegDeleteKeyIncludingSubkeys(HKCU, 'SOFTWARE\Classes\Roblox.Place');
    end;
  end;
end;
