[CmdletBinding()]
param([Parameter(Mandatory)][string]$DesktopDirectory, [Parameter(Mandatory)][string]$GameBarSetup,
      [Parameter(Mandatory)][string]$Output,
      [Parameter(Mandatory)][string]$Version, [switch]$Preview, [switch]$Offline)
. (Join-Path $PSScriptRoot 'windows-tools.ps1')
$repoRoot = Split-Path -Parent $PSScriptRoot
$source = Join-Path $repoRoot 'packaging/windows'
$desktop = (Resolve-Path -LiteralPath $DesktopDirectory).Path
$gameBar = Get-Item -LiteralPath $GameBarSetup
$expectedProduct = if ($Preview) { 'crosshair-rs Game Bar Preview' } else { 'crosshair-rs Game Bar' }
if ($gameBar.VersionInfo.ProductName -cne $expectedProduct -or $gameBar.VersionInfo.FileVersion -cne $Version) {
    throw 'The bundled Game Bar component must match the desktop channel and version.'
}
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Setup output already exists.' }
foreach ($name in @('crosshair-editor.exe','crosshair-engine.exe')) {
    if (!(Test-Path -LiteralPath (Join-Path $desktop $name) -PathType Leaf)) { throw "Missing desktop file: $name" }
}
$packageVersion = & node (Join-Path $PSScriptRoot 'release.mjs') package-version $Version
if ($LASTEXITCODE) { throw 'Invalid installer version.' }
$stage = Join-Path (Split-Path -Parent $Output) ('desktop-build-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
$product = if ($Preview) { 'crosshair-rs Preview' } else { 'crosshair-rs' }
$channel = if ($Preview) { 'crosshair-rs.Preview' } else { 'crosshair-rs' }
$arpKey = "Software\Microsoft\Windows\CurrentVersion\Uninstall\$channel"
$icon = Join-Path $repoRoot 'assets/app.ico'
$helper = Join-Path $stage 'desktop-user.exe'

# Render the project artwork on the light wizard surface at twice its nominal resolution.
Add-Type -AssemblyName System.Drawing
$logo = [Drawing.Image]::FromFile((Join-Path $source 'Assets/Square44x44Logo.targetsize-256.png'))
try {
    function Write-BrandBitmap($Path, $Width, $Height, $LogoSize, $Color) {
        $bitmap = [Drawing.Bitmap]::new($Width, $Height, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.Clear([Drawing.ColorTranslator]::FromHtml($Color))
            $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $graphics.DrawImage($logo, [int](($Width-$LogoSize)/2), [int](($Height-$LogoSize)/2), $LogoSize, $LogoSize)
            $bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Bmp)
        } finally { $graphics.Dispose(); $bitmap.Dispose() }
    }
    Write-BrandBitmap (Join-Path $stage 'welcome.bmp') 328 628 192 '#f1f2f3'
    Write-BrandBitmap (Join-Path $stage 'header.bmp') 300 114 68 '#ffffff'
} finally { $logo.Dispose() }

Initialize-X64Compiler
Push-Location $stage
try {
    $cpp = Resolve-Path -LiteralPath (Join-Path $source 'desktop.cpp') -Relative
    $argsChannel = if ($Preview) { '/DPREVIEW_CHANNEL' } else { '/DPRODUCTION_CHANNEL' }
    $numericVersion = $Version.Split('-')[0].Replace('.', ',')
    & (Get-WindowsSdkTool 'rc') /nologo /i (Join-Path $repoRoot 'assets') /d DESKTOP_SETUP "/dAPP_VERSION=$Version" "/dNUMERIC_VERSION=$numericVersion" /fo process.res (Join-Path $source 'process.rc')
    if ($LASTEXITCODE) { throw 'Desktop setup resources could not be built.' }
    & cl.exe /nologo /std:c++20 /EHsc /MT /W4 /WX /O2 /DWIN32_LEAN_AND_MEAN /DNOMINMAX /DUNICODE /D_UNICODE /DWINRT_NO_SOURCE_LOCATION $argsChannel $cpp /Fe:desktop-user.exe /link process.res /SUBSYSTEM:WINDOWS '/MANIFESTUAC:level="asInvoker" uiAccess="false"' /DEPENDENTLOADFLAG:0x800 '/PDBALTPATH:%_PDB%' windowsapp.lib shell32.lib msi.lib bcrypt.lib advapi32.lib user32.lib rstrtmgr.lib ole32.lib
    if ($LASTEXITCODE) { throw 'Desktop setup helper compilation failed.' }
} finally { Pop-Location }

$nsis = & (Join-Path $PSScriptRoot 'get-nsis.ps1') -Offline:$Offline
$defines = [ordered]@{ PRODUCT_NAME=$product; SETUP_OUT=$Output; VERSION=$Version; PACKAGE_VERSION=$packageVersion; BUILD_DIR=$stage; USER_HELPER=$helper; APP_ICON=$icon; SIDEBAR=(Join-Path $stage 'welcome.bmp'); HEADER_IMAGE=(Join-Path $stage 'header.bmp'); CHANNEL=$channel; ARP_KEY=$arpKey }
$configPath = Join-Path $stage 'config.nsh'
function Write-Config {
    $lines = foreach ($entry in $defines.GetEnumerator()) {
        $value = [string]$entry.Value
        if ($value -match '["\r\n$]') { throw 'Unsupported character in an installer build path.' }
        '!define ' + $entry.Key + ' "' + $value + '"'
    }
    [IO.File]::WriteAllLines($configPath, $lines, [Text.UTF8Encoding]::new($false))
}
Write-Config
& $nsis /V2 "/DCONFIG=$configPath" /DBUILD_UNINSTALLER (Join-Path $source 'setup.nsi')
if ($LASTEXITCODE) { throw 'Uninstaller compilation failed.' }
$writer = Start-Process -FilePath (Join-Path $stage 'write-uninstaller.exe') -WindowStyle Hidden -Wait -PassThru
if ($writer.ExitCode -ne 0) { throw 'Uninstaller generation failed.' }

# Windows Installer owns the privileged file transaction, rollback and exact removal list.
$cache = Join-Path $repoRoot 'target/release-deps'
$zip = Get-PinnedFile -Uri 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip' -Destination (Join-Path $cache 'wix314-binaries.zip') -Sha256 '6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31' -Offline:$Offline
$wix = Join-Path $stage 'wix'
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $wix)
$inputDir = Join-Path $stage 'files'
Copy-Item -LiteralPath $desktop -Destination $inputDir -Recurse
Copy-Item -LiteralPath $helper,(Join-Path $stage 'Uninstall.exe') -Destination $inputDir
Push-Location $stage
try {
    & (Join-Path $wix 'heat.exe') dir $inputDir -nologo -ag -srd -sreg -scom -sfrag -dr INSTALLFOLDER -cg DesktopFiles -var var.SourceDir -out files.wxs
    if ($LASTEXITCODE) { throw 'Desktop file inventory failed.' }
    $parts = @($packageVersion.Split('.') | ForEach-Object { [int]$_ })
    # The ARP entry carries the full SemVer. MSI limits its first two fields to eight bits.
    $msiVersion = "$([Math]::Min($parts[0],255)).$([Math]::Min($parts[1],255)).$($parts[2])"
    $order = 'v' + (($parts | ForEach-Object { $_.ToString('D5') }) -join '.')
    $upgrade = if ($Preview) { '9b47f0ea-5e0f-4a05-8975-c3d3858a8cf1' } else { '93b26df0-fb9f-42b6-939c-2b155c21d580' }
    $shell = if ($Preview) { 'f31c34f3-0521-42a0-a2fc-d2e0d649ac9f' } else { '3874a703-902c-4525-b30f-e844d9f8758e' }
    $protocol = if ($Preview) { 'crosshair-rs-preview' } else { 'crosshair-rs' }
    & (Join-Path $wix 'candle.exe') -nologo -arch x64 "-dSourceDir=$inputDir" "-dProductName=$product" "-dArpKey=$arpKey" "-dProtocol=$protocol" "-dMsiVersion=$msiVersion" "-dVersion=$Version" "-dVersionOrder=$order" "-dUpgradeCode=$upgrade" "-dShellGuid=$shell" (Join-Path $source 'desktop.wxs') files.wxs
    if ($LASTEXITCODE) { throw 'MSI compilation failed.' }
    & (Join-Path $wix 'light.exe') -nologo -spdb -sval -out desktop.msi desktop.wixobj files.wixobj
    if ($LASTEXITCODE) { throw 'MSI linking failed.' }
} finally { Pop-Location }
$defines.DESKTOP_MSI = Join-Path $stage 'desktop.msi'
$defines.MSI_HASH = (Get-FileHash -LiteralPath $defines.DESKTOP_MSI).Hash.ToLowerInvariant()
$defines.GAMEBAR_SETUP = $gameBar.FullName
$defines.GAMEBAR_HASH = (Get-FileHash -LiteralPath $gameBar.FullName).Hash.ToLowerInvariant()
Write-Config
& $nsis /V2 "/DCONFIG=$configPath" (Join-Path $source 'setup.nsi')
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $Output -PathType Leaf)) { throw 'Windows setup build failed.' }
Write-Output $Output
