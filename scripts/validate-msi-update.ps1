param([Parameter(Mandatory)][string]$Package)

# Inspect an assembled MSI. The database is read-only and OpenPackage flag 1
# isolates the session from the host. Never run installer actions here.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$path = (Resolve-Path -LiteralPath $Package).Path
$installer = New-Object -ComObject WindowsInstaller.Installer
$database = $installer.OpenDatabase($path, 0)
$view = $database.OpenView('SELECT `Condition` FROM `LaunchCondition`')
$view.Execute()
$gates = @(while ($row = $view.Fetch()) {
    if ($row.StringData(1) -match '\bALCOMD_UPDATE\b') { $row.StringData(1) }
})
$view.Close()
if ($gates.Count -ne 1) { throw 'Expected one update launch condition.' }

$sequences = @{}
foreach ($table in 'InstallUISequence', 'InstallExecuteSequence') {
    $items = @{}
    $view = $database.OpenView('SELECT `Action`,`Condition`,`Sequence` FROM `' + $table + '`')
    $view.Execute()
    while ($row = $view.Fetch()) {
        $items[$row.StringData(1)] = @{ Condition = $row.StringData(2); Order = $row.IntegerData(3) }
    }
    $view.Close()
    $actions = @('FindRelatedProducts', 'AppSearch', 'LaunchConditions',
        'SetExistingUserMsiRoot', 'SetExistingMachineMsiRoot', 'CostInitialize', 'CostFinalize')
    $actions += 'MigrateFeatureStates'
    if ($table -eq 'InstallUISequence') {
        $actions += 'ConfirmUpdate', 'CheckUserInteractive', 'CheckMachineInteractive', 'PrepareMsiUpdate', 'ExecuteAction'
    } else {
        $actions += 'InstallValidate', 'CheckUserExecute', 'CheckMachineExecute', 'CheckUpdatePrograms',
            'InstallInitialize', 'RemoveExistingProducts', 'RemoveFiles', 'InstallFiles',
            'CreateShortcuts', 'VerifyMenuLink', 'VerifyDesktopLink', 'InstallFinalize'
    }
    $previous = 0
    foreach ($action in $actions) {
        if (!$items.ContainsKey($action) -or $items[$action].Order -le $previous) {
            throw "Missing or out-of-order $action in $table"
        }
        $previous = $items[$action].Order
    }
    $sequences[$table] = $items
}

$links = @{ ProgramMenuFolder = 'StartMenuShortcut'; DesktopFolder = 'DesktopShortcut' }
$view = $database.OpenView('SELECT `Directory_`,`Component_`,`Target`,`WkDir` FROM `Shortcut`')
$view.Execute()
$target = $null
while ($row = $view.Fetch()) {
    $folder = $row.StringData(1)
    if ($links[$folder] -ne $row.StringData(2) -or $row.StringData(4) -ne 'ALCOMDROOT') {
        throw "Unexpected shortcut in $folder"
    }
    if (!$target) { $target = $row.StringData(3) }
    if ($target -ne $row.StringData(3) -or $target -notmatch '^\[#RuntimeFile\d+\]$') {
        throw 'The shortcuts must reference the same installed GUI file'
    }
    $links.Remove($folder)
}
$view.Close()
if ($links.Count) { throw 'Missing shortcut' }
$view = $database.OpenView('SELECT `Feature_`,`Component_` FROM `FeatureComponents`')
$view.Execute()
$features = @{}
while ($row = $view.Fetch()) { $features[$row.StringData(2)] = $row.StringData(1) }
$view.Close()
if ($features.StartMenuShortcut -ne 'Product' -or $features.DesktopShortcut -ne 'DesktopIcon') {
    throw 'Desktop shortcut must be independently selectable'
}
$installer.UILevel = 2
$session = $installer.OpenPackage($path, 1)
$session.Property('UILevel') = '5'
$session.Property('Installed') = ''
$ui = $sequences.InstallUISequence
$execute = $sequences.InstallExecuteSequence
if ($session.Property('ALCOMD_DESKTOP_ICON') -ne '1' -or
    $execute.VerifyMenuLink.Condition -ne '$StartMenuShortcut = 3' -or
    $execute.VerifyDesktopLink.Condition -ne '$DesktopShortcut = 3') {
    throw 'Incorrect shortcut defaults or verification conditions'
}
function Assert-MsiCondition([string]$Label, [string]$Expression, [bool]$Expected) {
    $result = $session.EvaluateCondition($Expression)
    if ($result -ne [int]$Expected) { throw "$Label returned $result for $Expression" }
}

