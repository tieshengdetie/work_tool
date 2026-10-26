; WorkTool keeps encrypted database credentials and all local preferences when
; the user removes or upgrades the application. Data removal is never implicit.
!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $DeleteAppDataCheckboxState 0
!macroend
