; Generate a content-specific filename and the tray PNG from the same multi-size ICO.
!tempfile ShellIconData
!system 'node "${__FILEDIR__}\..\..\scripts\windows-icons.mjs" "${__FILEDIR__}\icons\icon.ico" "${ShellIconData}"' = 0
!include "${ShellIconData}"
!delfile "${ShellIconData}"
!define TASKBAR_DIR "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
!define TRAY_SETTINGS "Control Panel\NotifyIconSettings"

; Keep the existing per-user installation and its executable on the first renamed update.
!define LEGACY_UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\My Simple AI"
Var LegacyInstall

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $R8 HKCU "Software\mysimple\My Simple AI" ""
  ReadRegStr $R9 HKCU "${LEGACY_UNINSTALL}" "InstallLocation"
  ReadRegStr $R7 HKCU "${UNINSTKEY}" "InstallLocation"
  ${If} $R7 == ""
  ${AndIf} $R8 != ""
  ${AndIf} $R9 == '"$R8"'
  ${AndIf} ${FileExists} "$R8\${MAINBINARYNAME}.exe"
    ${If} $INSTDIR == "$LOCALAPPDATA\${PRODUCTNAME}"
    ${OrIf} $INSTDIR == $R8
      StrCpy $LegacyInstall $R8
      StrCpy $INSTDIR $R8
      SetOutPath $INSTDIR
    ${EndIf}
  ${EndIf}
!macroend

; /UPDATE deliberately skips new shortcuts. Only migrate shortcuts to this executable.
!macro MigrateShortcut DIRECTORY
  !insertmacro IsShortcutTarget "${DIRECTORY}\My Simple AI.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 1
    ${IfNot} ${FileExists} "${DIRECTORY}\${PRODUCTNAME}.lnk"
      Rename "${DIRECTORY}\My Simple AI.lnk" "${DIRECTORY}\${PRODUCTNAME}.lnk"
    ${Else}
      !insertmacro IsShortcutTarget "${DIRECTORY}\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      Pop $0
      ${If} $0 = 1
        Delete "${DIRECTORY}\My Simple AI.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; Persist only the icon and label. Recreating a pin would lose its AppUserModelID
; and renaming a pinned .lnk would break Explorer's saved reference to it.
!macro RefreshShortcut FILE
  StrCpy $R4 "${FILE}"
  !insertmacro IsShortcutTarget "$R4" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 1
    !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
    ${If} $0 P<> 0
      ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}", .r1)'
      ${If} $1 P<> 0
        ${IPersistFile::Load} $1 '("$R4", ${STGM_READWRITE})i.r2'
        ${If} $2 = 0
          ${IShellLink::SetIconLocation} $0 '("$INSTDIR\${SHELL_ICON}", 0)i.r2'
          ${If} $2 = 0
            ${IShellLink::SetDescription} $0 '("${PRODUCTNAME}")'
            ${IPersistFile::Save} $1 '("$R4", 1)i.r2'
          ${EndIf}
        ${EndIf}
        ${IUnknown::Release} $1 ""
      ${EndIf}
      ${IUnknown::Release} $0 ""
    ${EndIf}
    ; SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSHNOWAIT
    System::Call 'shell32::SHChangeNotify(i 0x2000, i 0x2005, w R4, p 0)'
  ${EndIf}
!macroend

!macro RefreshHarnessIcons
  SetOutPath "$INSTDIR"
  File "/oname=${SHELL_ICON}" "${INSTALLERICON}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" '"$INSTDIR\${SHELL_ICON}",0'
  !insertmacro RefreshShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
  !insertmacro RefreshShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  !insertmacro RefreshShortcut "${TASKBAR_DIR}\My Simple AI.lnk"
  !insertmacro RefreshShortcut "${TASKBAR_DIR}\${PRODUCTNAME}.lnk"

  ; Windows 11 may retain a notification-area snapshot from pre-rename builds.
  ; Never create a tray entry, remove a key or change the user's visibility setting.
  StrCpy $R5 0
  ${Do}
    EnumRegKey $R6 HKCU "${TRAY_SETTINGS}" $R5
    ${IfThen} $R6 == "" ${|} ${ExitDo} ${|}
    IntOp $R5 $R5 + 1
    ReadRegStr $R7 HKCU "${TRAY_SETTINGS}\$R6" "ExecutablePath"
    ${If} $R7 == "$INSTDIR\${MAINBINARYNAME}.exe"
      WriteRegStr HKCU "${TRAY_SETTINGS}\$R6" "InitialTooltip" "${PRODUCTNAME}"
      WriteRegBin HKCU "${TRAY_SETTINGS}\$R6" "IconSnapshot" ${TRAY_ICON_HEX}
    ${EndIf}
  ${Loop}
  ; Older pins use icon 0 of the unchanged EXE path. Invalidate that system
  ; image index too, even if Explorer hasn't re-read the shortcut yet.
  ; SHFILEINFOW in the 32-bit NSIS process: HICON, iIcon, attributes, 340 WCHARs.
  System::Alloc 692
  Pop $0
  ${If} $0 P<> 0
    System::Call 'shell32::SHGetFileInfoW(w "$INSTDIR\${MAINBINARYNAME}.exe", i 0, p r0, i 692, i 0x4000) p.r1'
    ${If} $1 P<> 0
      System::Call '*$0(p, i .r2)'
      System::Call 'shell32::SHUpdateImageW(w "$INSTDIR\${MAINBINARYNAME}.exe", i 0, i 0, i r2)'
    ${EndIf}
    System::Free $0
  ${EndIf}
  ; Notify the shell without restarting Explorer or flushing other apps' caches.
  System::Call 'shell32::SHChangeNotify(i 0x2000, i 0x2005, w "$INSTDIR\${MAINBINARYNAME}.exe", p 0)'
  System::Call 'shell32::SHChangeNotify(i 0x1000, i 0x2005, w "${TASKBAR_DIR}", p 0)'
  ClearErrors
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\${SHELL_ICON}"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ReadRegStr $R9 HKCU "${UNINSTKEY}" "InstallLocation"
  ${If} $LegacyInstall == $INSTDIR
  ${AndIf} $R9 == '"$INSTDIR"'
    !insertmacro MigrateShortcut "$SMPROGRAMS"
    !insertmacro MigrateShortcut "$DESKTOP"
    ; Remove only the superseded Add/Remove Programs entry, never user storage.
    DeleteRegKey HKCU "${LEGACY_UNINSTALL}"
    DeleteRegValue HKCU "Software\mysimple\My Simple AI" ""
  ${EndIf}
  ${If} $R9 == '"$INSTDIR"'
    !insertmacro RefreshHarnessIcons
  ${EndIf}
!macroend
