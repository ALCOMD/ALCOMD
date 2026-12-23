param([Parameter(Mandatory)][string]$Compiler)

# Execute the production deletion rules on a synthetic profile. The fixture
# never resolves Windows account folders or registers an installed product.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = Split-Path $PSScriptRoot
$area = New-Item -ItemType Directory -Path (Join-Path $repo "target/inno-cleanup-$([guid]::NewGuid().ToString('N'))")
$cleanup = Get-Content -Raw -Encoding utf8 "$repo/xtask/src/distribution/inno-uninstall-data.iss"
$setup = Get-Content -Raw -Encoding utf8 "$repo/xtask/src/distribution/inno.iss"
$integration = Get-Content -Raw -Encoding utf8 "$repo/xtask/src/distribution/inno-integration.iss"
function Get-InnoFragment([string]$Source, [string]$First, [string]$After) {
    $start = $Source.IndexOf($First, [StringComparison]::Ordinal)
    $end = $Source.IndexOf($After, $start, [StringComparison]::Ordinal)
    if ($start -lt 0 -or $end -le $start) { throw "Missing fragment $First" }
    $Source.Substring($start, $end - $start)
}

# Keep receipts in memory and run the actual shortcut logic against disposable files.
$shortcuts = Get-InnoFragment $integration 'function ReadShortcut' 'procedure ApplyAssociation'
$shortcuts = $shortcuts.Replace('RegQueryStringValue(', 'ReadTestValue(').
    Replace('RegWriteStringValue(', 'WriteTestValue(').Replace('RegDeleteValue(', 'DeleteTestValue(')
$caption = Get-Content -Encoding utf8 "$repo/xtask/src/distribution/inno-languages.iss" |
    Where-Object { $_.StartsWith('UninstallClearData=') }
