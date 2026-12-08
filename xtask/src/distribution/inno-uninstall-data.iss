var
  RemoveLocalData, LocalDataCleanupReady: Boolean;

function LocalProductData: String;
begin
  Result := ExpandConstant('{localappdata}\@DATA_DIRECTORY@\data');
end;

function InitializeUninstall: Boolean;
var
  Options: TSetupForm;
  Choice: TNewCheckBox;
  Hint: TNewStaticText;
  ContinueButton, CancelButton: TNewButton;
begin
  Result := True;
  // A machine uninstall may run under a different account's elevated token.
  if UninstallSilent or IsAdminInstallMode or
    (ExpandConstant('{param:ALCOMDRetireScope|}') <> '') or EntryIsMissing(LocalProductData) then
    Exit;
  Options := CreateCustomForm;
  try
    Options.ClientWidth := ScaleX(465);
    Options.Caption := CustomMessage('DataCleanupTitle');
    Choice := TNewCheckBox.Create(Options);
    Choice.Parent := Options;
    Choice.SetBounds(ScaleX(16), ScaleY(16), Options.ClientWidth - ScaleX(32), ScaleY(22));
    Choice.Caption := CustomMessage('DataCleanupDescription');
    Choice.Checked := False;
    Hint := TNewStaticText.Create(Options);
    Hint.Parent := Options;
    Hint.AutoSize := False;
    Hint.WordWrap := True;
    Hint.SetBounds(Choice.Left, Choice.Top + Choice.Height + ScaleY(8), Choice.Width, ScaleY(60));
    Hint.Caption := CustomMessage('DataCleanupHint');
    Hint.AdjustHeight;
    ContinueButton := TNewButton.Create(Options);
    ContinueButton.Parent := Options;
    ContinueButton.Caption := SetupMessage(msgButtonOK);
    ContinueButton.ModalResult := mrOk;
    ContinueButton.Default := True;
    CancelButton := TNewButton.Create(Options);
    CancelButton.Parent := Options;
    CancelButton.Caption := SetupMessage(msgButtonCancel);
    CancelButton.ModalResult := mrCancel;
    CancelButton.Cancel := True;
    CancelButton.SetBounds(Options.ClientWidth - ScaleX(104), Hint.Top + Hint.Height + ScaleY(16),
      ScaleX(88), ScaleY(26));
    ContinueButton.SetBounds(CancelButton.Left - ScaleX(96), CancelButton.Top,
      CancelButton.Width, CancelButton.Height);
    Options.ClientHeight := CancelButton.Top + CancelButton.Height + ScaleY(16);
    Options.ActiveControl := ContinueButton;
    Result := Options.ShowModal = mrOk;
    if Result and Choice.Checked then begin
      Result := MsgBox(CustomMessage('DataCleanupConfirm'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
      RemoveLocalData := Result;
    end;
  finally
    Options.Free;
  end;
end;

function ManagedDataDirectory(Parent, Name: String): Boolean;
begin
  Result := False;
  if Parent = '' then
    Result := (Name = 'config') or (Name = 'extensions') or (Name = 'package-cache') or
      (Name = 'templates') or (Name = 'unity-migration-recovery') or (Name = 'user-package-staging')
  else if Parent = '\extensions' then
    Result := (Name = 'packages') or (Name = 'staging') or (Name = 'backups') or (Name = 'source-cache')
  else if Parent = '\package-cache' then
    Result := (Name = 'sha256') or (Name = 'incoming')
  else if Parent = '\package-cache\sha256' then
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
      (Name = 'client-catalog-v1.json')
  else if Parent = '\config' then
    Result := (Name = 'settings.toml') or (Name = 'settings.toml.new') or (Name = 'settings.toml.bak')
  else if Parent = '\templates' then
    Result := (Name = '@BLANK_TEMPLATE_DIGEST@.@TEMPLATE_EXTENSION@') and
      PlainFile(Directory + '\' + Name) and FileSize64(Directory + '\' + Name, Size) and
      (Size > 0) and (Size <= 1024 * 1024) and
      PlainFileMatches(Directory + '\' + Name, '@BLANK_TEMPLATE_DIGEST@')
  else begin
    CacheRoot := '\package-cache\sha256\';
    if (Length(Parent) = Length(CacheRoot) + 2) and (Pos(CacheRoot, Parent) = 1) then begin
      Digest := Copy(Name, 1, 64);
      Result := LowerDigest(Digest) and (Name = Digest + '.zip') and
        (Parent = CacheRoot + Copy(Digest, 1, 2));
    end;
  end;
end;

function ManagedDataTree(Root, Relative: String; var Remaining: Integer; Remove: Boolean): Boolean;
var
  Directory, Name: String;
  Entry: TFindRec;
begin
  Result := False;
  Directory := Root + Relative;
  if not PlainDirectoryChain(Directory, False) or not FindFirst(Directory + '\*', Entry) then
    Exit;
  try
    repeat
      Name := Entry.Name;
      if (Name <> '.') and (Name <> '..') then begin
        Remaining := Remaining - 1;
        if (Remaining < 0) or (Entry.Attributes and FILE_ATTRIBUTE_REPARSE_POINT <> 0) then
          Exit;
        if Entry.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0 then begin
          if not ManagedDataDirectory(Relative, Name) or
            not ManagedDataTree(Root, Relative + '\' + Name, Remaining, Remove) then
            Exit;
        end else begin
          if not ManagedDataFile(Directory, Relative, Name) then
            Exit;
          if Remove and (not PlainDirectoryChain(Directory, False) or
            not PlainFile(Directory + '\' + Name) or not DeleteFile(Directory + '\' + Name)) then
            Exit;
        end;
      end;
    until not FindNext(Entry);
    Result := True;
  finally
    FindClose(Entry);
  end;
  if Result and Remove then
    Result := PlainDirectoryChain(Directory, False) and RemoveDir(Directory);
end;

procedure FinishLocalDataCleanup;
var
  Root, Detached: String;
  Remaining: Integer;
begin
  Root := LocalProductData;
  if EntryIsMissing(Root) then
    Exit;
  Remaining := 100000;
  // Treat backups, pending work, installed extension data and unrecognized content
  // as ambiguous. Inspect everything before making a change to the account's data.
  if not PlainDirectoryChain(Root, False) or not PlainFile(Root + '\state.db') or
    not ManagedDataTree(Root, '', Remaining, False) then begin
    SuppressibleMsgBox(CustomMessage('DataCleanupKept'), mbInformation, MB_OK, IDOK);
    Exit;
  end;
  Detached := GenerateUniqueName(AddBackslash(ExtractFileDir(Root)), '.data-removal');
  if (Detached = '') or not RenameFile(Root, Detached) then begin
    SuppressibleMsgBox(CustomMessage('DataCleanupFailed'), mbInformation, MB_OK, IDOK);
    Exit;
  end;
  Remaining := 100000;
  if not ManagedDataTree(Detached, '', Remaining, False) then begin
    if RenameFile(Detached, Root) then
      SuppressibleMsgBox(CustomMessage('DataCleanupKept'), mbInformation, MB_OK, IDOK)
    else
      SuppressibleMsgBox(CustomMessage('DataCleanupFailed') + #13#10 + Detached, mbInformation, MB_OK, IDOK);
    Exit;
  end;
  Remaining := 100000;
  if not ManagedDataTree(Detached, '', Remaining, True) then
    SuppressibleMsgBox(CustomMessage('DataCleanupFailed') + #13#10 + Detached, mbInformation, MB_OK, IDOK);
end;
