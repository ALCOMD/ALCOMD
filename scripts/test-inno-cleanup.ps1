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
[Code]
const InvalidFileAttributes = `$FFFFFFFF;
$(Get-InnoFragment $base 'function FileAttributes' 'function OpenWindowsFile')
$(Get-InnoFragment $base 'function EntryIsMissing' 'function RegisteredRoot')
$(Get-InnoFragment $cleanup 'function ManagedDataDirectory' 'function CleanLocalData')
function InitializeSetup(): Boolean;
begin
  Result := CleanProductFolders(ExpandConstant('{src}\Local'), ExpandConstant('{src}\Roaming'));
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
    "$data/state.db", "$data/config/settings.toml", "$data/client-catalog-v1.json", "$data/core-installation-v1",
    "$data/package-cache/sha256/$prefix/$digest.manifest.json", "$data/package-cache/sha256/$prefix/$digest.zip",
    "$data/extensions/source-cache/sha256/$prefix/$digest.zip", "$area/Roaming/test.app/onboarding.json",
    "$browser/Cache/Cache_Data/f_001234", "$browser/Code Cache/js/0123456789abcdef_0", "$browser/GPUCache/index"
)
$keep = @(
    "$data/unrecognized.txt", "$data/templates/user.template", "$data/extensions/packages/example/file",
    "$data/extensions/data/example/progress", "$data/backups/backup", "$browser/History",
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
try {
    foreach ($pass in 1..2) {
        & "$area\cleanup-test.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART "/LOG=$area\cleanup.log" | Out-Null
        if ($LASTEXITCODE) { throw "Cleanup failed with $LASTEXITCODE" }
        foreach ($file in ($remove + $empty)) {
            if (Test-Path -LiteralPath $file) { throw "Unexpected residue $file" }
        }
        foreach ($file in $keep) {
            if ([IO.File]::ReadAllText($file) -ne 'fixture') { throw "Modified protected file $file" }
        }
    }
} finally {
    [IO.Directory]::Delete($junction, $false)
}
"Cleanup passed twice: $($remove.Count) files removed, $($keep.Count) retained, junction target preserved."
