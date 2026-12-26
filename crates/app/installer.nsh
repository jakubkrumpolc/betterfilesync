; Uninstalling also takes the schedules out of the Windows Task Scheduler.
; An update runs the uninstaller too, and must leave them.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ; The uninstaller asks this again, but the user may still cancel here, and
    ; then the schedules must stay.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --remove-schedules'
  ${EndIf}
!macroend
