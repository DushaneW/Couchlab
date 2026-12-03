; Couchlab installer for Windows (NSIS 3).
;
; Per-user install into %LOCALAPPDATA%\Programs\Couchlab: no administrator
; prompt, like other per-user apps. adb is not included (Google's licence);
; Couchlab offers to download it from Google on first start.
;
; Build: makensis /DVERSION=0.3.0 /DSRC=<folder with the files> /DOUT=<setup.exe> installer\couchlab.nsi
; <SRC> must contain couchlab.exe, couchlab-app.exe, couchlab-tv.apk, LICENSE,
; THIRD_PARTY_NOTICES.md, README.md and the licenses folder.

Unicode true
SetCompressor /SOLID lzma

!ifndef VERSION
  !error "Pass /DVERSION=x.y.z"
!endif
!ifndef SRC
  !error "Pass /DSRC=folder"
!endif
!ifndef OUT
  !define OUT "couchlab-setup-${VERSION}.exe"
!endif

!define APP "Couchlab"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Couchlab"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Couchlab"
InstallDirRegKey HKCU "Software\Couchlab" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show
BrandingText "Couchlab ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Couchlab"
VIAddVersionKey "FileDescription" "Couchlab setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

!include "MUI2.nsh"
!include "LogicLib.nsh"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\couchlab-app.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Couchlab"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${SRC}\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; A running Couchlab keeps its executable locked. Renaming it is the
; cheapest reliable test; ask the user to quit it rather than killing it,
; which could interrupt a change being written to the TV.
!macro EnsureNotRunning DIR
  ${Do}
    ClearErrors
    ${IfNot} ${FileExists} "${DIR}\couchlab-app.exe"
      ${Break}
    ${EndIf}
    Rename "${DIR}\couchlab-app.exe" "${DIR}\couchlab-app.exe.check"
    ${IfNot} ${Errors}
      Rename "${DIR}\couchlab-app.exe.check" "${DIR}\couchlab-app.exe"
      ${Break}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Couchlab is running. Click 'Quit Couchlab' in its browser page, then Retry." /SD IDCANCEL IDRETRY +2
    Abort
  ${Loop}
!macroend

Section "Couchlab" SecMain
  SectionIn RO
  !insertmacro EnsureNotRunning "$INSTDIR"
  SetOutPath "$INSTDIR"
  File "${SRC}\couchlab.exe"
  File "${SRC}\couchlab-app.exe"
  File "${SRC}\couchlab-tv.apk"
  File "${SRC}\LICENSE"
  File "${SRC}\THIRD_PARTY_NOTICES.md"
  File "${SRC}\README.md"
  SetOutPath "$INSTDIR\licenses"
  File "${SRC}\licenses\*.txt"
  SetOutPath "$INSTDIR"

  CreateDirectory "$SMPROGRAMS\Couchlab"
  CreateShortcut "$SMPROGRAMS\Couchlab\Couchlab.lnk" "$INSTDIR\couchlab-app.exe" "" "$INSTDIR\couchlab-app.exe" 0 \
    SW_SHOWNORMAL "" "Measure and safely tune your Android TV"

  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Couchlab" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "Couchlab"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Couchlab contributors"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\couchlab-app.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  !insertmacro EnsureNotRunning "$INSTDIR"
  Delete "$INSTDIR\couchlab.exe"
  Delete "$INSTDIR\couchlab-app.exe"
  Delete "$INSTDIR\couchlab-tv.apk"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\licenses\*.txt"
  RMDir "$INSTDIR\licenses"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Couchlab\Couchlab.lnk"
  RMDir "$SMPROGRAMS\Couchlab"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\Couchlab"

  ; Keeping the data is the default (and what a silent uninstall does): the
  ; change journals are the only record of how to undo changes on the TV.
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 \
    "Also delete your Couchlab data?$\r$\n$\r$\nThis removes measurements, reports, the downloaded adb and the change journals in $LOCALAPPDATA\Couchlab. Without the journals, changes made on your TV can only be undone in the TV's own settings.$\r$\n$\r$\nChoose No to keep them (recommended)." \
    /SD IDNO IDNO keep
  RMDir /r "$LOCALAPPDATA\Couchlab"
  DetailPrint "Removed $LOCALAPPDATA\Couchlab"
  Goto done
  keep:
  DetailPrint "Kept your data in $LOCALAPPDATA\Couchlab"
  done:
SectionEnd
