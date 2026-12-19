; La beta usaba el perfil del usuario. No ejecutar su desinstalador con privilegios.
Var BetaExe

!macro NSIS_HOOK_PREINSTALL
  SetShellVarContext current
  ReadRegStr $0 HKCU "${UNINSTKEY}" "DisplayVersion"
  ReadRegStr $1 HKCU "${UNINSTKEY}" "InstallLocation"
  ${If} $0 == "0.1.0-beta"
  ${AndIf} $1 == '"$LOCALAPPDATA\Revelado"'
    StrCpy $BetaExe "$LOCALAPPDATA\Revelado\revelado.exe"
  ${EndIf}
  SetShellVarContext all
  ${If} $BetaExe != ""
  ${AndIf} $BetaExe != "$INSTDIR\revelado.exe"
    !insertmacro CheckBetaClosed "$BetaExe"
  ${EndIf}
!macroend

; No interrumpir una transferencia del teléfono, tampoco en modo silencioso.
!macro CheckBetaClosed exe
  beta_check:
  !insertmacro RestartManager_StartSession $RestartManagerSession
  ${If} $RestartManagerSession != ""
    !insertmacro RestartManager_RegisterFile $RestartManagerSession "${exe}"
    ${If} $0 = 0
      System::Call 'RSTRTMGR::RmGetList(p $RestartManagerSession, *i .r1, *i .r2, p 0, *i .r3) i .r0'
    ${EndIf}
    Push $0
    !insertmacro RestartManager_EndSession $RestartManagerSession
    Pop $0
    ${If} $0 = ${ERROR_MORE_DATA}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Espera a que termine la transferencia y elige Salir en el icono de Revelado Beta junto al reloj. Después pulsa Reintentar." /SD IDCANCEL IDRETRY beta_check
      Abort
    ${EndIf}
  ${EndIf}
!macroend

!macro MigrateBeta runKey programs desktop
  ReadRegStr $0 HKCU "${runKey}" "Revelado"
  ${If} $0 == '"$BetaExe"'
  ${OrIf} $0 == "$BetaExe"
    WriteRegStr HKCU "${runKey}" "Revelado" '"$INSTDIR\revelado.exe"'
  ${EndIf}
  !insertmacro MigrateLink "${programs}\Revelado.lnk"
  !insertmacro MigrateLink "${desktop}\Revelado.lnk"
!macroend

!macro MigrateLink link
  !insertmacro IsShortcutTarget "${link}" "$BetaExe"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "${link}" "$INSTDIR\revelado.exe"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $BetaExe != ""
    SetShellVarContext current
    !insertmacro MigrateBeta "Software\Microsoft\Windows\CurrentVersion\Run" "$SMPROGRAMS" "$DESKTOP"
    SetShellVarContext all
  ${EndIf}
!macroend