# Evaluate the actual shared protocol component conditions, never AppSearch or installation.
$view = $database.OpenView('SELECT `Component`,`Condition` FROM `Component`')
$view.Execute()
$protocols = @{}
while ($row = $view.Fetch()) {
    if ($row.StringData(1) -match '^Protocol([0-9]+)$') {
        $protocols[$Matches[1]] = $row.StringData(2)
    }
}
$view.Close()
if ($protocols.Count -ne 3) { throw 'Expected three independent protocol declarations' }
$root = '"C:\Example Folder\'
$tail = $session.Property('GuiTail')
$session.Property('GuiRoot') = $root
foreach ($index in $protocols.Keys) {
    $condition = $protocols[$index]
    foreach ($scope in 'U', 'M') {
        $session.Property('ALLUSERS') = if ($scope -eq 'M') { '1' } else { '' }
        $command = "P$index$scope"
        Assert-MsiCondition 'Missing protocol' $condition $true
        $session.Property($command) = $root + 'sub' + $tail
        Assert-MsiCondition 'Repair application command' $condition $true
        $session.Property($command) = $root + '..\other' + $tail
        Assert-MsiCondition 'Outside install tree' $condition $false
        $session.Property($command) = '"D:\Other' + $tail
        Assert-MsiCondition 'Keep foreign command' $condition $false
        $session.Property($command) = ''
        $session.Property($command + 'D') = 'delegate'
        Assert-MsiCondition 'Keep delegated command' $condition $false
        $session.Property($command + 'D') = ''
    }
    $session.Property('ALLUSERS') = ''
    $session.Property("P${index}M") = '"D:\Other' + $tail
    Assert-MsiCondition 'Do not shadow machine handler' $condition $false
    $session.Property("P${index}M") = ''
}
$session.Property('GuiRoot') = ''
Write-Output 'MSI protocol registration conditions passed for both scopes.'

foreach ($scope in 'User', 'Machine') {
    $user = $scope -eq 'User'
    $session.Property('ALLUSERS') = if ($user) { '2' } else { '1' }
    $session.Property('MSIINSTALLPERUSER') = '1'
    $session.Property('ALCOMD_UPDATE') = '1'
    $session.Property('WIX_UPGRADE_DETECTED') = ''
    $session.Property('ALCOMD_USER_MSI_ROOT') = ''
    $session.Property('ALCOMD_MACHINE_MSI_ROOT') = ''
    $selected = if ($user) { 'ALCOMD_USER_MSI_ROOT' } else { 'ALCOMD_MACHINE_MSI_ROOT' }
    $other = if ($user) { 'ALCOMD_MACHINE_MSI_ROOT' } else { 'ALCOMD_USER_MSI_ROOT' }
    Assert-MsiCondition "$scope missing registration" $gates[0] $false
    $session.Property($selected) = 'C:\Example Folder\'
    Assert-MsiCondition "$scope missing related product" $gates[0] $false
    $session.Property('WIX_UPGRADE_DETECTED') = '{00000000-0000-0000-0000-000000000001}'
    $session.Property($selected) = ''
    $session.Property($other) = 'C:\Other Folder\'
    Assert-MsiCondition "$scope wrong scope" $gates[0] $false
    $session.Property($other) = ''
    $session.Property($selected) = 'C:\Example Folder\'
    Assert-MsiCondition "$scope matching registration" $gates[0] $true
    foreach ($sequence in $ui, $execute) {
        Assert-MsiCondition "$scope user directory" $sequence.SetExistingUserMsiRoot.Condition $user
        Assert-MsiCondition "$scope machine directory" $sequence.SetExistingMachineMsiRoot.Condition (!$user)
    }
    if ($user) { $session.Property('ALLUSERS') = '' }
    Assert-MsiCondition "$scope normalized" $gates[0] $true
    Assert-MsiCondition "$scope no scope picker" $ui.SelectScope.Condition $false
    Assert-MsiCondition "$scope no folder picker" $ui.SelectInstallDirectory.Condition $false
    Assert-MsiCondition "$scope confirmation" $ui.ConfirmUpdate.Condition $true
    Assert-MsiCondition "$scope shutdown" $ui.PrepareMsiUpdate.Condition $true
    Assert-MsiCondition "$scope final process check" $execute.CheckUpdatePrograms.Condition $true
}
$session.Property('ALCOMD_UPDATE') = ''
$session.Property('WIX_UPGRADE_DETECTED') = ''
Assert-MsiCondition 'Fresh install' $gates[0] $true
Assert-MsiCondition 'Fresh scope' $ui.SelectScope.Condition $true
Assert-MsiCondition 'Fresh directory' $ui.SelectInstallDirectory.Condition $true
Assert-MsiCondition 'Fresh install skips update confirmation' $ui.ConfirmUpdate.Condition $false
Assert-MsiCondition 'Fresh install skips shutdown' $ui.PrepareMsiUpdate.Condition $false
Assert-MsiCondition 'Fresh install skips update check' $execute.CheckUpdatePrograms.Condition $false
Write-Output 'MSI update conditions and action order passed for both scopes and fresh installation.'
