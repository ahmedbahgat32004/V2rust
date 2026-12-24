; The installer for V2RayRust.
;
; Why it exists: the zip is a folder a person can write to, and a program that
; runs from a folder the user can write to can be replaced by anything that can
; write there. Installed under Program Files the exe is admin-only to change, so
; a dropped file can no longer take the administrator token the app asks for.
;
; Built on the Windows runner by ISCC (see .github/workflows/ci.yml). The version
; comes in as /DAppVersion=1.228 so the file name and the Apps & features entry
; carry the same number the release does.
;
; What it does NOT do: it never touches %APPDATA%\V2RayRust. Servers, settings and
; traffic history live there, they survive an upgrade and an uninstall, and the
; uninstaller's own question says so.

#ifndef AppVersion
  #define AppVersion "0.0"
#endif
#define AppName "V2RayRust"
#define AppExe "V2RayRust.exe"
; The folder the packaging step assembles: the same files the zip carries.
#define StageDir "..\out\V2RayRust"

[Setup]
; A fixed AppId is what makes an upgrade an upgrade: a second install with the
; same id replaces the first one in place instead of appearing beside it.
AppId={{8E2C6B7A-3D14-4C9E-9C7B-2F5A1D6E4B90}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppName}
AppPublisherURL=https://github.com/ahmedbahgat32004/V2rust
DefaultDirName={autopf}\V2RayRust
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; per-machine, and admin: this is the whole point of the installer
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; the app's own icon, from the same .ico the exe carries
SetupIconFile=..\res\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename={#AppName}-{#AppVersion}-setup
OutputDir=.
; A running copy holds the exe and, when a tunnel is up, the adapter and the
; firewall session. Setup refuses rather than half-replacing a program that is
; running (see InitializeSetup).
CloseApplications=no
DisableWelcomePage=no

[Messages]
; The default asks whether to remove the program "and all of its components",
; which would read as a warning about the servers he typed in. They are not a
; component of the install and they are not removed.
ConfirmUninstall=This removes {#AppName} from this PC and deletes nothing else. Your servers, settings and traffic history stay in %APPDATA%\V2RayRust and are not touched, so installing again brings them back. Continue?

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "{#StageDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\sing-box.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\wintun.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\NOTICE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\Fix-Network.bat"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\SOURCE-COMMIT.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\LICENSE-*.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{commondesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
; The zip era left a Run entry pointing at a folder the user can write to, which
; is the hole the installer exists to close. It is deleted here, on the user who
; ran setup, and again on uninstall in case the app put it back.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#AppName}"; Flags: dontcreatekey deletevalue uninsdeletevalue

[Run]
; The logon task is deleted from [Code] below rather than from here: schtasks
; answers "cannot find the task" on a machine that never had one, and that exit
; code must not be able to fail an install or an uninstall.
Filename: "{app}\{#AppExe}"; Description: "Start {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Only what setup itself wrote. %APPDATA%\V2RayRust is deliberately absent: it is
; his data, not a component of the install.
Type: filesandordirs; Name: "{app}"

[Code]
// The other zip-era entry: a logon task created with schtasks, pointing at the
// same folder the user can write to. Deleted on install and again on uninstall,
// with the exit code deliberately ignored - "cannot find the task" is the answer
// on a machine that never had one, and it is not a failure.
procedure RemoveLogonTask();
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\schtasks.exe'),
       '/Delete /TN "{#AppName}" /F', '', SW_HIDE, ewWaitUntilTerminated,
       ResultCode);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    RemoveLogonTask();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RemoveLogonTask();
end;

// A copy that is running holds V2RayRust.exe, and with a tunnel up it also holds
// the adapter, the routes and the firewall session. Replacing the exe underneath
// it either fails halfway or leaves two copies fighting for one port, so setup
// stops and says what to do.
function AppIsRunning(): Boolean;
var
  ResultCode: Integer;
  TmpFile: String;
  Output: AnsiString;
begin
  Result := False;
  TmpFile := ExpandConstant('{tmp}\tasklist.txt');
  // tasklist writes to stdout, which Exec does not capture, so it is asked for
  // a file instead and the answer is read from that
  if Exec(ExpandConstant('{cmd}'),
          '/C ""{sys}\tasklist.exe" /FI ""IMAGENAME eq {#AppExe}"" /NH > "' + TmpFile + '""',
          '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    if LoadStringFromFile(TmpFile, Output) then
      Result := Pos('{#AppExe}', String(Output)) > 0;
    DeleteFile(TmpFile);
  end;
end;

function InitializeSetup(): Boolean;
begin
  Result := True;
  if AppIsRunning() then
  begin
    MsgBox('V2RayRust is running. Quit it first - and disconnect first if a tunnel is up, so the routes and the firewall filters come off cleanly - then run this setup again.', mbError, MB_OK);
    Result := False;
  end;
end;
