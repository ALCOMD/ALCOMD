[Setup]
AppId={@APP_ID@
AppName=@APP_NAME@
AppVersion=@APP_VERSION@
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
UsePreviousTasks=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ShowLanguageDialog=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupMutex=Global\@FAMILY_NAME@.ProductSetup
CloseApplications=no
RestartApplications=no
ChangesEnvironment=yes
ChangesAssociations=yes
SetupLogging=yes
UninstallDisplayIcon={app}\runtime\@GUI_NAME@.exe
OutputBaseFilename=@FAMILY_NAME@_@APP_VERSION@_windows_x86_64_setup

@LANGUAGES@

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
@FILES@

[Icons]
Name: "{tmp}\product-start-menu"; Filename: "{app}\runtime\@GUI_NAME@.exe"; AppUserModelID: "@APP_AUMID@"; Flags: uninsneveruninstall
Name: "{tmp}\product-desktop"; Filename: "{app}\runtime\@GUI_NAME@.exe"; AppUserModelID: "@APP_AUMID@"; Tasks: desktopicon; Flags: uninsneveruninstall

[Run]
Filename: "{app}\runtime\@GUI_NAME@.exe"; WorkingDir: "{app}\runtime"; Description: "{cm:LaunchProgram,@APP_NAME@}"; Flags: postinstall nowait skipifsilent runasoriginaluser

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

function FileAttributes(Name: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function OpenWindowsFile(Name: String; Access, Share, Security, Disposition,
  Flags, Template: Cardinal): Integer;
  external 'CreateFileW@kernel32.dll stdcall';
function LockWindowsFile(Handle: Integer; Flags, Reserved, LowLength, HighLength: Cardinal;
  var Range: TLockRange): Boolean;
  external 'LockFileEx@kernel32.dll stdcall';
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

// Used only for opt-in data deletion, never to admit an installation directory.
function PlainDirectoryChain(Path: String; MayBeMissing: Boolean): Boolean;
var Parent: String; Attributes: Cardinal;
begin
  Result := False;
  while Path <> '' do begin
    Attributes := FileAttributes(Path);
    if Attributes = InvalidFileAttributes then begin
      if not MayBeMissing or not EntryIsMissing(Path) then Exit;
    end else if ((Attributes and FILE_ATTRIBUTE_DIRECTORY) = 0) or
      ((Attributes and FILE_ATTRIBUTE_REPARSE_POINT) <> 0) then Exit;
    Parent := ExtractFileDir(Path);
    if Path = Parent then Break;
    Path := Parent;
  end;
  Result := True;
end;

function LowerDigest(Value: String): Boolean;
var I: Integer;
begin
  Result := False;
  if Length(Value) <> 64 then Exit;
  for I := 1 to Length(Value) do
    if Pos(Value[I], '0123456789abcdef') = 0 then Exit;
  Result := True;
end;

function RegisteredRoot(var Root: String): Boolean;
begin
  Result := RegQueryStringValue(HKA64, UninstallKey, 'InstallLocation', Root) and (Root <> '');
  Root := RemoveBackslashUnlessRoot(Root);
end;

function InitializeSetup: Boolean;
var
  I, Choice, Status: Integer;
  UserInstalled, MachineInstalled: Boolean;
  Argument, Arguments: String;
begin
  Result := True;
  for I := 1 to ParamCount do begin
    Argument := ParamStr(I);
    if (CompareText(Argument, '/CURRENTUSER') = 0) or
      (CompareText(Argument, '/ALLUSERS') = 0) then Exit;
  end;

  // Inno's native mode dialog runs before its language dialog. At this
  // event the selected language is active and SetupMutex is not held yet.
  UserInstalled := RegKeyExists(HKCU64, UninstallKey);
  MachineInstalled := RegKeyExists(HKLM64, UninstallKey);
  if UserInstalled <> MachineInstalled then begin
    if UserInstalled then Exit;
  end else begin
    Choice := SuppressibleTaskDialogMsgBox(SetupMessage(msgPrivilegesRequiredOverrideInstruction),
      FmtMessage(SetupMessage(msgPrivilegesRequiredOverrideText2), ['@APP_NAME@']),
      mbInformation, MB_YESNOCANCEL, [SetupMessage(msgPrivilegesRequiredOverrideCurrentUserRecommended),
       SetupMessage(msgPrivilegesRequiredOverrideAllUsers)], IDNO, IDYES);
    if Choice <> IDNO then begin
      Result := Choice = IDYES;
      Exit;
    end;
  end;

  // ParamStr omits Inno's internal loader and elevation arguments.
  // The initial instance holds any fixed log open; the next uses its own log.
  Arguments := '';
  for I := 1 to ParamCount do begin
    Argument := ParamStr(I);
    if CompareText(Copy(Argument, 1, 5), '/LOG=') <> 0 then
      Arguments := Arguments + '"' + Argument + '" ';
  end;
  Arguments := Arguments + '/ALLUSERS /LANG=' + ActiveLanguage;
  Result := False;
  if not ExecAsOriginalUser(ExpandConstant('{srcexe}'), Arguments, GetCurrentDir,
    SW_SHOWNORMAL, ewWaitUntilTerminated, Status) then
    SuppressibleMsgBox(SysErrorMessage(Status), mbError, MB_OK, IDOK)
  else
    Log('All-users setup exited with code ' + IntToStr(Status));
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
      ExtractTemporaryFiles('{app}\runtime\@UPDATER_FILE@');
      ExtractTemporaryFiles('{app}\runtime\*.dll');
      WorkerDirectory := ExpandConstant('{tmp}\') + '{app}\runtime';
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
  Result := CustomMessage('InstallProgramsStillRunning') + Result;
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

@INTEGRATION_CODE@

@UNINSTALL_DATA_CODE@

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then begin
    InstallIntegration;
    ReleaseShutdown;
  end;
end;

procedure CurPageChanged(PageID: Integer);
begin
  if (PageID = wpFinished) and CliPathAvailable then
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
