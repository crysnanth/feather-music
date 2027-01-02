; Instalador das duas edições para Windows x64. Gere com ./gerar-instalador.sh
Unicode true
Target amd64-unicode
!ifndef EDICAO | NOME | VERSAO | EXE | SAIDA
  !error "Use ./gerar-instalador.sh"
!endif
!include MUI2.nsh
!include FileFunc.nsh

!if "${EDICAO}" == "Feather"
  !define ID "FeatherMusic"
  !define FECHAR "Feche a janela"
!else
  !define ID "FeatherStandalone"
  !define FECHAR "Feche a janela"
!endif
!define CHAVE "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ID}"

Name "${NOME}"
OutFile "${SAIDA}"
SetCompressor /SOLID lzma
ManifestDPIAware true
; Instala só para o usuário atual e, por isso, não pede administrador.
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${NOME}"
BrandingText "${NOME} ${VERSAO}"

VIProductVersion "${VERSAO}.0"
VIAddVersionKey ProductName "${NOME}"
VIAddVersionKey FileDescription "Instalador do ${NOME}"
VIAddVersionKey FileVersion "${VERSAO}"
VIAddVersionKey ProductVersion "${VERSAO}"
VIAddVersionKey LegalCopyright ""

!define MUI_ICON "Feather\feather.ico"
!define MUI_UNICON "Feather\feather.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${NOME}.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir o ${NOME} agora"
; A segunda caixa da página final cria o atalho na área de trabalho.
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Criar atalho na área de trabalho"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION AtalhoDesktop
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"

; O Windows bloqueia a escrita em um executável aberto.
!macro EsperarFechar
  ${If} ${FileExists} "$INSTDIR\${NOME}.exe"
    ${Do}
      ClearErrors
      FileOpen $0 "$INSTDIR\${NOME}.exe" a
      ${IfNot} ${Errors}
        FileClose $0
        ${Break}
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "O ${NOME} está aberto. ${FECHAR} e tente novamente." /SD IDCANCEL IDRETRY +3
      SetErrorLevel 2
      Quit
    ${Loop}
  ${EndIf}
!macroend

Function .onInit
  ; O Feather abre o instalador com /S ao fechar. Espere até 30 segundos para ele terminar de sair.
  ${If} ${Silent}
  ${AndIf} ${FileExists} "$INSTDIR\${NOME}.exe"
    ${For} $1 1 60
      ClearErrors
      FileOpen $0 "$INSTDIR\${NOME}.exe" a
      ${IfNot} ${Errors}
        FileClose $0
        ${Break}
      ${EndIf}
      Sleep 500
    ${Next}
  ${EndIf}
  !insertmacro EsperarFechar
FunctionEnd

; O Feather usa /ABRIR quando a pessoa clica em "Reiniciar e atualizar".
Function Reabrir
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/ABRIR" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\${NOME}.exe"'
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  Call Reabrir
FunctionEnd

Function .onInstFailed
  Call Reabrir
FunctionEnd

Function un.onInit
  !insertmacro EsperarFechar
FunctionEnd

Function AtalhoDesktop
  CreateShortcut "$DESKTOP\${NOME}.lnk" "$INSTDIR\${NOME}.exe"
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  File "/oname=${NOME}.exe" "${EXE}"
!if "${EDICAO}" == "Feather"
  ; Até a 0.18, a janela era do WebView2. Os logins ficam no Gerenciador de Credenciais.
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$LOCALAPPDATA\Feather Music\EBWebView"
!endif
  File "/oname=Leia-me.txt" "${EDICAO}\Windows.txt"
  WriteUninstaller "$INSTDIR\Desinstalar.exe"
  CreateShortcut "$SMPROGRAMS\${NOME}.lnk" "$INSTDIR\${NOME}.exe"

  WriteRegStr HKCU "${CHAVE}" DisplayName "${NOME}"
  WriteRegStr HKCU "${CHAVE}" DisplayVersion "${VERSAO}"
  WriteRegStr HKCU "${CHAVE}" DisplayIcon "$INSTDIR\${NOME}.exe"
  WriteRegStr HKCU "${CHAVE}" Publisher "${NOME}"
  WriteRegStr HKCU "${CHAVE}" InstallLocation "$INSTDIR"
  WriteRegStr HKCU "${CHAVE}" UninstallString '"$INSTDIR\Desinstalar.exe"'
  WriteRegStr HKCU "${CHAVE}" QuietUninstallString '"$INSTDIR\Desinstalar.exe" /S'
  WriteRegDWORD HKCU "${CHAVE}" NoModify 1
  WriteRegDWORD HKCU "${CHAVE}" NoRepair 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${CHAVE}" EstimatedSize $0
SectionEnd

Section Uninstall
!if "${EDICAO}" == "Feather"
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Apagar também os logins do Spotify salvos neste computador?" /SD IDNO IDNO manter
    ExecWait '"$INSTDIR\${NOME}.exe" --logout'
  manter:
!endif
  Delete "$DESKTOP\${NOME}.lnk"
  Delete "$SMPROGRAMS\${NOME}.lnk"
  Delete "$INSTDIR\${NOME}.exe"
  Delete "$INSTDIR\Leia-me.txt"
!if "${EDICAO}" == "Feather"
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$LOCALAPPDATA\Feather Music\EBWebView"
  ; A chave e a conexão do Soloist, em "dados", só saem junto com os logins.
  RMDir /r "$LOCALAPPDATA\Feather Music\Soloist\programa"
  RMDir /r "$LOCALAPPDATA\Feather Music\Soloist\cache"
  RMDir "$LOCALAPPDATA\Feather Music\Soloist"
  RMDir "$LOCALAPPDATA\Feather Music"
!endif
  Delete "$INSTDIR\Desinstalar.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${CHAVE}"
SectionEnd
