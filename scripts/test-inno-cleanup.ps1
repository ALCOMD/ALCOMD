param([Parameter(Mandatory)][string]$Compiler)

# Execute the production deletion rules on a synthetic profile. The fixture
# never resolves Windows account folders or registers an installed product.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repo = Split-Path $PSScriptRoot
$area = New-Item -ItemType Directory -Path (Join-Path $repo "target/inno-cleanup-$([guid]::NewGuid().ToString('N'))")
$base = Get-Content -Raw -Encoding utf8 "$repo/xtask/src/distribution/inno.iss"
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
$(Get-InnoFragment $base 'function FileAttributes' 'function OpenWindowsFile')
$(Get-InnoFragment $base 'function EntryIsMissing' 'function RegisteredRoot')
$(Get-InnoFragment $cleanup 'function ManagedDataDirectory' 'function CleanLocalData')
function InitializeSetup(): Boolean;
var Choice: String;
begin
  Choice := ExpandConstant('{param:choice|keep}');
  SelectUninstallData(Choice = 'silent');
  Result := (Prompted <> (Choice = 'silent')) and (RemoveLocalData = (Choice = 'clear'));
  if Result and RemoveLocalData then begin
    Result := CleanProductFolders(ExpandConstant('{src}\Local'), ExpandConstant('{src}\Roaming'));
    if CleanProductFolders(ExpandConstant('{src}\Linked'), ExpandConstant('{src}\Roaming')) then
      RaiseException('Skipped extension junction not reported');
  end;
end;
"@
$script = $script.Replace('@DATA_DIRECTORY@', 'TestProduct').Replace('@BUNDLE_IDENTIFIER@', 'test.app').
    Replace('@TEMPLATE_EXTENSION@', 'template').Replace('@BLANK_TEMPLATE_DIGEST@', ('0' * 64))
Set-Content -LiteralPath "$area/fixture.iss" -Encoding utf8BOM -Value $script
& $Compiler /Q "$area/fixture.iss"
$data = "$area/Local/TestProduct/data"
$browser = "$area/Local/test.app/EBWebView/Default"
$digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes('fixture'))).ToLowerInvariant()
$prefix = $digest.Substring(0, 2)
$remove = @(
    "$data/extensions/packages/com.example.first/$digest/bin/backend.exe",
    "$data/extensions/packages/com.example.second/$digest/resources/nested/asset",
    "$data/extensions/data/com.example.first/preferences.json",
    "$data/extensions/data/com.example.second/cache/nested/私有数据.bin",
    "$data/state.db", "$data/config/settings.toml", "$data/client-catalog-v1.json", "$data/core-installation-v1",
    "$data/package-cache/sha256/$prefix/$digest.manifest.json", "$data/package-cache/sha256/$prefix/$digest.zip",
    "$data/extensions/source-cache/sha256/$prefix/$digest.zip", "$area/Roaming/test.app/onboarding.json",
    "$browser/Cache/Cache_Data/f_001234", "$browser/Code Cache/js/0123456789abcdef_0", "$browser/GPUCache/index"
)
$keep = @(
    "$data/unrecognized.txt", "$data/templates/user.template", "$data/extensions/custom/file",
    "$data/extensions/backups/recovery/file", "$data/backups/backup", "$browser/History",
    "$browser/Cache/Cache_Data/notes.txt", "$data/package-cache/sha256/00/$('0' * 64).zip",
    "$area/Roaming/test.app/custom.json", "$area/outside/index"
)
foreach ($file in ($remove + $keep)) {
    [IO.Directory]::CreateDirectory((Split-Path $file)) | Out-Null
    [IO.File]::WriteAllText($file, 'fixture')
}
$empty = "$data/unity-migration-recovery/unity-migration"
[IO.Directory]::CreateDirectory($empty) | Out-Null
$junction = "$area/Local/test.app/EBWebView/ShaderCache"
New-Item -ItemType Junction -Path $junction -Target "$area/outside" | Out-Null
$privateLink = "$area/Linked/TestProduct/data/extensions/data/com.example.first/linked"
[IO.Directory]::CreateDirectory((Split-Path $privateLink)) | Out-Null
New-Item -ItemType Junction -Path $privateLink -Target "$area/outside" | Out-Null
try {
    foreach ($choice in 'keep', 'silent', 'clear', 'clear') {
        & "$area\cleanup-test.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "/choice=$choice" "/LOG=$area\cleanup.log" | Out-Null
        if ($LASTEXITCODE) { throw "Cleanup failed with $LASTEXITCODE" }
        if ($choice -ne 'clear') {
            foreach ($file in $remove) {
                if ([IO.File]::ReadAllText($file) -ne 'fixture') { throw "Modified without opt-in: $file" }
            }
            continue
        }
        foreach ($file in ($remove + $empty + "$data/extensions/packages" + "$data/extensions/data")) {
            if (Test-Path -LiteralPath $file) { throw "Unexpected residue $file" }
        }
        foreach ($file in $keep) {
            if ([IO.File]::ReadAllText($file) -ne 'fixture') { throw "Modified protected file $file" }
        }
    }
} finally {
    [IO.Directory]::Delete($privateLink, $false)
    [IO.Directory]::Delete($junction, $false)
}
"Keep, silent and repeated cleanup passed: $($remove.Count) files removed, $($keep.Count) retained, junction target preserved."
