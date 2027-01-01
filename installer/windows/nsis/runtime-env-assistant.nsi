Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !define VERSION "1.2.1"
!endif
!ifndef STAGE
  !define STAGE "..\..\..\target\dist-staging"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\..\..\dist\RunReady-${VERSION}-x64-setup.exe"
!endif
!ifndef ICONFILE
  !define ICONFILE "..\..\..\assets\icon.ico"
!endif

; 界面文案（2052 = 简体中文，1033 = English）
LangString APP_NAME 2052 "RunReady"
LangString APP_NAME 1033 "RunReady"
LangString APP_CAPTION 2052 "RunReady ${VERSION} 安装"
LangString APP_CAPTION 1033 "RunReady ${VERSION} Setup"
LangString FINISH_RUN 2052 "运行 RunReady"
LangString FINISH_RUN 1033 "Run RunReady"
LangString SHORTCUT_DESC 2052 "Windows 运行环境只读检测与官方安装"
LangString SHORTCUT_DESC 1033 "Read-only Windows runtime check and official install helper"
LangString SEC_INSTALL 2052 "安装 RunReady"
LangString SEC_INSTALL 1033 "Install RunReady"
LangString MSG_CLOSING 2052 "正在关闭 RunReady..."
LangString MSG_CLOSING 1033 "Closing RunReady..."
LangString UNINSTALL_DONE 2052 "RunReady 已卸载。$\r$\n用户数据（设置、日志、下载缓存、离线包）保留在：$\r$\n$LOCALAPPDATA\RuntimeEnvAssistant$\r$\n如不再需要可手动删除该文件夹。"
LangString UNINSTALL_DONE 1033 "RunReady has been uninstalled.$\r$\nUser data (settings, logs, download cache, offline packages) is kept in:$\r$\n$LOCALAPPDATA\RuntimeEnvAssistant$\r$\nDelete that folder manually if you no longer need it."
LangString UNINSTALL_PURGE 2052 "是否同时删除全部用户数据？$\r$\n$\r$\n包括设置、日志、下载缓存和离线包。$\r$\n选择「否」将保留这些数据，方便以后重新安装时继续使用。"
LangString UNINSTALL_PURGE 1033 "Also delete all user data?$\r$\n$\r$\nThis removes settings, logs, download cache and offline packages.$\r$\nChoose No to keep them for a future reinstall."
LangString UNINSTALL_PURGED 2052 "RunReady 已卸载，全部用户数据已清理。"
LangString UNINSTALL_PURGED 1033 "RunReady has been uninstalled and all user data has been removed."

Name "$(APP_NAME)"
Caption "$(APP_CAPTION)"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\RuntimeEnvAssistant"
InstallDirRegKey HKCU "Software\RuntimeEnvAssistant" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32

Icon "${ICONFILE}"
UninstallIcon "${ICONFILE}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "RunReady"
VIAddVersionKey /LANG=2052 "CompanyName" "RunReady"
VIAddVersionKey /LANG=2052 "FileDescription" "RunReady 安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "RunReady"
VIAddVersionKey /LANG=1033 "ProductName" "RunReady"
VIAddVersionKey /LANG=1033 "CompanyName" "RunReady"
VIAddVersionKey /LANG=1033 "FileDescription" "RunReady Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "RunReady"

LangString WELCOME_TEXT 2052 "此向导将安装 RunReady。$\r$\n$\r$\n安装程序会先让你选择界面语言（简体中文 / English），然后安装到当前用户目录，不需要管理员权限。$\r$\n$\r$\n点击「下一步」继续。"
LangString WELCOME_TEXT 1033 "This wizard will install RunReady.$\r$\n$\r$\nSetup first asks for your interface language (English / 简体中文), then installs for the current user without administrator rights.$\r$\n$\r$\nClick Next to continue."
!define MUI_ICON "${ICONFILE}"
!define MUI_UNICON "${ICONFILE}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\runtime-env-assistant.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(FINISH_RUN)"
!define MUI_WELCOMEPAGE_TITLE "$(APP_NAME)"
!define MUI_WELCOMEPAGE_TEXT "$(WELCOME_TEXT)"

