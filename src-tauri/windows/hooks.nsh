Var LunaDefaultExplorerCheckbox
Var LunaSetDefaultExplorer
Var LunaPolicyArg

!define LUNA_POLICY_KEY "Software\Policies\LunaExplorer"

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

!macro LUNA_WRITE_POLICY val
  ClearErrors
  WriteRegDWORD HKLM "${LUNA_POLICY_KEY}" "DefaultExplorer" ${val}
  ${IfNot} ${Errors}
    WriteRegDWORD HKLM "${LUNA_POLICY_KEY}" "InstalledByLuna" 1
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  StrCpy $LunaPolicyArg ""
  ${GetOptions} $CMDLINE "/DEFAULTEXPLORER=" $LunaPolicyArg
  ${If} $LunaPolicyArg == "1"
  ${OrIf} $LunaPolicyArg == "0"
    SetRegView 64
    ClearErrors
    ReadRegDWORD $R0 HKLM "${LUNA_POLICY_KEY}" "DefaultExplorer"
    ${If} ${Errors}
      ${If} $LunaPolicyArg == "1"
        !insertmacro LUNA_WRITE_POLICY 1
      ${Else}
        !insertmacro LUNA_WRITE_POLICY 0
      ${EndIf}
    ${Else}
      ClearErrors
      ReadRegDWORD $R1 HKLM "${LUNA_POLICY_KEY}" "InstalledByLuna"
      ${IfNot} ${Errors}
      ${AndIf} $R1 = 1
        ${If} $LunaPolicyArg == "1"
          !insertmacro LUNA_WRITE_POLICY 1
        ${Else}
          !insertmacro LUNA_WRITE_POLICY 0
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ${If} $LunaSetDefaultExplorer = 1
  ${OrIf} $LunaPolicyArg == "1"
    ${If} $UpdateMode <> 1
    ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "--enable-default-explorer"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --cleanup-default-explorer'
    ${EndIf}
    SetRegView 64
    ClearErrors
    ReadRegDWORD $R1 HKLM "${LUNA_POLICY_KEY}" "InstalledByLuna"
    ${IfNot} ${Errors}
    ${AndIf} $R1 = 1
      DeleteRegValue HKLM "${LUNA_POLICY_KEY}" "DefaultExplorer"
      DeleteRegValue HKLM "${LUNA_POLICY_KEY}" "InstalledByLuna"
      DeleteRegKey /ifempty HKLM "${LUNA_POLICY_KEY}"
    ${EndIf}
  ${EndIf}
!macroend