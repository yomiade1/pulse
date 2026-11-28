; Pulse hooks for the Tauri NSIS installer (per-user, no elevation).
;
; Install: a running 0.2.1 desktop (Pulse.Desktop.exe) holds the single-instance lock the new engine needs, so it is
; closed first. Everything else about the 0.2.1 install (its sign-in entry, Start menu shortcut and program folder
; under %LOCALAPPDATA%\Programs\PulseWindows) is migrated by the app itself on first start, which also covers the
; per-machine MSI; see crates/pulse-app/src/legacy.rs. The data root %LOCALAPPDATA%\PulseWindows is never touched
; by installing or upgrading.
;
; Uninstall: removes the sign-in entry (Run value "PulseWindows") when it starts this installation. With the
; uninstaller's "Delete the application data" choice (or /DELETEAPPDATA), also removes the data root.

!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM Pulse.Desktop.exe'
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PulseWindows"
    StrLen $2 '"$INSTDIR\'
    StrCpy $1 $0 $2
    ${If} $1 == '"$INSTDIR\'
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PulseWindows"
    ${EndIf}
  ${EndIf}
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RMDir /r "$LOCALAPPDATA\PulseWindows"
  ${EndIf}
!macroend
