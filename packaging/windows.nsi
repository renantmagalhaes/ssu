Unicode true
RequestExecutionLevel user
!include "LogicLib.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "WinMessages.nsh"
!include "MUI2.nsh"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SSU.ScreenshotUtility"
Name "SSU - Screenshot Utility"
OutFile "${RELEASE}\SSU-Setup-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\SSU"
!define MUI_ICON "ssu.ico"
!define MUI_UNICON "ssu.ico"
SetCompressor /SOLID lzma
ShowInstDetails nevershow
ShowUninstDetails nevershow
!define MUI_WELCOMEPAGE_TITLE "Install SSU for this account"
!define MUI_WELCOMEPAGE_TEXT "SSU starts now and at sign-in. Press Print Screen to select a region, then annotate, copy or save it.$\r$\n$\r$\nUse the notification area icon for other capture modes. Quit or uninstall SSU to release Print Screen. Your Windows keyboard settings stay unchanged."
!define MUI_WELCOMEPAGE_BUTTON "Install"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
    ${IfNot} ${RunningX64}
    ${OrIfNot} ${AtLeastWin10}
        MessageBox MB_ICONSTOP "SSU requires 64-bit Windows 10 or later."
        Abort
    ${EndIf}
FunctionEnd

; Request a graceful exit. Never kill an editor with unsaved annotations.
!macro StopListener
    FindWindow $0 "SSU.PrintScreen.Listener"
    ${If} $0 != 0
        SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=2000
        StrCpy $1 50
        ${Do}
            Sleep 100
            FindWindow $0 "SSU.PrintScreen.Listener"
            ${If} $0 == 0
                ${ExitDo}
            ${EndIf}
            IntOp $1 $1 - 1
        ${LoopUntil} $1 == 0
    ${EndIf}
!macroend

Section "SSU"
    SetShellVarContext current
    !insertmacro StopListener
    SetOutPath "$INSTDIR"
    SetOverwrite on
    File "${RELEASE}\ssu.exe"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateDirectory "$SMPROGRAMS\SSU"
    CreateShortcut "$SMPROGRAMS\SSU\Take a screenshot.lnk" "$INSTDIR\ssu.exe"
    CreateShortcut "$SMPROGRAMS\SSU\SSU - Enable Print Screen.lnk" "$INSTDIR\ssu.exe" "--listen"
    CreateShortcut "$SMSTARTUP\SSU - Screenshot Utility.lnk" "$INSTDIR\ssu.exe" "--listen"
    WriteRegStr HKCU "${APPKEY}" "DisplayName" "SSU - Screenshot Utility"
    WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\ssu.exe"
    WriteRegStr HKCU "${APPKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
    Exec '"$INSTDIR\ssu.exe" --listen'
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    !insertmacro StopListener
    retry:
    ClearErrors
    Delete "$INSTDIR\ssu.exe"
    IfErrors 0 removed
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Please close any open SSU editors and retry." /SD IDCANCEL IDRETRY retry
    Exec '"$INSTDIR\ssu.exe" --listen'
    Abort
    removed:
    Delete "$SMSTARTUP\SSU - Screenshot Utility.lnk"
    Delete "$SMPROGRAMS\SSU\Take a screenshot.lnk"
    Delete "$SMPROGRAMS\SSU\SSU - Enable Print Screen.lnk"
    RMDir "$SMPROGRAMS\SSU"
    DeleteRegKey HKCU "${APPKEY}"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd
