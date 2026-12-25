; The setup .exe: SCORMCraft for one person, with no administrator rights (Dioxus.toml names this file).
; Dioxus's own script lets people pick the folder, then deletes that whole folder when it is removed.
; This one always uses the same folder of its own, and never touches courses (%APPDATA%\SCORMCraft).
;   /S        no questions
;   /UPDATE   run by the app's updater: starts SCORMCraft again afterwards
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!define DIR "$LOCALAPPDATA\Programs\SCORMCraft"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SCORMCraft-setup"
!define WEBVIEW "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "SCORMCraft"
OutFile "{{output_path}}"
Unicode true
InstallDir "${DIR}"
RequestExecutionLevel user

VIProductVersion "{{version}}.0"
VIAddVersionKey "ProductName" "SCORMCraft"
VIAddVersionKey "FileVersion" "{{version}}"
VIAddVersionKey "ProductVersion" "{{version}}"
VIAddVersionKey "FileDescription" "SCORMCraft setup"
VIAddVersionKey "CompanyName" "SCORMCraft"
VIAddVersionKey "LegalCopyright" ""

{{#if installer_icon}}
!define MUI_ICON "{{installer_icon}}"
!define MUI_UNICON "{{installer_icon}}"
{{/if}}
!define MUI_FINISHPAGE_RUN "$INSTDIR\SCORMCraft.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Waits up to 30 seconds for SCORMCraft to close, as Windows won't replace a running program.
!macro WaitUntilClosed
  StrCpy $1 0
  ${DoWhile} ${FileExists} "$INSTDIR\SCORMCraft.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\SCORMCraft.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 >= 60
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Close SCORMCraft, then try again." /SD IDCANCEL IDRETRY +3
      SetErrorLevel 1
      Quit
      StrCpy $1 0
    ${EndIf}
    Sleep 500
  ${Loop}
!macroend

; Whatever folder was asked for (/D=), or this program was copied to, it is this one.
Function .onInit
  StrCpy $INSTDIR "${DIR}"
FunctionEnd
Function un.onInit
  StrCpy $INSTDIR "${DIR}"
FunctionEnd

Section
  !insertmacro WaitUntilClosed
  SetOutPath "$INSTDIR"
  File "/oname=SCORMCraft.exe" "{{main_binary_path}}"
  {{#each staged_files}}
  SetOutPath "$INSTDIR{{#if this.target_dir}}\{{this.target_dir}}{{/if}}"
  File "{{this.source}}"
  {{/each}}
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\SCORMCraft.lnk" "$INSTDIR\SCORMCraft.exe"

  WriteRegStr HKCU "${KEY}" "DisplayName" "SCORMCraft"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\SCORMCraft.exe"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "{{version}}"
  WriteRegStr HKCU "${KEY}" "Publisher" "SCORMCraft"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" "$0"

  ; Windows 11, and 10 once updated, have WebView2 already.
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\${WEBVIEW}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\${WEBVIEW}" "pv"
  ${EndIf}
  ${If} $0 == ""
    MessageBox MB_YESNO|MB_ICONINFORMATION "SCORMCraft needs Microsoft Edge WebView2, which this computer doesn't have. Download it from Microsoft now?" /SD IDNO IDNO +2
    ExecShell "open" "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
  ${EndIf}

  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\SCORMCraft.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  !insertmacro WaitUntilClosed
  RMDir /r "$INSTDIR"
  Delete "$SMPROGRAMS\SCORMCraft.lnk"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
