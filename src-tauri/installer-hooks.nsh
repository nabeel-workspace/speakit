; SpeakIt installer hooks (Tauri NSIS).
; Create a desktop shortcut on install so the icon is always available.
; The uninstaller removes it again.
;
; Tauri's finish page also has an opt-in "desktop shortcut" checkbox. The hook
; below always creates the shortcut, so hide that checkbox instead of offering
; a choice that makes no difference.

!macro NSIS_HOOK_PREFINISHPAGE
  !undef MUI_FINISHPAGE_SHOWREADME
  !undef MUI_FINISHPAGE_SHOWREADME_TEXT
  !undef MUI_FINISHPAGE_SHOWREADME_FUNCTION
!macroend

!macro NSIS_HOOK_POSTINSTALL
  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$DESKTOP\${PRODUCTNAME}.lnk"
!macroend
