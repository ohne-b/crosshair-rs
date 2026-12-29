Unicode true
!include "${CONFIG}"
!addplugindir /x86-unicode "${BUILD_DIR}"
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "nsDialogs.nsh"

Name "${PRODUCT_NAME}"
RequestExecutionLevel user
ManifestSupportedOS all
ManifestDPIAware true
CRCCheck force
!ifdef FAST_COMPRESSION
; PR previews and the synthetic upgrade fixture trade size for faster setup tests.
SetCompressor /SOLID zlib
!else
SetCompressor /SOLID lzma
!endif
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT_NAME}"
VIProductVersion "${PACKAGE_VERSION}"
VIAddVersionKey /LANG=1033 "ProductName" "${PRODUCT_NAME}"
!ifdef BUILD_UNINSTALLER
VIAddVersionKey /LANG=1033 "FileDescription" "${PRODUCT_NAME} Uninstaller"
!else
VIAddVersionKey /LANG=1033 "FileDescription" "${PRODUCT_NAME} Setup"
!endif
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "crosshair-rs contributors"
BrandingText " "
!define MUI_ICON "${APP_ICON}"
!define MUI_UNICON "${APP_ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDEBAR}"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${SIDEBAR}"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${HEADER_IMAGE}"
!define MUI_HEADERIMAGE_UNBITMAP "${HEADER_IMAGE}"
!define MUI_FINISHPAGE_REBOOTLATER_DEFAULT

Var Quiet
!ifdef BUILD_UNINSTALLER
Var RemoveData
Var DeleteControl
!else
Var Mode
Var PreviousLocation
Var PreviousScope
Var DesktopShortcut
Var StartAtLogin
Var OriginalDesktop
Var OriginalStartup
Var GameBar
Var OriginalGameBar
!endif

!ifdef BUILD_UNINSTALLER
OutFile "${BUILD_DIR}\write-uninstaller.exe"
SilentInstall silent
!insertmacro MUI_UNPAGE_WELCOME
UninstPage custom un.Options un.OptionsLeave
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!else
OutFile "${SETUP_OUT}"
!define MUI_WELCOMEPAGE_TEXT "Install ${PRODUCT_NAME} ${VERSION} on this computer."
!insertmacro MUI_PAGE_WELCOME
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_COMPONENTSPAGE_TEXT_TOP "Choose which components to install."
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirectoryLeave
!define MUI_DIRECTORYPAGE_TEXT_TOP "To install in a different folder, click Browse."
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\crosshair-editor.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${PRODUCT_NAME}"
!insertmacro MUI_PAGE_FINISH
!endif
!insertmacro MUI_LANGUAGE "English"

!macro PersonalSetup
    ClearErrors
    Desktop::Run "$Quiet" personal
    Pop $0
    IfErrors 0 +2
    StrCpy $0 1
    ${If} $0 != -1
        SetErrorLevel $0
        Quit
    ${EndIf}
!macroend

!macro CheckResult
    Pop $0
    IfErrors 0 +2
    StrCpy $0 1
    ${If} $0 == 3010
    ${OrIf} $0 == 1641
        SetRebootFlag true
    ${ElseIf} $0 != 0
        SetErrorLevel $0
        Abort
    ${EndIf}
!macroend

!ifdef BUILD_UNINSTALLER
Section
    WriteUninstaller "$EXEDIR\Uninstall.exe"
SectionEnd

Function un.onInit
    SetRegView 64
    IfSilent 0 +2
    StrCpy $Quiet "silent"
    ReadRegStr $0 HKLM "${ARP_KEY}" "InstallLocation"
    ${If} $0 == ""
        !insertmacro PersonalSetup
    ${EndIf}
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/MIGRATE" $1
    ${IfNot} ${Errors}
        ClearErrors
        Desktop::Run "silent" migrate
        Pop $0
        IfErrors 0 +2
        StrCpy $0 1
        SetErrorLevel $0
        Quit
    ${EndIf}
    StrCpy $RemoveData 0
    ReadRegStr $0 HKLM "${ARP_KEY}" "ProductCode"
    ${If} $0 == ""
        ReadRegStr $0 HKCU "${ARP_KEY}" "ProductCode"
    ${EndIf}
    ${If} $0 == ""
        ReadRegStr $0 HKCU "Software\ohne-b\${CHANNEL}\Uninstall" "InstallLocation"
        ${If} $0 != ""
            ClearErrors
            ReadRegDWORD $0 HKCU "Software\ohne-b\${CHANNEL}\Uninstall" "RemoveData"
            ${IfNot} ${Errors}
            ${AndIf} $0 == 1
                StrCpy $RemoveData 1
            ${EndIf}
        ${EndIf}
    ${EndIf}
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/REMOVEDATA=" $1
    ${IfNot} ${Errors}
        StrCpy $RemoveData $1
        ${If} $RemoveData != 0
        ${AndIf} $RemoveData != 1
            SetErrorLevel 87
            Quit
        ${EndIf}
    ${EndIf}
