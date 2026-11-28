Unicode true
!include "${CONFIG}"
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "nsDialogs.nsh"

Name "${PRODUCT_NAME}"
RequestExecutionLevel user
ManifestSupportedOS all
ManifestDPIAware true
CRCCheck force
SetCompressor /SOLID lzma
InstallDir "$PROGRAMFILES64\${PRODUCT_NAME}"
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
Var DesktopShortcut
Var StartAtLogin
Var OriginalStartup
Var DesktopControl
Var StartupControl
Var GameBar
Var GameBarControl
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
!define MUI_PAGE_CUSTOMFUNCTION_PRE DirectoryPre
!define MUI_DIRECTORYPAGE_TEXT_TOP "To install in a different folder, click Browse."
!insertmacro MUI_PAGE_DIRECTORY
Page custom OptionsPage OptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\crosshair-editor.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${PRODUCT_NAME}"
!insertmacro MUI_PAGE_FINISH
!endif
!insertmacro MUI_LANGUAGE "English"

!macro LoadHelper
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File /oname=desktop-user.exe "${USER_HELPER}"
    SetOutPath "$SYSDIR"
!macroend

!macro RunHelper Arguments
    ClearErrors
    ExecWait '"$PLUGINSDIR\desktop-user.exe" $Quiet ${Arguments}' $0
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
    StrCpy $RemoveData 0
    ReadRegStr $0 HKLM "${ARP_KEY}" "ProductCode"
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
    IfSilent 0 +2
    StrCpy $Quiet "--silent"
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
    ${NSD_CreateLabel} 0 4u 100% 26u "The application will be removed for everyone who uses this computer."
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
    !insertmacro LoadHelper
    !insertmacro RunHelper '--uninstall $RemoveData'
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
    ${If} $PreviousLocation != ""
        StrCpy $INSTDIR $PreviousLocation
    ${EndIf}
    StrCpy $Mode "install"
    StrCpy $DesktopShortcut "keep"
    StrCpy $StartAtLogin 0
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/DESKTOP=" $DesktopShortcut
    IfErrors 0 +2
    StrCpy $DesktopShortcut "keep"
    ClearErrors
    ${GetOptions} $0 "/STARTUP=" $StartAtLogin
    IfErrors 0 +2
    StrCpy $StartAtLogin 0
    ${If} $DesktopShortcut != 0
    ${AndIf} $DesktopShortcut != 1
    ${AndIf} $DesktopShortcut != "keep"
        Goto invalid
    ${EndIf}
    ${If} $StartAtLogin != 0
    ${AndIf} $StartAtLogin != 1
        Goto invalid
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/UPDATE" $1
    ${IfNot} ${Errors}
        StrCpy $Mode "update"
    ${EndIf}
    ClearErrors
    ${GetOptions} $0 "/GAMEBAR=" $GameBar
    ${If} ${Errors}
        StrCpy $GameBar 1
        ${If} $Mode == "update"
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
    StrCpy $Quiet "--silent"
    ${IfNot} ${IsNativeAMD64}
    ${OrIfNot} ${AtLeastWin11}
        MessageBox MB_OK|MB_ICONSTOP "This version requires x64 Windows 11." /SD IDOK
        Goto invalid
    ${EndIf}
    Return
invalid:
    SetErrorLevel 87
    Quit
FunctionEnd

Function DirectoryPre
    StrCmp $PreviousLocation "" +2
    Abort
FunctionEnd

Function OptionsPage
    !insertmacro MUI_HEADER_TEXT "Installation options" "Choose features and shortcuts for your Windows account."
    nsDialogs::Create 1018
    Pop $0
    ${NSD_CreateCheckbox} 0 10u 100% 13u "Create a desktop shortcut"
    Pop $DesktopControl
    ${If} $DesktopShortcut == "keep"
        IfFileExists "$DESKTOP\${PRODUCT_NAME}.lnk" 0 +2
        ${NSD_Check} $DesktopControl
    ${Else}
        ${NSD_SetState} $DesktopControl $DesktopShortcut
    ${EndIf}
    ${NSD_CreateCheckbox} 0 32u 100% 13u "Launch at Windows sign-in"
    Pop $StartupControl
    !insertmacro LoadHelper
    ExecWait '"$PLUGINSDIR\desktop-user.exe" --silent --startup-default' $0
    StrCpy $OriginalStartup $0
    ${If} $0 == 1
        ${NSD_Check} $StartupControl
    ${Else}
        ${NSD_SetState} $StartupControl $StartAtLogin
    ${EndIf}
    ${NSD_CreateCheckbox} 0 54u 100% 13u "Game Bar support"
    Pop $GameBarControl
    ClearErrors
    ExecWait '"$PLUGINSDIR\desktop-user.exe" --silent --has-gamebar' $0
    IfErrors 0 +2
    StrCpy $0 -1
    ${If} $0 == 0
        StrCpy $1 "Clear this option to remove the widget."
    ${ElseIf} $0 == 1
        StrCpy $1 "You can add the widget later by running Setup again."
    ${Else}
        StrCpy $1 "Run Setup again to add the widget, or clear this option to remove it."
    ${EndIf}
    ${If} $GameBar == "keep"
        ${If} $0 == 0
            ${NSD_Check} $GameBarControl
        ${ElseIf} $0 != 1
            EnableWindow $GameBarControl 0
            StrCpy $1 "Setup could not check whether the widget is installed. This update will keep your current choice."
        ${EndIf}
    ${Else}
        ${NSD_SetState} $GameBarControl $GameBar
    ${EndIf}
    ${NSD_OnClick} $GameBarControl GameBarChanged
    ${NSD_CreateLabel} 12u 70u 90% 34u "Show your crosshair in supported fullscreen games with Xbox Game Bar. $1"
    Pop $0
    nsDialogs::Show
FunctionEnd

Function GameBarChanged
    Pop $0
    ${NSD_GetState} $GameBarControl $GameBar
FunctionEnd

Function OptionsLeave
    ${NSD_GetState} $DesktopControl $DesktopShortcut
    ${NSD_GetState} $StartupControl $StartAtLogin
    ; A silent upgrade preserves preferences. An interactive choice is explicit.
    ${If} $StartAtLogin == $OriginalStartup
        StrCpy $StartAtLogin "keep"
    ${ElseIf} $StartAtLogin == 0
        StrCpy $StartAtLogin "disable"
    ${EndIf}
FunctionEnd

Section "Install"
    !insertmacro LoadHelper
    SetOutPath "$PLUGINSDIR"
    File /oname=desktop.msi "${DESKTOP_MSI}"
    File /oname=gamebar.exe "${GAMEBAR_SETUP}"
    SetOutPath "$SYSDIR"
    ; A trailing slash would escape the closing quote in CommandLineToArgvW.
    ${If} $INSTDIR != ""
        StrCpy $1 $INSTDIR 1 -1
        StrCmp $1 "\" 0 +2
        StrCpy $INSTDIR $INSTDIR -1
    ${EndIf}
    StrCpy $1 $INSTDIR
    ${If} $Mode == "export-gamebar"
        StrCpy $1 "$EXEDIR\gamebar.exe"
    ${EndIf}
    !insertmacro RunHelper '--$Mode "$PLUGINSDIR\desktop.msi" ${MSI_HASH} "$1" $DesktopShortcut $StartAtLogin ${GAMEBAR_HASH} $GameBar'
    SetErrorLevel $0
SectionEnd
!endif
