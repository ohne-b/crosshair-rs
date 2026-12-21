[CmdletBinding()]
param([Parameter(Mandatory)][string]$Directory, [Parameter(Mandatory)][string]$Version,
      [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{64}$')][string]$ExpectedPackageHash,
      [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{64}$')][string]$ExpectedGameBarHash, [switch]$Offline)
. (Join-Path $PSScriptRoot 'windows-tools.ps1')
& node (Join-Path $PSScriptRoot 'release.mjs') verify-assets $Directory $Version
if ($LASTEXITCODE) { throw 'Release asset verification failed.' }
if (!$env:CROSSHAIR_UPDATE_PUBLIC_KEY -or !$env:CROSSHAIR_PACKAGE_PUBLISHER) { throw 'Release verification requires the public key and package publisher.' }
$manifest = Get-Content -LiteralPath (Join-Path $Directory 'latest.json') -Raw | ConvertFrom-Json
$minisign = & (Join-Path $PSScriptRoot 'get-minisign.ps1') -Offline:$Offline
$root = [IO.Path]::GetFullPath((Join-Path (Split-Path -Parent $PSScriptRoot) 'target/release-checks'))
$temporary = Join-Path $root ([Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temporary -Force | Out-Null
function Test-SetupMode([string]$File, [string]$Mode) {
    $process = Start-Process -FilePath $File -ArgumentList "/S $Mode" -WindowStyle Hidden -PassThru
    try {
        if (!$process.WaitForExit(60000)) { $process.Kill(); $process.WaitForExit(); throw "Setup $Mode timed out." }
        if ($process.ExitCode) { throw "Setup $Mode failed." }
    } finally { $process.Dispose() }
}
$locked = $null
$component = $null
try {
    $artifact = $manifest.platforms.'windows-x86_64-nsis'
    $installer = Join-Path $temporary 'setup.exe'
    Copy-Item -LiteralPath (Join-Path $Directory ($artifact.url.Split('/')[-1])) -Destination $installer
    $locked = [IO.File]::Open($installer, 'Open', 'Read', 'Read')
    $signature = Join-Path $temporary 'setup.minisig'
    [IO.File]::WriteAllBytes($signature, [Convert]::FromBase64String($artifact.signature))
    & $minisign -V -H -P $env:CROSSHAIR_UPDATE_PUBLIC_KEY -m $installer -x $signature
    if ($LASTEXITCODE) { throw 'Installer signature verification failed.' }
    $linux = Get-Content -LiteralPath (Join-Path $Directory 'latest-linux.json') -Raw | ConvertFrom-Json
    foreach ($domain in @('linux-x86_64-appimage', 'linux-x86_64-deb')) {
        $artifact = $linux.platforms.$domain
        $file = Join-Path $Directory ($artifact.url.Split('/')[-1])
        [IO.File]::WriteAllBytes($signature, [Convert]::FromBase64String($artifact.signature))
        & $minisign -V -H -P $env:CROSSHAIR_UPDATE_PUBLIC_KEY -m $file -x $signature
        if ($LASTEXITCODE) { throw 'Linux package signature verification failed.' }
    }
    Test-SetupMode $installer '/VERIFYONLY'
    Test-SetupMode $installer '/EXPORTGAMEBAR'
    $gamebar = Join-Path $temporary 'gamebar.exe'
    $component = [IO.File]::Open($gamebar, 'Open', 'Read', 'Read')
    if ((Get-FileHash -LiteralPath $gamebar).Hash.ToLowerInvariant() -cne $ExpectedGameBarHash) { throw 'Embedded Game Bar installer differs from Validation.' }
    Test-SetupMode $gamebar '/EXTRACT'
    $package = Join-Path $temporary 'package.msix'
    if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedPackageHash) { throw 'Embedded package differs from Validation.' }
    $identity = Read-AppxIdentity $package
    $mapped = & node (Join-Path $PSScriptRoot 'release.mjs') package-version $Version
    if ($LASTEXITCODE -or $identity.Name -cne 'OhneB.crosshair-rs.GameBar' -or $identity.Version -ne $mapped -or $identity.Publisher -cne $env:CROSSHAIR_PACKAGE_PUBLISHER -or $identity.ProcessorArchitecture -cne 'x64') { throw 'Released package identity mismatch.' }
    Write-Output 'Offline installer signature, version, widget identity and exact validated payloads verified.'
} finally {
    if ($component) { $component.Dispose() }
    if ($locked) { $locked.Dispose() }
    $resolved = [IO.Path]::GetFullPath($temporary)
    if (!$resolved.StartsWith($root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe release-verification cleanup path.' }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
