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
!macroend
