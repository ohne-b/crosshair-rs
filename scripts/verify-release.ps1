[CmdletBinding()]
param([Parameter(Mandatory)][string]$Directory, [Parameter(Mandatory)][string]$Version,
      [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{64}$')][string]$ExpectedPackageHash, [switch]$Offline)
. (Join-Path $PSScriptRoot 'windows-tools.ps1')
& node (Join-Path $PSScriptRoot 'release.mjs') verify-assets $Directory $Version
if ($LASTEXITCODE) { throw 'Release asset verification failed.' }
if (!$env:CROSSHAIR_UPDATE_PUBLIC_KEY -or !$env:CROSSHAIR_PACKAGE_PUBLISHER) { throw 'Release verification requires the public key and package publisher.' }
$manifest = Get-Content -LiteralPath (Join-Path $Directory 'latest.json') -Raw | ConvertFrom-Json
$minisign = & (Join-Path $PSScriptRoot 'get-minisign.ps1') -Offline:$Offline
$root = [IO.Path]::GetFullPath((Join-Path (Split-Path -Parent $PSScriptRoot) 'target/release-checks'))
$temporary = Join-Path $root ([Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temporary -Force | Out-Null
$locked = $null
try {
    foreach ($component in 'desktop','gamebar') {
        $platform = if ($component -eq 'desktop') { 'windows-x86_64-nsis' } else { 'windows-x86_64-gamebar' }
        $artifact = $manifest.platforms.$platform
        $installer = Join-Path $temporary "$component.exe"
        Copy-Item -LiteralPath (Join-Path $Directory ($artifact.url.Split('/')[-1])) -Destination $installer
        $locked = [IO.File]::Open($installer, 'Open', 'Read', 'Read')
        $signature = Join-Path $temporary "$component.minisig"
        [IO.File]::WriteAllBytes($signature, [Convert]::FromBase64String($artifact.signature))
        & $minisign -V -H -P $env:CROSSHAIR_UPDATE_PUBLIC_KEY -m $installer -x $signature
        if ($LASTEXITCODE) { throw "$component signature verification failed." }
        $modes = if ($component -eq 'gamebar') { '/VERIFYONLY','/EXTRACT' } else { '/VERIFYONLY' }
        foreach ($mode in $modes) {
            $process = Start-Process -FilePath $installer -ArgumentList "/S $mode" -WindowStyle Hidden -PassThru
            try {
                if (!$process.WaitForExit(60000)) { $process.Kill(); $process.WaitForExit(); throw "$component verification timed out." }
                if ($process.ExitCode) { throw "$component $mode failed." }
            } finally { $process.Dispose() }
        }
        $locked.Dispose()
        $locked = $null
    }
    $package = Join-Path $temporary 'package.msix'
    if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedPackageHash) { throw 'Embedded package differs from Validation.' }
    $identity = Read-AppxIdentity $package
    $mapped = & node (Join-Path $PSScriptRoot 'release.mjs') package-version $Version
    if ($LASTEXITCODE -or $identity.Name -cne 'OhneB.crosshair-rs.GameBar' -or $identity.Version -ne $mapped -or $identity.Publisher -cne $env:CROSSHAIR_PACKAGE_PUBLISHER -or $identity.ProcessorArchitecture -cne 'x64') { throw 'Released package identity mismatch.' }
    Write-Output 'Desktop and Game Bar signatures, version, widget identity and validated bytes verified.'
} finally {
    if ($locked) { $locked.Dispose() }
    $resolved = [IO.Path]::GetFullPath($temporary)
    if (!$resolved.StartsWith($root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe release-verification cleanup path.' }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
