Var LunaDefaultExplorerCheckbox
Var LunaSetDefaultExplorer

!define MUI_PAGE_CUSTOMFUNCTION_SHOW LunaWelcomeShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE LunaWelcomeLeave

Function LunaWelcomeShow
  ${NSD_CreateCheckbox} 120u 154u 195u 22u "Đặt Luna làm trình duyệt file mặc định"
  Pop $LunaDefaultExplorerCheckbox
  SetCtlColors $LunaDefaultExplorerCheckbox "" 0xFFFFFF
  ${If} $LunaSetDefaultExplorer = 1
    ${NSD_Check} $LunaDefaultExplorerCheckbox
  ${EndIf}
FunctionEnd

Function LunaWelcomeLeave
  ${NSD_GetState} $LunaDefaultExplorerCheckbox $LunaSetDefaultExplorer
FunctionEnd

!macro NSIS_HOOK_POSTINSTALL
  ${If} $LunaSetDefaultExplorer = 1
  ${AndIf} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "--enable-default-explorer"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --cleanup-default-explorer'
    ${EndIf}
  ${EndIf}
!macroend