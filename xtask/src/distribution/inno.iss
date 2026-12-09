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
DefaultDirName={code:DefaultProductRoot}
DisableDirPage=no
DirExistsWarning=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousPrivileges=no
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupMutex=Global\@FAMILY_NAME@.ProductSetup
CloseApplications=no
RestartApplications=no
ChangesEnvironment=yes
SetupLogging=yes
UninstallDisplayIcon={app}\runtime\@APP_VERSION@\@GUI_NAME@.exe
Uninstallable=not IsRepairInstallation
OutputBaseFilename=@FAMILY_NAME@_@APP_VERSION@_windows_x86_64_setup

@LANGUAGES@

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Check: OfferDesktopIcon

[Files]
@FILES@
Source: "active-runtime-v1"; DestDir: "{app}"; Flags: ignoreversion uninsneveruninstall; Check: IsInitialActivation

[Icons]
Name: "{tmp}\candidate-start-menu"; Filename: "{app}\runtime\@APP_VERSION@\@GUI_NAME@.exe"; AppUserModelID: "@APP_AUMID@"; Flags: createonlyiffileexists uninsneveruninstall; Check: CreateStartMenuIcon
Name: "{tmp}\candidate-desktop"; Filename: "{app}\runtime\@APP_VERSION@\@GUI_NAME@.exe"; AppUserModelID: "@APP_AUMID@"; Flags: createonlyiffileexists uninsneveruninstall; Check: CreateDesktopIcon

[Run]
Filename: "{app}\runtime\@APP_VERSION@\@GUI_NAME@.exe"; WorkingDir: "{app}\runtime\@APP_VERSION@"; Description: "{cm:LaunchProgram,@APP_NAME@}"; Flags: postinstall nowait skipifsilent runasoriginaluser; Check: CanLaunchInstalledGui

[Registry]
@ASSOCIATION_REGISTRY@

[UninstallDelete]
@UNINSTALL_FILES@

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\@APP_ID@_is1';
  UserScopeLocatorKey = 'Software\@APP_PUBLISHER@\@FAMILY_NAME@\WindowsInstaller';
  RootLocator = '.@INSTALL_DIRECTORY@-install-root-v1';
  RootUninstallGuard = '.@INSTALL_DIRECTORY@-uninstall-root-v1';
  ActiveRuntime = 'active-runtime-v1';
  UpdateIntent = 'update-intent-v1';
  ScopeTransition = 'scope-transition-v1';
  ScopeDestinationPrepared = 'scope-destination-v1';
  ScopeDestinationCommit = 'scope-destination-commit-v1';
  ShortcutSnapshot = 'previous-start-menu-v1';
  DesktopSnapshot = 'previous-desktop-v1';
  UpdateInstalled = 'installed-v1';
  PreviousShortcutFile = 'previous-start-menu.lnk';
  CandidateShortcutFile = 'candidate-start-menu.lnk';
  PreviousDesktopFile = 'previous-desktop.lnk';
  CandidateDesktopFile = 'candidate-desktop.lnk';
  MissingFile = 2;
  MissingPath = 3;
  LockViolation = 33;
  FixedDrive = 3;
  InvalidFileAttributes = $FFFFFFFF;
  ReplaceExisting = 1;
  WriteThrough = 8;
  UserEnvironment = 'Environment';
  MachineEnvironment = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';
  // These claims live in the reserved root and survive loss of the stock Inno key.
  CliPathReceipt = 'cli-path-owner-v1';
  StartMenuReceipt = 'start-menu-owner-v1';
  DesktopReceipt = 'desktop-owner-v1';
  ProductProtocolKey = 'Software\Classes\@URI_SCHEME@';
  ProductProtocolOwner = '@FAMILY_NAME@.InstallationRoot';
  ProductProtocolDescription = 'URL:@APP_NAME@ protocol';
  StringValue = 1;
  ExpandStringValue = 2;
  ReadEnvironmentString = $10000006;
  KeyQueryValue = 1;
  Registry64BitView = $0100;
  IncompleteInstallation = 9;

type
  TLeaseRange = record
    Internal, InternalHigh, Offset, OffsetHigh, EventHandle: Cardinal;
  end;

var
  ProgramLease: Integer;
  NonEmptyDirectoryPage: TOutputMsgWizardPage;
  InstallPreparationPage: TOutputMsgWizardPage;
  InstallShutdownApprovedRoot: String;
  CommittingUpdate, UpdateEntriesReady, Repairing, RebuildUninstallRegistration: Boolean;
  OfflineUpdate: Boolean;
  ConvertingScope, ScopeSourceRetired: Boolean;
  InstallationIncomplete, InstalledCliPathAvailable: Boolean;
  PreviousVersion, PreviousDigest, UpdateJournal, UpdateStage: String;
  PreviousShortcut, PreviousDesktop, RepairStage: String;
  ScopeStage, ScopeSourceRoot, ScopeSourceVersion, ScopeSourceDigest, ScopeUninstaller: String;
  ScopeDestination, ScopeRequester, ScopePlanArguments, ScopePlanDigest: String;
  ScopeDestinationIntent: String;
  RetiredUninstallDigest: String;
  UninstallScopePlan: String;
  InstallRootWorker: String;
  UninstallRootGuardPath: String;

function OpenLeaseFile(FileName: String; Access, Share: Cardinal; Security: Integer;
  Disposition, Flags: Cardinal; Template: Integer): Integer;
  external 'CreateFileW@kernel32.dll stdcall';

function TryLockLease(Handle: Integer; Flags, Reserved, LengthLow, LengthHigh: Cardinal;
  var Range: TLeaseRange): Boolean;
  external 'LockFileEx@kernel32.dll stdcall';

function CloseKernelHandle(Handle: Integer): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function FlushFile(Handle: Integer): Boolean;
  external 'FlushFileBuffers@kernel32.dll stdcall';

function PublishFile(Source, Destination: String; Flags: Cardinal): Boolean;
  external 'MoveFileExW@kernel32.dll stdcall';

