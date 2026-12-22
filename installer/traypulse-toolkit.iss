; TrayPulse Toolkit installer (Inno Setup 6).
; One progress bar, no wizard pages, no admin rights: installs per user, adds a
; Startup folder shortcut, then starts TrayPulse Toolkit.
; Build: ISCC /DAppVersion=X.Y.Z installer\traypulse-toolkit.iss  (after cargo build --release)
; ARM64: add /DArch=arm64, after cargo build --release --target aarch64-pc-windows-msvc.
; Both setups install to the same place under the same AppId, so either one
; upgrades the other.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef Arch
  #define Arch "x64"
#endif
#if Arch == "arm64"
  #define ExeDir "..\target\aarch64-pc-windows-msvc\release"
  #define ArchAllowed "arm64"
  #define SetupSuffix "-arm64"
#else
  #define ExeDir "..\target\release"
  #define ArchAllowed "x64compatible"
  #define SetupSuffix "-x64"
#endif

[Setup]
; Never change AppId: upgrades and the uninstaller find the install by it.
AppId={{AEA3F245-0D8B-4A42-99C5-0AF238AC9047}
AppName=TrayPulse Toolkit
AppVersion={#AppVersion}
AppPublisher=Rahim Alizada
AppPublisherURL=https://github.com/rahimalizada/traypulse-toolkit
AppSupportURL=https://github.com/rahimalizada/traypulse-toolkit/issues
; A fixed path keeps the tray icon GUIDs, and so the tray order, across upgrades.
DefaultDirName={localappdata}\Programs\TrayPulse Toolkit
PrivilegesRequired=lowest
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchAllowed}
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableFinishedPage=yes
; TrayPulse Toolkit is closed in [Code] instead, without a prompt.
CloseApplications=no
UninstallDisplayName=TrayPulse Toolkit
UninstallDisplayIcon={app}\traypulse-toolkit.exe
SetupIconFile=..\assets\traypulse-toolkit.ico
; Tells the shell icons changed, so an upgrade shows the new app icon at once.
ChangesAssociations=yes
OutputDir=..\target\installer
OutputBaseFilename=traypulse-toolkit-setup-v{#AppVersion}{#SetupSuffix}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#ExeDir}\traypulse-toolkit.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ExeDir}\traypulse-processes.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userstartup}\TrayPulse Toolkit"; Filename: "{app}\traypulse-toolkit.exe"
Name: "{userprograms}\TrayPulse Toolkit"; Filename: "{app}\traypulse-toolkit.exe"

[Registry]
; The app saves its settings here; only the uninstaller touches the key.
Root: HKCU; Subkey: "Software\TrayPulse Toolkit"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\traypulse-toolkit.exe"; Flags: nowait

[Code]
const
  WM_CLOSE = $0010;

{ Asks a running TrayPulse Toolkit to quit, so it removes its own tray icons; kills it
  if it has not quit after two seconds. }
procedure StopTrayPulse;
var
  Wnd: HWND;
  I, ResultCode: Integer;
begin
  Wnd := FindWindowByClassName('TrayPulseToolkit');
  if Wnd = 0 then
    Exit;
  PostMessage(Wnd, WM_CLOSE, 0, 0);
  for I := 1 to 20 do
  begin
    if FindWindowByClassName('TrayPulseToolkit') = 0 then
      Exit;
    Sleep(100);
  end;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im traypulse-toolkit.exe', '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopTrayPulse;
  Result := '';
end;

function InitializeUninstall(): Boolean;
var
  Wnd: HWND;
  ResultCode: Integer;
begin
  StopTrayPulse;
  { An open TrayPulse window would keep its files in use. 1 closes it even when it is set
    to hide. }
  Wnd := FindWindowByClassName('TrayPulseProcesses');
  if Wnd <> 0 then
  begin
    PostMessage(Wnd, WM_CLOSE, 1, 0);
    Sleep(1000);
  end;
  { After a crash the user's power settings are still saved in the key the uninstaller
    deletes: put them back first. }
  if Exec(ExpandConstant('{app}\traypulse-toolkit.exe'), '--restore-settings', '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode) and (ResultCode <> 0) and not UninstallSilent then
    MsgBox('TrayPulse Toolkit could not put your screen and sleep times back. ' +
      'Check them in Windows Settings, under Power.', mbInformation, MB_OK);
  Result := True;
end;

{ Files are kept unless the user says otherwise; a silent uninstall never asks. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data: String;
begin
  Data := ExpandConstant('{localappdata}\TrayPulse Toolkit');
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent and DirExists(Data) and
    (MsgBox('Also delete your History recordings, column layouts and lists?' + #13#10#13#10 +
    Data + #13#10#13#10 + 'A History folder you picked elsewhere is kept.',
    mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    DelTree(Data, True, True, True);
end;
