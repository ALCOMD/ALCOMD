param([Parameter(Mandatory)][string]$Compiler)

# Execute the production deletion rules on a synthetic profile. The fixture
# never resolves Windows account folders or registers an installed product.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = Split-Path $PSScriptRoot
$area = New-Item -ItemType Directory -Path (Join-Path $repo "target/inno-cleanup-$([guid]::NewGuid().ToString('N'))")
$cleanup = Get-Content -Raw -Encoding utf8 "$repo/xtask/src/distribution/inno-uninstall-data.iss"
function Get-InnoFragment([string]$Source, [string]$First, [string]$After) {
    $start = $Source.IndexOf($First, [StringComparison]::Ordinal)
    $end = $Source.IndexOf($After, $start, [StringComparison]::Ordinal)
    if ($start -lt 0 -or $end -le $start) { throw "Missing fragment $First" }
    $Source.Substring($start, $end - $start)
}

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
[CustomMessages]
UninstallDataTitle=Test
UninstallDataDescription=Test
$caption
[Code]
const InvalidFileAttributes = `$FFFFFFFF;
var RemoveLocalData, Prompted: Boolean;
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
  SelectUninstallData(Choice = 'silent');
  Result := (Prompted <> (Choice = 'silent')) and (RemoveLocalData = (Choice = 'clear'));
end;
"@
Set-Content -LiteralPath "$area/fixture.iss" -Encoding utf8BOM -Value $script
& $Compiler /Q "$area/fixture.iss"
foreach ($choice in 'keep', 'silent', 'clear', 'clear') {
    & "$area\cleanup-test.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "/choice=$choice" "/LOG=$area\cleanup.log" | Out-Null
    if ($LASTEXITCODE) { throw "Cleanup selection failed with $LASTEXITCODE" }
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
