[CmdletBinding()]
param([Parameter(Mandatory)][string]$ArtifactDirectory)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Deployment acceptance runs only on a disposable GitHub-hosted runner.'
}
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'The deployment runner must already be elevated.' }

. (Join-Path $PSScriptRoot 'windows-tools.ps1')
$artifactRoot = (Resolve-Path -LiteralPath $ArtifactDirectory).Path
$build = Get-Content -LiteralPath (Join-Path $artifactRoot 'build.json') -Raw | ConvertFrom-Json
$identity = Read-AppxIdentity (Join-Path $artifactRoot $build.package)
if ($identity.Name -notin @('OhneB.crosshair-rs.GameBar', 'OhneB.crosshair-rs.GameBar.Preview')) { throw 'Unexpected widget identity.' }
$preview = $identity.Name.EndsWith('.Preview')
$channel = if ($preview) { 'crosshair-rs.Preview' } else { 'crosshair-rs' }
$displayName = if ($preview) { 'crosshair-rs Preview' } else { 'crosshair-rs' }
$legacyName = $identity.Name.Replace('.GameBar', '')
$uninstallKey = "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$channel"
$arp = "HKLM:\$uninstallKey"
$userArp = "HKCU:\$uninstallKey"
$pending = "HKCU:\Software\ohne-b\$channel\Uninstall"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$data = Join-Path $env:LOCALAPPDATA $(if ($preview) { 'crosshair-rs\Desktop.Preview' } else { 'crosshair-rs\Desktop' })
$desktopLink = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) ($displayName + '.lnk')
$fixture = Join-Path $artifactRoot ('deployment-' + [Guid]::NewGuid().ToString('N'))
$install = Join-Path $env:ProgramFiles ("crosshair-rs QA " + [Guid]::NewGuid().ToString('N'))
$userInstall = Join-Path $env:LOCALAPPDATA "Programs\$displayName"
$distribution = Join-Path $fixture 'download'
$setup = Join-Path $distribution $build.setup
$editor = Join-Path $install 'crosshair-editor.exe'
$engine = Join-Path $install 'crosshair-engine.exe'
$uninstaller = Join-Path $install 'Uninstall.exe'
$statePath = Join-Path $data 'state.json'
$testData = Join-Path $fixture 'runtime'
$scope = 'deployment-qa'
if ((Test-Path -LiteralPath $arp) -or (Test-Path -LiteralPath $userArp) -or (Test-Path -LiteralPath $userInstall) -or
    (Test-Path -LiteralPath $pending) -or (Test-Path -LiteralPath $data) -or (Test-Path -LiteralPath $desktopLink) -or
    (Test-Path -LiteralPath $install) -or (Get-AppxPackage -Name $legacyName) -or (Get-AppxPackage -Name $identity.Name)) {
    throw 'Refusing to alter an existing installation, shortcut or data folder.'
}
New-Item -ItemType Directory -Path $fixture, $testData, $distribution | Out-Null
Copy-Item -LiteralPath (Join-Path $artifactRoot $build.setup) -Destination $setup