; 安装器语言：记住上次选择作为默认值，但每次安装都允许重新选择
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "Software\RuntimeEnvAssistant"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallLanguage"
!define MUI_LANGDLL_ALWAYSSHOW
!define MUI_LANGDLL_WINDOWTITLE "Language / 语言"
!define MUI_LANGDLL_INFO "Please choose the installer and app language:$\r$\n请选择安装程序和界面语言："

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ; 默认简体中文；若已有 InstallLanguage 则 MUI 会用上次选择作为默认并仍弹出选择框
  StrCpy $LANGUAGE 2052
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Section "$(SEC_INSTALL)" SecMain
  SetOutPath "$INSTDIR"
  File "${STAGE}\runtime-env-assistant.exe"
  File "${STAGE}\README.md"
  File "${STAGE}\RELEASE_NOTES.md"
  File "${STAGE}\LICENSE"
  SetOutPath "$INSTDIR\rules"
  ; 升级/覆盖安装时保留用户已有规则库（含已逐条更新的规则）；首次安装才写入内置规则
  IfFileExists "$INSTDIR\rules\components.json" keep_rules 0
    File "${STAGE}\rules\components.json"
  keep_rules:
  SetOutPath "$INSTDIR\docs"
  File "${STAGE}\docs\用户使用说明.md"
  File "${STAGE}\docs\规则库schema说明.md"
  File "${STAGE}\docs\测试报告.md"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; 记录界面语言：language.txt 供便携路径直接读取，Language 供注册表回退，InstallLanguage 供安装器记忆
  ; 静默升级时保持用户原有语言选择，不覆盖 language.txt 和注册表
  IfSilent lang_done
  ${If} $LANGUAGE == 1033
    StrCpy $R1 "en"
  ${Else}
    StrCpy $R1 "zh"
  ${EndIf}
  ClearErrors
  FileOpen $0 "$INSTDIR\language.txt" w
  FileWrite $0 "$R1"
  FileClose $0
  WriteRegStr HKCU "Software\RuntimeEnvAssistant" "Language" "$R1"
  WriteRegStr HKCU "Software\RuntimeEnvAssistant" "InstallLanguage" "$LANGUAGE"
  lang_done:

  ; 清理旧快捷方式（升级时语言或名称可能不同，避免留下重复/旧名快捷方式）
  Delete "$SMPROGRAMS\运行环境集成助手\运行环境集成助手.lnk"
  Delete "$SMPROGRAMS\Runtime Environment Assistant\Runtime Environment Assistant.lnk"
  RMDir "$SMPROGRAMS\运行环境集成助手"
  RMDir "$SMPROGRAMS\Runtime Environment Assistant"
  Delete "$DESKTOP\运行环境集成助手.lnk"
  Delete "$DESKTOP\Runtime Environment Assistant.lnk"
  Delete "$SMPROGRAMS\RunReady\RunReady.lnk"
  RMDir "$SMPROGRAMS\RunReady"
  Delete "$DESKTOP\RunReady.lnk"

  CreateDirectory "$SMPROGRAMS\$(APP_NAME)"
  CreateShortCut "$SMPROGRAMS\$(APP_NAME)\$(APP_NAME).lnk" "$INSTDIR\runtime-env-assistant.exe" "" "$INSTDIR\runtime-env-assistant.exe" 0 SW_SHOWNORMAL "" "$(SHORTCUT_DESC)"
  CreateShortCut "$DESKTOP\$(APP_NAME).lnk" "$INSTDIR\runtime-env-assistant.exe" "" "$INSTDIR\runtime-env-assistant.exe" 0 SW_SHOWNORMAL "" "$(SHORTCUT_DESC)"

  WriteRegStr HKCU "Software\RuntimeEnvAssistant" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "DisplayName" "$(APP_NAME)"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "Publisher" "RunReady"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "DisplayIcon" "$INSTDIR\runtime-env-assistant.exe,0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "NoRepair" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "EstimatedSize" 22000
SectionEnd

Section "Uninstall"
  DetailPrint "$(MSG_CLOSING)"
  nsExec::ExecToLog 'taskkill /F /IM runtime-env-assistant.exe'
  Delete "$SMPROGRAMS\运行环境集成助手\运行环境集成助手.lnk"
  Delete "$SMPROGRAMS\Runtime Environment Assistant\Runtime Environment Assistant.lnk"
  RMDir "$SMPROGRAMS\运行环境集成助手"
  RMDir "$SMPROGRAMS\Runtime Environment Assistant"
  Delete "$DESKTOP\运行环境集成助手.lnk"
  Delete "$DESKTOP\Runtime Environment Assistant.lnk"
  Delete "$SMPROGRAMS\RunReady\RunReady.lnk"
  RMDir "$SMPROGRAMS\RunReady"
  Delete "$DESKTOP\RunReady.lnk"

  DeleteRegValue HKCU "Software\RuntimeEnvAssistant" "InstallDir"
  DeleteRegValue HKCU "Software\RuntimeEnvAssistant" "Language"
  DeleteRegValue HKCU "Software\RuntimeEnvAssistant" "InstallLanguage"
  DeleteRegKey /ifempty HKCU "Software\RuntimeEnvAssistant"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant"

  ; 静默卸载默认保留用户数据；交互式卸载询问是否一并清理，避免残留
  IfSilent un_keep_data
  MessageBox MB_YESNO|MB_ICONQUESTION "$(UNINSTALL_PURGE)" IDNO un_keep_data
  RMDir /r "$LOCALAPPDATA\RuntimeEnvAssistant"
  RMDir /r "$INSTDIR"
  IfSilent un_done
  MessageBox MB_OK "$(UNINSTALL_PURGED)"
  Goto un_done

  un_keep_data:
  Delete "$INSTDIR\docs\用户使用说明.md"
  Delete "$INSTDIR\docs\规则库schema说明.md"
  Delete "$INSTDIR\docs\测试报告.md"
  RMDir "$INSTDIR\docs"
  Delete "$INSTDIR\rules\components.json"
  RMDir "$INSTDIR\rules"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\RELEASE_NOTES.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\language.txt"
  Delete "$INSTDIR\runtime-env-assistant.exe"
  Delete "$INSTDIR\uninstall.exe"
  ; 只删除空目录：保留 data\ 与 logs\ 中的用户数据；数据目录非空时 RMDir 会静默跳过
  RMDir "$INSTDIR"

  IfSilent un_done
  MessageBox MB_OK "$(UNINSTALL_DONE)"
  un_done:
SectionEnd