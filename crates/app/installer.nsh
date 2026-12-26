; Uninstalling also takes the schedules out of the Windows Task Scheduler.
; An update runs the uninstaller too, and must leave them.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --remove-schedules'
  ${EndIf}
!macroend
