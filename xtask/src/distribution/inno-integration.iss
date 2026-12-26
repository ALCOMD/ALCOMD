function EnvironmentKey: String;
begin
  if IsAdminInstallMode then
    Result := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  else
    Result := 'Environment';
end;

function ReadPath(var Value: String; var Kind: Cardinal): Boolean;
var Hive, Size: Cardinal; Status: Integer;
begin
  if IsAdminInstallMode then Hive := HKEY_LOCAL_MACHINE else Hive := HKEY_CURRENT_USER;
  Value := ''; Kind := 0; Size := 0;
  Status := ReadRegistryValueType(Hive, EnvironmentKey, 'Path', $10000006, Kind, 0, Size);
  Result := Status = 2;
  if Result then begin Kind := 0; Exit; end;
  Result := (Status = 0) and (Size <= 65534) and
    RegQueryStringValue(HKA64, EnvironmentKey, 'Path', Value);
end;

function WritePath(Value: String; Kind: Cardinal): Boolean;
begin
  case Kind of
    0: Result := RegDeleteValue(HKA64, EnvironmentKey, 'Path');
    1: Result := RegWriteStringValue(HKA64, EnvironmentKey, 'Path', Value);
    2: Result := RegWriteExpandStringValue(HKA64, EnvironmentKey, 'Path', Value);
  else
    Result := False;
  end;
end;

function ContainsPathEntry(Value, Entry: String): Boolean;
var Delimiter: Integer; Candidate: String;
begin
  Value := Value + ';';
  Result := False;
  while Value <> '' do begin
    Delimiter := Pos(';', Value);
    Candidate := Trim(Copy(Value, 1, Delimiter - 1));
    Delete(Value, 1, Delimiter);
    if (Length(Candidate) >= 2) and (Candidate[1] = '"') and
      (Candidate[Length(Candidate)] = '"') then
      Candidate := Copy(Candidate, 2, Length(Candidate) - 2);
    if CompareText(RemoveBackslashUnlessRoot(Candidate), Entry) = 0 then begin
      Result := True;
      Exit;
    end;
  end;
end;

function InstallCliPath: Boolean;
var Entry, Value, Receipt: String; Kind: Cardinal;
begin
  Result := False;
  Entry := ExpandConstant('{app}');
  if (Pos(';', Entry) <> 0) or (Pos('%', Entry) <> 0) or not ReadPath(Value, Kind) then Exit;
  if ContainsPathEntry(Value, Entry) then begin Result := True; Exit; end;
  if Kind = 0 then begin Receipt := 'missing|' + Entry; Kind := 2; end
  else Receipt := 'existing|' + Entry;
  if Value <> '' then Value := Value + ';';
  Value := Value + Entry;
  if Length(Value) > 32766 then Exit;
  if not RegWriteStringValue(HKA64, IntegrationKey, 'PathOwner', Receipt) then Exit;
  Result := WritePath(Value, Kind);
  if not Result then RegDeleteValue(HKA64, IntegrationKey, 'PathOwner');
end;

procedure RemoveCliPath;
var Entry, Value, Receipt, Token: String; Kind: Cardinal; Position: Integer;
begin
  Entry := ExpandConstant('{app}');
  if not RegQueryStringValue(HKA64, IntegrationKey, 'PathOwner', Receipt) or
    ((Receipt <> 'missing|' + Entry) and (Receipt <> 'existing|' + Entry)) then Exit;
  if not ReadPath(Value, Kind) then begin Log('Cannot read the current PATH; leaving it unchanged.'); Exit; end;
  Value := ';' + Value + ';';
  Token := ';' + Entry + ';';
  Position := Pos(Token, Value);
  if (Position <> 0) and (Pos(Token, Copy(Value, Position + Length(Token) - 1, Length(Value))) = 0) then begin
    Delete(Value, Position, Length(Token) - 1);
    Value := Copy(Value, 2, Length(Value) - 2);
    if (Value = '') and (Receipt = 'missing|' + Entry) then Kind := 0;
    if not WritePath(Value, Kind) then Log('Could not remove the ALCOMD PATH entry.');
  end;
  RegDeleteValue(HKA64, IntegrationKey, 'PathOwner');
end;