function Invoke-Program([string]$File, [string]$Arguments, [bool]$ExpectSuccess = $true) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    try {
        if (!$process.WaitForExit(180000)) { throw "Timed out waiting for $([IO.Path]::GetFileName($File))." }
        if (($process.ExitCode -eq 0) -ne $ExpectSuccess) { throw "$([IO.Path]::GetFileName($File)) returned $($process.ExitCode) for $Arguments" }
    } finally { $process.Dispose() }
}
function Invoke-EngineCommand([string]$Json) {
    $reply = Join-Path $fixture ([Guid]::NewGuid().ToString('N') + '.json')
    Invoke-Program $engine ('--ipc-scope ' + $scope + ' --command "' + $Json.Replace('"','\"') + '" --reply-file "' + $reply + '"')
    $response = Get-Content -LiteralPath $reply -Raw | ConvertFrom-Json
    if (!$response.result.PSObject.Properties['Ok']) { throw "Engine rejected $Json" }
    return $response.result.Ok
}
function Wait-For([scriptblock]$Condition, [string]$ErrorText) {
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    $lastError = ''
    do {
        try {
            $value = & $Condition
            if ($value) { return $value }
        } catch { $lastError = $_.Exception.Message }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "$ErrorText $lastError".TrimEnd()
}

function Invoke-UserSetup([string]$Arguments, [int]$ExpectedExitCode = 0, [string]$File = $setup) {
    & $userLauncher $File $Arguments
    if ($LASTEXITCODE -ne $ExpectedExitCode) { throw "Per-user setup returned $LASTEXITCODE for $Arguments (expected $ExpectedExitCode)." }
}

function Install-MachineFixture([string]$BuildRoot) {
    $msi = @(Get-Item -Path (Join-Path $BuildRoot 'desktop-build-*/desktop.msi'))
    if ($msi.Count -ne 1) { throw 'Expected one desktop MSI for the shared installation fixture.' }
    Invoke-Program "$env:SystemRoot\System32\msiexec.exe" ('/qn /norestart /i "' + $msi[0].FullName + '" ALLUSERS=1 MSIINSTALLPERUSER="" INSTALLFOLDER="' + $install + '"')
}
function Uninstall-Desktop([bool]$RemoveData) {
    # Execute a copy just as NSIS does for Installed Apps. _?= lets the test wait for the actual uninstaller.
    $copy = Join-Path $fixture 'uninstall-test.exe'
    Copy-Item -LiteralPath $uninstaller -Destination $copy -Force
    $options = if ($RemoveData) { '/S /REMOVEDATA=1' } else { '/S' }
    Invoke-Program $copy "$options _?=$install"
    if ((Test-Path -LiteralPath $arp) -or (Test-Path -LiteralPath $engine) -or (Test-Path -LiteralPath $uninstaller)) { throw 'Uninstall left a desktop registration or executable.' }
    if ($channel -in (Get-Item -LiteralPath $run -ErrorAction SilentlyContinue).Property) { throw 'Uninstall left launch at sign-in enabled.' }
    if (Get-AppxPackage -Name $identity.Name) { throw 'Uninstall left the Game Bar widget registered.' }
}

function Assert-WidgetVersion([string]$Version) {
    $widget = Get-AppxPackage -Name $identity.Name
    if (!$widget -or $widget.Version -ne $Version -or $widget.Publisher -cne $identity.Publisher) { throw "Expected the bundled Game Bar widget at version $Version." }
}

function Install-LegacyFixture {
    # The manifest registers the old family, so Windows creates the real per-user package storage layout.
    $layout = Join-Path $fixture 'legacy'
    $logos = Join-Path $layout 'Assets'
    New-Item -ItemType Directory -Path $logos -Force | Out-Null
    foreach ($logo in @('StoreLogo.png','Square150x150Logo.png','Square44x44Logo.png')) {
        Copy-Item -LiteralPath (Join-Path "$PSScriptRoot/../packaging/windows/Assets" $logo) -Destination $logos
    }
    Copy-Item -LiteralPath (Join-Path $fixture 'legacy-editor.exe') -Destination (Join-Path $layout 'crosshair-editor.exe')
    [xml]$manifest = @"
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
         xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
         xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
         IgnorableNamespaces="uap rescap">
  <Identity Name="$legacyName" Publisher="$($identity.Publisher)" Version="0.0.0.1" ProcessorArchitecture="x64" />
  <Properties><DisplayName>Legacy test</DisplayName><PublisherDisplayName>Test</PublisherDisplayName><Logo>Assets\StoreLogo.png</Logo></Properties>
  <Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.22000.0" MaxVersionTested="10.0.26100.0" /></Dependencies>
  <Resources><Resource Language="en-US" /></Resources>
  <Applications><Application Id="Editor" Executable="crosshair-editor.exe" EntryPoint="Windows.FullTrustApplication">
    <uap:VisualElements DisplayName="Legacy test" Description="Migration test" Square150x150Logo="Assets\Square150x150Logo.png" Square44x44Logo="Assets\Square44x44Logo.png" BackgroundColor="transparent" />
  </Application></Applications><Capabilities><rescap:Capability Name="runFullTrust" /></Capabilities>
</Package>
"@
    $manifest.Save((Join-Path $layout 'AppxManifest.xml'))
    $package = Join-Path $fixture 'legacy.msix'
    & (Get-WindowsSdkTool 'makeappx') pack /d $layout /p $package | Out-Null
    if ($LASTEXITCODE) { throw 'Could not build the legacy package fixture.' }
    Add-AppxPackage -AllowUnsigned -Path $package
    $registered = Get-AppxPackage -Name $legacyName
    if (!$registered -or $registered.Publisher -cne $identity.Publisher) { throw 'The legacy package identity is missing.' }
    $old = Join-Path $env:LOCALAPPDATA ("Packages\" + $registered.PackageFamilyName + '\LocalState')
    New-Item -ItemType Directory -Force -Path $old | Out-Null
    Copy-Item -LiteralPath (Join-Path $fixture 'saved-state.json') -Destination (Join-Path $old 'state.json')
}

function Assert-DesktopUpgrade([string]$ExpectedStateHash) {
    $source = Join-Path $fixture 'old desktop files'
    New-Item -ItemType Directory -Path $source | Out-Null
    # The old fixture has its own MSI product/version and a file absent from the new payload.
    Copy-Item -LiteralPath (Join-Path $fixture 'legacy-editor.exe') -Destination (Join-Path $source 'crosshair-editor.exe')
    Copy-Item -LiteralPath (Join-Path $fixture 'legacy-engine.exe') -Destination (Join-Path $source 'crosshair-engine.exe')
    Set-Content -LiteralPath (Join-Path $source 'old-payload.txt') -Value 'previous version only'
    $oldSetup = Join-Path $fixture 'previous-setup.exe'
    $previousVersion = if ($build.version.Contains('-')) { '0.0.1' } else { "$($build.version)-rc.1" }
    $previousPackageVersion = & node (Join-Path $PSScriptRoot 'release.mjs') package-version $previousVersion
    if ($LASTEXITCODE) { throw 'Could not map the previous package version.' }
    $stage = @(Get-ChildItem -LiteralPath $artifactRoot -Directory -Filter 'stage-*')
    if ($stage.Count -ne 1) { throw 'Expected one validated widget layout.' }
    $layout = Join-Path $fixture 'previous widget'
    Copy-Item -LiteralPath $stage[0].FullName -Destination $layout -Recurse
    $manifestPath = Join-Path $layout 'AppxManifest.xml'
    [xml]$manifest = Get-Content -LiteralPath $manifestPath -Raw
    $manifest.Package.Identity.SetAttribute('Version', $previousPackageVersion)
    $manifest.Save($manifestPath)
    $oldPackage = Join-Path $fixture 'previous.msix'
    & (Get-WindowsSdkTool 'makeappx') pack /d $layout /p $oldPackage | Out-Null
    if ($LASTEXITCODE) { throw 'Could not pack the previous widget.' }
    $oldWidget = Join-Path $fixture 'previous-gamebar.exe'
    & (Join-Path $PSScriptRoot 'build-gamebar-setup.ps1') -Package $oldPackage -Framework (Join-Path $artifactRoot 'Microsoft.VCLibs.x64.14.00.appx') -Output $oldWidget -Version $previousVersion -Offline | Out-Null
    & (Join-Path $PSScriptRoot 'build-setup.ps1') -DesktopDirectory $source -GameBarSetup $oldWidget -Output $oldSetup -Version $previousVersion -Preview:$preview -Offline -UpgradeFixture | Out-Null
    Install-MachineFixture $fixture
    Invoke-Program $oldSetup '/S /GAMEBAR=1'
    if ((Get-ItemProperty -LiteralPath $arp).DisplayVersion -cne $previousVersion) { throw 'Previous desktop fixture was not installed.' }
    Assert-WidgetVersion $previousPackageVersion
    Invoke-Program $setup "/S /UPDATE /D=$userInstall"
    Assert-WidgetVersion $build.packageVersion
    $registration = Get-ItemProperty -LiteralPath $arp
    if ($registration.DisplayVersion -cne $build.version -or $registration.InstallLocation.TrimEnd('\') -ine $install -or
        (Test-Path -LiteralPath $userArp) -or (Test-Path -LiteralPath $userInstall) -or
        (Test-Path -LiteralPath (Join-Path $install 'old-payload.txt')) -or
        (Get-FileHash -LiteralPath $statePath).Hash -cne $ExpectedStateHash) { throw 'Desktop upgrade left an old component or changed user data.' }
    Invoke-Program $oldSetup '/S /UPDATE' $false
    if ((Get-ItemProperty -LiteralPath $arp).DisplayVersion -cne $build.version) { throw 'A downgrade changed the desktop registration.' }
    $entries = @(Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' |
        Where-Object { $_.DisplayName -ceq $displayName -and $_.SystemComponent -ne 1 })
    if ($entries.Count -ne 1) { throw 'The desktop upgrade must leave one visible Installed Apps entry.' }
}

try {
    Initialize-X64Compiler
    $userLauncher = Join-Path $fixture 'run-user-setup.exe'
    $launcherSource = Join-Path $PSScriptRoot 'tests/run-user-setup.cpp'
    Push-Location $fixture
    try {
        & cl.exe /nologo /std:c++20 /EHsc /MT /W4 /WX $launcherSource /Fe:run-user-setup.exe /link advapi32.lib windowsapp.lib
        if ($LASTEXITCODE) { throw 'Could not build the ordinary-user test launcher.' }
    } finally { Pop-Location }
    Install-MachineFixture $artifactRoot
    Invoke-Program $setup "/S /GAMEBAR=0 /DESKTOP=1 /STARTUP=1 /D=$install"
    $installed = Get-ItemProperty -LiteralPath $arp
    if ($installed.InstallLocation.TrimEnd('\') -ine $install -or $installed.DisplayVersion -cne $build.version) { throw 'Incorrect install directory or version in Installed Apps.' }
    if ($installed.DisplayIcon -ine "$editor,0" -or $installed.UninstallString -ine ('"' + $uninstaller + '"')) { throw 'Installed Apps does not resolve to the branded icon and uninstaller.' }
    foreach ($path in @($editor,$engine,$uninstaller)) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing $([IO.Path]::GetFileName($path)) from the selected directory." }
    }
    if ((Get-AppxPackage -Name $identity.Name) -or (Test-Path -LiteralPath (Join-Path $install 'crosshair-gamebar.exe'))) { throw 'A desktop-only install included Game Bar.' }
    $shell = New-Object -ComObject WScript.Shell
    if ($shell.CreateShortcut($desktopLink).TargetPath -ine $editor) { throw 'Desktop shortcut points to the wrong executable.' }
    $startLink = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) ($displayName + '.lnk')
    if ($shell.CreateShortcut($startLink).TargetPath -ine $editor) { throw 'Start shortcut points to the wrong executable.' }

    if (!(Get-ItemPropertyValue -LiteralPath $run -Name $channel).Contains($engine)) { throw 'Launch at sign-in does not point to the installed engine.' }
    $state = Get-Content -LiteralPath $statePath -Raw | ConvertFrom-Json
    if ($state.settings.launch_at_login -ne $true) { throw 'Setup did not save the chosen sign-in preference.' }
    $originalLocal = $env:LOCALAPPDATA
    $redirect = New-Item -ItemType Directory -Path (Join-Path $fixture 'overridden local app data')
    try {
        $env:LOCALAPPDATA = $redirect.FullName
        Invoke-Program $engine '--configure-startup false'
        if ((Get-Content -LiteralPath $statePath -Raw | ConvertFrom-Json).settings.launch_at_login -ne $false) { throw 'Installed engine did not update its known-folder store.' }
        Invoke-Program $engine '--configure-startup true'
        if ((Test-Path -LiteralPath (Join-Path $redirect.FullName 'crosshair-rs')) -or
            (Get-Content -LiteralPath $statePath -Raw | ConvertFrom-Json).settings.launch_at_login -ne $true) { throw 'LOCALAPPDATA redirected the installed store.' }
    } finally { $env:LOCALAPPDATA = $originalLocal }
    $state.settings.discord_presence = $false
    $state.settings.show_on_launch = $false
    $state.base_visible = $false
    [IO.File]::WriteAllText((Join-Path $testData 'state.json'), ($state | ConvertTo-Json -Depth 100), [Text.UTF8Encoding]::new($false))
    Copy-Item -LiteralPath $statePath -Destination (Join-Path $fixture 'saved-state.json')
    Copy-Item -LiteralPath $editor -Destination (Join-Path $fixture 'legacy-editor.exe')
    Copy-Item -LiteralPath $engine -Destination (Join-Path $fixture 'legacy-engine.exe')
    $stateHash = (Get-FileHash -LiteralPath $statePath).Hash
    $customShortcut = $shell.CreateShortcut($desktopLink)
    $customShortcut.Description = 'Customized test shortcut'
    $customShortcut.Save()
    $linkHash = (Get-FileHash -LiteralPath $desktopLink).Hash
    Invoke-Program $setup '/S /UPDATE'
    if (Get-AppxPackage -Name $identity.Name) { throw 'Updating a desktop-only installation enabled Game Bar.' }
    if ((Get-FileHash -LiteralPath $statePath).Hash -cne $stateHash -or (Get-ItemProperty -LiteralPath $arp).InstallLocation.TrimEnd('\') -ine $install) { throw 'Updating changed saved data or the chosen directory.' }
    if ((Get-FileHash -LiteralPath $desktopLink).Hash -cne $linkHash) { throw 'Updating lost a desktop shortcut customization.' }
    Invoke-Program $setup '/S /GAMEBAR=1'
    Assert-WidgetVersion $build.packageVersion
    $framework = @(Get-AppxPackage -Name 'Microsoft.VCLibs.140.00' | Where-Object Architecture -eq X64 | ForEach-Object PackageFullName)
    if (!$framework) { throw 'The installed widget has no registered x64 runtime.' }
    Invoke-Program $setup '/S /GAMEBAR=0'
    if (Get-AppxPackage -Name $identity.Name) { throw 'Clearing Game Bar left the widget registered.' }
    Invoke-Program $setup '/S /UPDATE'
    if (Get-AppxPackage -Name $identity.Name) { throw 'Updating reinstalled the removed widget.' }
    $remaining = @(Get-AppxPackage -Name 'Microsoft.VCLibs.140.00' | ForEach-Object PackageFullName)
    if (@($framework | Where-Object { $_ -notin $remaining }).Count) { throw 'Removing Game Bar removed a shared runtime.' }
    $updates = Join-Path $data 'updates'
    $staging = Join-Path $data 'staging'
    $job = New-Item -ItemType Directory -Force -Path (Join-Path $updates ([Guid]::NewGuid().ToString()))
    New-Item -ItemType Directory -Force -Path $staging | Out-Null
    Set-Content -LiteralPath (Join-Path $job.FullName 'setup.exe') -Value 'cached download'
    Set-Content -LiteralPath (Join-Path $updates 'current.json') -Value 'stale journal'
    Set-Content -LiteralPath (Join-Path $staging ([Guid]::NewGuid().ToString())) -Value 'import scratch'
    $backup = Join-Path $data 'backups/fixture.json'
    $export = Join-Path $fixture 'export.json'
    Copy-Item -LiteralPath $statePath -Destination $backup
    Copy-Item -LiteralPath $statePath -Destination $export
    $lease = [IO.File]::Open((Join-Path $updates 'update.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
    try {
        foreach ($choice in @(0,1)) {
            Invoke-Program $setup "/S /UNINSTALL /REMOVEDATA=$choice" $false
            if (!(Test-Path -LiteralPath $arp) -or (Test-Path -LiteralPath $pending)) { throw 'Uninstall proceeded while a coordinator held the update lock.' }
        }
    } finally { $lease.Dispose() }

    # Hold an owned shortcut open so each cleanup stops after Windows Installer has committed.
    $held = [IO.File]::Open($desktopLink, 'Open', 'Read', 'Read')
    try {
        Invoke-Program $setup '/S /UNINSTALL' $false
        if ((Test-Path -LiteralPath $arp) -or (Get-ItemPropertyValue -LiteralPath $pending -Name 'RemoveData') -ne 0) { throw 'Interrupted default uninstall did not record keep-data intent.' }
        foreach ($choice in @(1,0)) {
            Invoke-UserSetup "/S /UNINSTALL /REMOVEDATA=$choice" -ExpectedExitCode 32 # ERROR_SHARING_VIOLATION from the held shortcut.
            if ((Get-ItemPropertyValue -LiteralPath $pending -Name 'RemoveData') -ne $choice) { throw 'Interrupted retry discarded the explicit data choice.' }
        }
        # Earlier uninstallers recorded the directory alone. Upgrading their cleanup must keep data.
        Remove-ItemProperty -LiteralPath $pending -Name 'RemoveData'
    } finally { $held.Dispose() }
    Invoke-UserSetup '/S /UNINSTALL'
    if ((Test-Path -LiteralPath $pending) -or (Test-Path -LiteralPath $desktopLink)) { throw 'Finishing a legacy uninstall left pending cleanup.' }
    if ((Test-Path -LiteralPath $updates) -or (Test-Path -LiteralPath $staging) -or
        (Get-FileHash -LiteralPath $backup).Hash -cne $stateHash -or
        (Get-FileHash -LiteralPath $export).Hash -cne $stateHash) { throw 'Default uninstall did not clear scratch and keep backups and exports.' }
    if ((Get-FileHash -LiteralPath $statePath).Hash -cne $stateHash) { throw 'Default uninstall did not keep settings.' }
    Assert-DesktopUpgrade $stateHash
    Uninstall-Desktop $false

    $previousSetup = Get-Item -LiteralPath (Join-Path $fixture 'previous-setup.exe')
    Invoke-UserSetup '/S /GAMEBAR=0' -File $previousSetup.FullName
    if (Get-AppxPackage -Name $identity.Name) { throw 'Personal desktop-only setup installed Game Bar.' }
    $registeredUser = Get-ItemProperty -LiteralPath $userArp
    $userStart = Join-Path ([Environment]::GetFolderPath('Programs')) ($displayName + '.lnk')
    if ($registeredUser.DisplayVersion -cne $previousSetup.VersionInfo.FileVersion -or
        $registeredUser.InstallLocation.TrimEnd('\') -ine $userInstall -or (Test-Path -LiteralPath $arp) -or
        $shell.CreateShortcut($userStart).TargetPath -ine (Join-Path $userInstall 'crosshair-editor.exe') -or
        (Test-Path -LiteralPath $desktopLink) -or $channel -in (Get-Item -LiteralPath $run -ErrorAction SilentlyContinue).Property -or
        (Get-FileHash -LiteralPath $statePath).Hash -cne $stateHash) { throw 'Moving to a personal install changed the library, scope or default shortcuts.' }
    $custom = Join-Path $env:LOCALAPPDATA ("crosshair-rs QA " + [Guid]::NewGuid().ToString('N'))
    Invoke-UserSetup "/S /UPDATE /D=$custom"
    if (Get-AppxPackage -Name $identity.Name) { throw 'Personal desktop-only update installed Game Bar.' }
    $updated = Get-ItemProperty -LiteralPath $userArp
    if ($updated.DisplayVersion -cne $build.version -or $updated.InstallLocation.TrimEnd('\') -ine $userInstall -or
        (Test-Path -LiteralPath $custom) -or (Test-Path -LiteralPath (Join-Path $userInstall 'old-payload.txt')) -or
        (Get-FileHash -LiteralPath $statePath).Hash -cne $stateHash) { throw 'A personal upgrade changed the folder or library, or failed to replace the previous version.' }
    # Exercise an explicitly elevated personal update on interactive runners.
    # A service session has no desktop user to relaunch as.
    if ([Diagnostics.Process]::GetCurrentProcess().SessionId -ne 0) {
        Invoke-Program $setup '/S /UPDATE /GAMEBAR=0'
        if ((Get-ItemPropertyValue $userArp InstallLocation).TrimEnd('\') -ine $userInstall -or
            (Test-Path $arp) -or (Get-AppxPackage -Name $identity.Name) -or
            (Get-FileHash -LiteralPath $statePath).Hash -cne $stateHash) { throw 'Elevated setup changed the personal installation or library.' }
    }
    # Supply the widget's same-account elevation outside the non-interactive task.
    Invoke-Program (Join-Path $artifactRoot 'gamebar-bootstrap.exe') '/S'
    $family = (Get-AppxPackage -Name $identity.Name).PackageFamilyName.ToLowerInvariant()
    $hash = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::Unicode.GetBytes($family))
    $widgetSid = 'S-1-15-2-' + ((0..6 | ForEach-Object { [BitConverter]::ToUInt32($hash, $_ * 4) }) -join '-')
    $userKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($uninstallKey)
    try { $access = $userKey.GetAccessControl().GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) }
    finally { $userKey.Dispose() }
    if (!($access | Where-Object { $_.IdentityReference.Value -eq $widgetSid -and $_.AccessControlType -eq 'Allow' -and
            ($_.RegistryRights -band [Security.AccessControl.RegistryRights]::QueryValues) })) { throw 'The Game Bar widget cannot read the per-user desktop registration.' }
    Invoke-UserSetup '/S /UPDATE'
    Assert-WidgetVersion $build.packageVersion
    Invoke-UserSetup '/S /UNINSTALL'
    Invoke-UserSetup "/S /GAMEBAR=0 /DESKTOP=1 /STARTUP=1 /D=$custom"
    if ((Get-ItemProperty -LiteralPath $userArp).InstallLocation.TrimEnd('\') -ine $custom -or
        $shell.CreateShortcut($desktopLink).TargetPath -ine (Join-Path $custom 'crosshair-editor.exe') -or
        !(Get-ItemPropertyValue -LiteralPath $run -Name $channel).Contains((Join-Path $custom 'crosshair-engine.exe'))) { throw 'Personal setup did not apply the chosen folder and shortcuts.' }

    # The runner is elevated. Exercise the installed engine and migration-only
    # entry point in a personal folder with spaces before moving it.
    Invoke-Program (Join-Path $custom 'crosshair-engine.exe') '--configure-startup true'
    Invoke-UserSetup "/MIGRATE _?=$custom" -File (Join-Path $custom 'Uninstall.exe')
    if (!(Test-Path $userArp) -or !(Test-Path (Join-Path $custom 'crosshair-engine.exe'))) { throw 'Migration removed the personal installation.' }

    # Run the move selected on the manual directory page using the same verified payloads.
    $beforeMove = (Get-FileHash -LiteralPath $statePath).Hash
    $moveArgs = '/S /GAMEBAR=0 /MOVETO="' + $userInstall + '"'
    $held = [IO.File]::Open($desktopLink, 'Open', 'Read', 'Read')
    try {
        Invoke-UserSetup $moveArgs -ExpectedExitCode 32
        if ((Get-ItemPropertyValue $userArp InstallLocation).TrimEnd('\') -ine $custom -or !(Test-Path (Join-Path $custom 'crosshair-editor.exe'))) { throw 'Failed move lost the original install.' }
    } finally { $held.Dispose() }
    Invoke-UserSetup $moveArgs
    $newEditor = Join-Path $userInstall 'crosshair-editor.exe'
    if ((Get-ItemPropertyValue $userArp InstallLocation).TrimEnd('\') -ine $userInstall -or
        !(Test-Path $newEditor) -or (Test-Path (Join-Path $custom 'crosshair-editor.exe')) -or
        $shell.CreateShortcut($desktopLink).TargetPath -ine $newEditor -or $shell.CreateShortcut($userStart).TargetPath -ine $newEditor -or
        !(Get-ItemPropertyValue $run $channel).Contains((Join-Path $userInstall 'crosshair-engine.exe')) -or
        (Get-FileHash -LiteralPath $statePath).Hash -cne $beforeMove) { throw 'Moving the desktop installation left stale files or shortcuts, or changed the library.' }
    Invoke-UserSetup '/S /UNINSTALL /REMOVEDATA=1'
    if ((Test-Path -LiteralPath $userArp) -or (Test-Path -LiteralPath $userStart) -or (Get-AppxPackage -Name $identity.Name) -or
        (Test-Path -LiteralPath $desktopLink) -or (Test-Path -LiteralPath $data)) { throw 'Personal uninstall left its registration, shortcuts or opted-in data.' }

    Install-LegacyFixture
    Install-MachineFixture $artifactRoot
    Invoke-Program $setup '/S /GAMEBAR=1'
    if ((Get-FileHash -LiteralPath $statePath).Hash -cne $stateHash -or (Get-AppxPackage -Name $legacyName)) { throw 'Migration did not preserve the legacy settings or retire the legacy package.' }
    Assert-WidgetVersion $build.packageVersion

    $window = Start-Process -FilePath $editor -ArgumentList ('--ipc-scope ' + $scope + ' --test-data-dir "' + $testData + '" --no-input') -PassThru
    try {
        $null = Wait-For { $window.Refresh(); !$window.HasExited -and $window.MainWindowHandle -ne 0 } 'The installed editor did not open.'
        # The editor owns the live subscription. This command reads the same status once.
        $startup = Wait-For { Invoke-EngineCommand '{"type":"read_startup"}' } 'The installed engine did not answer.'
        if (!$startup.status.widget.installed) { throw 'The installed desktop engine did not discover its optional widget.' }
        Invoke-Program $setup '/S /UPDATE' $false
        if ($window.HasExited) { throw 'Setup closed a running editor.' }
        if ($startup.status.startup_enabled -isnot [bool]) { throw 'The native startup state could not be queried.' }
        $enabled = $startup.status.startup_enabled
        $toggle = if ($enabled) { 'false' } else { 'true' }
        $stateLock = [IO.File]::Open((Join-Path $testData 'state.json'), 'Open', 'Read', 'Read')
        try {
            Invoke-Program $engine ('--ipc-scope ' + $scope + ' --configure-startup ' + $toggle) $false
        } finally { $stateLock.Dispose() }
        if ((Invoke-EngineCommand '{"type":"read_startup"}').status.startup_enabled -ne $enabled) { throw 'Failed persistence left Windows startup in the wrong state.' }
        $null = Invoke-EngineCommand '{"type":"quit","discard_unsaved":false}'
        if (!$window.WaitForExit(15000)) { throw 'Quit did not stop the editor.' }
        $null = Wait-For { !(Get-Process -Name 'crosshair-engine' -ErrorAction SilentlyContinue | Where-Object Path -eq $engine) } 'Quit did not stop the engine.'
    } catch {
        # Stop only the pair in this disposable installation so it releases the fixture's files.
        Write-Warning "Installed app check failed: $_"
        foreach ($process in (Get-Process -Name 'crosshair-editor','crosshair-engine' -ErrorAction SilentlyContinue |
                Where-Object { $_.Path -in @($editor, $engine) })) {
            try {
                Stop-Process -InputObject $process -Force -ErrorAction SilentlyContinue
                $null = $process.WaitForExit(10000)
            } finally { $process.Dispose() }
        }
        throw
    } finally { $window.Dispose() }

    $unowned = Join-Path $install 'keep-my-file.txt'
    Set-Content -LiteralPath $unowned -Value 'not an installed file'
    $blocker = [IO.File]::Open((Join-Path $data 'busy-test-file'), 'CreateNew', 'Write', 'None')
    try {
        Invoke-Program $setup '/S /UNINSTALL /REMOVEDATA=1' $false
        if ((Test-Path -LiteralPath $arp) -or (Get-ItemPropertyValue -LiteralPath $pending -Name 'RemoveData') -ne 1) { throw 'Interrupted uninstall lost the requested purge.' }
    } finally { $blocker.Dispose() }
    Invoke-UserSetup '/S /UNINSTALL'
    if (Test-Path -LiteralPath $pending) { throw 'A completed uninstall left its pending data choice.' }
    if ((Test-Path -LiteralPath $data) -or (Get-AppxPackage -Name $identity.Name)) { throw 'Uninstall did not remove the selected data and optional widget.' }
    if (!(Test-Path -LiteralPath $unowned -PathType Leaf)) { throw 'Uninstall removed an unrelated file from the selected directory.' }
    Write-Output 'Single-file setup, Game Bar opt-out, repair, widget upgrade, custom folder, shortcuts, sign-in, uninstall, migration and isolated app launch passed.'
} finally {
    $resolved = [IO.Path]::GetFullPath($fixture)
    if (!$resolved.StartsWith($artifactRoot + '\', [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe test fixture cleanup path.' }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
