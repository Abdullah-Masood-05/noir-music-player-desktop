; Hooks included by tauri-bundler's installer.nsi. The bundler inserts each
; macro inside a section, after the variables used here are declared.

; A silent install over an existing copy is an update, even though the in-app
; updater runs the setup with /S alone, without /UPDATE.
; Update mode stops the setup from recreating shortcuts the user has renamed,
; moved or deleted. Interactive installs are unchanged, since the finish page
; asks about the desktop shortcut.
!macro NSIS_HOOK_PREINSTALL
  ${If} ${Silent}
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $UpdateMode 1
  ${EndIf}
!macroend
