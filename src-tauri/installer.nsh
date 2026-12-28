; The task that starts Vado with Windows, when the person turned it on. An update keeps it.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    nsExec::Exec 'schtasks /Delete /TN "Vado" /F'
  ${EndIf}
!macroend