function GetAttributes(FileName: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall';

function GetDriveType(Root: String): Cardinal;
  external 'GetDriveTypeW@kernel32.dll stdcall';

function ReadRegistryValueType(Root: Cardinal; Key, Name: String; Flags: Cardinal;
  var ValueType: Cardinal; Data: Integer; var Size: Cardinal): Integer;
  external 'RegGetValueW@advapi32.dll stdcall';

function OpenRegistryKey(Root: Cardinal; Key: String; Options, Access: Cardinal;
  var Handle: Cardinal): Integer;
  external 'RegOpenKeyExW@advapi32.dll stdcall';

function FlushRegistryKey(Handle: Cardinal): Integer;
  external 'RegFlushKey@advapi32.dll stdcall';

function CloseRegistryKey(Handle: Cardinal): Integer;
  external 'RegCloseKey@advapi32.dll stdcall';

function MissingEntry(Error: Integer): Boolean;
begin
  Result := (Error = MissingFile) or (Error = MissingPath);
end;

function EntryIsMissing(Path: String): Boolean;
begin
  Result := (GetAttributes(Path) = InvalidFileAttributes) and MissingEntry(DLLGetLastError);
end;

function PlainFile(Path: String): Boolean;
var
  Attributes: Cardinal;
begin
  Attributes := GetAttributes(Path);
  Result := (Attributes <> InvalidFileAttributes) and
    (Attributes and (FILE_ATTRIBUTE_DIRECTORY or FILE_ATTRIBUTE_REPARSE_POINT) = 0);
end;

@WEBVIEW2_CODE@

function RecordBytes(Path: String; MaxSize: Integer; var Bytes: AnsiString): Boolean;
var
  Size: Int64;
begin
  Result := PlainFile(Path) and FileSize64(Path, Size) and (Size > 0) and
    (Size <= MaxSize) and LoadStringFromFile(Path, Bytes) and (Length(Bytes) = Size);
end;

function RecordText(Path: String; MaxSize: Integer; var Content: String): Boolean;
var
  Bytes: AnsiString;
begin
  Result := RecordBytes(Path, MaxSize, Bytes);
  if Result then
    Content := String(Bytes);
end;

function RecordMatches(Path, Expected: String): Boolean;
var
  Content: String;
begin
  Result := RecordText(Path, Length(Expected), Content) and (Content = Expected);
end;

function SyncPlainFile(Path: String): Boolean;
var
  Handle: Integer;
begin
  Result := False;
  if not PlainFile(Path) then
    Exit;
  // GENERIC_WRITE, FILE_SHARE_READ, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT.
  Handle := OpenLeaseFile(Path, $40000000, 1, 0, 3, $00200000, 0);
  if Handle = -1 then
    Exit;
  try
    Result := FlushFile(Handle);
  finally
    CloseKernelHandle(Handle);
  end;
end;

function StageRecord(Path: String; Bytes: AnsiString): String;
begin
  Result := GenerateUniqueName(AddBackslash(ExtractFileDir(Path)), '.tmp');
  if (Result <> '') and (not SaveStringToFile(Result, Bytes, False) or not SyncPlainFile(Result)) then begin
    DeleteFile(Result);
    Result := '';
  end;
end;

function PublishRecord(Path, Content: String): Boolean;
var
  Temporary: String;
begin
  Result := RecordMatches(Path, Content);
  if Result or not EntryIsMissing(Path) then
    Exit;
  Temporary := StageRecord(Path, AnsiString(Content));
  if Temporary = '' then
    Exit;
  try
    Result := PublishFile(Temporary, Path, WriteThrough);
  finally
    if not Result then
      DeleteFile(Temporary);
  end;
end;

function LowerDigest(Value: String): Boolean;
var
  Index: Integer;
begin
  Result := False;
  if Length(Value) <> 64 then
    Exit;
  for Index := 1 to Length(Value) do
    if Pos(Value[Index], '0123456789abcdef') = 0 then
      Exit;
  Result := True;
end;

function PlainVersion(Value: String): Boolean;
var
  Index: Integer;
begin
  Result := False;
  if (Value = '') or (Length(Value) > 128) or (Value[Length(Value)] = '.') or
    (Pos(Value[1], '0123456789') = 0) then
    Exit;
  for Index := 1 to Length(Value) do
    if Pos(Value[Index], '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz.-') = 0 then
      Exit;
  Result := True;
end;

function PlainDirectoryChain(Path: String; MayBeMissing: Boolean): Boolean;
var
  Drive, Parent: String;
  Attributes: Cardinal;
begin
  Result := False;
  Drive := ExtractFileDrive(Path);
  if (Length(Drive) <> 2) or (Copy(Drive, 2, 1) <> ':') then
    Exit;
  if GetDriveType(AddBackslash(Drive)) <> FixedDrive then
    Exit;

  while CompareText(Path, AddBackslash(Drive)) <> 0 do begin
    Attributes := GetAttributes(Path);
    if Attributes = InvalidFileAttributes then begin
      if not MayBeMissing or not MissingEntry(DLLGetLastError) then
        Exit;
    end else if (Attributes and FILE_ATTRIBUTE_DIRECTORY = 0) or
      (Attributes and FILE_ATTRIBUTE_REPARSE_POINT <> 0) then
      Exit;
    Parent := ExtractFileDir(Path);
    if (Parent = '') or (Parent = Path) then
      Exit;
    Path := Parent;
  end;
  Result := True;
end;

function ScopeRootLocator(Machine: Boolean): String;
begin
  if Machine then
    Result := ExpandConstant('{commonpf64}\') + RootLocator
  else
    Result := ExpandConstant('{localappdata}\') + RootLocator;
end;

function ReadScopeRoot(Machine: Boolean; var Root: String): Boolean;
var
  Locator: String;
  Bytes: AnsiString;
  Size: Int64;
  Separator: Integer;
begin
  Result := False;
  Locator := ScopeRootLocator(Machine);
  if not PlainFile(Locator) or not FileSize64(Locator, Size) or (Size < 51) or
    (Size > 4146) or not LoadStringFromFile(Locator, Bytes) or (Length(Bytes) <> Size) then
    Exit;
  Separator := Pos(#10, Bytes);
  if (Separator < 4) or (Length(Bytes) <> Separator + 49) or (Bytes[Length(Bytes)] <> #10) then
    Exit;
  Root := Utf8Decode(Copy(Bytes, 1, Separator - 1));
  Result := (Root <> '') and (Pos('"', Root) = 0) and (Pos(#13, Root) = 0) and
    PlainDirectoryChain(Root, False);
end;

function DefaultProductRoot(Param: String): String;
begin
  if not ReadScopeRoot(IsAdminInstallMode, Result) then
    Result := ExpandConstant('{autopf}\@INSTALL_DIRECTORY@');
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = wpSelectDir) and (CommittingUpdate or
    not EntryIsMissing(ScopeRootLocator(IsAdminInstallMode)));
end;

function PlainFileMatches(FileName, Digest: String): Boolean;
  forward;

function RootWorkerMatches(Directory: String): Boolean;
begin
  Result := PlainFileMatches(Directory + '\@UPDATER_FILE@', '@UPDATER_DIGEST@')@ROOT_WORKER_CHECKS@;
end;

procedure LogRootWorkerOutput(const Line: String; const ErrorOutput, FirstLine: Boolean);
begin
  Log(Line);
end;

function RootWorkerStatus(Action, Root: String): Integer;
var
  Arguments: String;
  ExitCode: Integer;
begin
  Result := -1;
  if (Root = '') or (Pos('"', Root) <> 0) or (Pos(#13, Root) <> 0) or (Pos(#10, Root) <> 0) or
    not RootWorkerMatches(InstallRootWorker) then
    Exit;
  Arguments := 'windows-install-root --action ' + Action + ' --root "' + Root + '"';
  if IsAdminInstallMode then
    Arguments := Arguments + ' --machine';
  try
    if ExecAndLogOutput(InstallRootWorker + '\@UPDATER_FILE@', Arguments, InstallRootWorker,
      SW_HIDE, ewWaitUntilTerminated, ExitCode, @LogRootWorkerOutput) then
      Result := ExitCode;
  except
    Log('Could not run the ALCOMD installation helper: ' + GetExceptionMessage);
  end;
  if Result <> 0 then
    Log('Install root action ' + Action + ' returned ' + IntToStr(Result));
end;

function RunRootWorker(Action, Root: String): Boolean;
begin
  Result := RootWorkerStatus(Action, Root) = 0;
end;

function PrepareRootWorker: Boolean;
begin
  if InstallRootWorker = '' then begin
    ExtractTemporaryFiles('{app}\runtime\@APP_VERSION@\@UPDATER_FILE@');
    ExtractTemporaryFiles('{app}\runtime\@APP_VERSION@\*.dll');
    InstallRootWorker := ExpandConstant('{tmp}\') + '{app}\runtime\@APP_VERSION@';
  end;
  Result := RootWorkerMatches(InstallRootWorker);
end;

var ChannelCheckMessage: String;

function CheckProductChannels(Interactive, OrdinaryInstall: Boolean): Boolean;
var
  Arguments: String;
  ExitCode: Integer;
begin
  Result := False;
  ChannelCheckMessage := CustomMessage('InstallInventoryUnavailable');
  if not PrepareRootWorker then begin
    Log('ALCOMD_INSTALL_INVENTORY_UNAVAILABLE: the preflight worker could not be verified.');
    Exit;
  end;
  Arguments := 'check-install-conflicts --channel inno';
  if IsAdminInstallMode then
    Arguments := Arguments + ' --machine';
  if OrdinaryInstall then
    Arguments := Arguments + ' --inno-manifest @MANIFEST_DIGEST@';
  if Interactive then
    Arguments := Arguments + ' --interactive --language ' + ActiveLanguage;
  // Ask for uninstall consent as the initiating account before this installer writes anything.
  if not ExecAsOriginalUser(InstallRootWorker + '\@UPDATER_FILE@', Arguments, InstallRootWorker,
    SW_HIDE, ewWaitUntilTerminated, ExitCode) then begin
    Log('ALCOMD_INSTALL_INVENTORY_UNAVAILABLE: the original-account preflight could not start.');
    Exit;
  end;
  case ExitCode of
    0: Result := True;
    3: begin
      ChannelCheckMessage := CustomMessage('InstallConflict');
      Log('ALCOMD_INSTALL_CONFLICT: remove the incompatible installation first.');
    end;
    4: begin
      ChannelCheckMessage := CustomMessage('InstallDowngradeBlocked');
      Log('ALCOMD_DOWNGRADE_BLOCKED: a newer ALCOMD version is installed.');
    end;
  else
    Log('ALCOMD_INSTALL_INVENTORY_UNAVAILABLE: the original-account preflight could not complete.');
  end;
end;

function MatchesReservedRoot(Root: String): Boolean;
var
  Registered: String;
begin
  Result := ReadScopeRoot(IsAdminInstallMode, Registered) and (CompareText(Root, Registered) = 0);
end;

function InsideMsiInstallRoot(Root: String): Boolean;
var
  UserRoot, MachineRoot: String;
begin
  Root := AddBackslash(Root);
  UserRoot := ExpandConstant('{localappdata}\Programs\@INSTALL_DIRECTORY@ MSI\');
  MachineRoot := ExpandConstant('{commonpf64}\@INSTALL_DIRECTORY@ MSI\');
  Result := (CompareText(Copy(Root, 1, Length(UserRoot)), UserRoot) = 0) or
    (CompareText(Copy(Root, 1, Length(MachineRoot)), MachineRoot) = 0);
end;

function CheckPreparedRoot(Root: String): Boolean;
begin
  Result := MatchesReservedRoot(Root) and PrepareRootWorker and RunRootWorker('check', Root);
end;

function ReservePreparedRoot(Root: String; var Status: Integer): Boolean;
var
  ReservedRoot: String;
begin
  Status := -1;
  Result := False;
  if not PrepareRootWorker then
    Exit;
  Status := RootWorkerStatus('reserve', Root);
  Result := (Status = 0) and CheckPreparedRoot(Root);
  if Result and not IsAdminInstallMode then
    Result := ReadScopeRoot(False, ReservedRoot) and
      RegWriteStringValue(HKEY_CURRENT_USER, UserScopeLocatorKey, 'OwnedRoot', ReservedRoot);
end;

function PreserveUninstallRootWorker(Runtime: String): Boolean;
begin
  Result := False;
  if not RootWorkerMatches(Runtime) then
    Exit;
  InstallRootWorker := ExpandConstant('{tmp}');
  if not FileCopy(Runtime + '\@UPDATER_FILE@', InstallRootWorker + '\@UPDATER_FILE@', True) then
    Exit;
@ROOT_WORKER_COPIES@
  Result := RootWorkerMatches(InstallRootWorker);
end;

function ConflictWithLoadedProfile: Boolean;
var
  Profiles: TArrayOfString;
  Index: Integer;
begin
  Result := True;
  if not RegGetSubkeyNames(HKEY_USERS, '', Profiles) then
    Exit;
  for Index := 0 to GetArrayLength(Profiles) - 1 do
    if RegKeyExists(HKEY_USERS, Profiles[Index] + '\' + UninstallKey) or
      RegValueExists(HKEY_USERS, Profiles[Index] + '\' + UserScopeLocatorKey, 'OwnedRoot') then
      Exit;
  Result := False;
end;

function MachineInstallationPresent: Boolean;
begin
  // An interrupted update can have deleted the machine uninstall key without
  // removing its installation. A different user must still see the conflict.
  Result := RegKeyExists(HKEY_LOCAL_MACHINE_64, UninstallKey) or
    not EntryIsMissing(ScopeRootLocator(True)) or
    not EntryIsMissing(ExpandConstant('{commonpf}\@INSTALL_DIRECTORY@'));
end;

function PrepareUpdate(Root: String; var PrerequisiteError: String): Boolean;
  forward;

function PrepareRepair(Root: String): Boolean;
  forward;

function ApplyRepair(Root: String): Boolean;
  forward;

function PrepareScopeConversion(Root: String): String;
  forward;

function InstallRegistryRoot: Cardinal;
  forward;

function OwnedUninstallRoot(Root: String): Boolean;
  forward;

function UpdateScopeConflicts: Boolean;
  forward;

function AcquireProgramLease(Manifest: String): Boolean;
  forward;

procedure ReleaseProgramLease;
  forward;

function OpenProgramShutdownRequest(Root: String): Integer;
  forward;

function WaitForProgramLease(Manifest: String): Boolean;
  forward;

function CloseProgramsForInstall(Root: String): Boolean;
var
  RecordValue, Version, Manifest: String;
  Request, Attempt: Integer;
begin
  if MatchesReservedRoot(Root) and RecordText(Root + '\' + ActiveRuntime, 129, RecordValue) then begin
    Version := Copy(RecordValue, 1, Length(RecordValue) - 1);
    if PlainVersion(Version) and (RecordValue = Version + #10) then begin
      Manifest := Root + '\runtime\' + Version + '\@MANIFEST_NAME@';
      if PlainDirectoryChain(ExtractFileDir(Manifest), False) and PlainFile(Manifest) then begin
        Result := False;
        Request := OpenProgramShutdownRequest(Root);
        if Request = -1 then
          Exit;
        try
          Log('Requested graceful ALCOMD shutdown before installation.');
          if not WaitForProgramLease(Manifest) then
            Exit;
          for Attempt := 1 to 8 do begin
            if RunRootWorker('check-programs', Root) then begin
              Result := True;
              Exit;
            end;
            Sleep(150);
          end;
          // Ask Windows to close any still-running processes, such as those
          // launched from a payload that predates the shared shutdown request.
          Result := RunRootWorker('close-programs-except-core', Root) and
            RunRootWorker('check-programs', Root);
        finally
          ReleaseProgramLease;
          CloseKernelHandle(Request);
        end;
        Exit;
      end;
    end;
  end;
  Result := RunRootWorker('close-programs', Root);
end;

function InstallProgramStatus(Root: String): Integer;
begin
  Result := 0;
  if EntryIsMissing(Root) then
    Exit;
  Result := -1;
  if PrepareRootWorker then
    Result := RootWorkerStatus('check-programs', Root);
end;

function PrepareInstallPrograms(Root: String): String;
var
  Status: Integer;
begin
  Status := InstallProgramStatus(Root);
  Result := CustomMessage('InstallProgramsCheckFailed');
  if (Status <> 0) and (Status <> 6) then
    Exit;
  if Status = 6 then begin
    if not WizardSilent and (CompareText(InstallShutdownApprovedRoot, Root) <> 0) then begin
      Result := CustomMessage('InstallProgramsGoBack');
      Exit;
    end;
    Result := CustomMessage('InstallProgramsStillRunning');
    if not CloseProgramsForInstall(Root) then
      Exit;
  end;
  Result := '';
end;

function SkipNonEmptyDirectoryNotice(Page: TWizardPage): Boolean;
var
  Root: String;
begin
  Result := True;
  if WizardSilent or CommittingUpdate then
    Exit;
  Root := RemoveBackslashUnlessRoot(WizardDirValue);
  if EntryIsMissing(Root) or not PlainDirectoryChain(Root, False) or MatchesReservedRoot(Root) then
    Exit;
  if PrepareRootWorker then
    Result := RootWorkerStatus('inspect-contents', Root) <> 6;
end;

procedure EnterNonEmptyDirectoryNotice(Page: TWizardPage);
var
  Root: String;
begin
  Root := RemoveBackslashUnlessRoot(WizardDirValue);
  NonEmptyDirectoryPage.MsgLabel.Caption := FmtMessage(CustomMessage('NonEmptyInstallRootNotice'), [Root]);
  WizardForm.AdjustLabelHeight(NonEmptyDirectoryPage.MsgLabel);
end;

function InstallPreparationNotice(Root: String): String;
var
  OldVersion, InstallScope: String;
  Status: Integer;
begin
  Result := '';
  if EntryIsMissing(Root) or not PlainDirectoryChain(Root, False) then
    Exit;
  if MatchesReservedRoot(Root) then begin
    if RegQueryStringValue(HKA64, UninstallKey, 'DisplayVersion', OldVersion) and
      PlainVersion(OldVersion) and (OldVersion <> '@APP_VERSION@') then begin
      if IsAdminInstallMode then
        InstallScope := CustomMessage('OfflineUpdateAllUsers')
      else
        InstallScope := CustomMessage('OfflineUpdateCurrentUser');
      Result := FmtMessage(CustomMessage('OfflineUpdateNotice'), [OldVersion, '@APP_VERSION@', InstallScope]);
    end;
  end;
  Status := InstallProgramStatus(Root);
  if Status <> 0 then begin
    if Result <> '' then
      Result := Result + #13#10#13#10;
    if Status = 6 then
      Result := Result + CustomMessage('InstallCloseProgramsNotice')
    else
      Result := Result + CustomMessage('InstallProgramsCheckFailed');
  end;
end;

function SkipInstallPreparation(Page: TWizardPage): Boolean;
begin
  Result := WizardSilent or CommittingUpdate;
  if not Result then
    Result := InstallPreparationNotice(RemoveBackslashUnlessRoot(WizardDirValue)) = '';
end;

procedure SetInstallPreparationText(Description: String);
begin
  InstallPreparationPage.MsgLabel.Caption := Description;
  WizardForm.AdjustLabelHeight(InstallPreparationPage.MsgLabel);
end;

procedure EnterInstallPreparation(Page: TWizardPage);
begin
  SetInstallPreparationText(InstallPreparationNotice(RemoveBackslashUnlessRoot(WizardDirValue)));
end;

function AdvanceInstallPreparation(Page: TWizardPage): Boolean;
var
  Root, ErrorText: String;
  Status: Integer;
  BackEnabled: Boolean;
begin
  Root := RemoveBackslashUnlessRoot(WizardDirValue);
  Status := InstallProgramStatus(Root);
  if Status = 6 then begin
    InstallShutdownApprovedRoot := Root;
    SetInstallPreparationText(CustomMessage('InstallClosingPrograms'));
    WizardForm.Update;
  end;
  BackEnabled := WizardForm.BackButton.Enabled;
  WizardForm.BackButton.Enabled := False;
  WizardForm.NextButton.Enabled := False;
  try
    ErrorText := PrepareInstallPrograms(Root);
  finally
    WizardForm.NextButton.Enabled := True;
    WizardForm.BackButton.Enabled := BackEnabled;
  end;
  Result := ErrorText = '';
  if not Result then
    SetInstallPreparationText(ErrorText);
end;

procedure InitializeWizard;
begin
  NonEmptyDirectoryPage := CreateOutputMsgPage(wpSelectTasks,
    CustomMessage('InstallPreparationTitle'), CustomMessage('InstallPreparationDescription'), '');
  NonEmptyDirectoryPage.OnShouldSkipPage := @SkipNonEmptyDirectoryNotice;
  NonEmptyDirectoryPage.OnActivate := @EnterNonEmptyDirectoryNotice;

  InstallPreparationPage := CreateOutputMsgPage(NonEmptyDirectoryPage.ID,
    CustomMessage('InstallPreparationTitle'), CustomMessage('InstallPreparationDescription'), '');
  InstallPreparationPage.OnShouldSkipPage := @SkipInstallPreparation;
  InstallPreparationPage.OnActivate := @EnterInstallPreparation;
  InstallPreparationPage.OnNextButtonClick := @AdvanceInstallPreparation;
end;

function ProductStagePath(Root, Prefix, Digest: String): String;
  forward;

function RunOfflineUpdateWorker(Action, Root: String): Boolean;
var
  Arguments: String;
  ExitCode: Integer;
begin
  Result := False;
  if (Root = '') or (Pos('"', Root) <> 0) or (Pos(#13, Root) <> 0) or (Pos(#10, Root) <> 0) or
    not RootWorkerMatches(InstallRootWorker) or
    not PlainFileMatches(InstallRootWorker + '\@MANIFEST_NAME@', '@MANIFEST_DIGEST@') then
    Exit;
  Arguments := Action + '-offline-windows-update --root "' + Root +
    '" --staged-runtime "' + InstallRootWorker + '"';
  if IsAdminInstallMode then begin
    Arguments := Arguments + ' --machine';
    Result := Exec(InstallRootWorker + '\@UPDATER_FILE@', Arguments, InstallRootWorker, SW_HIDE,
      ewWaitUntilTerminated, ExitCode) and (ExitCode = 0);
  end else
    Result := ExecAsOriginalUser(InstallRootWorker + '\@UPDATER_FILE@', Arguments, InstallRootWorker,
      SW_HIDE, ewWaitUntilTerminated, ExitCode) and (ExitCode = 0);
end;

function ReadOfflineUpdateIntent(Root: String): Boolean;
var
  Intent, Version, Digest, Remaining: String;
  Separator: Integer;
begin
  Result := False;
  if not RecordText(Root + '\' + UpdateIntent, 388, Intent) then
    Exit;
  Separator := Pos('|', Intent);
  if Separator <= 1 then
    Exit;
  Version := Copy(Intent, 1, Separator - 1);
  Remaining := Copy(Intent, Separator + 1, Length(Intent));
  Separator := Pos('|', Remaining);
  if Separator <= 1 then
    Exit;
  Digest := Copy(Remaining, 1, Separator - 1);
  if not PlainVersion(Version) or (Version = '@APP_VERSION@') or not LowerDigest(Digest) or
    (Intent <> Version + '|' + Digest + '|@APP_VERSION@|@MANIFEST_DIGEST@' + #10) then
    Exit;
  PreviousVersion := Version;
  PreviousDigest := Digest;
  Result := True;
end;

function PrepareOfflineUpdate(Root: String; Pending: Boolean; var ErrorText: String): Boolean;
var
  OldVersion, Receipt, PrerequisiteError: String;
begin
  Result := False;
  ErrorText := CustomMessage('UpdateUnverified');
  if UpdateScopeConflicts or not EntryIsMissing(Root + '\' + ScopeTransition) then
    Exit;
  if not Pending then begin
    if not OwnedUninstallRoot(Root) or
      not RegQueryStringValue(InstallRegistryRoot, UninstallKey, 'DisplayVersion', OldVersion) or
      not PlainVersion(OldVersion) or (OldVersion = '@APP_VERSION@') then
      Exit;
  end;

  ErrorText := CheckWebView2;
  if ErrorText <> '' then
    Exit;
  ErrorText := PrepareInstallPrograms(Root);
  if ErrorText <> '' then
    Exit;
  ErrorText := CustomMessage('UpdateUnverified');
  ExtractTemporaryFiles('{app}\runtime\@APP_VERSION@\*');
  if not RunOfflineUpdateWorker('prepare', Root) or not ReadOfflineUpdateIntent(Root) then
    Exit;

  Receipt := ProductStagePath(Root, '@UPDATE_STAGE_PREFIX@', '@MANIFEST_DIGEST@') +
    '.transaction\' + UpdateInstalled;
  if not EntryIsMissing(Receipt) then begin
    // The installer completed on an earlier run. Finalize the transaction without replaying
    // its writes, then let Setup follow the ordinary same-payload repair path.
    Result := RecordMatches(Receipt, '@MANIFEST_DIGEST@' + #10) and
      RunOfflineUpdateWorker('finish', Root);
    if Result then begin
      PreviousVersion := '';
      PreviousDigest := '';
    end;
    Exit;
  end;

  if not AcquireProgramLease(Root + '\runtime\' + PreviousVersion + '\@MANIFEST_NAME@') then
    Exit;
  OfflineUpdate := True;
  PrerequisiteError := '';
  if not PrepareUpdate(Root, PrerequisiteError) then begin
    ReleaseProgramLease;
    OfflineUpdate := False;
    if PrerequisiteError <> '' then
      ErrorText := PrerequisiteError;
    Exit;
  end;
  CommittingUpdate := True;
  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Root, PrerequisiteError: String;
  ScopeReserved, PendingUpdate: Boolean;
  ReserveStatus: Integer;
begin
  Result := CustomMessage('InstallPathUnsafe');
  Root := RemoveBackslashUnlessRoot(WizardDirValue);
  if not PlainDirectoryChain(Root, True) or (Pos('"', Root) <> 0) then
    Exit;
  if InsideMsiInstallRoot(Root) then begin
    Result := CustomMessage('InstallPathMsi');
    Exit;
  end;
  // Check dependencies before asking the user to remove an active installation.
  if not WizardSilent and not CommittingUpdate then begin
    Result := CheckWebView2;
    if Result <> '' then
      Exit;
  end;
  PendingUpdate := MatchesReservedRoot(Root) and not EntryIsMissing(Root + '\' + UpdateIntent);
  if not CheckProductChannels(not WizardSilent and not CommittingUpdate and not PendingUpdate,
    not CommittingUpdate and not PendingUpdate) then begin
    Result := ChannelCheckMessage;
    Exit;
  end;
  ScopeReserved := not EntryIsMissing(ScopeRootLocator(IsAdminInstallMode));
  if ScopeReserved and not CheckPreparedRoot(Root) then begin
    Result := CustomMessage('ReservedRootUnverified');
    Exit;
  end;

  if CommittingUpdate then begin
    Result := CustomMessage('UpdateUnverified');
    if ScopeReserved and PrepareUpdate(Root, PrerequisiteError) then
      Result := ''
    else if PrerequisiteError <> '' then
      Result := PrerequisiteError;
    Exit;
  end;
  if (IsAdminInstallMode and ConflictWithLoadedProfile) or
    (not IsAdminInstallMode and MachineInstallationPresent) then begin
    Result := PrepareScopeConversion(Root);
    Exit;
  end;

  if ScopeReserved and (PendingUpdate or
    (not EntryIsMissing(Root + '\' + ActiveRuntime) and
      not RecordMatches(Root + '\' + ActiveRuntime, '@APP_VERSION@' + #10))) then begin
    if not PrepareOfflineUpdate(Root, PendingUpdate, PrerequisiteError) then begin
      Result := PrerequisiteError;
      Exit;
    end;
    if CommittingUpdate then begin
      Result := '';
      Exit;
    end;
  end;

  if ScopeReserved and (not EntryIsMissing(Root + '\' + ActiveRuntime) or
    RegKeyExists(InstallRegistryRoot, UninstallKey)) then begin
    Result := PrepareInstallPrograms(Root);
    if Result <> '' then
      Exit;
    Result := CustomMessage('RepairUnverified');
    Repairing := PrepareRepair(Root);
    if Repairing then begin
      Result := CheckWebView2;
      if (Result = '') and not ApplyRepair(Root) then
        Result := CustomMessage('RepairIncomplete');
    end;
    Exit;
  end;
  Result := CustomMessage('ExistingInstallation');
  if (not IsAdminInstallMode and MachineInstallationPresent) or
    RegKeyExists(InstallRegistryRoot, UninstallKey) then
    Exit;
  if IsAdminInstallMode and ConflictWithLoadedProfile then
    Exit;
  Result := CheckWebView2;
  if Result <> '' then
    Exit;
  Result := PrepareInstallPrograms(Root);
  if (Result = '') and not ReservePreparedRoot(Root, ReserveStatus) then begin
    if ReserveStatus = 5 then
      Result := FmtMessage(CustomMessage('ReserveRootPermissionDenied'), [Root])
    else
      Result := FmtMessage(CustomMessage('ReserveRootFailed'), [Root]);
  end;
end;

function OwnedUninstallRoot(Root: String): Boolean;
var
  RegisteredRoot: String;
begin
  Result := False;
  if not MatchesReservedRoot(Root) then
    Exit;
  if IsAdminInstallMode then begin
    if not RegQueryStringValue(HKEY_LOCAL_MACHINE_64, UninstallKey, 'InstallLocation', RegisteredRoot) then
      Exit;
  end else begin
    if not RegQueryStringValue(HKEY_CURRENT_USER, UninstallKey, 'InstallLocation', RegisteredRoot) then
      Exit;
  end;
  Result := CompareText(Root, RemoveBackslashUnlessRoot(RegisteredRoot)) = 0;
end;

function InstallRegistryRoot: Cardinal;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE_64
  else
    Result := HKEY_CURRENT_USER;
end;

@PROTOCOL_CODE@

function UpdateScopeConflicts: Boolean;
begin
  if IsAdminInstallMode then
    Result := ConflictWithLoadedProfile
  else
    Result := MachineInstallationPresent;
end;

function PublishStagedRuntime(Source, Destination: String): Boolean;
  forward;

function ProductStagePath(Root, Prefix, Digest: String): String;
begin
  Result := AddBackslash(ExtractFileDir(Root)) + '.' + ExtractFileName(Root) + Prefix + Digest;
end;

function InitializeSetup: Boolean;
var
  Digest, Commit, Scope, Root, Destination, Extracted: String;
begin
  Digest := ExpandConstant('{param:ALCOMDStage|}');
  Commit := ExpandConstant('{param:ALCOMDCommit|}');
  Scope := ExpandConstant('{param:ALCOMDScope|}');
  PreviousVersion := ExpandConstant('{param:ALCOMDPrevious|}');
  PreviousDigest := ExpandConstant('{param:ALCOMDPreviousDigest|}');
  CommittingUpdate := Commit <> '';
  Result := (Digest = '') and (Commit = '') and (Scope = '') and
    (PreviousVersion = '') and (PreviousDigest = '');
  if Result then
    Exit;
  // Private ordinary-update modes bind scope before touching either installation.
  if ((Scope = '') and IsAdminInstallMode) or
    ((Scope <> '') and ((Scope <> 'all-users') or not IsAdminInstallMode)) then
    Exit;
  if CommittingUpdate then begin
    Result := (Digest = '') and (Commit = '@MANIFEST_DIGEST@') and PlainVersion(PreviousVersion) and
      (PreviousVersion <> '@APP_VERSION@') and LowerDigest(PreviousDigest);
    Exit;
  end;
  Root := DefaultProductRoot('');
  if (PreviousVersion <> '') or (PreviousDigest <> '') or UpdateScopeConflicts then
    Exit;
  if not CheckProductChannels(False, False) then
    Exit;
  if (Digest <> '@MANIFEST_DIGEST@') or not CheckPreparedRoot(Root) or not OwnedUninstallRoot(Root) or
    not PlainDirectoryChain(Root, False) then
    Exit;
  Destination := ProductStagePath(Root, '@UPDATE_STAGE_PREFIX@', Digest);
  if not EntryIsMissing(Destination) then
    Exit;
  ExtractTemporaryFiles('{app}\runtime\@APP_VERSION@\*');
  Extracted := ExpandConstant('{tmp}\') + '{app}\runtime\@APP_VERSION@';
  if not PublishStagedRuntime(Extracted, Destination) then
    Log('Could not publish the ALCOMD staging directory.');
end;

function IsFreshInstallation: Boolean;
begin
  Result := not CommittingUpdate and not Repairing;
end;

function IsRepairInstallation: Boolean;
begin
  Result := Repairing and not RebuildUninstallRegistration;
end;

function IsInitialActivation: Boolean;
begin
  Result := IsFreshInstallation and not ConvertingScope;
end;

function IsUpdateInstallation: Boolean;
begin
  Result := CommittingUpdate or ConvertingScope or RebuildUninstallRegistration;
end;

function IsRebuiltRegistration: Boolean;
begin
  Result := RebuildUninstallRegistration;
end;

function OfferDesktopIcon: Boolean;
begin
  Result := not CommittingUpdate and not WizardNoIcons;
end;

function CreateStartMenuIcon: Boolean;
begin
  if CommittingUpdate then
    Result := LowerDigest(PreviousShortcut) and EntryIsMissing(UpdateJournal + '\' + CandidateShortcutFile)
  else
    Result := not WizardNoIcons;
end;

function CreateDesktopIcon: Boolean;
begin
  if CommittingUpdate then
    Result := LowerDigest(PreviousDesktop) and EntryIsMissing(UpdateJournal + '\' + CandidateDesktopFile)
  else
    Result := not WizardNoIcons and WizardIsTaskSelected('desktopicon');
end;

function ReadPath(var Path: String; var ValueType: Cardinal): Boolean;
var
  Key: String;
  Root: Cardinal;
  Size: Cardinal;
  ReadResult: Integer;
begin
  if IsAdminInstallMode then begin
    Root := HKEY_LOCAL_MACHINE;
    Key := MachineEnvironment;
  end else begin
    Root := HKEY_CURRENT_USER;
    Key := UserEnvironment;
  end;
  Size := 0;
  ValueType := 0;
  Path := '';
  ReadResult := ReadRegistryValueType(Root, Key, 'Path', ReadEnvironmentString, ValueType, 0, Size);
  Result := ReadResult = MissingFile;
  if Result then begin
    ValueType := 0;
    Exit;
  end;
  if (ReadResult <> 0) or (Size > 65534) then
    Exit;
  Result := RegQueryStringValue(InstallRegistryRoot, Key, 'Path', Path);
end;

function WritePath(Path: String; ValueType: Cardinal): Boolean;
var
  Key: String;
  Root: Cardinal;
begin
  Root := InstallRegistryRoot;
  if IsAdminInstallMode then
    Key := MachineEnvironment
  else
    Key := UserEnvironment;
  case ValueType of
    0: Result := RegDeleteValue(Root, Key, 'Path');
    StringValue: Result := RegWriteStringValue(Root, Key, 'Path', Path);
    ExpandStringValue: Result := RegWriteExpandStringValue(Root, Key, 'Path', Path);
  else
    Result := False;
  end;
end;

function PathEntryIsPresent(Path, Entry: String): Boolean;
var
  Delimiter: Integer;
  Candidate, Separator: String;
begin
  // A String separator keeps Pos, Copy and Delete in Unicode character units.
  Separator := ';';
  Path := Path + ';';
  while Path <> '' do begin
    Delimiter := Pos(Separator, Path);
    Candidate := Trim(Copy(Path, 1, Delimiter - 1));
    Delete(Path, 1, Delimiter);
    if (Length(Candidate) >= 2) and (Candidate[1] = '"') and
      (Candidate[Length(Candidate)] = '"') then
      Candidate := Copy(Candidate, 2, Length(Candidate) - 2);
    if CompareText(RemoveBackslashUnlessRoot(Candidate), Entry) = 0 then begin
      Result := True;
      Exit;
    end;
  end;
  Result := False;
end;

function ExactPathSlot(Path, Entry: String): Integer;
begin
  Result := Pos(Entry, Path);
  if (Result <> 0) and
    (Pos(Entry, Copy(Path, Result + Length(Entry) - 1, Length(Path))) <> 0) then
    Result := 0;
end;

function ReadShellReceipt(Path: String; var Claim: String): Boolean;
var
  Bytes: AnsiString;
begin
  // A protected scope can be installed at a Unicode path.
  Result := RecordBytes(Path, 131072, Bytes);
  if not Result then
    Exit;
  Claim := Utf8Decode(Bytes);
  Result := Utf8Encode(Claim) = Bytes;
end;

function ShellReceiptMatches(Path, Claim: String): Boolean;
var
  Recorded: String;
begin
  Result := ReadShellReceipt(Path, Recorded) and (Recorded = Claim);
end;

function WriteShellReceipt(Path, Claim, Previous: String): Boolean;
var
  Temporary: String;
begin
  Result := ShellReceiptMatches(Path, Claim);
  if Result then
    Exit;
  Temporary := StageRecord(Path, Utf8Encode(Claim));
  if Temporary = '' then
    Exit;
  try
    if Previous = '' then
      Result := EntryIsMissing(Path) and PublishFile(Temporary, Path, WriteThrough)
    else
      Result := ShellReceiptMatches(Path, Previous) and
        PublishFile(Temporary, Path, ReplaceExisting or WriteThrough);
  finally
    if not Result then
      DeleteFile(Temporary);
  end;
end;

function ClearShellReceipt(Path, Claim: String): Boolean;
begin
  Result := ShellReceiptMatches(Path, Claim) and DeleteFile(Path);
end;

function InstallCliPath: Boolean;
var
  Entry, Path, Claim, Receipt: String;
  ValueType: Cardinal;
begin
  Result := False;
  Entry := ExpandConstant('{app}\bin');
  Receipt := ExpandConstant('{app}\') + CliPathReceipt;
  if (Pos(';', Entry) <> 0) or (Pos('%', Entry) <> 0) or not ReadPath(Path, ValueType) then
    Exit;
  if PathEntryIsPresent(Path, Entry) then begin
    Result := True;
    Exit;
  end;
  Claim := 'existing|' + Entry;
  if ValueType = 0 then begin
    Claim := 'missing|' + Entry;
    ValueType := ExpandStringValue;
  end;
  if Path <> '' then
    Path := Path + ';';
  Path := Path + Entry;
  if Length(Path) > 32766 then
    Exit;
  if not EntryIsMissing(Receipt) or not WriteShellReceipt(Receipt, Claim, '') then
    Exit;
  Result := WritePath(Path, ValueType);
  if not Result then
    if not ClearShellReceipt(Receipt, Claim) then
      Log('Could not clear the CLI PATH ownership receipt.');
end;

function RemoveOwnedCliPath: Boolean;
var
  Entry, Path, Claim, Token, Receipt: String;
  ValueType: Cardinal;
  Position: Integer;
begin
  Result := True;
  Receipt := ExpandConstant('{app}\') + CliPathReceipt;
  if not ReadShellReceipt(Receipt, Claim) then
    Exit;
  Entry := ExpandConstant('{app}\bin');
  if (Claim <> 'missing|' + Entry) and (Claim <> 'existing|' + Entry) then
    Exit;
  if not ReadPath(Path, ValueType) then begin
    Result := False;
    Exit;
  end;
  Path := ';' + Path + ';';
  Token := ';' + Entry + ';';
  Position := ExactPathSlot(Path, Token);
  if Position <> 0 then begin
    Delete(Path, Position, Length(Token) - 1);
    if Length(Path) > 1 then
      Path := Copy(Path, 2, Length(Path) - 2)
    else
      Path := '';
    if (Path = '') and (Claim = 'missing|' + Entry) then
      ValueType := 0;
    if not WritePath(Path, ValueType) then begin
      Result := False;
      Exit;
    end;
  end;
  Result := ClearShellReceipt(Receipt, Claim);
end;

function ReadDigest(FileName: String; var Digest: String): Boolean;
begin
  Result := False;
  if not PlainFile(FileName) then
    Exit;
  try
    Digest := Lowercase(GetSHA256OfFile(FileName));
    Result := True;
  except
    Log('Could not read an installed ALCOMD file.');
  end;
end;

function PlainFileMatches(FileName, Digest: String): Boolean;
var
  Observed: String;
begin
  Result := ReadDigest(FileName, Observed) and (Observed = Digest);
end;

function CanLaunchInstalledGui: Boolean;
var
  Root: String;
begin
  Root := ExpandConstant('{app}');
  Result := not CommittingUpdate and not ConvertingScope and not InstallationIncomplete and
    OwnedUninstallRoot(Root) and RecordMatches(Root + '\' + ActiveRuntime, '@APP_VERSION@' + #10) and
    PlainFileMatches(Root + '\runtime\@APP_VERSION@\@GUI_NAME@.exe', '@GUI_DIGEST@');
end;

function StartMenuEntry: String;
begin
  Result := ExpandConstant('{autoprograms}\@FAMILY_NAME@.lnk');
end;

function DesktopEntry: String;
begin
  Result := ExpandConstant('{autodesktop}\@FAMILY_NAME@.lnk');
end;

function PublishCopy(Source, Destination, Digest, Previous, Scratch: String): Boolean;
var
  Temporary: String;
  Flags: Cardinal;
begin
  Result := PlainFileMatches(Destination, Digest);
  if Result then
    Exit;
  if not PlainFileMatches(Source, Digest) then
    Exit;
  if Previous = '' then
    Flags := WriteThrough
  else
    Flags := WriteThrough or ReplaceExisting;
  Temporary := GenerateUniqueName(AddBackslash(Scratch), '.tmp');
  if (Temporary = '') or not CopyFile(Source, Temporary, True) then
    Exit;
  try
    if not PlainFileMatches(Temporary, Digest) or not SyncPlainFile(Temporary) then
      Exit;
    if Previous = '' then begin
      if not EntryIsMissing(Destination) then
        Exit;
    end else if not PlainFileMatches(Destination, Previous) then
      Exit;
    Result := PublishFile(Temporary, Destination, Flags);
  finally
    if not Result then
      DeleteFile(Temporary);
  end;
end;

function ReadShortcutReceipt(Path, Destination: String; var Digest: String): Boolean;
var
  Claim: String;
begin
  Result := False;
  if not ReadShellReceipt(Path, Claim) or (Copy(Claim, 65, Length(Claim)) <> '|' + Destination) then
    Exit;
  Digest := Copy(Claim, 1, 64);
  Result := LowerDigest(Digest);
end;

function SnapshotShortcut(Receipt, Shortcut, Snapshot, PreviousFile: String; var Previous: String): Boolean;
var
  Digest: String;
begin
  Result := False;
  Previous := 'none';
  if ReadShortcutReceipt(Receipt, Shortcut, Digest) and
    PlainDirectoryChain(ExtractFileDir(Shortcut), False) and PlainFileMatches(Shortcut, Digest) then begin
    if not PublishCopy(Shortcut, UpdateJournal + '\' + PreviousFile, Digest, '', UpdateJournal) then
      Exit;
    Previous := Digest;
  end;
  Result := PublishRecord(UpdateJournal + '\' + Snapshot, Previous + #10);
end;

function ReadShortcutSnapshot(Snapshot, PreviousFile: String; var Previous: String): Boolean;
var
  Content: String;
begin
  Result := False;
  if not RecordText(UpdateJournal + '\' + Snapshot, 65, Content) then
    Exit;
  if Content[Length(Content)] <> #10 then
    Exit;
  Previous := Copy(Content, 1, Length(Content) - 1);
  Result := (Previous = 'none') or (LowerDigest(Previous) and
    PlainFileMatches(UpdateJournal + '\' + PreviousFile, Previous));
end;

function UpdateShortcut(Destination, Receipt, CandidateFile, Previous: String): Boolean;
var
  Candidate, Digest, Extracted, PreviousClaim: String;
begin
  Result := True;
  if Previous = 'none' then
    Exit;
  if not PlainDirectoryChain(ExtractFileDir(Destination), False) then
    Exit;
  PreviousClaim := Previous + '|' + Destination;
  Candidate := UpdateJournal + '\' + CandidateFile;
  if EntryIsMissing(Candidate) then begin
    // Inno produces this link with the permanent AUMID. Keep its exact bytes for retries.
    Extracted := ExpandConstant('{tmp}\') + CandidateFile;
    Result := ReadDigest(Extracted, Digest) and PublishCopy(Extracted, Candidate, Digest, '', UpdateJournal);
  end else
    Result := ReadDigest(Candidate, Digest);
  if not Result then
    Exit;
  if ShellReceiptMatches(Receipt, PreviousClaim) and PlainFileMatches(Destination, Previous) then begin
    Result := PublishCopy(Candidate, Destination, Digest, Previous, ExtractFileDir(Destination));
    if not Result then
      Exit;
  end;
  // If the user replaced or removed the prior link, preserve their choice.
  if PlainFileMatches(Destination, Digest) and ShellReceiptMatches(Receipt, PreviousClaim) then
    Result := WriteShellReceipt(Receipt, Digest + '|' + Destination, PreviousClaim);
end;

function UpdateLeaseIsHeld(Manifest: String): Boolean;
var
  Handle: Integer;
  Range: TLeaseRange;
begin
  Result := False;
  Handle := OpenLeaseFile(Manifest, $80000000, 5, 0, 3, $00200000, 0);
  if Handle = -1 then
    Exit;
  Range.Internal := 0;
  Range.InternalHigh := 0;
  Range.Offset := 0;
  Range.OffsetHigh := 1;
  Range.EventHandle := 0;
  try
    // FAIL_IMMEDIATELY without EXCLUSIVE: only the Updater maintenance lease blocks this probe.
    if not TryLockLease(Handle, 1, 0, 1, 0, Range) then
      Result := DLLGetLastError = LockViolation;
  finally
    CloseKernelHandle(Handle);
  end;
end;

function UpdateRegistryMatches(Root: String; Resuming: Boolean): Boolean;
var
  Registered, Version: String;
  Names: TArrayOfString;
  Index: Integer;
  RegistryRoot: Cardinal;
begin
  Result := False;
  if UpdateScopeConflicts then
    Exit;
  RegistryRoot := InstallRegistryRoot;
  if OwnedUninstallRoot(Root) then begin
    if RegQueryStringValue(RegistryRoot, UninstallKey, 'DisplayVersion', Version) then
      Result := (Version = PreviousVersion) or (Resuming and (Version = '@APP_VERSION@'))
    else
      Result := Resuming and not RegValueExists(RegistryRoot, UninstallKey, 'DisplayVersion');
    Exit;
  end;
  if not Resuming then
    Exit;
  // Stock Inno recreates the uninstall key. A retry can encounter its initial, incomplete prefix.
  if RegValueExists(RegistryRoot, UninstallKey, 'InstallLocation') then
    Exit;
  if not RegKeyExists(RegistryRoot, UninstallKey) then begin
    Result := True;
    Exit;
  end;
  if not RegGetValueNames(RegistryRoot, UninstallKey, Names) then
    Exit;
  for Index := 0 to GetArrayLength(Names) - 1 do
    if (Names[Index] <> 'Inno Setup: Setup Version') and (Names[Index] <> 'Inno Setup: App Path') then
      Exit;
  if RegValueExists(RegistryRoot, UninstallKey, 'Inno Setup: App Path') then
    if not RegQueryStringValue(RegistryRoot, UninstallKey, 'Inno Setup: App Path', Registered) or
      (CompareText(Registered, Root) <> 0) then
      Exit;
  Result := True;
end;

function CopyRuntimeFile(Directory, Relative: String): Boolean;
var
  Destination, Parent, Digest: String;
begin
  Result := False;
  Destination := Directory + '\' + Relative;
  Parent := ExtractFileDir(Destination);
  if not PlainDirectoryChain(Parent, True) or not ForceDirectories(Parent) or
    not PlainDirectoryChain(Parent, False) or not ReadDigest(UpdateStage + '\' + Relative, Digest) then
    Exit;
  Result := PublishCopy(UpdateStage + '\' + Relative, Destination, Digest, '', UpdateJournal);
end;

function CopyRuntime(Directory: String): Boolean;
begin
  Result := False;
@UPDATE_FILES@
  Result := True;
end;

function RuntimeMatchesStage(Directory, Stage: String; Depth: Integer; var Remaining: Integer): Boolean;
var
  Entry: TFindRec;
  Child, Reference, Digest: String;
begin
  Result := False;
  if (Depth > 4) or not PlainDirectoryChain(Directory, False) or not PlainDirectoryChain(Stage, False) or
    not FindFirst(AddBackslash(Directory) + '*', Entry) then
    Exit;
  try
    repeat
      if (Entry.Name <> '.') and (Entry.Name <> '..') then begin
        if (Entry.Attributes and FILE_ATTRIBUTE_REPARSE_POINT <> 0) or (Remaining = 0) then
          Exit;
        Child := AddBackslash(Directory) + Entry.Name;
        Reference := AddBackslash(Stage) + Entry.Name;
        if Entry.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0 then begin
          if not RuntimeMatchesStage(Child, Reference, Depth + 1, Remaining) then
            Exit;
        end else begin
          if not ReadDigest(Reference, Digest) or not PlainFileMatches(Child, Digest) then
            Exit;
          Remaining := Remaining - 1;
        end;
      end;
    until not FindNext(Entry);
    Result := True;
  finally
    FindClose(Entry);
  end;
end;

function PublishStagedRuntime(Source, Destination: String): Boolean;
var
  Scratch, Runtime: String;
  Remaining: Integer;
begin
  Result := False;
  if not PlainDirectoryChain(Source, False) or
    not PlainFileMatches(Source + '\@MANIFEST_NAME@', '@MANIFEST_DIGEST@') then
    Exit;
  // Create fresh files on the destination volume so they inherit the installation
  // parent's ACL, including when a different administrator later resumes the update.
  Scratch := GenerateUniqueName(AddBackslash(ExtractFileDir(Destination)), '.tmp');
  if (Scratch = '') or not CreateDir(Scratch) then
    Exit;
  try
    UpdateStage := Source;
    UpdateJournal := Scratch;
    Runtime := Scratch + '\runtime';
    Remaining := @RUNTIME_FILE_COUNT@;
    Result := CopyRuntime(Runtime) and RuntimeMatchesStage(Runtime, Source, 0, Remaining) and
      (Remaining = 0) and EntryIsMissing(Destination) and PublishFile(Runtime, Destination, WriteThrough);
  finally
    if not DelTree(Scratch, True, True, True) then
      Log('Could not remove the ALCOMD update extraction scratch directory.');
  end;
end;

function StableBinOwned(Root, OldRuntime, Name: String): Boolean;
var
  InstalledDigest, Prior, Candidate: String;
begin
  Result := ReadDigest(Root + '\bin\' + Name, InstalledDigest) and
    ReadDigest(OldRuntime + '\' + Name, Prior) and
    ReadDigest(UpdateStage + '\' + Name, Candidate) and
    ((InstalledDigest = Prior) or (InstalledDigest = Candidate));
end;

function PublishStableBin(Root, OldRuntime, Name: String): Boolean;
var
  Prior, Candidate: String;
begin
  Result := ReadDigest(OldRuntime + '\' + Name, Prior) and
    ReadDigest(UpdateStage + '\' + Name, Candidate) and
    PublishCopy(UpdateStage + '\' + Name, Root + '\bin\' + Name, Candidate, Prior, UpdateJournal);
end;

function PrepareUpdate(Root: String; var PrerequisiteError: String): Boolean;
var
  OldRuntime, NewRuntime, CandidateRuntime, Manifest, Intent: String;
  Resuming: Boolean;
  Remaining: Integer;
begin
  Result := False;
  if not PlainDirectoryChain(Root + '\bin', False) or
    not EntryIsMissing(Root + '\' + ScopeTransition) then
    Exit;
  Intent := PreviousVersion + '|' + PreviousDigest + '|@APP_VERSION@|@MANIFEST_DIGEST@' + #10;
  if not RecordMatches(Root + '\' + UpdateIntent, Intent) then
    Exit;
  UpdateStage := ProductStagePath(Root, '@UPDATE_STAGE_PREFIX@', '@MANIFEST_DIGEST@');
  UpdateJournal := UpdateStage + '.transaction';
  if not PlainDirectoryChain(UpdateStage, False) or not PlainDirectoryChain(UpdateJournal, False) or
    not EntryIsMissing(UpdateJournal + '\' + UpdateInstalled) or
    not PlainFileMatches(UpdateStage + '\@MANIFEST_NAME@', '@MANIFEST_DIGEST@') then
    Exit;
  Resuming := not EntryIsMissing(UpdateJournal + '\' + ShortcutSnapshot);
  if not RecordMatches(Root + '\' + ActiveRuntime, PreviousVersion + #10) and
    not (Resuming and RecordMatches(Root + '\' + ActiveRuntime, '@APP_VERSION@' + #10)) then
    Exit;
  OldRuntime := Root + '\runtime\' + PreviousVersion;
  Manifest := OldRuntime + '\@MANIFEST_NAME@';
  if not PlainDirectoryChain(OldRuntime, False) or not PlainFileMatches(Manifest, PreviousDigest) or
    (not OfflineUpdate and not UpdateLeaseIsHeld(Manifest)) or not UpdateRegistryMatches(Root, Resuming) or
    not StableBinOwned(Root, OldRuntime, '@CLI_FILE@') or
    not StableBinOwned(Root, OldRuntime, '@CRT_FILE@') then
    Exit;
  PrerequisiteError := CheckWebView2;
  if PrerequisiteError <> '' then
    Exit;
  if EntryIsMissing(UpdateJournal + '\' + DesktopSnapshot) then begin
    if Resuming or not SnapshotShortcut(Root + '\' + DesktopReceipt, DesktopEntry,
      DesktopSnapshot, PreviousDesktopFile, PreviousDesktop) then
      Exit;
  end else if not ReadShortcutSnapshot(DesktopSnapshot, PreviousDesktopFile, PreviousDesktop) then
    Exit;
  if Resuming then begin
    if not ReadShortcutSnapshot(ShortcutSnapshot, PreviousShortcutFile, PreviousShortcut) then
      Exit;
  end else if not SnapshotShortcut(Root + '\' + StartMenuReceipt, StartMenuEntry,
    ShortcutSnapshot, PreviousShortcutFile, PreviousShortcut) then
    Exit;

  // All copy work lives in the transaction until a complete, signed runtime can be renamed.
  // Windows may leave temporary files on process exit, so they never enter the runtime tree.
  NewRuntime := Root + '\runtime\@APP_VERSION@';
  if EntryIsMissing(NewRuntime) then begin
    CandidateRuntime := UpdateJournal + '\runtime';
    Remaining := @RUNTIME_FILE_COUNT@;
    if not CopyRuntime(CandidateRuntime) or
      not RuntimeMatchesStage(CandidateRuntime, UpdateStage, 0, Remaining) or (Remaining <> 0) or
      not PublishFile(CandidateRuntime, NewRuntime, WriteThrough) then
      Exit;
  end else begin
    Remaining := @RUNTIME_FILE_COUNT@;
    if not RuntimeMatchesStage(NewRuntime, UpdateStage, 0, Remaining) or (Remaining <> 0) then
      Exit;
  end;
  Result := PublishStableBin(Root, OldRuntime, '@CLI_FILE@') and PublishStableBin(Root, OldRuntime, '@CRT_FILE@');
end;

function RepairFilesMatch(Root: String; Complete: Boolean): Boolean;
var
  Runtime, Cli, Crt, Digest: String;
  Remaining: Integer;
begin
  Result := False;
  Runtime := Root + '\runtime\@APP_VERSION@';
  Cli := Root + '\bin\@CLI_FILE@';
  Crt := Root + '\bin\@CRT_FILE@';
  Remaining := @RUNTIME_FILE_COUNT@;
  if not PlainDirectoryChain(Root + '\bin', not Complete) or
    not RuntimeMatchesStage(Runtime, RepairStage, 0, Remaining) or
    (Complete and (Remaining <> 0)) or
    not ReadDigest(RepairStage + '\@CLI_FILE@', Digest) or
    not (PlainFileMatches(Cli, Digest) or (not Complete and EntryIsMissing(Cli))) then
    Exit;
  Result := PlainFileMatches(Crt, '@CRT_DIGEST@') or (not Complete and EntryIsMissing(Crt));
end;

function PrepareRepair(Root: String): Boolean;
var
  Runtime, Manifest, InstalledVersion: String;
begin
  Result := False;
  Runtime := Root + '\runtime\@APP_VERSION@';
  Manifest := Runtime + '\@MANIFEST_NAME@';
  if not CheckPreparedRoot(Root) or UpdateScopeConflicts or not PlainDirectoryChain(Runtime, False) or
    not EntryIsMissing(Root + '\' + UpdateIntent) or
    not EntryIsMissing(Root + '\' + ScopeTransition) or
    not RecordMatches(Root + '\' + ActiveRuntime, '@APP_VERSION@' + #10) or
    not PlainFileMatches(Manifest, '@MANIFEST_DIGEST@') then
    Exit;
  RebuildUninstallRegistration := not RegKeyExists(InstallRegistryRoot, UninstallKey);
  if not RebuildUninstallRegistration then
    if not OwnedUninstallRoot(Root) or
      not RegQueryStringValue(InstallRegistryRoot, UninstallKey, 'DisplayVersion', InstalledVersion) or
      (InstalledVersion <> '@APP_VERSION@') then
      Exit;
  if ProgramLease <= 0 then
    if not AcquireProgramLease(Manifest) then
      Exit;
  if RepairStage = '' then begin
    ExtractTemporaryFiles('{app}\runtime\@APP_VERSION@\*');
    RepairStage := ExpandConstant('{tmp}\') + '{app}\runtime\@APP_VERSION@';
  end;
  Result := RepairFilesMatch(Root, False);
end;

function ApplyRepair(Root: String): Boolean;
var
  Scratch: String;
begin
  Result := False;
  Scratch := GenerateUniqueName(AddBackslash(Root), '.tmp');
  if (Scratch = '') or not CreateDir(Scratch) then
    Exit;
  try
    UpdateStage := RepairStage;
    UpdateJournal := Scratch;
    Result := CopyRuntime(Root + '\runtime\@APP_VERSION@') and
      CopyRuntimeFile(Root + '\bin', '@CLI_FILE@') and
      CopyRuntimeFile(Root + '\bin', '@CRT_FILE@') and
      RepairFilesMatch(Root, True);
  finally
    if not RemoveDir(Scratch) then
      Log('Could not remove the ALCOMD repair scratch directory.');
  end;
end;

function SyncUninstallRegistration: Boolean;
var
  Root, Access, Handle: Cardinal;
begin
  Result := False;
  Root := HKEY_CURRENT_USER;
  Access := KeyQueryValue;
  if IsAdminInstallMode then begin
    // The native API has explicit registry view flags, unlike the Inno registry helpers.
    Root := HKEY_LOCAL_MACHINE;
    Access := Access or Registry64BitView;
  end;
  if OpenRegistryKey(Root, UninstallKey, 0, Access, Handle) <> 0 then
    Exit;
  try
    Result := FlushRegistryKey(Handle) = 0;
  finally
    CloseRegistryKey(Handle);
  end;
end;

function PublishShortcut(Source, Destination, Receipt: String): Boolean;
var
  Digest, Claim, Parent, Previous, PreviousDigest: String;
begin
  Result := False;
  Parent := ExtractFileDir(Destination);
  if not PlainDirectoryChain(Parent, False) then
    Exit;
  Previous := '';
  if not EntryIsMissing(Receipt) then begin
    if not ReadShortcutReceipt(Receipt, Destination, PreviousDigest) then
      Exit;
    Previous := PreviousDigest + '|' + Destination;
  end;
  if not EntryIsMissing(Destination) then begin
    Result := (Previous <> '') and PlainFileMatches(Destination, PreviousDigest);
    Exit;
  end;
  if not ReadDigest(Source, Digest) then begin
    Log('Could not read the staged shortcut: ' + Source);
    Exit;
  end;
  Claim := Digest + '|' + Destination;
  if not WriteShellReceipt(Receipt, Claim, Previous) then
    Exit;
  Result := PublishCopy(Source, Destination, Digest, '', Parent);
  if not Result then begin
    Log('Could not publish the shortcut: ' + Destination);
    if Previous = '' then begin
      if not ClearShellReceipt(Receipt, Claim) then
        Log('Could not clear the shortcut ownership receipt: ' + Receipt);
    end else if not WriteShellReceipt(Receipt, Previous, Claim) then
      Log('Could not restore the shortcut ownership receipt: ' + Receipt);
  end;
end;

procedure PublishInstallationShortcuts;
var
  Root, Temporary: String;
begin
  if WizardNoIcons then
    Exit;
  Root := ExpandConstant('{app}\');
  Temporary := ExpandConstant('{tmp}\');
  if not PublishShortcut(Temporary + CandidateShortcutFile, StartMenuEntry, Root + StartMenuReceipt) then
    SuppressibleMsgBox(CustomMessage('StartMenuShortcutFailed'), mbInformation, MB_OK, IDOK);
  if WizardIsTaskSelected('desktopicon') and
    not PublishShortcut(Temporary + CandidateDesktopFile, DesktopEntry, Root + DesktopReceipt) then
    SuppressibleMsgBox(CustomMessage('DesktopShortcutFailed'), mbInformation, MB_OK, IDOK);
end;

function RemoveOwnedShortcut(Destination, Receipt: String): Boolean;
var
  Digest: String;
begin
  Result := True;
  if not ReadShortcutReceipt(Receipt, Destination, Digest) then
    Exit;
  if PlainDirectoryChain(ExtractFileDir(Destination), False) and PlainFileMatches(Destination, Digest) then
    if not DeleteFile(Destination) then begin
      Result := False;
      Log('Could not remove the ALCOMD-owned shortcut: ' + Destination);
      Exit;
    end;
  Result := ClearShellReceipt(Receipt, Digest + '|' + Destination);
  if not Result then
    Log('Could not clear the shortcut ownership receipt: ' + Receipt);
end;

@SCOPE_CODE@

@UNINSTALL_DATA_CODE@

function CloseProgramsInUninstallWindow(Root: String): Boolean;
var
  PreviousStatus: String;
begin
  PreviousStatus := UninstallProgressForm.StatusLabel.Caption;
  UninstallProgressForm.StatusLabel.Caption := CustomMessage('InstallClosingPrograms');
  UninstallProgressForm.Update;
  try
    Result := CloseProgramsForInstall(Root);
  finally
    UninstallProgressForm.StatusLabel.Caption := PreviousStatus;
  end;
end;

procedure ReportIncompleteInstallation(MessageText: String);
begin
  InstallationIncomplete := True;
  Log(MessageText);
  SuppressibleMsgBox(MessageText, mbError, MB_OK, IDOK);
end;

function GetCustomSetupExitCode: Integer;
begin
  // Inno treats exceptions raised after copying files as nonfatal.
  Result := 0;
  if InstallationIncomplete then
    Result := IncompleteInstallation;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID <> wpFinished then
    Exit;
  if OfflineUpdate and UpdateEntriesReady then
    WizardForm.FinishedLabel.Caption := CustomMessage('OfflineUpdateFinish')
  else if InstallationIncomplete then
    WizardForm.FinishedLabel.Caption := CustomMessage('InstallationNotCompleted')
  else if InstalledCliPathAvailable then
    WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10 +
      CustomMessage('CliPathRefresh');
end;

procedure ReleaseProgramLease;
begin
  if (ProgramLease <> 0) and (ProgramLease <> -1) then
    CloseKernelHandle(ProgramLease);
  ProgramLease := 0;
end;

procedure CheckInstallDestination(Path: String);
var
  Attributes: Cardinal;
begin
  Attributes := GetAttributes(Path);
  if not PlainDirectoryChain(ExtractFileDir(Path), True) or
    ((Attributes <> InvalidFileAttributes) and (Attributes and FILE_ATTRIBUTE_REPARSE_POINT <> 0)) then
    RaiseException(CustomMessage('InstallPathUnsafe'));
end;

procedure CheckInstallDestinations(Root: String);
begin
  if not CheckPreparedRoot(Root) then
    RaiseException(CustomMessage('InstallPathUnsafe'));
  CheckInstallDestination(Root + '\' + ActiveRuntime);
@DESTINATION_CHECKS@
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Root: String;
begin
  if CommittingUpdate then begin
    if CurStep = ssPostInstall then begin
      InstallationIncomplete := True;
      Root := ExpandConstant('{app}');
      UpdateEntriesReady := OwnedUninstallRoot(Root) and
        UpdateShortcut(StartMenuEntry, Root + '\' + StartMenuReceipt, CandidateShortcutFile, PreviousShortcut) and
        UpdateShortcut(DesktopEntry, Root + '\' + DesktopReceipt, CandidateDesktopFile, PreviousDesktop) and
        PublishProductProtocol(PreviousVersion, False) and SyncUninstallRegistration;
      if not UpdateEntriesReady then
        ReportIncompleteInstallation(CustomMessage('UpdateEntriesFailed'));
    end else if CurStep = ssDone then begin
      if UpdateEntriesReady then begin
        if not PublishRecord(UpdateJournal + '\' + UpdateInstalled, '@MANIFEST_DIGEST@' + #10) then
          ReportIncompleteInstallation(CustomMessage('UpdateReceiptFailed'))
        else if OfflineUpdate then begin
          ReleaseProgramLease;
          if RunOfflineUpdateWorker('finish', ExpandConstant('{app}')) then
            InstallationIncomplete := False
          else
            ReportIncompleteInstallation(CustomMessage('OfflineUpdateIncomplete'));
        end else
          InstallationIncomplete := False;
      end;
    end;
    Exit;
  end;
  if ConvertingScope then begin
    if CurStep = ssInstall then
      CheckInstallDestinations(ExpandConstant('{app}'))
    else if CurStep = ssDone then begin
      InstallationIncomplete := True;
      if FinishScopeConversion then
        InstallationIncomplete := False
      else
        ReportIncompleteInstallation(CustomMessage('ScopeIncomplete'));
    end;
    Exit;
  end;
  if (CurStep = ssInstall) and not Repairing then
    CheckInstallDestinations(ExpandConstant('{app}'));
  if CurStep <> ssPostInstall then
    Exit;
  if Repairing then begin
    if not RepairFilesMatch(ExpandConstant('{app}'), True) or
      (RebuildUninstallRegistration and (not OwnedUninstallRoot(ExpandConstant('{app}')) or
        not SyncUninstallRegistration)) then
      ReportIncompleteInstallation(CustomMessage('RepairUnverified'))
    else if not PublishProductProtocol('', False) then
      ReportIncompleteInstallation(CustomMessage('RepairProtocolFailed'))
    else begin
      PublishInstallationShortcuts;
      // The GUI selected on the completion page needs to start Core.
      ReleaseProgramLease;
    end;
    Exit;
  end;
  if not OwnedUninstallRoot(ExpandConstant('{app}')) or
    not RecordMatches(ExpandConstant('{app}\') + ActiveRuntime, '@APP_VERSION@' + #10) then begin
    ReportIncompleteInstallation(CustomMessage('ActiveInstallationFailed'));
    Exit;
  end;
  InstalledCliPathAvailable := InstallCliPath;
  if not InstalledCliPathAvailable then begin
    Log('ALCOMD CLI PATH integration failed. The existing PATH was preserved.');
    SuppressibleMsgBox(CustomMessage('CliPathInstallFailed'),
      mbInformation, MB_OK, IDOK);
  end;
  PublishInstallationShortcuts;
  if not PublishProductProtocol('', False) then
    ReportIncompleteInstallation(CustomMessage('InstallProtocolFailed'));
end;

function AcquireProgramLease(Manifest: String): Boolean;
var
  Range: TLeaseRange;
begin
  Result := False;
  // GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, OPEN_EXISTING,
  // FILE_FLAG_OPEN_REPARSE_POINT. Deletion is allowed once Core is excluded.
  ProgramLease := OpenLeaseFile(Manifest, $80000000, 5, 0, 3, $00200000, 0);
  if ProgramLease = -1 then
    Exit;
  Range.Internal := 0;
  Range.InternalHigh := 0;
  Range.Offset := 0;
  Range.OffsetHigh := 1;
  Range.EventHandle := 0;
  // Core shares this byte at 4 GiB. Request an exclusive lock without waiting.
  Result := TryLockLease(ProgramLease, 3, 0, 1, 0, Range);
  if not Result then begin
    CloseKernelHandle(ProgramLease);
    ProgramLease := 0;
  end;
end;

function OpenProgramShutdownRequest(Root: String): Integer;
var
  Request: Integer;
  Attempt: Integer;
  Range: TLeaseRange;
begin
  Result := -1;
  // GENERIC_READ | DELETE, FILE_SHARE_READ | FILE_SHARE_DELETE, CREATE_NEW,
  // FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT.
  Request := OpenLeaseFile(Root + '\@UNINSTALL_REQUEST@', $80010000, 5, 0, 1, $04200000, 0);
  if Request = -1 then
    Exit;
  Range.Internal := 0;
  Range.InternalHigh := 0;
  Range.Offset := 0;
  Range.OffsetHigh := 0;
  Range.EventHandle := 0;
  for Attempt := 1 to 5 do begin
    if TryLockLease(Request, 3, 0, 1, 0, Range) then begin
      Result := Request;
      Exit;
    end;
    Sleep(25);
  end;
  CloseKernelHandle(Request);
end;

function WaitForProgramLease(Manifest: String): Boolean;
var
  Attempt: Integer;
begin
  for Attempt := 1 to 150 do begin
    Result := AcquireProgramLease(Manifest);
    if Result then
      Exit;
    Sleep(100);
  end;
end;

function WaitForUninstallProgramLease(Root, Manifest: String): Boolean;
var
  Request: Integer;
begin
  Result := AcquireProgramLease(Manifest);
  if Result then
    Exit;
  Request := OpenProgramShutdownRequest(Root);
  if Request = -1 then
    Exit;
  try
    Log('Requested graceful ALCOMD Core shutdown before uninstall.');
    Result := WaitForProgramLease(Manifest);
  finally
    CloseKernelHandle(Request);
  end;
end;

procedure RemoveEmptyProgramDirectory(Path: String);
begin
  if PlainDirectoryChain(Path, False) and RemoveDir(Path) then
    Log('Removed empty ALCOMD program directory: ' + Path);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Root, Runtime, Manifest, UpdaterCommand, RetirementDigest, ProfileRoot: String;
  ExitCode: Integer;
  Retired, Verified: Boolean;
begin
  Root := ExpandConstant('{app}');
  if CurUninstallStep = usPostUninstall then begin
    ReleaseProgramLease;
    if EntryIsMissing(Root + '\' + ActiveRuntime) then begin
      if (UninstallScopePlan <> '') and
        RecordMatches(Root + '\' + ScopeDestinationPrepared, UninstallScopePlan) and
        RecordMatches(Root + '\' + ScopeDestinationCommit, UninstallScopePlan) then
        if DeleteFile(Root + '\' + ScopeDestinationPrepared) then
          DeleteFile(Root + '\' + ScopeDestinationCommit);
      if (RetiredUninstallDigest <> '') and
        PlainFileMatches(Root + '\' + ScopeTransition, RetiredUninstallDigest) then
        DeleteFile(Root + '\' + ScopeTransition);
      if RecordMatches(UninstallRootGuardPath, '@MANIFEST_DIGEST@' + #10) and
        RunRootWorker('check', Root) then begin
        // Remove directories after Inno removes the files, including the last leased manifest.
@UNINSTALL_DIRECTORIES@
      end;
      if RecordMatches(UninstallRootGuardPath, '@MANIFEST_DIGEST@' + #10) and
        RunRootWorker('release', Root) then begin
        if not IsAdminInstallMode and
          RegQueryStringValue(HKEY_CURRENT_USER, UserScopeLocatorKey, 'OwnedRoot', ProfileRoot) and
          (CompareText(ProfileRoot, Root) = 0) then
          RegDeleteValue(HKEY_CURRENT_USER, UserScopeLocatorKey, 'OwnedRoot');
        if DeleteFile(UninstallRootGuardPath) then
          RemoveDir(Root);
      end else
        Log('The ALCOMD installation locator was kept for recovery.');
    end;
    if LocalDataCleanupReady and EntryIsMissing(Root + '\' + ActiveRuntime) and
      not RegKeyExists(InstallRegistryRoot, UninstallKey) then
      FinishLocalDataCleanup;
    Exit;
  end;
  if CurUninstallStep <> usUninstall then
    Exit;
  Runtime := Root + '\runtime\@APP_VERSION@';
  Manifest := Runtime + '\@MANIFEST_NAME@';
  RetirementDigest := ExpandConstant('{param:ALCOMDRetireScope|}');
  Retired := RetirementDigest <> '';
  if Retired then
    Verified := LowerDigest(RetirementDigest) and
      PlainFileMatches(Root + '\' + ScopeTransition, RetirementDigest) and
      EntryIsMissing(Root + '\' + ActiveRuntime)
  else
    Verified := EntryIsMissing(Root + '\' + ScopeTransition) and
      RecordMatches(Root + '\' + ActiveRuntime, '@APP_VERSION@' + #10);
  if not MatchesReservedRoot(Root) or
    (RegKeyExists(InstallRegistryRoot, UninstallKey) and not OwnedUninstallRoot(Root)) or
    not PlainDirectoryChain(Runtime, False) or
    not PlainDirectoryChain(Root + '\bin', False) or
    not EntryIsMissing(Root + '\' + UpdateIntent) or
    not Verified or
    not PlainFileMatches(Manifest, '@MANIFEST_DIGEST@') then begin
    Log('Could not confirm installed ALCOMD program ownership. No files were removed.');
    SuppressibleMsgBox(CustomMessage('UninstallFilesUnverified'),
      mbError, MB_OK, IDOK);
    Abort;
  end;
  if not PreserveUninstallRootWorker(Runtime) or not RunRootWorker('check', Root) then begin
    Log('The protected ALCOMD installation locator could not be verified. No files were removed.');
    Abort;
  end;
  if not Retired and not UninstallSilent and (RootWorkerStatus('check-programs', Root) = 6) then begin
    if not ShowUninstallProgramStep(CustomMessage('UninstallCloseProgramsNotice')) then
      Abort;
    while not CloseProgramsInUninstallWindow(Root) do
      if not ShowUninstallProgramStep(CustomMessage('UninstallProgramsRunning')) then
        Abort;
  end;
  if Retired then
    Verified := AcquireProgramLease(Manifest)
  else
    Verified := WaitForUninstallProgramLease(Root, Manifest);
  while not Verified do begin
    Log('Could not lock the installed ALCOMD runtime. No files were removed.');
    if Retired or UninstallSilent or
      not ShowUninstallProgramStep(CustomMessage('UninstallCloseApplications')) then
      Abort;
    Verified := WaitForUninstallProgramLease(Root, Manifest);
  end;
  if not EntryIsMissing(Root + '\' + ScopeDestinationPrepared) or
    not EntryIsMissing(Root + '\' + ScopeDestinationCommit) then
    if not RecordText(Root + '\' + ScopeDestinationPrepared, 8192, UninstallScopePlan) or
      not RecordMatches(Root + '\' + ScopeDestinationCommit, UninstallScopePlan) then begin
      Log('Could not verify the committed Windows scope records. No files were removed.');
      Abort;
    end;
  if Retired then begin
    UpdaterCommand := 'verify-retired-windows-scope-uninstall --approved-plan ' + RetirementDigest;
    if IsAdminInstallMode then
      UpdaterCommand := UpdaterCommand + ' --machine';
  end else if IsAdminInstallMode then
    UpdaterCommand := 'verify-installed-uninstall'
  else
    UpdaterCommand := 'unregister-installed-core';
  Verified := False;
  repeat
    if not PlainFileMatches(Runtime + '\@UPDATER_FILE@', '@UPDATER_DIGEST@') or
      not PlainFileMatches(Runtime + '\@CRT_FILE@', '@CRT_DIGEST@') or
      not Exec(Runtime + '\@UPDATER_FILE@',
      UpdaterCommand + ' --source-sha @SOURCE_SHA@', Runtime, SW_HIDE,
      ewWaitUntilTerminated, ExitCode) then
      Break;
    if ExitCode <> 6 then begin
      Verified := ExitCode = 0;
      Break;
    end;
    Log('An installed ALCOMD program is still in use.');
    if UninstallSilent or
      not ShowUninstallProgramStep(CustomMessage('UninstallProgramsRunning')) then
      Abort;
  until False;
  if not Verified then begin
    Log('Could not verify all ALCOMD program files or update the owned registration. The installation was kept.');
    SuppressibleMsgBox(CustomMessage('UninstallRegistrationUnverified'),
      mbError, MB_OK, IDOK);
    Abort;
  end;
  // Keep the protected directory identity available until post-uninstall releases its locator.
  UninstallRootGuardPath := Root + '\' + RootUninstallGuard;
  if not RecordMatches(UninstallRootGuardPath, '@MANIFEST_DIGEST@' + #10) and
    (not EntryIsMissing(UninstallRootGuardPath) or
      not PublishRecord(UninstallRootGuardPath, '@MANIFEST_DIGEST@' + #10)) then
    Abort;
  if not RemoveOwnedCliPath then begin
    Log('Could not remove the ALCOMD-owned CLI PATH entry.');
    SuppressibleMsgBox(CustomMessage('UninstallCliPathFailed'),
      mbInformation, MB_OK, IDOK);
    if Retired then
      Abort;
  end;
  if not RemoveOwnedShortcut(StartMenuEntry, Root + '\' + StartMenuReceipt) and Retired then
    Abort;
  if not RemoveOwnedShortcut(DesktopEntry, Root + '\' + DesktopReceipt) and Retired then
    Abort;
  if not RemoveOwnedProductProtocol(Root, Retired) then begin
    Log('Could not remove the ALCOMD-owned link protocol.');
    Abort;
  end;
  if Retired then begin
    RetiredUninstallDigest := RetirementDigest;
    Exit;
  end;
  if not RecordMatches(Root + '\' + ActiveRuntime, '@APP_VERSION@' + #10) or
    not DeleteFile(Root + '\' + ActiveRuntime) then begin
    Log('Could not remove the ALCOMD active-runtime record.');
    Abort;
  end;
  LocalDataCleanupReady := RemoveLocalData and not IsAdminInstallMode and not Retired;
end;

procedure DeinitializeSetup;
begin
  RestoreUncommittedScope;
  ReleaseProgramLease;
end;

procedure DeinitializeUninstall;
begin
  ReleaseProgramLease;
  if (UninstallRootGuardPath <> '') and RecordMatches(UninstallRootGuardPath, '@MANIFEST_DIGEST@' + #10) then
    DeleteFile(UninstallRootGuardPath);
end;
