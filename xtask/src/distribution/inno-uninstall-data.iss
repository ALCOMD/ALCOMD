var
  RemoveLocalData, LocalDataCleanupReady: Boolean;

function LocalProductData: String;
begin
  Result := ExpandConstant('{localappdata}\@DATA_DIRECTORY@\data');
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

procedure InitializeUninstallProgressForm;
var
  KeepLocalData: Boolean;
begin
  // A machine uninstall may run under a different account's elevated token.
  if UninstallSilent or IsAdminInstallMode or
    (ExpandConstant('{param:ALCOMDRetireScope|}') <> '') or EntryIsMissing(LocalProductData) then
    Exit;
  KeepLocalData := True;
  if not ShowUninstallStep(CustomMessage('UninstallDataTitle'), CustomMessage('UninstallDataDescription'),
    CustomMessage('UninstallKeepData'), KeepLocalData) then
    Abort;
  RemoveLocalData := not KeepLocalData;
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
