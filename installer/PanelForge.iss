; PanelForge one-click installer (Inno Setup 6). Built by scripts\package.ps1, which passes:
;   /DAppVersion=0.1.0  /DSrc=<dist\PanelForge>  /DPawnIO=<PawnIO_setup.exe>
; SPEC "One-click install": no wizard pages, one UAC prompt, installs, sets autostart, starts.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef Src
  #define Src "..\dist\PanelForge"
#endif
#ifndef PawnIO
  #define PawnIO "..\target\downloads\PawnIO_setup.exe"
#endif

[Setup]
AppId={{6C1F5A0E-2B7D-4E8A-9C3F-5D0B8A7E4F21}
AppName=PanelForge
AppVersion={#AppVersion}
AppVerName=PanelForge {#AppVersion}
AppCopyright=Copyright (C) 2026 PanelForge contributors. GPL-3.0-or-later
VersionInfoVersion={#AppVersion}
VersionInfoProductName=PanelForge
VersionInfoProductVersion={#AppVersion}
VersionInfoDescription=PanelForge Setup
AppPublisher=PanelForge contributors
; AppPublisherURL=<add the GitHub repo URL once it exists>
DefaultDirName={autopf}\PanelForge
SetupIconFile=..\branding\panelforge.ico
UninstallDisplayIcon={app}\panelforge.ico
OutputBaseFilename=PanelForge-Setup
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; one click: no welcome / folder / group / ready / finished pages, just a progress bar
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableFinishedPage=yes
CloseApplications=force
RestartApplications=no
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
SetupLogging=yes

[Files]
Source: "{#Src}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#PawnIO}"; DestDir: "{tmp}"; Flags: deleteafterinstall; Check: not PawnIOInstalled

[Icons]
; Starts the logon task, so PanelForge gets admin rights without a UAC prompt.
Name: "{autoprograms}\PanelForge"; Filename: "{sys}\schtasks.exe"; Parameters: "/Run /TN PanelForge"; IconFilename: "{app}\panelforge.ico"; Flags: runminimized

[Run]
; PawnIO kernel driver: LibreHardwareMonitor 0.9.5+ needs it for CPU temps, fans and RAM.
Filename: "{tmp}\PawnIO_setup.exe"; Parameters: "-install -silent"; StatusMsg: "Installing the PawnIO hardware driver..."; Flags: waituntilterminated; Check: not PawnIOInstalled
Filename: "{app}\panelforge.exe"; Parameters: "--install-task"; StatusMsg: "Setting up autostart..."; Flags: runhidden waituntilterminated
Filename: "{sys}\schtasks.exe"; Parameters: "/Run /TN PanelForge"; Flags: runhidden nowait

[Code]
function PawnIOInstalled: Boolean;
begin
  Result := RegKeyExists(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO');
end;

// Processes running from our own install folder (matched by full path, so a dev copy or
// another app's PresentMon is never touched). Kill=True force-ends them.
function AppProcs(Kill: Boolean): Integer;
var
  Locator, WMI, Procs, P: Variant;
  I: Integer;
  Dir, Path: String;
begin
  Result := 0;
  Dir := Lowercase(AddBackslash(ExpandConstant('{app}')));
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    WMI := Locator.ConnectServer('.', 'root\CIMV2');
    Procs := WMI.ExecQuery('SELECT ProcessId, ExecutablePath FROM Win32_Process WHERE ' +
      'Name=''panelforge.exe'' OR Name=''PanelForgeLhm.exe'' OR Name=''PresentMon.exe''');
    for I := 0 to Procs.Count - 1 do
    begin
      P := Procs.ItemIndex(I);
      Path := '';
      if not VarIsNull(P.ExecutablePath) then
        Path := P.ExecutablePath;
      if Pos(Dir, Lowercase(Path)) = 1 then
      begin
        Result := Result + 1;
        if Kill then
        begin
          Log('Force-ending ' + Path);
          P.Terminate();
        end;
      end;
    end;
  except
    Log('Process check failed: ' + GetExceptionMessage);
  end;
end;

// End the logon task's copy and wait until our processes are gone (the LHM helper exits by
// itself once panelforge's pipe closes); force-end only our own leftovers after 5 s.
procedure StopApp;
var
  Code, I: Integer;
begin
  Exec(ExpandConstant('{sys}\schtasks.exe'), '/End /TN PanelForge', '', SW_HIDE, ewWaitUntilTerminated, Code);
  for I := 1 to 20 do
  begin
    if AppProcs(False) = 0 then
      exit;
    Sleep(250);
  end;
  AppProcs(True);
  Sleep(500);
end;

// Upgrade: stop the running copy so its files can be replaced.
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopApp;
  Result := '';
end;

function HasSubDirs(Dir: String): Boolean;
var
  F: TFindRec;
begin
  Result := False;
  if FindFirst(AddBackslash(Dir) + '*', F) then
  try
    repeat
      if (F.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0) and (F.Name <> '.') and (F.Name <> '..') then
        Result := True;
    until Result or not FindNext(F);
  finally
    FindClose(F);
  end;
end;

// Theme folders the user added to {app}\themes (ours are already deleted by now) move to
// %APPDATA%\PanelForge\themes so one question covers both places.
procedure MoveLeftoverThemes(Dest: String);
var
  F: TFindRec;
  Src: String;
begin
  Src := ExpandConstant('{app}\themes\');
  if FindFirst(Src + '*', F) then
  try
    repeat
      if (F.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0) and (F.Name <> '.') and (F.Name <> '..') then
      begin
        ForceDirectories(Dest);
        RenameFile(Src + F.Name, AddBackslash(Dest) + F.Name);
      end;
    until not FindNext(F);
  finally
    FindClose(F);
  end;
end;

procedure DeleteAllBut(Dir, Keep: String);
var
  F: TFindRec;
begin
  if FindFirst(AddBackslash(Dir) + '*', F) then
  try
    repeat
      if (F.Name <> '.') and (F.Name <> '..') and (CompareText(F.Name, Keep) <> 0) then
      begin
        if F.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0 then
          DelTree(AddBackslash(Dir) + F.Name, True, True, True)
        else
          DeleteFile(AddBackslash(Dir) + F.Name);
      end;
    until not FindNext(F);
  finally
    FindClose(F);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data, Themes: String;
  Keep: Boolean;
  Code: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    // before any file is deleted. PawnIO stays installed: other tools share it.
    StopApp;
    Exec(ExpandConstant('{app}\panelforge.exe'), '--uninstall-task', '', SW_HIDE, ewWaitUntilTerminated, Code);
  end;
  if CurUninstallStep <> usPostUninstall then
    exit;
  Data := ExpandConstant('{userappdata}\PanelForge');
  Themes := Data + '\themes';
  MoveLeftoverThemes(Themes);
  Keep := False;
  if HasSubDirs(Themes) then
  begin
    // Silent uninstall (upgrades, winget): never delete the user's own work.
    Keep := UninstallSilent() or (MsgBox('Keep the themes you made?' + #13#10#13#10 +
      'Yes keeps them in ' + Themes + '.' + #13#10 + 'No deletes them too.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON1) = IDYES);
  end;
  if Keep then
    DeleteAllBut(Data, 'themes')
  else
    DelTree(Data, True, True, True);
  // only ever our own folder, even if someone installed with /DIR=
  if CompareText(ExtractFileName(RemoveBackslash(ExpandConstant('{app}'))), 'PanelForge') = 0 then
    DelTree(ExpandConstant('{app}'), True, True, True);
end;
