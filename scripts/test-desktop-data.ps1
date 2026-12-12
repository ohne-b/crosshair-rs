[CmdletBinding()]
param([Parameter(Mandatory)][string]$BuildDirectory)
. (Join-Path $PSScriptRoot 'windows-tools.ps1')
$stage = (Resolve-Path -LiteralPath $BuildDirectory).Path
$source = Join-Path (Split-Path -Parent $PSScriptRoot) 'packaging/windows/desktop-tests.cpp'
$fixture = Join-Path ([IO.Path]::GetTempPath()) ('crosshair-data-test-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $fixture | Out-Null
Initialize-X64Compiler
Push-Location $fixture
try {
    Invoke-NsisCompiler /nologo /std:c++20 /EHsc /MT /O2 /W4 /WX /DWIN32_LEAN_AND_MEAN /DNOMINMAX /DUNICODE /D_UNICODE $source /Fe:desktop-tests.exe /link /SUBSYSTEM:CONSOLE (Join-Path $stage 'desktop.obj') windowsapp.lib shell32.lib msi.lib bcrypt.lib advapi32.lib user32.lib rstrtmgr.lib ole32.lib
    if ($LASTEXITCODE) { throw 'Native desktop tests could not be built.' }
    $root = Join-Path $fixture 'profile'
    $legacySid = 'S-1-5-32-546'  # Guests
    $desktopSid = 'S-1-5-32-559' # Performance Log Users
    foreach ($entry in @{old=$legacySid;local=$desktopSid}.GetEnumerator()) {
        $folder = New-Item -ItemType Directory -Path (Join-Path $root $entry.Key) -Force
        & icacls.exe $folder.FullName /grant ("*" + $entry.Value + ":(OI)(CI)(RX)") | Out-Null
        if ($LASTEXITCODE) { throw 'Could not prepare the inheritance fixture.' }
    }
    $external = New-Item -ItemType Directory -Path (Join-Path $root 'outside') -Force
    $public = New-Item -ItemType Directory -Path (Join-Path $root 'public')
    & icacls.exe $public.FullName /grant '*S-1-5-11:(M)' | Out-Null
    if ($LASTEXITCODE) { throw 'Could not prepare the writable folder fixture.' }
    New-Item -ItemType Junction -Path (Join-Path $root 'link') -Target $external.FullName | Out-Null
    & ./desktop-tests.exe $root $env:ProgramFiles
    if ($LASTEXITCODE) { throw 'Native desktop data checks failed.' }
    # Round-trip an x86 setup shortcut through the native Windows shell.
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $root 'editor.lnk'))
    $shortcut.Description = 'Customized shortcut'
    $shortcut.Save()
    & ./desktop-tests.exe --check-shortcut (Join-Path $root 'editor.lnk') (Join-Path $env:ProgramFiles 'crosshair-rs QA\crosshair-editor.exe')
    if ($LASTEXITCODE) { throw 'Setup lost the native Program Files target after shortcut customization.' }
    foreach ($relative in @('local/acl-test','local/acl-test/assets','local/acl-test/assets/image','local/acl-test/state.json')) {
        $acl = Get-Acl -LiteralPath (Join-Path $root $relative)
        $rules = $acl.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])
        if ($acl.AreAccessRulesProtected -or !($rules | Where-Object { $_.IsInherited -and $_.IdentityReference.Value -eq $desktopSid }) -or
            ($rules | Where-Object { $_.IdentityReference.Value -eq $legacySid })) { throw "Migrated item has the wrong access rules: $relative" }
    }
} finally {
    Pop-Location
    $resolved = [IO.Path]::GetFullPath($fixture)
    if ([IO.Path]::GetDirectoryName($resolved) -ne [IO.Path]::GetTempPath().TrimEnd('\') -or
        [IO.Path]::GetFileName($resolved) -notmatch '^crosshair-data-test-[0-9a-f]{32}$') { throw 'Unsafe fixture cleanup path.' }
    foreach ($relative in @('profile/link','profile/old/staging','profile/old/linked','profile/local/Desktop/updates','profile/local/Desktop/linked')) {
        $link = Join-Path $resolved $relative
        if ((Test-Path -LiteralPath $link) -and ((Get-Item -LiteralPath $link -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            [IO.Directory]::Delete($link)
        }
    }
    Remove-Item -LiteralPath $resolved -Force -Recurse
}