{ One registry value binds the digest to the exact path in this installation scope. }
function ReadShortcut(Receipt, Destination: String; var Path, Digest: String): Boolean;
var Value, Name: String; I: Integer;
begin
  Result := False;
  if not RegQueryStringValue(HKA64, IntegrationKey, Receipt, Value) or
    (Pos('|', Value) <> 65) then Exit;
  Digest := Copy(Value, 1, 64);
  for I := 1 to Length(Digest) do
    if Pos(Digest[I], '0123456789abcdef') = 0 then Exit;
  Path := Copy(Value, 66, Length(Value));
  Name := ExtractFileName(Path);
  { The installer only emits alphanumeric display names with optional spaces.
    Never use an unchecked registry path as a deletion target. }
  if (CompareText(Path, AddBackslash(ExtractFileDir(Destination)) + Name) <> 0) or
    (Length(Name) <= 4) or (ExtractFileExt(Name) <> '.lnk') then Exit;
  for I := 1 to Length(Name) - 4 do
    if Pos(Name[I], 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 ') = 0 then Exit;
  Result := True;
end;

function RetireShortcut(Path, Digest: String): Boolean;
begin
  Result := EntryIsMissing(Path);
  if Result or not PlainFile(Path) then Exit;
  try
    if CompareText(GetSHA256OfFile(Path), Digest) <> 0 then begin
      Log('Keeping modified shortcut: ' + Path);
      Result := True;
      Exit;
    end;
  except
    Log('Could not verify shortcut: ' + Path + ': ' + GetExceptionMessage);
    Exit;
  end;
  Result := DeleteFile(Path);
  if not Result then
    Log('Could not remove shortcut ' + Path + ': ' + SysErrorMessage(DLLGetLastError));
end;

const MoveFileReplaceExisting = 1;

function MoveShortcutFile(Source, Destination: String; Flags: Cardinal): Boolean;
  external 'MoveFileExW@kernel32.dll stdcall';

function PublishShortcut(Receipt, Candidate, Destination: String): Boolean;
var Previous, Digest, NewDigest, Staged: String;
  Recorded, Renamed, Missing: Boolean;
begin
  Result := False;
  if not PlainFile(Candidate) then Exit;
  Missing := EntryIsMissing(Destination);
  if not Missing and not PlainFile(Destination) then begin
    Log('Not a regular shortcut: ' + Destination);
    Exit;
  end;
  Recorded := ReadShortcut(Receipt, Destination, Previous, Digest);
  try
    NewDigest := Lowercase(GetSHA256OfFile(Candidate));
  except
    Log('Could not verify shortcut candidate: ' + GetExceptionMessage);
    Exit;
  end;
  { Replace the selected directory entry without writing through an existing link. }
  Staged := Destination + '.' + ExtractFileName(ExpandConstant('{tmp}')) + '.tmp';
  if not FileCopy(Candidate, Staged, True) then begin
    Log('Could not stage shortcut ' + Destination + ': ' + SysErrorMessage(DLLGetLastError));
    Exit;
  end;
  if not MoveShortcutFile(Staged, Destination, MoveFileReplaceExisting) then begin
    Log('Could not install shortcut ' + Destination + ': ' + SysErrorMessage(DLLGetLastError));
    RetireShortcut(Staged, NewDigest);
    Exit;
  end;
  Renamed := Recorded and (CompareText(Previous, Destination) <> 0);
  Log('Installed shortcut: ' + Destination);
  if not PlainFileMatches(Destination, NewDigest) then begin
    Log('Shortcut changed during installation: ' + Destination);
    Exit;
  end;
  if not RegWriteStringValue(HKA64, IntegrationKey, Receipt, NewDigest + '|' + Destination) then begin
    Log('Could not record shortcut ownership: ' + Destination);
    if Missing then RetireShortcut(Destination, NewDigest);
    Exit;
  end;
  if Renamed and not RetireShortcut(Previous, Digest) then begin
    { Keep the old receipt for a later repair if the old file is locked. }
    if RegWriteStringValue(HKA64, IntegrationKey, Receipt, Digest + '|' + Previous) then
      RetireShortcut(Destination, NewDigest);
    Exit;
  end;
  Result := True;
end;

procedure RemoveShortcut(Receipt, Destination: String);
var Path, Digest: String;
begin
  if not ReadShortcut(Receipt, Destination, Path, Digest) then Exit;
  if not RetireShortcut(Path, Digest) then Exit;
  RegDeleteValue(HKA64, IntegrationKey, Receipt);
end;

procedure ApplyAssociation(Remove: Boolean; Key, Name, Value: String);
var Current: String;
begin
  if Remove then begin
    if RegQueryStringValue(HKA64, Key, Name, Current) and (Current = Value) then begin
      if not RegDeleteValue(HKA64, Key, Name) then Log('Could not remove association value: ' + Key + '\' + Name);
      RegDeleteKeyIfEmpty(HKA64, Key);
    end;
  end else begin
    if not RegWriteStringValue(HKA64, Key, Name, Value) then Log('Could not register association value: ' + Key + '\' + Name);
  end;
end;

function SameInstallationCommand(Current, Gui: String): Boolean;
var Path, Root: String;
begin
  Result := False;
  if (Length(Current) < 7) or (Current[1] <> '"') or
     (Copy(Current, Length(Current) - 5, 6) <> '" "%1"') then Exit;
  Path := Copy(Current, 2, Length(Current) - 7);
  Root := ExtractFilePath(Gui);
  Result := (CompareText(Copy(Path, 1, Length(Root)), Root) = 0) and
    (CompareText(ExtractFileName(Path), ExtractFileName(Gui)) = 0) and
    (Pos('"', Path) = 0) and (Pos('\..\', Path) = 0) and (Pos('/', Path) = 0);
end;

procedure ApplyProtocol(Remove: Boolean; Key, Description, Gui: String);
var CommandKey, Command, Current, Owner: String;
begin
  CommandKey := Key + '\shell\open\command';
  Command := '"' + Gui + '" "%1"';
  if Remove then begin
    if RegValueExists(HKA64, CommandKey, 'DelegateExecute') or
       not RegQueryStringValue(HKA64, Key, '', Owner) or (Owner <> Description) or
       not RegQueryStringValue(HKA64, CommandKey, '', Current) or (Current <> Command) then Exit;
    ApplyAssociation(True, CommandKey, '', Command);
    RegDeleteKeyIfEmpty(HKA64, Key + '\shell\open');
    RegDeleteKeyIfEmpty(HKA64, Key + '\shell');
    ApplyAssociation(True, Key, 'URL Protocol', '');
    ApplyAssociation(True, Key, '', Description);
    Exit;
  end;
  // Do not shadow a machine-wide handler with a new per-user command.
  if not IsAdminInstallMode and not RegKeyExists(HKCU64, CommandKey) and
     RegKeyExists(HKLM64, CommandKey) then Exit;
  if RegValueExists(HKA64, CommandKey, 'DelegateExecute') or
     (RegValueExists(HKA64, CommandKey, '') and
      (not RegQueryStringValue(HKA64, CommandKey, '', Current) or
       ((Current <> '') and not SameInstallationCommand(Current, Gui)))) then begin
    if not RegValueExists(HKA64, Key, 'URL Protocol') then
      ApplyAssociation(False, Key, 'URL Protocol', '');
    Exit;
  end;
  ApplyAssociation(False, Key, '', Description);
  ApplyAssociation(False, Key, 'URL Protocol', '');
  ApplyAssociation(False, CommandKey, '', Command);
end;

procedure ReconcileAssociations(Remove: Boolean);
begin
@ASSOCIATION_CALLS@
  NotifyAssociations($08000000, 0, 0, 0);
end;

function StartMenuLink: String;
begin
  Result := ExpandConstant('{autoprograms}\@APP_NAME@.lnk');
end;

function DesktopLink: String;
begin
  Result := ExpandConstant('{autodesktop}\@APP_NAME@.lnk');
end;

procedure InstallIntegration;
var Owner: String;
begin
  if RegQueryStringValue(HKA64, IntegrationKey, 'Root', Owner) and
    (CompareText(Owner, ExpandConstant('{app}')) <> 0) then begin
    if not WizardNoIcons then ShortcutFailure := CustomMessage('ShortcutOwnerConflict');
    Exit;
  end;
  if not RegWriteStringValue(HKA64, IntegrationKey, 'Root', ExpandConstant('{app}')) then begin
    Log('Could not record integration ownership. Existing integration was left unchanged.');
    if not WizardNoIcons then ShortcutFailure := CustomMessage('ShortcutWriteFailed');
    Exit;
  end;
  CliPathAvailable := InstallCliPath;
  if not CliPathAvailable then Log(CustomMessage('CliPathInstallFailed'));
  if WizardNoIcons then begin
    RemoveShortcut('StartMenu', StartMenuLink);
    RemoveShortcut('Desktop', DesktopLink);
  end else begin
    if not PublishShortcut('StartMenu', ExpandConstant('{tmp}\product-start-menu.lnk'), StartMenuLink) then
      ShortcutFailure := CustomMessage('ShortcutWriteFailed') + #13#10 + StartMenuLink;
    if WizardIsTaskSelected('desktopicon') then begin
      if not PublishShortcut('Desktop', ExpandConstant('{tmp}\product-desktop.lnk'), DesktopLink) then begin
        if ShortcutFailure = '' then ShortcutFailure := CustomMessage('ShortcutWriteFailed');
        ShortcutFailure := ShortcutFailure + #13#10 + DesktopLink;
      end;
    end else
      RemoveShortcut('Desktop', DesktopLink);
  end;
  ReconcileAssociations(False);
end;

procedure RemoveIntegration;
var Owner: String;
begin
  if not RegQueryStringValue(HKA64, IntegrationKey, 'Root', Owner) or
    (CompareText(Owner, ExpandConstant('{app}')) <> 0) then Exit;
  RemoveCliPath;
  RemoveShortcut('StartMenu', StartMenuLink);
  RemoveShortcut('Desktop', DesktopLink);
  ReconcileAssociations(True);
  RegDeleteValue(HKA64, IntegrationKey, 'Root');
  RegDeleteKeyIfEmpty(HKA64, IntegrationKey);
end;
