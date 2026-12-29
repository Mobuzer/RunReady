Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !define VERSION "1.2.0"
!endif
!ifndef STAGE
  !define STAGE "..\..\..\target\dist-staging"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\..\..\dist\RuntimeEnvAssistant-${VERSION}-x64-setup.exe"
!endif
!ifndef ICONFILE
  !define ICONFILE "..\..\..\assets\icon.ico"
!endif

Name "运行环境集成助手"
Caption "运行环境集成助手 ${VERSION} 安装"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\RuntimeEnvAssistant"
InstallDirRegKey HKCU "Software\RuntimeEnvAssistant" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32

Icon "${ICONFILE}"
UninstallIcon "${ICONFILE}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "运行环境集成助手"
VIAddVersionKey /LANG=2052 "CompanyName" "RuntimeEnvAssistant"
VIAddVersionKey /LANG=2052 "FileDescription" "运行环境集成助手安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "RuntimeEnvAssistant"

!define MUI_ICON "${ICONFILE}"
!define MUI_UNICON "${ICONFILE}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\runtime-env-assistant.exe"
!define MUI_FINISHPAGE_RUN_TEXT "运行 运行环境集成助手"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "安装运行环境集成助手" SecMain
  SetOutPath "$INSTDIR"
  File "${STAGE}\runtime-env-assistant.exe"
  File "${STAGE}\README.md"
  SetOutPath "$INSTDIR\rules"
  File "${STAGE}\rules\components.json"
  SetOutPath "$INSTDIR\docs"
  File "${STAGE}\docs\用户使用说明.md"
  File "${STAGE}\docs\规则库schema说明.md"
  File "${STAGE}\docs\测试报告.md"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\运行环境集成助手"
  CreateShortCut "$SMPROGRAMS\运行环境集成助手\运行环境集成助手.lnk" "$INSTDIR\runtime-env-assistant.exe" "" "$INSTDIR\runtime-env-assistant.exe" 0 SW_SHOWNORMAL "" "Windows 运行环境只读检测与官方安装"
  CreateShortCut "$DESKTOP\运行环境集成助手.lnk" "$INSTDIR\runtime-env-assistant.exe" "" "$INSTDIR\runtime-env-assistant.exe" 0 SW_SHOWNORMAL "" "Windows 运行环境只读检测与官方安装"

  WriteRegStr HKCU "Software\RuntimeEnvAssistant" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "DisplayName" "运行环境集成助手"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "Publisher" "RuntimeEnvAssistant"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "DisplayIcon" "$INSTDIR\runtime-env-assistant.exe,0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "NoRepair" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant" "EstimatedSize" 22000
SectionEnd

Section "Uninstall"
  DetailPrint "正在关闭运行环境集成助手..."
  nsExec::ExecToLog 'taskkill /F /IM runtime-env-assistant.exe'
  Delete "$SMPROGRAMS\运行环境集成助手\运行环境集成助手.lnk"
  RMDir "$SMPROGRAMS\运行环境集成助手"
  Delete "$DESKTOP\运行环境集成助手.lnk"

  Delete "$INSTDIR\docs\用户使用说明.md"
  Delete "$INSTDIR\docs\规则库schema说明.md"
  Delete "$INSTDIR\docs\测试报告.md"
  RMDir "$INSTDIR\docs"
  Delete "$INSTDIR\rules\components.json"
  RMDir "$INSTDIR\rules"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\runtime-env-assistant.exe"
  Delete "$INSTDIR\uninstall.exe"
  ; 只删除空目录：保留 data\ 与 logs\ 中的用户数据；数据目录非空时 RMDir 会静默跳过
  RMDir "$INSTDIR"

  DeleteRegValue HKCU "Software\RuntimeEnvAssistant" "InstallDir"
  DeleteRegKey /ifempty HKCU "Software\RuntimeEnvAssistant"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\RuntimeEnvAssistant"

  IfSilent un_done
  MessageBox MB_OK "程序已卸载。$\r$\n用户数据（设置、日志、下载缓存、离线包）保留在：$\r$\n$LOCALAPPDATA\RuntimeEnvAssistant$\r$\n如不再需要可手动删除该文件夹。"
  un_done:
SectionEnd