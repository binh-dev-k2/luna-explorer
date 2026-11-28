Var LunaDefaultExplorerCheckbox
Var LunaSetDefaultExplorer

!define MUI_PAGE_CUSTOMFUNCTION_SHOW LunaWelcomeShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE LunaWelcomeLeave

Function LunaWelcomeShow
  ${NSD_CreateCheckbox} 120u 154u 195u 22u "Đặt Luna làm trình duyệt file mặc định"
  Pop $LunaDefaultExplorerCheckbox
  SetCtlColors $LunaDefaultExplorerCheckbox "" 0xFFFFFF

  Push $0
  Push $1
  Push $2
  Push $3
  Push $4

  ; Shrink MUI welcome text label (immediate previous sibling, y=45u..175u) to 104u
  ; (y=45u..149u) using DPI-aware MapDialogRect and remove SS_NOTIFY so it cannot
  ; overlap or swallow clicks intended for the checkbox at y=154u.
  System::Call 'user32::GetParent(p $LunaDefaultExplorerCheckbox)p.r0'
  System::Call 'user32::GetWindow(p $LunaDefaultExplorerCheckbox, i 3)p.r1'
  ${If} $0 <> 0
  ${AndIf} $1 <> 0
    ${NSD_RemoveStyle} $1 ${SS_NOTIFY}
    System::Call '*(i 0, i 0, i 195, i 104)p.r2'
    System::Call 'user32::MapDialogRect(p r0, p r2)'
    System::Call '*$2(i, i, i.r3, i.r4)'
    System::Free $2
    ; SWP_NOMOVE (0x0002) | SWP_NOZORDER (0x0004) | SWP_NOACTIVATE (0x0010) = 0x0016
    System::Call 'user32::SetWindowPos(p r1, p 0, i 0, i 0, i r3, i r4, i 0x0016)'
  ${EndIf}

  ; Place checkbox at top of Z-order (HWND_TOP = 0, SWP_NOSIZE|SWP_NOMOVE|SWP_NOACTIVATE = 0x0013).
  System::Call 'user32::SetWindowPos(p $LunaDefaultExplorerCheckbox, p 0, i 0, i 0, i 0, i 0, i 0x0013)'

  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0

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