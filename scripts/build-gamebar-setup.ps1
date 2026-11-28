[CmdletBinding()]
param([Parameter(Mandatory)][string]$Package, [Parameter(Mandatory)][string]$Framework,
      [Parameter(Mandatory)][string]$Output, [Parameter(Mandatory)][string]$Version, [switch]$Offline)
. (Join-Path $PSScriptRoot 'windows-tools.ps1')
$repoRoot = Split-Path -Parent $PSScriptRoot
$Package = (Resolve-Path -LiteralPath $Package).Path
$Framework = (Resolve-Path -LiteralPath $Framework).Path
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Setup output already exists.' }
$packageVersion = & node (Join-Path $PSScriptRoot 'release.mjs') package-version $Version
if ($LASTEXITCODE) { throw 'Invalid installer version.' }
$identity = Read-AppxIdentity $Package
if ($identity.Name -notin @('OhneB.crosshair-rs.GameBar', 'OhneB.crosshair-rs.GameBar.Preview') -or $identity.Publisher -cne 'CN=ohne-b, OID.2.25.311729368913984317654407730594956997722=1' -or $identity.Version -ne $packageVersion -or $identity.ProcessorArchitecture -ne 'x64') { throw 'Installer payload identity does not match the requested version.' }
$hash = (Get-FileHash -LiteralPath $Package -Algorithm SHA256).Hash.ToLowerInvariant()
$archive = [IO.Compression.ZipFile]::OpenRead($Package)
try {
    $map = $archive.GetEntry('AppxBlockMap.xml')
    if (!$map -or !$map.Length) { throw 'The Game Bar package is missing its block map.' }
    $stream = $map.Open()
    try { $blockMapHash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant() }
    finally { $stream.Dispose() }
} finally { $archive.Dispose() }
$stage = Join-Path (Split-Path -Parent $Output) ('setup-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
Initialize-X64Compiler
$desktop = if ($identity.Name.EndsWith('.Preview')) { 'crosshair-rs.Preview' } else { 'crosshair-rs' }
$header = @(
    ('constexpr wchar_t payload_hash[] = L"' + $hash + '";')
    ('constexpr wchar_t block_map_hash[] = L"' + $blockMapHash + '";')
    ('constexpr wchar_t widget_family[] = L"' + $identity.Name + '_0c0cqzve6jhp6";')
    ('constexpr wchar_t desktop_key[] = LR"(Software\Microsoft\Windows\CurrentVersion\Uninstall\' + $desktop + ')";')
    ('constexpr wchar_t desktop_version[] = L"' + $Version + '";')
)
[IO.File]::WriteAllLines((Join-Path $stage 'payload.h'), $header, [Text.UTF8Encoding]::new($false))
$installer = Join-Path $stage 'install.exe'
Push-Location $stage
try {
    $source = Resolve-Path -LiteralPath (Join-Path $repoRoot 'packaging/windows/install.cpp') -Relative
    $numericVersion = $Version.Split('-')[0].Replace('.', ',')
    & (Get-WindowsSdkTool 'rc') /nologo /i (Join-Path $repoRoot 'assets') /d GAMEBAR_SETUP "/dAPP_VERSION=$Version" "/dNUMERIC_VERSION=$numericVersion" /fo process.res (Join-Path $repoRoot 'packaging/windows/process.rc')
    if ($LASTEXITCODE) { throw 'Game Bar setup resources could not be built.' }
    & cl.exe /nologo /std:c++20 /EHsc /MT /W4 /WX /O2 /DWIN32_LEAN_AND_MEAN /DNOMINMAX /DUNICODE /D_UNICODE /DWINRT_NO_SOURCE_LOCATION "/I$stage" "/I$(Join-Path $repoRoot 'target/gamebar/generated')" $source /Fe:install.exe /link process.res /SUBSYSTEM:WINDOWS '/MANIFESTUAC:level="asInvoker" uiAccess="false"' /DEPENDENTLOADFLAG:0x800 '/PDBALTPATH:%_PDB%' windowsapp.lib advapi32.lib shell32.lib shlwapi.lib bcrypt.lib user32.lib
    if ($LASTEXITCODE) { throw 'Native installer compilation failed.' }
} finally { Pop-Location }
$compiler = & (Join-Path $PSScriptRoot 'get-nsis.ps1') -Offline:$Offline
$productName = if ($identity.Name.EndsWith('.Preview')) { 'crosshair-rs Game Bar Preview' } else { 'crosshair-rs Game Bar' }
$definitions = [ordered]@{ ICON=(Join-Path $repoRoot 'assets/app.ico'); PRODUCT_NAME=$productName; SETUP_OUT=$Output; PAYLOAD=$Package; FRAMEWORK=$Framework; INSTALL_HELPER=$installer; VERSION=$Version; PACKAGE_VERSION=$packageVersion }
$config = foreach ($entry in $definitions.GetEnumerator()) {
    $literal = [string]$entry.Value
    if ($literal.Contains('"') -or $literal.Contains('${') -or $literal.Contains('$%') -or $literal.Contains("`r") -or $literal.Contains("`n")) { throw 'Unsupported characters in an installer build path.' }
    '!define ' + $entry.Key + ' "' + $literal + '"'
}
$configPath = Join-Path $stage 'config.nsh'
[IO.File]::WriteAllLines($configPath, $config, [Text.UTF8Encoding]::new($false))
& $compiler /V2 "/DCONFIG=$configPath" (Join-Path $repoRoot 'packaging/windows/gamebar.nsi')
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $Output -PathType Leaf)) { throw 'Windows setup build failed.' }
Write-Output $Output
