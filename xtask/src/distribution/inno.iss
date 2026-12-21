[Setup]
AppId={@APP_ID@
AppName=@APP_NAME@
AppVersion=@APP_VERSION@
UninstallDisplayName=@APP_NAME@
AppPublisher=@APP_PUBLISHER@
AppPublisherURL=@HOMEPAGE_URL@
AppSupportURL=@HOMEPAGE_URL@
AppUpdatesURL=@HOMEPAGE_URL@
SetupIconFile=setup.ico
LicenseFile=LICENSE
WizardStyle=modern
VersionInfoCompany=@APP_PUBLISHER@
VersionInfoDescription=@APP_NAME@ Setup
VersionInfoProductName=@APP_NAME@
VersionInfoProductVersion=@FILE_VERSION@
VersionInfoProductTextVersion=@APP_VERSION@
VersionInfoVersion=@FILE_VERSION@
DefaultDirName={autopf}\@INSTALL_DIRECTORY@
DisableDirPage=auto
DirExistsWarning=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
UsePreviousAppDir=yes
UsePreviousPrivileges=yes
UsePreviousTasks=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupMutex=Global\@FAMILY_NAME@.ProductSetup
CloseApplications=no
RestartApplications=no
ChangesEnvironment=yes
ChangesAssociations=yes
SetupLogging=yes
Compression=lzma2/ultra
SolidCompression=yes
UninstallDisplayIcon={app}\@GUI_NAME@.exe
OutputBaseFilename=@FAMILY_NAME@_@APP_VERSION@_windows_x86_64_setup

@LANGUAGES@

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
@FILES@

[Icons]
Name: "{tmp}\product-start-menu"; Filename: "{app}\@GUI_NAME@.exe"; AppUserModelID: "@APP_AUMID@"; Flags: uninsneveruninstall
Name: "{tmp}\product-desktop"; Filename: "{app}\@GUI_NAME@.exe"; AppUserModelID: "@APP_AUMID@"; Tasks: desktopicon; Flags: uninsneveruninstall

[Run]
Filename: "{code:DefaultAppsUri}"; Description: "{cm:ChooseDefaults,@APP_NAME@}"; Flags: shellexec postinstall unchecked nowait skipifsilent runasoriginaluser; Check: ShortcutsReady
Filename: "{app}\@GUI_NAME@.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,@APP_NAME@}"; Flags: postinstall nowait skipifsilent runasoriginaluser; Check: ShortcutsReady

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\@APP_ID@_is1';
  IntegrationKey = 'Software\@APP_PUBLISHER@\@FAMILY_NAME@\InnoIntegration';
  InvalidFileAttributes = $FFFFFFFF;
  SharingViolation = 32;
  LockViolation = 33;

type
  TLockRange = record
    Internal, InternalHigh, Offset, OffsetHigh, EventHandle: Cardinal;
  end;

var
  NonEmptyDirectoryPage, CloseProgramsPage: TOutputMsgWizardPage;
  ShutdownHandle: Integer;
  ApprovedRoot, WorkerDirectory, WorkerDetails: String;
  CliPathAvailable: Boolean;
  ShortcutFailure: String;

function FileAttributes(Name: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function OpenWindowsFile(Name: String; Access, Share, Security, Disposition,
  Flags, Template: Cardinal): Integer;
  external 'CreateFileW@kernel32.dll stdcall';
function LockWindowsFile(Handle: Integer; Flags, Reserved, LowLength, HighLength: Cardinal;
  var Range: TLockRange): Boolean;
  external 'LockFileEx@kernel32.dll stdcall';
function UnlockWindowsFile(Handle: Integer; Reserved, LowLength, HighLength: Cardinal;
  var Range: TLockRange): Boolean;
  external 'UnlockFileEx@kernel32.dll stdcall';
function CloseWindowsHandle(Handle: Integer): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';
function ReadRegistryValueType(Root: Cardinal; Key, Name: String; Flags: Cardinal;
  var ValueType: Cardinal; Data: Integer; var Size: Cardinal): Integer;
  external 'RegGetValueW@advapi32.dll stdcall';
procedure NotifyAssociations(EventId, Flags, Item1, Item2: Cardinal);
  external 'SHChangeNotify@shell32.dll stdcall';

function EntryIsMissing(Path: String): Boolean;
begin
  Result := (FileAttributes(Path) = InvalidFileAttributes) and
    ((DLLGetLastError = 2) or (DLLGetLastError = 3));
end;

function PlainFile(Path: String): Boolean;
var Attributes: Cardinal;
begin
  Attributes := FileAttributes(Path);
  Result := (Attributes <> InvalidFileAttributes) and
    ((Attributes and (FILE_ATTRIBUTE_DIRECTORY or FILE_ATTRIBUTE_REPARSE_POINT)) = 0);
end;

function PlainFileMatches(Path, Digest: String): Boolean;
begin
  Result := False;
  if PlainFile(Path) then
    try
      Result := CompareText(GetSHA256OfFile(Path), Digest) = 0;
    except
      Log('Unable to read ' + Path + ': ' + GetExceptionMessage);
    end;
end;

function RegisteredRoot(var Root: String): Boolean;
begin
  Result := RegQueryStringValue(HKA64, UninstallKey, 'InstallLocation', Root) and (Root <> '');
  Root := RemoveBackslashUnlessRoot(Root);
end;

function RootOfWizard: String;
begin
  Result := RemoveBackslashUnlessRoot(WizardDirValue);
end;

procedure CaptureWorker(const Line: String; const ErrorOutput, FirstLine: Boolean);
begin
  Log(Line);
  if (Line <> '') and (Length(WorkerDetails) < 1000) then
    WorkerDetails := WorkerDetails + #13#10 + Copy(Line, 1, 200);
end;

function WorkerReady: Boolean;
begin
  Result := False;
  try
    if WorkerDirectory = '' then begin
      ExtractTemporaryFiles('{app}\@UPDATER_FILE@');
      ExtractTemporaryFiles('{app}\*.dll');
      WorkerDirectory := ExpandConstant('{tmp}\') + '{app}';
    end;
    Result := PlainFileMatches(WorkerDirectory + '\@UPDATER_FILE@', '@UPDATER_DIGEST@')@ROOT_WORKER_CHECKS@;
  except
    Log(GetExceptionMessage);
  end;
end;

function InspectContents(Root: String): Boolean;
var Status: Integer;
begin
  Result := WorkerReady and ExecAndLogOutput(WorkerDirectory + '\@UPDATER_FILE@',
    'windows-install-root --action inspect-contents --root ' + AddQuotes(Root), WorkerDirectory,
    SW_HIDE, ewWaitUntilTerminated, Status, @CaptureWorker) and (Status = 6);
end;

function DescribePrograms(Root: String): String;
var Status: Integer;
begin
  WorkerDetails := '';
  Result := '';
  if WorkerReady and ExecAndLogOutput(WorkerDirectory + '\@UPDATER_FILE@',
    'windows-install-root --action check-programs --root ' + AddQuotes(Root), WorkerDirectory,
    SW_HIDE, ewWaitUntilTerminated, Status, @CaptureWorker) and (Status = 6) then
    Result := WorkerDetails;
end;

function CheckChannels: String;
var Status: Integer; Args: String;
begin
  Result := CustomMessage('InstallInventoryUnavailable');
  if not WorkerReady then Exit;
  Args := 'check-install-conflicts --channel inno';
  if IsAdminInstallMode then Args := Args + ' --machine';
  if not ExecAsOriginalUser(WorkerDirectory + '\@UPDATER_FILE@', Args, WorkerDirectory,
    SW_HIDE, ewWaitUntilTerminated, Status) then begin
    Result := Result + #13#10 + SysErrorMessage(Status);
    Exit;
  end;
  case Status of
    0: Result := '';
    3: Result := CustomMessage('InstallConflict');
  end;
end;

procedure ReleaseShutdown;
begin
  if (ShutdownHandle <> 0) and (ShutdownHandle <> -1) then CloseWindowsHandle(ShutdownHandle);
  ShutdownHandle := 0;
  ApprovedRoot := '';
end;

function RequestShutdown(Root: String): String;
var Range: TLockRange; ErrorCode: Integer;
begin
  Result := '';
  if (ShutdownHandle <> 0) and (ShutdownHandle <> -1) then Exit;
  // Share read and delete. The locked, delete-on-close marker is not a persistent state machine.
  ShutdownHandle := OpenWindowsFile(Root + '\@UNINSTALL_REQUEST@', $80010000, 5, 0, 1, $04200000, 0);
  if ShutdownHandle <> -1 then begin
    Range.Internal := 0; Range.InternalHigh := 0; Range.Offset := 0;
    Range.OffsetHigh := 0; Range.EventHandle := 0;
    if LockWindowsFile(ShutdownHandle, 3, 0, 1, 0, Range) then Exit;
  end;
  ErrorCode := DLLGetLastError;
  ReleaseShutdown;
  Result := SysErrorMessage(ErrorCode);
end;

procedure CheckProgramFile(Root, Relative: String; var Busy: String);
var Path: String; Handle, ErrorCode: Integer;
begin
  Path := Root + '\' + Relative;
  if not PlainFile(Path) then Exit;
  // When an executable is mapped, Windows refuses an ordinary write open.
  // This does not write anything. Other errors remain for native file handling.
  Handle := OpenWindowsFile(Path, $40000000, 7, 0, 3, $00200000, 0);
  if Handle <> -1 then begin
    CloseWindowsHandle(Handle);
    Exit;
  end;
  ErrorCode := DLLGetLastError;
  if (ErrorCode = SharingViolation) or (ErrorCode = LockViolation) then
    Busy := Busy + #13#10 + Relative + ': ' + SysErrorMessage(ErrorCode);
end;

function BusyPrograms(Root: String): String;
begin
  Result := '';
@CHECK_PROGRAMS@
end;

// Core holds a shared byte per pending PID beyond the signed payload. Probe
// whole ranges first so cost depends on the backend count, not the PID values.
// These hints are display-only. They never select a process to stop or launch.
procedure FindPendingBackends(Handle: Integer; First, Count: Cardinal;
  var Details: String; var Probes: Integer);
var Range: TLockRange; Half: Cardinal;
begin
  if (Probes <= 0) or (Length(Details) >= 600) then Exit;
  Probes := Probes - 1;
  Range.Internal := 0; Range.InternalHigh := 0; Range.EventHandle := 0;
  Range.OffsetHigh := @PENDING_BACKEND_RANGE@; Range.Offset := First;
  if LockWindowsFile(Handle, 3, 0, Count, 0, Range) then begin
    UnlockWindowsFile(Handle, 0, Count, 0, Range);
    Exit;
  end;
  if DLLGetLastError <> LockViolation then Exit;
  if Count = 1 then begin
    Details := Details + #13#10 + CustomMessage('PendingExtension') + ' (PID ' + IntToStr(First) + ')';
    Exit;
  end;
  Half := Count div 2;
  FindPendingBackends(Handle, First, Half, Details, Probes);
  FindPendingBackends(Handle, First + Half, Half, Details, Probes);
end;

function PendingBackends(Root: String): String;
var Path: String; Handle, Probes: Integer;
begin
  Result := '';
  Path := Root + '\@PAYLOAD_MANIFEST@';
  if not PlainFile(Path) then Exit;
  Handle := OpenWindowsFile(Path, $80000000, 7, 0, 3, $00200000, 0);
  if Handle = -1 then Exit;
  try
    Probes := 1024;
    FindPendingBackends(Handle, 0, $80000000, Result, Probes);
    FindPendingBackends(Handle, $80000000, $80000000, Result, Probes);
  finally
    CloseWindowsHandle(Handle);
  end;
end;

function ClosePrograms(Root: String): String;
var I: Integer;
begin
  Result := RequestShutdown(Root);
  if Result <> '' then begin
    // Do not turn failure to create an advisory shutdown marker into an
    // admission check. Native Setup/Uninstall owns actual file-operation errors.
    Log('Could not signal ALCOMD shutdown: ' + Result);
    Result := BusyPrograms(Root);
    if Result <> '' then Result := CustomMessage('InstallProgramsStillRunning') + Result;
    Exit;
  end;
  for I := 1 to 40 do begin
    Result := BusyPrograms(Root);
    if Result = '' then Exit;
    Sleep(100);
  end;
  Result := CustomMessage('InstallProgramsStillRunning') + Result + PendingBackends(Root);
end;

function SkipDirectoryNotice(Page: TWizardPage): Boolean;
var Registered: String;
begin
  Result := WizardSilent or RegisteredRoot(Registered) or not InspectContents(RootOfWizard);
end;

procedure EnterDirectoryNotice(Page: TWizardPage);
begin
  NonEmptyDirectoryPage.MsgLabel.Caption := FmtMessage(CustomMessage('NonEmptyInstallRootNotice'), [RootOfWizard]);
  WizardForm.AdjustLabelHeight(NonEmptyDirectoryPage.MsgLabel);
end;

function SkipClosePrograms(Page: TWizardPage): Boolean;
var Registered: String;
begin
  Result := WizardSilent or not RegisteredRoot(Registered) or not DirExists(Registered);
end;

procedure EnterClosePrograms(Page: TWizardPage);
begin
  CloseProgramsPage.MsgLabel.Caption := CustomMessage('InstallCloseProgramsNotice') + BusyPrograms(RootOfWizard);
  WizardForm.AdjustLabelHeight(CloseProgramsPage.MsgLabel);
end;

function AdvanceClosePrograms(Page: TWizardPage): Boolean;
var ErrorText: String;
begin
  CloseProgramsPage.MsgLabel.Caption := CustomMessage('InstallClosingPrograms');
  WizardForm.Update;
  ErrorText := ClosePrograms(RootOfWizard);
  Result := ErrorText = '';
  if Result then ApprovedRoot := RootOfWizard else begin
    CloseProgramsPage.MsgLabel.Caption := ErrorText + DescribePrograms(RootOfWizard);
    WizardForm.AdjustLabelHeight(CloseProgramsPage.MsgLabel);
  end;
end;

procedure InitializeWizard;
begin
  NonEmptyDirectoryPage := CreateOutputMsgPage(wpSelectDir, SetupMessage(msgWizardSelectDir), '', '');
  NonEmptyDirectoryPage.OnShouldSkipPage := @SkipDirectoryNotice;
  NonEmptyDirectoryPage.OnActivate := @EnterDirectoryNotice;
  CloseProgramsPage := CreateOutputMsgPage(NonEmptyDirectoryPage.ID, CustomMessage('UninstallCloseProgramsTitle'), '', '');
  CloseProgramsPage.OnShouldSkipPage := @SkipClosePrograms;
  CloseProgramsPage.OnActivate := @EnterClosePrograms;
  CloseProgramsPage.OnNextButtonClick := @AdvanceClosePrograms;
end;

function BackButtonClick(CurPageID: Integer): Boolean;
begin
  ReleaseShutdown;
  Result := True;
end;

@WEBVIEW2_CODE@

@INTEGRATION_CODE@

function PrepareToInstall(var NeedsRestart: Boolean): String;
var Registered: String;
begin
  Result := CheckChannels;
  if Result <> '' then Exit;
  if RegisteredRoot(Registered) and (CompareText(Registered, RootOfWizard) <> 0) then begin
    Result := FmtMessage(CustomMessage('KeepInstalledDirectory'), [Registered]);
    Exit;
  end;
  Result := CheckWebView2;
  if Result <> '' then Exit;
  if DirExists(RootOfWizard) and RegKeyExists(HKA64, UninstallKey) and
    (CompareText(ApprovedRoot, RootOfWizard) <> 0) then Result := ClosePrograms(RootOfWizard);
end;

function ShortcutsReady: Boolean;
begin
  Result := ShortcutFailure = '';
end;

function GetCustomSetupExitCode: Integer;
begin
  if ShortcutsReady then Result := 0 else Result := 10;
end;

@UNINSTALL_DATA_CODE@

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then begin
    try
      InstallIntegration;
    finally
      ReleaseShutdown;
    end;
    if not ShortcutsReady then Log(ShortcutFailure);
  end;
end;

function DefaultAppsUri(Param: String): String;
begin
  if IsAdminInstallMode then
    Result := 'ms-settings:defaultapps?registeredAppMachine=@BUNDLE_ID@'
  else
    Result := 'ms-settings:defaultapps?registeredAppUser=@BUNDLE_ID@';
end;

procedure CurPageChanged(PageID: Integer);
begin
  if PageID <> wpFinished then Exit;
  if not ShortcutsReady then begin
    WizardForm.FinishedHeadingLabel.Caption := CustomMessage('ShortcutFailureTitle');
    WizardForm.FinishedLabel.Caption := ShortcutFailure;
    WizardForm.RunList.Visible := False;
  end else if CliPathAvailable then
    WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10 +
      CustomMessage('CliPathRefresh');
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var Root, ErrorText: String;
begin
  Root := RemoveBackslashUnlessRoot(ExpandConstant('{app}'));
  if Step = usUninstall then begin
    if DirExists(Root) then begin
      if not UninstallSilent and not ShowUninstallProgramStep(CustomMessage('UninstallCloseProgramsNotice') + BusyPrograms(Root)) then Abort;
      repeat
        ErrorText := ClosePrograms(Root);
        if ErrorText = '' then Break;
        if UninstallSilent or not ShowUninstallProgramStep(ErrorText) then Abort;
      until False;
    end;
    if RemoveLocalData and not StageCleanupWorker(Root) then begin
      SuppressibleMsgBox(CustomMessage('CleanupWorkerFailed'), mbError, MB_OK, IDOK);
      Abort;
    end;
    RemoveIntegration;
  end else if Step = usPostUninstall then begin
    if RemoveLocalData then FinishLocalDataCleanup;
    ReleaseShutdown;
    RemoveDir(Root);
  end;
end;

procedure DeinitializeSetup;
begin
  ReleaseShutdown;
end;

procedure DeinitializeUninstall;
begin
  ReleaseShutdown;
end;
