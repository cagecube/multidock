; Agents in a terminal run below multidock.exe, which can't be replaced meanwhile.
; The message asks before it ends them.
!macro NSIS_HOOK_PREINSTALL
  !insertmacro CheckIfAppIsRunning "$INSTDIR\multidock.exe" "An agent started by Multidock"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  !insertmacro CheckIfAppIsRunning "$INSTDIR\multidock.exe" "An agent started by Multidock"
  ; Accounts stay unless the user ticks the box that deletes the app's data.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    nsExec::ExecToLog '"$INSTDIR\multidock.exe" remove-data --yes'
    Pop $0
    ${If} $0 != 0
      DetailPrint "Some account data could not be deleted."
    ${EndIf}
  ${EndIf}
!macroend