FunctionEnd

Function un.Options
    !insertmacro MUI_HEADER_TEXT "Remove ${PRODUCT_NAME}" "Choose what to keep on this computer."
    nsDialogs::Create 1018
    Pop $0
    ReadRegStr $0 HKLM "${ARP_KEY}" "ProductCode"
    ${If} $0 != ""
        StrCpy $1 "The application will be removed for everyone who uses this computer."
    ${Else}
        StrCpy $1 "The application will be removed from your Windows account."
    ${EndIf}
    ${NSD_CreateLabel} 0 4u 100% 26u "$1"
    Pop $0
    ${NSD_CreateCheckbox} 0 42u 100% 14u "Delete my crosshairs and settings"
    Pop $DeleteControl
    ${NSD_SetState} $DeleteControl $RemoveData
    ${NSD_CreateLabel} 12u 60u 90% 36u "Also permanently deletes this Windows account's profiles, custom images, and backups. Leave unchecked to use them again after reinstalling."
    Pop $0
    nsDialogs::Show
FunctionEnd

Function un.OptionsLeave
    ${NSD_GetState} $DeleteControl $RemoveData
FunctionEnd

Section "Uninstall"
    ClearErrors
    Desktop::Run "$Quiet" uninstall "$RemoveData"
    !insertmacro CheckResult
    SetErrorLevel $0
SectionEnd

!else
Function .onInit
    SetRegView 64
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/UNINSTALL" $1
    ${IfNot} ${Errors}
        InitPluginsDir
        SetOutPath "$PLUGINSDIR"
        File /oname=Uninstall.exe "${BUILD_DIR}\Uninstall.exe"
        SetOutPath "$SYSDIR"
        ExecWait '"$PLUGINSDIR\Uninstall.exe" $0 _?=$PLUGINSDIR' $1
        SetErrorLevel $1
        Quit
    ${EndIf}
    ReadRegStr $PreviousLocation HKLM "${ARP_KEY}" "InstallLocation"
    StrCpy $PreviousScope "shared"
    ${If} $PreviousLocation == ""
        StrCpy $PreviousScope "user"
        ReadRegStr $PreviousLocation HKCU "${ARP_KEY}" "InstallLocation"
    ${EndIf}
    ${If} $PreviousLocation != ""
        GetFullPathName $PreviousLocation "$PreviousLocation\."
        StrCpy $INSTDIR $PreviousLocation
    ${EndIf}
    StrCpy $Mode "install"
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/DESKTOP=" $DesktopShortcut
    IfErrors 0 +2
    StrCpy $DesktopShortcut "keep"
    ${If} $DesktopShortcut != 0
    ${AndIf} $DesktopShortcut != 1
    ${AndIf} $DesktopShortcut != "keep"
        Goto invalid
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/STARTUP=" $StartAtLogin
    ${If} ${Errors}
        StrCpy $StartAtLogin "keep"
    ${ElseIf} $StartAtLogin != 0
    ${AndIf} $StartAtLogin != 1
        Goto invalid
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/UPDATE" $1
    ${IfNot} ${Errors}
        StrCpy $Mode "update"
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/MOVETO=" $1
    ${IfNot} ${Errors}
        ${If} $Mode != "install"
        ${OrIf} $1 == ""
        ${OrIf} $PreviousLocation == ""
        ${OrIf} $PreviousScope != "user"
        ${OrIfNot} ${Silent}
            Goto invalid
        ${EndIf}
        StrCpy $Mode "move-user"
        StrCpy $INSTDIR $1
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/GAMEBAR=" $GameBar
    ${If} ${Errors}
        StrCpy $GameBar 1
        ${If} $Mode == "update"
        ${OrIf} $PreviousLocation != ""
            StrCpy $GameBar "keep"
        ${EndIf}
    ${ElseIf} $GameBar != 0
    ${AndIf} $GameBar != 1
        Goto invalid
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/EXTRACT" $1
    ${IfNot} ${Errors}
        ; Earlier clients expect an MSIX here. A manual setup migrates their data.
        Goto invalid
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/VERIFYONLY" $1
    ${IfNot} ${Errors}
        StrCpy $Mode "verify"
        SetSilent silent
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/EXPORTGAMEBAR" $1
    ${IfNot} ${Errors}
        StrCpy $Mode "export-gamebar"
        SetSilent silent
    ${EndIf}
    IfSilent 0 +2
    StrCpy $Quiet "silent"
    ${IfNot} ${IsNativeAMD64}
    ${OrIfNot} ${AtLeastWin11}
        MessageBox MB_OK|MB_ICONSTOP "This version requires x64 Windows 11." /SD IDOK
        Goto invalid
    ${EndIf}
    ${IfNot} ${Silent}
        ; The directory page can turn a shared install into a personal one.
        !insertmacro PersonalSetup
        Call InitComponents
    ${ElseIf} $PreviousScope == "user"
    ${AndIf} $Mode != "verify"
    ${AndIf} $Mode != "export-gamebar"
        !insertmacro PersonalSetup
    ${EndIf}
    Return
invalid:
    SetErrorLevel 87
    Quit
FunctionEnd

Function DirectoryLeave
    ${If} $PreviousLocation == ""
    ${OrIf} $Mode != "install"
        Return
    ${EndIf}
    GetFullPathName $0 "$INSTDIR\."
    ${If} $0 != $PreviousLocation
        ${If} $PreviousScope == "shared"
            MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Move ${PRODUCT_NAME} to this folder for your account? Other Windows users will lose access to the shared installation. Saved crosshairs and settings will be kept." IDYES +2
            Abort
        ${EndIf}
        StrCpy $Mode "move-$PreviousScope"
    ${EndIf}
FunctionEnd

Section "${PRODUCT_NAME} (required)" SecApp
    SectionIn RO
    IfSilent +2
    Call ApplyComponentChoices
    ${If} $StartAtLogin == 0
        StrCpy $StartAtLogin "disable"
    ${EndIf}
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File /oname=desktop.msi "${DESKTOP_MSI}"
    ${If} $GameBar != 0
    ${OrIf} $Mode == "verify"
    ${OrIf} $Mode == "export-gamebar"
        File /oname=gamebar.exe "${GAMEBAR_SETUP}"
    ${EndIf}
    SetOutPath "$SYSDIR"
    StrCpy $1 $INSTDIR
    ${If} $Mode == "export-gamebar"
        StrCpy $1 "$EXEDIR\gamebar.exe"
    ${EndIf}
    ClearErrors
    Desktop::Run "$Quiet" "$Mode" "$PLUGINSDIR\desktop.msi" "${MSI_HASH}" "$1" "$DesktopShortcut" "$StartAtLogin" "${GAMEBAR_HASH}" "$GameBar" "$PreviousLocation"
    !insertmacro CheckResult
    SetErrorLevel $0
SectionEnd

; Setup applies all three choices when it installs the selected components.
Section "Xbox Game Bar widget" SecGameBar
SectionEnd
Section /o "Create a desktop shortcut" SecDesktop
SectionEnd
Section /o "Launch at sign-in" SecStartup
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "Install the crosshair editor and overlay."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecGameBar} "Show your crosshair in supported fullscreen games. Installing or updating the widget requires administrator approval."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Add a crosshair editor shortcut to your desktop."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecStartup} "Start the crosshair overlay when you sign in to Windows."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

!macro InitChoice Section Choice Original Probe
    ${If} ${Choice} == "keep"
        ClearErrors
        Desktop::Run "silent" "${Probe}"
        Pop $0
        IfErrors 0 +2
        StrCpy $0 2
        ${If} $0 == 0
            StrCpy $0 ${SF_SELECTED}
        ${ElseIf} $0 == 1
            StrCpy $0 0
        ${Else}
            ; An unreadable preference must survive setup.
            StrCpy $0 ${SF_RO}
            SectionGetText ${Section} $1
            SectionSetText ${Section} "$1 (unavailable)"
        ${EndIf}
    ${Else}
        StrCpy $0 ${Choice}
    ${EndIf}
    SectionSetFlags ${Section} $0
    IntOp ${Original} $0 & ${SF_SELECTED}
!macroend

Function InitComponents
    InitPluginsDir
    !insertmacro InitChoice ${SecGameBar} $GameBar $OriginalGameBar has-gamebar
    !insertmacro InitChoice ${SecDesktop} $DesktopShortcut $OriginalDesktop has-shortcut
    !insertmacro InitChoice ${SecStartup} $StartAtLogin $OriginalStartup startup-enabled
FunctionEnd

!macro ApplyChoice Section Choice Original
    SectionGetFlags ${Section} $0
    IntOp $0 $0 & ${SF_SELECTED}
    ${If} $0 != ${Original}
        StrCpy ${Choice} $0
    ${EndIf}
!macroend

Function ApplyComponentChoices
    !insertmacro ApplyChoice ${SecGameBar} $GameBar $OriginalGameBar
    !insertmacro ApplyChoice ${SecDesktop} $DesktopShortcut $OriginalDesktop
    !insertmacro ApplyChoice ${SecStartup} $StartAtLogin $OriginalStartup
FunctionEnd
!endif
