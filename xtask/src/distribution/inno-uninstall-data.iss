var
  RemoveLocalData: Boolean;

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

// Uninstall removes the runtime before usPostUninstall. Stage only the
// manifest-pinned worker and its DLLs in the uninstaller's private temp dir.
function StageCleanupWorker(Root: String): Boolean;
var Source: String;
begin
  Result := False;
  WorkerDirectory := ExpandConstant('{tmp}\cleanup-worker');
  Source := Root + '\runtime\';
  if not CreateDir(WorkerDirectory) then Exit;
  if not FileCopy(Source + '@UPDATER_FILE@', WorkerDirectory + '\@UPDATER_FILE@', True) then Exit;
@COPY_CLEANUP_DLLS@
  Result := WorkerReady;
end;

function RunCleanupWorker(Desktop: Boolean): Boolean;
var Args: String; Status: Integer;
begin
  Args := 'clear-uninstalled-data';
  if Desktop then Args := Args + ' --desktop';
  Result := (WorkerDirectory <> '') and WorkerReady and
    Exec(WorkerDirectory + '\@UPDATER_FILE@', Args, WorkerDirectory, SW_HIDE,
      ewWaitUntilTerminated, Status) and (Status = 0);
end;

procedure FinishLocalDataCleanup;
begin
  if not RunCleanupWorker(IsAdminInstallMode) then
    SuppressibleMsgBox(CustomMessage('DataCleanupFailed'), mbInformation, MB_OK, IDOK);
end;
