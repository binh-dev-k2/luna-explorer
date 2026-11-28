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

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} $PassiveMode <> 1
    ${IfNot} ${Silent}
      SetShellVarContext current
      ${If} ${FileExists} "$APPDATA\luna\*.*"
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Xóa cả cài đặt, theme và ngôn ngữ của bạn (%APPDATA%\luna)?" /SD IDNO IDYES luna_del_appdata IDNO luna_keep_appdata
        luna_del_appdata:
          RMDir /r "$APPDATA\luna"
        luna_keep_appdata:
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend