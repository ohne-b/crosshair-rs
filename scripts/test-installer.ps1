[CmdletBinding()]
param([Parameter(Mandatory)][string]$ArtifactDirectory)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.Drawing
. (Join-Path $PSScriptRoot 'windows-tools.ps1')
$root = [IO.Path]::GetFullPath((Join-Path (Split-Path -Parent $PSScriptRoot) 'target/installer-tests'))
$directory = Join-Path $root ("quoted ' `$ path-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $directory -Force | Out-Null
$package = Join-Path $directory 'package.msix'
$framework = Join-Path $directory 'Microsoft.VCLibs.x64.14.00.appx'
function Run-Check([string]$Executable, [string]$Arguments, [bool]$Success = $true, [Nullable[int]]$ExpectedExitCode = $null) {
    $process = Start-Process -FilePath $Executable -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    try {
        if (!$process.WaitForExit(60000)) { $process.Kill(); $process.WaitForExit(); throw 'Installer check timed out.' }
        if (($process.ExitCode -eq 0) -ne $Success) { throw "Unexpected result for $Arguments (exit $($process.ExitCode))." }
        if ($null -ne $ExpectedExitCode -and $process.ExitCode -ne $ExpectedExitCode) { throw 'Setup did not preserve the native helper error code.' }
    } finally { $process.Dispose() }
}
function Assert-UserExecutionLevel([string]$Path) {
    $output = Join-Path $directory 'execution-level.manifest'
    & (Get-WindowsSdkTool 'mt') -nologo "-inputresource:$Path;#1" "-out:$output"
    if ($LASTEXITCODE) { throw "Missing embedded manifest in $([IO.Path]::GetFileName($Path))." }
    [xml]$manifest = Get-Content -LiteralPath $output -Raw
    $request = $manifest.SelectSingleNode("//*[local-name()='requestedExecutionLevel']")
    if ($request.level -cne 'asInvoker' -or $request.uiAccess -cne 'false') {
        throw "Unexpected Windows permissions for $([IO.Path]::GetFileName($Path))."
    }
}
function Assert-ShellIcon([string]$Path) {
    $icon = [Drawing.Icon]::ExtractAssociatedIcon($Path)
    try {
        $actual = $icon.ToBitmap()
        $expected = [Drawing.Bitmap]::new((Join-Path $PSScriptRoot "../packaging/windows/Assets/Square44x44Logo.targetsize-$($actual.Width).png"))
        try {
            for ($y = 0; $y -lt $actual.Height; $y++) {
                for ($x = 0; $x -lt $actual.Width; $x++) {
                    $pixel = $actual.GetPixel($x, $y)
                    $reference = $expected.GetPixel($x, $y)
                    if ($pixel.A -ne $reference.A -or ($pixel.A -eq 255 -and $pixel.ToArgb() -ne $reference.ToArgb())) {
                        throw "Windows did not resolve the project logo for $([IO.Path]::GetFileName($Path))."
                    }
                }
            }
        } finally { $expected.Dispose(); $actual.Dispose() }
    } finally { $icon.Dispose() }
}
try {
    Copy-Item -LiteralPath (Join-Path $ArtifactDirectory 'Microsoft.VCLibs.x64.14.00.appx') -Destination $framework
    $archive = [IO.Compression.ZipFile]::Open($package, 'Create')
    try {
        $entry = $archive.CreateEntry('AppxManifest.xml')
        $writer = [IO.StreamWriter]::new($entry.Open())
        try { $writer.Write("<Package><Identity Name='OhneB.crosshair-rs.GameBar.Preview' Publisher='CN=ohne-b, OID.2.25.311729368913984317654407730594956997722=1' Version='0.1.0.1' ProcessorArchitecture='x64'/></Package>") } finally { $writer.Dispose() }
        $writer = [IO.StreamWriter]::new($archive.CreateEntry('AppxBlockMap.xml').Open())
        try { $writer.Write('<BlockMap />') } finally { $writer.Dispose() }
    } finally { $archive.Dispose() }
    $fixture = Join-Path $directory 'fixture.exe'
    $buildWidgetSetup = Join-Path $PSScriptRoot 'build-gamebar-setup.ps1'
    & $buildWidgetSetup -Package $package -Framework $framework -Output $fixture -Version '0.1.0-alpha.1' -Offline | Out-Null
    $compilerPath = $env:Path
    Run-Check $fixture '/S /VERIFYONLY'
    $helpers = @(Get-ChildItem -LiteralPath $directory -Filter 'install.exe' -Recurse -File)
    if ($helpers.Count -ne 1) { throw 'Expected exactly one fixture helper.' }
    $helper = Join-Path $directory 'install.exe'
    Copy-Item -LiteralPath $helpers[0].FullName -Destination $helper
    Run-Check $helper '--verify'
    $original = [IO.File]::ReadAllBytes($package)
    [IO.File]::AppendAllText($package, 'tampered')
    Run-Check $helper '--verify' $false
    [IO.File]::WriteAllBytes($package, $original)
    [IO.File]::AppendAllText($framework, 'tampered')
    Run-Check $helper '--verify' $false
    $damagedSetup = Join-Path $directory 'damaged-framework.exe'
    & $buildWidgetSetup -Package $package -Framework $framework -Output $damagedSetup -Version '0.1.0-alpha.1' -Offline | Out-Null
    if ($env:Path -cne $compilerPath) { throw 'Repeated setup builds changed the compiler PATH.' }
    Run-Check $damagedSetup '/S /VERIFYONLY' $false -2147467259 # E_FAIL from the native hash check.
    Copy-Item -LiteralPath (Join-Path $ArtifactDirectory 'Microsoft.VCLibs.x64.14.00.appx') -Destination $framework -Force
    Run-Check $helper '--verify'
    $wrongVersionRejected = $false
    try {
        & $buildWidgetSetup -Package $package -Framework $framework -Output (Join-Path $directory 'wrong.exe') -Version '0.1.0-alpha.2' -Offline | Out-Null
    } catch { $wrongVersionRejected = $true }
    if (!$wrongVersionRejected) { throw 'Installer accepted mismatched package metadata.' }
    Remove-Item -LiteralPath $package
    $build = Get-Content -LiteralPath (Join-Path $ArtifactDirectory 'build.json') -Raw | ConvertFrom-Json
    $setup = Join-Path $directory 'installer.exe'
    Copy-Item -LiteralPath (Join-Path $ArtifactDirectory $build.setup) -Destination $setup
    Assert-UserExecutionLevel $setup
    $widgetBuild = @(Get-ChildItem -LiteralPath $ArtifactDirectory -Directory -Filter 'setup-*')
    if ($widgetBuild.Count -ne 1) { throw 'Expected one Game Bar installer staging directory.' }
    Assert-UserExecutionLevel (Join-Path $widgetBuild[0].FullName 'install.exe')
    Run-Check $setup '/S /VERIFYONLY'
    Run-Check $setup '/S /VERIFYONLY /GAMEBAR=0'
    Run-Check $setup '/S /VERIFYONLY /DESKTOP=1 /STARTUP=1'
    Run-Check $setup '/S /VERIFYONLY /DESKTOP=invalid' $false
    Run-Check $setup '/S /VERIFYONLY /STARTUP=invalid' $false
    Run-Check $setup '/S /VERIFYONLY /GAMEBAR=invalid' $false
    Run-Check $setup '/S /VERIFYONLY /EXTRACT' $false
    $widgetSetup = Join-Path $directory 'gamebar.exe'
    Run-Check $setup '/S /EXPORTGAMEBAR /GAMEBAR=0'
    Run-Check $setup '/S /EXPORTGAMEBAR' $false
    if ((Get-FileHash -LiteralPath $widgetSetup).Hash -ne $build.gamebarSha256) { throw 'Embedded Game Bar setup differs from Validation.' }
    Assert-UserExecutionLevel $widgetSetup
    Assert-ShellIcon $setup
    Assert-ShellIcon $widgetSetup
    $desktopBuild = @(Get-ChildItem -LiteralPath $ArtifactDirectory -Directory -Filter 'desktop-build-*')
    if ($desktopBuild.Count -ne 1) { throw 'Expected one desktop installer staging directory.' }
    & (Join-Path $PSScriptRoot 'test-desktop-data.ps1') -BuildDirectory $desktopBuild[0].FullName
    $files = Join-Path $desktopBuild[0].FullName 'files'
    $executables = 'Uninstall.exe', 'crosshair-editor.exe', 'crosshair-engine.exe' | ForEach-Object { Join-Path $files $_ }
    $payload = Get-ChildItem -LiteralPath $files -File -Filter '*.exe' -Recurse -Force
    if (Compare-Object $executables $payload.FullName) { throw 'Unexpected desktop executable set.' }
    foreach ($path in $executables) {
        Assert-UserExecutionLevel $path
        Assert-ShellIcon $path
    }
    Run-Check $widgetSetup '/S /VERIFYONLY'
    Run-Check $widgetSetup '/S /EXTRACT'
    Run-Check $widgetSetup '/S /EXTRACT' $false
    if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath (Join-Path $ArtifactDirectory $build.package)).Hash) { throw 'The Game Bar installer contains a different widget package from Validation.' }
    $archive = [IO.Compression.ZipFile]::OpenRead($package)
    try {
        $reader = [IO.StreamReader]::new($archive.GetEntry('AppxManifest.xml').Open())
        try { [xml]$manifest = $reader.ReadToEnd() } finally { $reader.Dispose() }
        $widget = $manifest.SelectSingleNode("//*[local-name()='AppExtension' and @Id='CrosshairOverlay']")
        $widgetVisuals = $manifest.SelectSingleNode("//*[local-name()='Application' and @Id='Widget']/*[local-name()='VisualElements']")
        $displayName = if ($manifest.Package.Identity.Name.EndsWith('.Preview')) { 'crosshair-rs Preview' } else { 'crosshair-rs' }
        if ($manifest.SelectNodes("//*[local-name()='Application']").Count -ne 1 -or $widget.DisplayName -cne $displayName) { throw 'Expected one Game Bar application with the channel name in the widget picker.' }
        foreach ($name in @('crosshair-editor.exe', 'crosshair-engine.exe')) {
            if ($archive.GetEntry($name)) { throw "The optional widget package includes a desktop executable: $name" }
        }
        if ($widgetVisuals.DisplayName -cne 'crosshair-gamebar') { throw 'The widget process must be named crosshair-gamebar.' }
        if ($widgetVisuals.BackgroundColor -ne 'transparent') { throw 'The Game Bar icon background must be transparent.' }
        $pri = Join-Path $directory 'resources.pri'
        $entry = $archive.GetEntry('resources.pri')
        if (!$entry) { throw 'Package resource index is missing.' }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $pri)
        $dump = Join-Path $directory 'resources.xml'
        & (Get-WindowsSdkTool 'makepri') dump /if $pri /of $dump /dt detailed /o | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect package resource index.' }
        [xml]$index = Get-Content -LiteralPath $dump -Raw
        # A single-byte encoding lets us compare embedded PNG payloads without changing any bytes.
        $bytes = [Text.Encoding]::GetEncoding(28591)
        $widgetPath = Join-Path $directory 'crosshair-gamebar.exe'
        [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry('crosshair-gamebar.exe'), $widgetPath)
        $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($widgetPath)
        if ($info.FileDescription -cne 'crosshair-gamebar' -or $info.FileVersion -cne $build.version) { throw 'Incorrect widget process description or version.' }
        $widgetBytes = $bytes.GetString([IO.File]::ReadAllBytes($widgetPath))
        foreach ($size in @(16, 24, 32, 48, 256)) {
            $entry = $archive.GetEntry("Assets/Square44x44Logo.targetsize-$size.png")
            $reader = [IO.BinaryReader]::new($entry.Open())
            try { $logo = $bytes.GetString($reader.ReadBytes([int]$entry.Length)) } finally { $reader.Dispose() }
            if (!$widgetBytes.Contains($logo)) { throw "Widget executable is missing the packaged $size px logo." }
            foreach ($form in @('UNPLATED', 'LIGHTUNPLATED')) {
                $candidate = $index.SelectSingleNode("//NamedResource[@name='Square44x44Logo.png']/Candidate[QualifierSet/Qualifier[@name='TargetSize' and @value='$size'] and QualifierSet/Qualifier[@name='AlternateForm' and @value='$form']]")
                if (!$candidate) { throw "Missing indexed taskbar icon: $size $form" }
                $entry = $archive.GetEntry($candidate.Value.Replace('\', '/'))
                if (!$entry) { throw 'Indexed taskbar icon is missing from the package.' }
                $stream = $entry.Open()
                try {
                    $image = [Drawing.Bitmap]::new($stream)
                    try {
                        if ($image.Width -ne $size -or $image.Height -ne $size -or $image.GetPixel(0, 0).A -ne 0 -or $image.GetPixel([int]($size / 2), [int]($size / 2)).A -ne 0) { throw 'Taskbar icon size or transparency is incorrect.' }
                    } finally { $image.Dispose() }
                } finally { $stream.Dispose() }
            }
        }
    } finally { $archive.Dispose() }
    Write-Output 'Packaged taskbar icon backgrounds, indexed light/dark size variants and PNG transparency passed.'
    Write-Output 'Native setup verification, quoted paths, tampered payload/dependency rejection, version checks, exact extraction and overwrite rejection passed. No installation or elevation occurred.'
} finally {
    $resolved = [IO.Path]::GetFullPath($directory)
    if (!$resolved.StartsWith($root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe fixture cleanup path.' }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