if (@($caption).Count -ne 1) { throw 'Expected one default uninstall data caption' }
$script = @"
[Setup]
AppName=Cleanup regression
AppVersion=1
PrivilegesRequired=lowest
CreateAppDir=no
Uninstallable=no
DisableStartupPrompt=yes
OutputBaseFilename=cleanup-test
OutputDir=.
[Icons]
Name: "{tmp}\Desktop"; Filename: "{sys}\notepad.exe"; Flags: uninsneveruninstall
Name: "{tmp}\New"; Filename: "{srcexe}"; Flags: uninsneveruninstall
[CustomMessages]
UninstallDataTitle=Test
UninstallDataDescription=Test
$caption
[Code]
const InvalidFileAttributes = `$FFFFFFFF;
  IntegrationKey = 'Test';
var RemoveLocalData, Prompted, FailWrite: Boolean;
  TestValue, ShortcutFailure: String;
function FileAttributes(Name: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall';
$(Get-InnoFragment $setup 'function EntryIsMissing' 'function RegisteredRoot')
function ReadTestValue(Hive: Integer; Key, Receipt: String; var Value: String): Boolean;
begin
  Value := TestValue;
  Result := Value <> '';
end;
function WriteTestValue(Hive: Integer; Key, Receipt, Value: String): Boolean;
begin
  Result := not FailWrite;
  if Result then TestValue := Value;
end;
procedure DeleteTestValue(Hive: Integer; Key, Receipt: String);
begin
  TestValue := '';
end;
$shortcuts
$(Get-InnoFragment $integration 'function SameInstallationCommand' 'procedure ApplyProtocol')
procedure CheckProtocolCommands;
var Gui: String;
begin
  Gui := 'C:\Example Folder\gui.exe';
  if not SameInstallationCommand('"C:\Example Folder\sub\gui.exe" "%1"', Gui) or
     not SameInstallationCommand('"' + Gui + '" "%1"', Gui) or
     SameInstallationCommand('"C:\Example Folder Other\gui.exe" "%1"', Gui) or
     SameInstallationCommand('"C:\Example Folder\..\other\gui.exe" "%1"', Gui) or
     SameInstallationCommand('"C:\Example Folder\gui.exe" link "%1"', Gui) or
     SameInstallationCommand('"C:\Example Folder\other.exe" "%1"', Gui) then
    RaiseException('Wrong shared protocol command ownership');
end;
procedure CheckShortcuts;
var Root, Candidate, First, Second, Outside, Digest, UserDigest: String;
  Locked: TFileStream;
begin
  Root := ExpandConstant('{tmp}\Links');
  if not CreateDir(Root) then RaiseException('Fixture directory failed');
  Candidate := ExpandConstant('{tmp}\Candidate.lnk');
  Outside := ExpandConstant('{tmp}\Outside.lnk');
  First := Root + '\First App.lnk';
  Second := Root + '\Second App.lnk';
  if not SaveStringToFile(Candidate, 'owned', False) then RaiseException('Fixture write failed');
  Digest := Lowercase(GetSHA256OfFile(Candidate));
  if not PublishShortcut('Test', Candidate, First) then RaiseException('First publish failed');
  if not PlainFileMatches(First, Digest) then RaiseException('First install failed');
  if not SaveStringToFile(Second, 'foreign', False) then RaiseException('Conflict fixture failed');
  if not PublishShortcut('Test', Candidate, Second) then RaiseException('Conflict blocked install');
  if not PlainFileMatches(Second, Digest) or (TestValue <> Digest + '|' + Second) or
    FileExists(First) then RaiseException('Did not replace the selected shortcut');
  if not PublishShortcut('Test', Candidate, Second) or FileExists(Root + '\Second App (2).lnk') then
    RaiseException('Repair duplicated shortcut');
  RemoveShortcut('Test', Second);
  if FileExists(Second) then RaiseException('Replaced shortcut was not removed');
  if not PublishShortcut('Test', Candidate, First) then RaiseException('Recreate failed');
  FailWrite := True;
  if PublishShortcut('Test', Candidate, Second) then RaiseException('Missing receipt reported as success');
  FailWrite := False;
  if not FileExists(First) or FileExists(Second) then RaiseException('Failed receipt lost old shortcut');
  Locked := TFileStream.Create(First, fmOpenRead or fmShareExclusive);
  try
    if PublishShortcut('Test', Candidate, Second) then RaiseException('Locked rename reported as success');
    if FileExists(Second) or (TestValue <> Digest + '|' + First) then RaiseException('Locked shortcut lost ownership');
  finally
    Locked.Free;
  end;
  PublishShortcut('Test', Candidate, Second);
  if FileExists(First) or not PlainFileMatches(Second, Digest) then RaiseException('Rename failed');
  RemoveShortcut('Test', First);
  if FileExists(Second) or (TestValue <> '') then RaiseException('Uninstall ignored recorded path');
  PublishShortcut('Test', Candidate, First);
  if not SaveStringToFile(First, 'user', False) then RaiseException('User edit failed');
  UserDigest := GetSHA256OfFile(First);
  if not PublishShortcut('Test', Candidate, First) or not PlainFileMatches(First, Digest) then
    RaiseException('Selected shortcut was not repaired');
  if not SaveStringToFile(First, 'user', False) then RaiseException('User edit failed');
  PublishShortcut('Test', Candidate, Second);
  if not PlainFileMatches(First, UserDigest) or not FileExists(Second) then RaiseException('User edit lost');
  if not SaveStringToFile(Second, 'user', False) then RaiseException('Second edit failed');
  RemoveShortcut('Test', Second);
  if not PlainFileMatches(Second, UserDigest) then RaiseException('Uninstall removed user edit');
  if not FileCopy(Candidate, Outside, True) then RaiseException('Outside fixture failed');
  TestValue := Digest + '|' + Outside;
  RemoveShortcut('Test', First);
  TestValue := Digest + '|' + Root + '\..\Outside.lnk';
  RemoveShortcut('Test', First);
  if not FileExists(Outside) then RaiseException('Receipt escaped shortcut folder');
  Log('Shortcut ownership tests passed');
end;
$(Get-InnoFragment $setup 'function ShortcutsReady' '@UNINSTALL_DATA_CODE@')
procedure CurStepChanged(Step: TSetupStep);
var Choice, Link, Candidate, ForeignDigest: String; Locked: TFileStream;
begin
  if Step <> ssPostInstall then Exit;
  Choice := ExpandConstant('{param:choice|keep}');
  if (Choice <> 'conflict') and (Choice <> 'write-error') then Exit;
  Link := ExpandConstant('{tmp}\Desktop.lnk');
  Candidate := ExpandConstant('{tmp}\New.lnk');
  ForeignDigest := GetSHA256OfFile(Link);
  if ForeignDigest = GetSHA256OfFile(Candidate) then RaiseException('Expected different shortcut targets');
  if Choice = 'write-error' then begin
    Locked := TFileStream.Create(Link, fmOpenRead or fmShareExclusive);
    try
      if not PublishShortcut('Desktop', Candidate, Link) then ShortcutFailure := Link;
    finally
      Locked.Free;
    end;
    if not PlainFileMatches(Link, ForeignDigest) then RaiseException('Locked original changed');
  end else begin
    if not PublishShortcut('Desktop', Candidate, Link) then ShortcutFailure := Link;
    if not PlainFileMatches(Link, GetSHA256OfFile(Candidate)) or FileExists(ExpandConstant('{tmp}\Desktop (2).lnk')) then
      RaiseException('Same-name replacement failed');
  end;
  Log('Verified shortcut outcome');
end;
function ShowUninstallStep(Title, Description, CheckCaption: String; var Checked: Boolean): Boolean;
begin
  if Checked or (CheckCaption <> 'Also delete local settings and app data') then RaiseException('Unexpected cleanup default');
  Prompted := True;
  Checked := ExpandConstant('{param:choice|keep}') = 'clear';
  Result := True;
end;
$(Get-InnoFragment $cleanup 'procedure SelectUninstallData' 'procedure InitializeUninstallProgressForm')
function InitializeSetup(): Boolean;
var Choice: String;
begin
  Choice := ExpandConstant('{param:choice|keep}');
  if Choice = 'silent' then begin
    CheckProtocolCommands;
    CheckShortcuts;
  end;
  SelectUninstallData(Choice = 'silent');
  Result := (Prompted <> (Choice = 'silent')) and (RemoveLocalData = (Choice = 'clear'));
end;
"@
Set-Content -LiteralPath "$area/fixture.iss" -Encoding utf8BOM -Value $script
& $Compiler /Q "$area/fixture.iss"
foreach ($choice in 'keep', 'silent', 'clear', 'clear') {
    & "$area\cleanup-test.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "/choice=$choice" "/LOG=$area\$choice.log" | Out-Null
    if ($LASTEXITCODE) { throw "Cleanup selection failed with $LASTEXITCODE" }
}
if (-not (Select-String -LiteralPath "$area/silent.log" -SimpleMatch 'Shortcut ownership tests passed' -Quiet)) {
    throw 'Shortcut tests did not complete'
}
foreach ($case in @(@('conflict', 0), @('write-error', 10))) {
    $choice = $case[0]
    $log = "$area\$choice.log"
    $exitCode = & {
        $PSNativeCommandUseErrorActionPreference = $false
        & "$area\cleanup-test.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "/choice=$choice" "/LOG=$log" | Out-Null
        $LASTEXITCODE
    }
    if ($exitCode -ne $case[1]) { throw "$choice returned $exitCode" }
    if (-not (Select-String -LiteralPath $log -SimpleMatch 'Verified shortcut outcome' -Quiet)) {
        throw "Shortcut checks did not complete for $choice"
    }
}
# Build the actual installer script and exercise the shared worker against
# disposable roots only. Never launch an uninstall against the desktop account.
$env:ALCOMD_TEST_ISCC = (Resolve-Path -LiteralPath $Compiler).Path
Push-Location $repo
try {
    cargo test -p xtask inno_authoring_uses_native_maintenance_and_stable_layout
    if ($LASTEXITCODE) { throw "Inno authoring or compilation failed" }
    cargo test -p alcomd-platform --lib local_cleanup::tests
    if ($LASTEXITCODE) { throw "Profile cleanup failed" }
} finally {
    Pop-Location
}
