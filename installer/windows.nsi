Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor zlib
Name "${PRODUCT_NAME}"
!ifdef LITE
OutFile "${SOURCE}\Dusklink-Setup-x64-Lite.exe"
!else
OutFile "${SOURCE}\Dusklink-Setup-x64.exe"
!endif
InstallDir "$LOCALAPPDATA\Programs\Dusklink"
BrandingText "${PRODUCT_NAME}  ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "FileDescription" "${PRODUCT_NAME} Windows x64"
VIAddVersionKey "LegalCopyright" "Dusklink contributors"
VIAddVersionKey "FileVersion" "${VERSION}"
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Dusklink"
InstallDirRegKey HKCU "${UNKEY}" "InstallLocation"
!define MUI_ABORTWARNING
!define MUI_ICON "..\assets\dusklink.ico"
!define MUI_UNICON "..\assets\dusklink.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\dusklink.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${RunningX64}
    Abort
  ${EndIf}
FunctionEnd

Section
  SetShellVarContext current
  ; Refuse to overwrite another program or unrelated license files.
  IfFileExists "$INSTDIR\dusklink.exe" 0 check_files
  IfFileExists "$INSTDIR\Uninstall.exe" safe
  check_files:
  IfFileExists "$INSTDIR\dusklink.exe" collision
  IfFileExists "$INSTDIR\Uninstall.exe" collision
  IfFileExists "$INSTDIR\LICENSE" collision
  IfFileExists "$INSTDIR\LICENSE-LUCIDE" collision
  IfFileExists "$INSTDIR\LICENSE-AUDIO" collision safe
  collision:
  MessageBox MB_OK|MB_ICONSTOP "此目录已有同名文件，请为 Dusklink 选择单独的安装目录。" /SD IDOK
  SetErrorLevel 3
  Abort
  safe:
  SetOutPath "$INSTDIR"
  ; Never replace a running client. An update may have just requested exit.
  StrCpy $1 100
  wait_client:
  IfFileExists "$INSTDIR\dusklink.exe" 0 ready
  ClearErrors
  FileOpen $0 "$INSTDIR\dusklink.exe" a
  IfErrors busy
  FileClose $0
  Goto ready
  busy:
  Sleep 100
  IntOp $1 $1 - 1
  IntCmp $1 0 locked locked wait_client
  locked:
  MessageBox MB_OK|MB_ICONSTOP "请先退出所有 Dusklink 客户端，再运行安装包。" /SD IDOK
  SetErrorLevel 2
  Abort
  ready:
  SetOverwrite on
  File "${SOURCE}\LICENSE"
  File "${SOURCE}\LICENSE-LUCIDE"
  File "${SOURCE}\native-audio\LICENSE-AUDIO"
  SetOutPath "$INSTDIR"
  File "${SOURCE}\dusklink.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ; Silent /D= staging can opt out of shortcuts and registration.
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/ISOLATED" $1
  IfErrors +2
  Goto done
  ClearErrors
  CreateShortcut "$SMPROGRAMS\Dusklink.lnk" "$INSTDIR\dusklink.exe"
  CreateShortcut "$DESKTOP\Dusklink.lnk" "$INSTDIR\dusklink.exe"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\dusklink.exe"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  ${GetParameters} $0
  ${GetOptions} $0 "/UPDATE" $1
  IfErrors done
  Exec '"$INSTDIR\dusklink.exe"'
  done:
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\dusklink.exe"
  IfErrors 0 remove
  MessageBox MB_OK|MB_ICONSTOP "请先退出 Dusklink。" /SD IDOK
  SetErrorLevel 2
  Abort
  remove:
  ; An old or isolated installation must not remove a newer installation's shortcuts.
  ReadRegStr $0 HKCU "${UNKEY}" "InstallLocation"
  StrCmp "$INSTDIR" "$0" 0 files
  Delete "$SMPROGRAMS\Dusklink.lnk"
  Delete "$DESKTOP\Dusklink.lnk"
  DeleteRegKey HKCU "${UNKEY}"
  files:
  ; Legacy versions only installed these files in the default directory.
  StrCmp "$INSTDIR" "$LOCALAPPDATA\Programs\Dusklink" 0 licenses
  Delete "$INSTDIR\ffmpeg\bin\ffmpeg.exe"
  RMDir "$INSTDIR\ffmpeg\bin"
  Delete "$INSTDIR\ffmpeg\LICENSE"
  Delete "$INSTDIR\ffmpeg\configure-flags.txt"
  Delete "$INSTDIR\ffmpeg\README.txt"
  Delete "$INSTDIR\ffmpeg\SOURCES.md"
  Delete "$INSTDIR\ffmpeg\ffmpeg-9.1.tar.xz"
  Delete "$INSTDIR\ffmpeg\ffmpeg-9.1.tar.xz.asc"
  RMDir "$INSTDIR\ffmpeg"
  licenses:
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\LICENSE-LUCIDE"
  Delete "$INSTDIR\LICENSE-AUDIO"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
