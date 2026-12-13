const
  ProcessQueryLimitedInformation = $1000;
  CleanupTokenAccess = $000E; // TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_IMPERSONATE
  TokenElevationClass = 20;
  RoamingAppDataFolder = $001A;
  LocalAppDataFolder = $001C;
  FolderPathCapacity = 260; // SHGetFolderPathW requires MAX_PATH characters

var
  RemoveLocalData: Boolean;

function GetShellWindow: Integer;
  external 'GetShellWindow@user32.dll stdcall uninstallonly';
function GetWindowThreadProcessId(Window: Integer; var ProcessId: Cardinal): Cardinal;
  external 'GetWindowThreadProcessId@user32.dll stdcall uninstallonly';
function OpenProcess(Access: Cardinal; InheritHandle: Boolean; ProcessId: Cardinal): Integer;
  external 'OpenProcess@kernel32.dll stdcall uninstallonly';
function OpenProcessToken(Process: Integer; Access: Cardinal; var Token: Integer): Boolean;
  external 'OpenProcessToken@advapi32.dll stdcall uninstallonly';
function GetTokenInformation(Token: Integer; InformationClass: Cardinal;
  var Value: Cardinal; Length: Cardinal; var ReturnedLength: Cardinal): Boolean;
  external 'GetTokenInformation@advapi32.dll stdcall uninstallonly';
function ImpersonateLoggedOnUser(Token: Integer): Boolean;
  external 'ImpersonateLoggedOnUser@advapi32.dll stdcall uninstallonly';
function RevertToSelf: Boolean;
  external 'RevertToSelf@advapi32.dll stdcall uninstallonly';
procedure ExitProcess(Code: Cardinal);
  external 'ExitProcess@kernel32.dll stdcall uninstallonly';
function GetCleanupFolder(Window, Folder, Token: Integer; Flags: Cardinal; Buffer: String): Integer;
  external 'SHGetFolderPathW@shell32.dll stdcall uninstallonly';

function OpenDesktopUserToken: Integer;
var Window, Process, Token: Integer; ProcessId, Elevated, ReturnedLength: Cardinal;
begin
  Result := 0;
  Window := GetShellWindow;
  if (Window = 0) or (GetWindowThreadProcessId(Window, ProcessId) = 0) then Exit;
  Process := OpenProcess(ProcessQueryLimitedInformation, False, ProcessId);
  if Process = 0 then Exit;
  try
    if not OpenProcessToken(Process, CleanupTokenAccess, Token) then Exit;
    if GetTokenInformation(Token, TokenElevationClass, Elevated, 4, ReturnedLength) and
      (Elevated = 0) then
      Result := Token
    else
      CloseWindowsHandle(Token);
  finally
    CloseWindowsHandle(Process);
  end;
end;

function CleanupBase(Token, FolderId: Integer): String;
var Folder: String; Terminator: Integer;
begin
  Result := '';
  SetLength(Folder, FolderPathCapacity);
  if GetCleanupFolder(0, FolderId, Token, 0, Folder) <> 0 then Exit;
  Terminator := Pos(#0, Folder);
  if Terminator > 1 then
    Result := RemoveBackslashUnlessRoot(Copy(Folder, 1, Terminator - 1));
end;

function ShowUninstallStep(Title, Description, CheckCaption: String; var Checked: Boolean): Boolean;
var
  Page: TNewNotebookPage;
  DescriptionLabel: TNewStaticText;
  CheckBox: TNewCheckBox;
  NextButton: TNewButton;
  OldPageName, OldDescription: String;
  OldCancelResult: Integer;
  OldCancelEnabled, WasVisible: Boolean;
begin
  Result := False;
  WasVisible := UninstallProgressForm.Visible;
  if WasVisible then
    UninstallProgressForm.Hide;
  OldPageName := UninstallProgressForm.PageNameLabel.Caption;
  OldDescription := UninstallProgressForm.PageDescriptionLabel.Caption;
  OldCancelResult := UninstallProgressForm.CancelButton.ModalResult;
  OldCancelEnabled := UninstallProgressForm.CancelButton.Enabled;

  Page := TNewNotebookPage.Create(UninstallProgressForm);
  Page.Notebook := UninstallProgressForm.InnerNotebook;
  UninstallProgressForm.InnerNotebook.ActivePage := Page;
  NextButton := TNewButton.Create(UninstallProgressForm);
  try
    DescriptionLabel := TNewStaticText.Create(Page);
    DescriptionLabel.Parent := Page;
    DescriptionLabel.AutoSize := False;
    DescriptionLabel.WordWrap := True;
    if CheckCaption = '' then
      DescriptionLabel.SetBounds(0, ScaleY(8), Page.ClientWidth, Page.ClientHeight - ScaleY(8))
    else
      DescriptionLabel.SetBounds(0, ScaleY(8), Page.ClientWidth, ScaleY(64));
    DescriptionLabel.Caption := Description;
    CheckBox := TNewCheckBox.Create(Page);
    CheckBox.Parent := Page;
    CheckBox.SetBounds(0, ScaleY(82), Page.ClientWidth, ScaleY(26));
    CheckBox.Caption := CheckCaption;
    CheckBox.Visible := CheckCaption <> '';
    CheckBox.Checked := Checked;

    NextButton.Parent := UninstallProgressForm.CancelButton.Parent;
    NextButton.Caption := SetupMessage(msgButtonNext);
    NextButton.Width := UninstallProgressForm.CalculateButtonWidth([NextButton.Caption]);
    NextButton.Height := UninstallProgressForm.CancelButton.Height;
    NextButton.Top := UninstallProgressForm.CancelButton.Top;
    NextButton.Left := UninstallProgressForm.CancelButton.Left - ScaleX(8) - NextButton.Width;
    NextButton.Default := True;
    NextButton.ModalResult := mrOk;
    UninstallProgressForm.CancelButton.Enabled := True;
    UninstallProgressForm.CancelButton.ModalResult := mrCancel;
    UninstallProgressForm.PageNameLabel.Caption := Title;
    UninstallProgressForm.PageDescriptionLabel.Caption := '';
    UninstallProgressForm.ActiveControl := NextButton;
    Result := UninstallProgressForm.ShowModal = mrOk;
    if Result and CheckBox.Visible then
      Checked := CheckBox.Checked;
  finally
    UninstallProgressForm.InnerNotebook.ActivePage := UninstallProgressForm.InstallingPage;
    UninstallProgressForm.PageNameLabel.Caption := OldPageName;
    UninstallProgressForm.PageDescriptionLabel.Caption := OldDescription;
    UninstallProgressForm.CancelButton.ModalResult := OldCancelResult;
    UninstallProgressForm.CancelButton.Enabled := OldCancelEnabled;
    NextButton.Free;
    Page.Free;
    if WasVisible and Result then
      UninstallProgressForm.Show;
  end;
end;

function ShowUninstallProgramStep(Description: String): Boolean;
var
  Unused: Boolean;
begin
  Unused := False;
  Result := ShowUninstallStep(CustomMessage('UninstallCloseProgramsTitle'), Description, '', Unused);
end;

procedure SelectUninstallData(Silent: Boolean);
begin
  RemoveLocalData := False;
  if Silent then Exit;
  if not ShowUninstallStep(CustomMessage('UninstallDataTitle'), CustomMessage('UninstallDataDescription'),
    CustomMessage('UninstallClearData'), RemoveLocalData) then
    Abort;
end;

procedure InitializeUninstallProgressForm;
begin
  SelectUninstallData(UninstallSilent);
end;

function ManagedDataDirectory(Parent, Name: String): Boolean;
begin
  Result := False;
  if Parent = '' then
    Result := (Name = 'config') or (Name = 'package-cache') or (Name = 'templates') or
      (Name = 'extensions') or (Name = 'unity-migration-recovery') or (Name = 'user-package-staging')
  else if Parent = '\extensions' then
    Result := (Name = 'source-cache') or (Name = 'packages') or (Name = 'data') or
      (Name = 'staging') or (Name = 'backups')
  else if Parent = '\unity-migration-recovery' then
    Result := Name = 'unity-migration'
  else if (Parent = '\package-cache') or (Parent = '\extensions\source-cache') then
    Result := (Name = 'sha256') or (Name = 'incoming')
  else if (Parent = '\package-cache\sha256') or (Parent = '\extensions\source-cache\sha256') then
    Result := (Length(Name) = 2) and LowerDigest(Name + StringOfChar('0', 62));
end;

function ManagedDataFile(Directory, Parent, Name: String): Boolean;
var
  Digest, CacheRoot: String;
  Size: Int64;
begin
  Result := False;
  if Parent = '' then
    Result := (Name = 'state.db') or (Name = 'state.db-wal') or
      (Name = 'state.db-shm') or (Name = 'state.db-journal') or
      (Name = 'client-catalog-v1.json') or (Name = 'core-installation-v1')
  else if Parent = '\config' then
    Result := (Name = 'settings.toml') or (Name = 'settings.toml.new') or (Name = 'settings.toml.bak')
  else if Parent = '\templates' then
    Result := (Name = '@BLANK_TEMPLATE_DIGEST@.@TEMPLATE_EXTENSION@') and
      PlainFile(Directory + '\' + Name) and FileSize64(Directory + '\' + Name, Size) and
      (Size > 0) and (Size <= 1024 * 1024) and
      PlainFileMatches(Directory + '\' + Name, '@BLANK_TEMPLATE_DIGEST@')
  else begin
    Digest := Copy(Name, 1, 64);
    if not LowerDigest(Digest) then Exit;
    CacheRoot := '\package-cache\sha256\' + Copy(Digest, 1, 2);
    if ((Parent = CacheRoot) and ((Name = Digest + '.zip') or (Name = Digest + '.manifest.json'))) or
      ((Parent = '\extensions\source-cache\sha256\' + Copy(Digest, 1, 2)) and (Name = Digest + '.zip')) then
      Result := PlainFileMatches(Directory + '\' + Name, Digest);
  end;
end;

// Only visit browser cache locations, never the profile or an arbitrary subtree.
function BrowserCacheDirectory(Parent, Name: String): Boolean;
begin
  Result := False;
  if Parent = '' then
    Result := (Name = 'Default') or (Name = 'ShaderCache') or (Name = 'GrShaderCache') or
      (Name = 'GPUPersistentCache')
  else if Parent = '\Default' then
    Result := (Name = 'Cache') or (Name = 'Code Cache') or (Name = 'GPUCache') or
      (Name = 'DawnGraphiteCache') or (Name = 'DawnWebGPUCache')
  else if Parent = '\Default\Cache' then
    Result := Name = 'Cache_Data'
  else if Parent = '\Default\Code Cache' then
    Result := (Name = 'js') or (Name = 'wasm')
  else if (Parent = '\Default\Cache\Cache_Data') or (Parent = '\Default\Code Cache\js') or
    (Parent = '\Default\Code Cache\wasm') then
    Result := Name = 'index-dir';
end;

function BrowserCacheFile(Parent, Name: String): Boolean;
var L: Integer;
begin
  Result := False;
  if (Parent = '') or (Parent = '\Default') or (Parent = '\Default\Cache') or
    (Parent = '\Default\Code Cache') then Exit;
  if ExtractFileName(Parent) = 'index-dir' then begin
    Result := Name = 'the-real-index';
    Exit;
  end;
  L := Length(Name);
  Result := (Name = 'index') or (Name = 'data_0') or (Name = 'data_1') or
    (Name = 'data_2') or (Name = 'data_3') or
    ((L = 8) and (Copy(Name, 1, 2) = 'f_') and LowerDigest(Copy(Name, 3, 6) + StringOfChar('0', 58))) or
    ((L = 18) and (Copy(Name, 17, 1) = '_') and (Pos(Name[18], '01s') > 0) and
      LowerDigest(Copy(Name, 1, 16) + StringOfChar('0', 48)));
end;

function RemoveManagedData(Root, Relative: String; Browser: Boolean; var Remaining: Integer): Boolean;
var
  Directory, Name: String;
  Entry: TFindRec;
  ExtensionContent: Boolean;
begin
  Result := False;
  // Installed trees and private data may contain arbitrary extension-defined
  // filenames. Never apply this policy to the parent, backups or staging.
  ExtensionContent := not Browser and
    ((Pos('\extensions\packages\', Relative + '\') = 1) or
     (Pos('\extensions\data\', Relative + '\') = 1));
  Directory := Root + Relative;
  if not PlainDirectoryChain(Directory, False) or not FindFirst(Directory + '\*', Entry) then
    Exit;
  Result := True;
  try
    repeat
      Name := Entry.Name;
      if (Name <> '.') and (Name <> '..') then begin
        Remaining := Remaining - 1;
        if Remaining < 0 then begin
          Result := False;
          Exit;
        end;
        if (Entry.Attributes and FILE_ATTRIBUTE_REPARSE_POINT <> 0) or
          (Copy(Name, Length(Name), 1) = '.') or (Copy(Name, Length(Name), 1) = ' ') then begin
          // Do not follow a redirect or let Win32 normalize a different name.
          if ExtensionContent or ((Relative = '\extensions') and
            ((Name = 'packages') or (Name = 'data'))) then Result := False;
        end else begin
          if Entry.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0 then begin
            if (ExtensionContent or (Browser and BrowserCacheDirectory(Relative, Name)) or
              (not Browser and ManagedDataDirectory(Relative, Name))) and
              not RemoveManagedData(Root, Relative + '\' + Name, Browser, Remaining) then
              Result := False;
          end else if (ExtensionContent or (Browser and BrowserCacheFile(Relative, Name)) or
            (not Browser and ManagedDataFile(Directory, Relative, Name))) and
            (not PlainDirectoryChain(Directory, False) or
              not PlainFile(Directory + '\' + Name) or not DeleteFile(Directory + '\' + Name)) then
            Result := False;
        end;
      end;
    until not FindNext(Entry);
  finally
    FindClose(Entry);
  end;
  if PlainDirectoryChain(Directory, False) then begin
    if not RemoveDir(Directory) and ExtensionContent then Result := False;
  end else
    Result := False;
end;

function CleanProductFolders(LocalBase, RoamingBase: String): Boolean;
var Root, Settings, Progress: String; Remaining: Integer;
begin
  Result := False;
  if (LocalBase = '') or (RoamingBase = '') then Exit;
  Remaining := 100000;
  Root := LocalBase + '\@DATA_DIRECTORY@\data';
  Result := EntryIsMissing(Root) or RemoveManagedData(Root, '', False, Remaining);
  if PlainDirectoryChain(ExtractFileDir(Root), False) then RemoveDir(ExtractFileDir(Root));
  Settings := RoamingBase + '\@BUNDLE_IDENTIFIER@';
  Progress := Settings + '\onboarding.json';
  if not EntryIsMissing(Settings) then begin
    if not PlainDirectoryChain(Settings, False) then
      Result := False
    else begin
      if not EntryIsMissing(Progress) and (not PlainFile(Progress) or not DeleteFile(Progress)) then
        Result := False;
      RemoveDir(Settings);
    end;
  end;
  Root := LocalBase + '\@BUNDLE_IDENTIFIER@\EBWebView';
  if not EntryIsMissing(Root) and not RemoveManagedData(Root, '', True, Remaining) then
    Result := False;
  if PlainDirectoryChain(ExtractFileDir(Root), False) then RemoveDir(ExtractFileDir(Root));
end;

function CleanLocalData(Token: Integer): Boolean;
begin
  Result := CleanProductFolders(CleanupBase(Token, LocalAppDataFolder),
    CleanupBase(Token, RoamingAppDataFolder));
end;

procedure FinishLocalDataCleanup;
var Token: Integer; Cleaned: Boolean;
begin
  Cleaned := False;
  try
    if not IsAdminInstallMode then
      Cleaned := CleanLocalData(0)
    else begin
      Token := OpenDesktopUserToken;
      if Token <> 0 then
        try
          // Resolve and change only the desktop user's data, with that user's access.
          if ImpersonateLoggedOnUser(Token) then
            try
              Cleaned := CleanLocalData(Token);
            finally
              if not RevertToSelf then ExitProcess(1);
            end;
        finally
          CloseWindowsHandle(Token);
        end;
    end;
  except
    Log('Local data cleanup failed: ' + GetExceptionMessage);
  end;
  if not Cleaned then
    SuppressibleMsgBox(CustomMessage('DataCleanupFailed'), mbInformation, MB_OK, IDOK);
end;
