; Bakin's own installer for the native app (PLAN-1.0 β B3/B2, QA C485–C495): no Tauri, no WebView2.
;
; Built by packaging/build-installer.ps1 (release.ps1 calls it; makensis from Tauri's NSIS copy or
; the PATH):
;   makensis /DVERSION=1.0.0 /DVERSION4=1.0.0.0 /DSRCEXE=<bakin.exe> /DROOT=<repo> /DOUTFILE=<setup.exe>
;            [/DCATALOGDIR=<engine-dist\bakin-catalog>]
;
; What it does, from what the user expects:
; * Per user (no admin), in %LOCALAPPDATA%\Programs\Bakin, or **where Bakin already is**: the
;   0.24 Tauri app's folder (HKCU\Software\BladeHoly\Bakin, e.g. C:\Bakin) is upgraded in place.
; * Start menu shortcut with Bakin's AppUserModelID (dev.bakin.desktop: Windows' notifications
;   show Bakin's name and a click on one opens it, see core/src/notify.rs), the «Aplicaciones»
;   entry (the same Uninstall\Bakin key as 0.24), `bakin://`, the browser extension's
;   native-messaging host, the AUMID's name and icon. Nothing of WebView2.
; * The user's data (%LOCALAPPDATA%\BakinData or where it was moved: settings, vault, hotkeys.json,
;   queue, library, downloads) is **never** touched by installing or updating. The old app's
;   leftovers go: bakin-desktop.exe, its Python engine, its WebView2 profile
;   (%LOCALAPPDATA%\dev.bakin.desktop); shortcuts, a taskbar pin, «Iniciar con Windows» and
;   `bakin://` that pointed at bakin-desktop.exe now point at bakin.exe.
; * A failed install leaves the old Bakin working: everything is first unpacked into
;   <install>\.install-new; only then Bakin is closed and the old files are moved aside
;   (<install>\.install-old) and the new ones moved in, with a way back if a move fails. An
;   install cut halfway (power, a crash) is finished or undone by the next run.
; * Uninstalling **asks** whether to delete Bakin's data too (default: no; a silent uninstall
;   keeps it unless /DELETEDATA). If yes, `bakin --forget-data` sends it to the Recycle Bin
;   (the vault is deleted) and never touches download or library folders inside it.
; * Only what points at this install is removed: another Bakin (a copy moved by hand, a newer
;   install elsewhere) keeps its keys.
;
; Switches (Tauri's, so the 0.24 updater can run it): /S silent, /P passive (progress only),
; /UPDATE (from an updater: no new shortcuts), /NS (no shortcuts), /R (start Bakin when done,
; with /ARGS "<args>"), /D=<folder> (last). Uninstaller: /S, /P, /UPDATE, /DELETEDATA.
;
; TESTS ONLY: /TESTROOT=<folder under %TEMP%> (packaging/install-test.ps1). Every registry key
; goes under HKCU\Software\BakinTest\<name of that folder>\…, the Start menu, desktop, taskbar
; pins and %LOCALAPPDATA% are folders inside it, the install folder must be inside it, data is
; BAKIN_HOME=<it>\home, Bakin is never started, the jump list is never cleared. The uninstaller of
; such an install stays in that mode by itself (install-test-root.txt).
;
; The shortcut/AUMID/Restart Manager macros follow Tauri's NSIS template (MIT/Apache-2.0,
; tauri-apps/tauri crates/tauri-bundler/src/bundle/windows/nsis/utils.nsh).

Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !error "makensis /DVERSION=… /DVERSION4=… /DSRCEXE=… /DROOT=… /DOUTFILE=… [/DCATALOGDIR=…] (packaging/build-installer.ps1)"
!endif
!ifndef SRCEXE
  !error "SRCEXE: the bakin.exe to install"
!endif
!ifndef ROOT
  !error "ROOT: the repository (LICENSE, licenses, extension, icons)"
!endif
!ifndef OUTFILE
  !error "OUTFILE: the setup to write"
!endif
!ifndef VERSION4
  !define VERSION4 "${VERSION}.0"
!endif

!define PRODUCT "Bakin"
!define MANUFACTURER "BladeHoly"
!define AUMID "dev.bakin.desktop"
!define EXE "bakin.exe"
!define OLDEXE "bakin-desktop.exe"
; under HKCU\Software (or a test run's HKCU\Software\BakinTest\<name>\Software): "$RegBase\${KEY}"
!define UNINSTKEY "Microsoft\Windows\CurrentVersion\Uninstall\Bakin"
!define MANUKEY "BladeHoly"
!define PRODUCTKEY "BladeHoly\Bakin"
!define CLASSKEY "Classes\bakin"
!define AUMIDKEY "Classes\AppUserModelId\dev.bakin.desktop"
!define RUNKEY "Microsoft\Windows\CurrentVersion\Run"
!define NMHOST "dev.bakin.cookies"
; the icon set built from the user's art (tools/geniconset); bakin.exe carries bakin.ico itself
!define ICONS "${ROOT}\assets\brand\icons"
!define PLACEHOLDER "placeholder\Bakin"

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include x64.nsh
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "Win\RestartManager.nsh"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "${PLACEHOLDER}"
BrandingText "Bakin ${VERSION}"
VIProductVersion "${VERSION4}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT}"
VIAddVersionKey "CompanyName" "${MANUFACTURER}"
VIAddVersionKey "LegalCopyright" "MIT"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

Var TestRoot      ; tests only (see above)
Var RegBase       ; "Software", or "Software\BakinTest\<name>\Software" in a test run
Var StartDir
Var DesktopDir
Var PinnedDir
Var LocalData
Var PrevDir       ; where the registry says Bakin is
Var Upgrading     ; 1: an install found at $INSTDIR
Var MovedFrom     ; the registry's folder when Bakin isn't there anymore
Var OldMain       ; the old install's main exe (bakin-desktop.exe for 0.24)
Var Passive
Var UpdateMode
Var NoShortcut
Var DeleteData
Var Problem

; ------------------------------------------------------------------ pages

!define MUI_ICON "${ICONS}\bakin.ico"
!define MUI_UNICON "${ICONS}\bakin.ico"
!define MUI_ABORTWARNING

!define MUI_PAGE_CUSTOMFUNCTION_PRE DirectoryPre
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirectoryLeave
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(openBakin)"
!define MUI_FINISHPAGE_RUN_FUNCTION RunBakin
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(desktopShortcut)"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION DesktopShortcut
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "English"

LangString openBakin ${LANG_SPANISH} "Abrir Bakin"
LangString openBakin ${LANG_ENGLISH} "Open Bakin"
LangString desktopShortcut ${LANG_SPANISH} "Crear un acceso directo en el escritorio"
LangString desktopShortcut ${LANG_ENGLISH} "Create a desktop shortcut"
LangString appRunning ${LANG_SPANISH} "Bakin está abierto. Para seguir hay que cerrarlo (si suena música, se corta).$\n$\n¿Cerrar Bakin y seguir?"
LangString appRunning ${LANG_ENGLISH} "Bakin is open. It has to close to go on (music that's playing stops).$\n$\nClose Bakin and go on?"
LangString cantClose ${LANG_SPANISH} "No se pudo cerrar Bakin. Ciérralo desde la bandeja (Salir de Bakin) y vuelve a probar. No se cambió nada."
LangString cantClose ${LANG_ENGLISH} "Bakin couldn't be closed. Quit it from the tray (Quit Bakin) and try again. Nothing was changed."
LangString stageFailed ${LANG_SPANISH} "No se pudieron copiar los archivos nuevos (¿falta espacio en el disco?). Tu Bakin de antes sigue igual."
LangString stageFailed ${LANG_ENGLISH} "The new files couldn't be copied (is the disk full?). Your Bakin is as it was."
LangString swapFailed ${LANG_SPANISH} "Un archivo de Bakin está en uso y no se pudo reemplazar. Se dejó todo como estaba; cierra lo que lo use y vuelve a probar."
LangString swapFailed ${LANG_ENGLISH} "A Bakin file is in use and couldn't be replaced. Everything was put back as it was; close whatever uses it and try again."
LangString moved ${LANG_SPANISH} "Bakin estaba instalado en «$MovedFrom», pero ya no está ahí. Si lo moviste a mano, elige esa carpeta en el paso siguiente; si no, se instala en la de siempre. Tus datos no se tocan."
LangString moved ${LANG_ENGLISH} "Bakin was installed in «$MovedFrom», but it isn't there anymore. If you moved it by hand, choose that folder in the next step; otherwise it installs in the usual one. Your data isn't touched."
LangString resumed ${LANG_SPANISH} "Se terminó de ordenar una instalación anterior que se había cortado."
LangString resumed ${LANG_ENGLISH} "A previous install that was cut short was tidied up."
LangString askData ${LANG_SPANISH} "¿Borrar también tus datos de Bakin?$\n$\nSon tus ajustes, la cola, los atajos, las listas y las cookies guardadas. Van a la Papelera de reciclaje (las cookies se borran del todo). Tu música, tus fotos y tus descargas no se tocan.$\n$\nSí: borrarlos.  No: dejarlos (si vuelves a instalar Bakin, sigue todo como estaba)."
LangString askData ${LANG_ENGLISH} "Also delete your Bakin data?$\n$\nThat's your settings, queue, shortcuts, playlists and saved cookies. They go to the Recycle Bin (cookies are deleted for good). Your music, photos and downloads are never touched.$\n$\nYes: delete them.  No: keep them (install Bakin again and everything is as it was)."
LangString dataLeft ${LANG_SPANISH} "Algunos datos de Bakin quedaron en su carpeta (por ejemplo, una carpeta de descargas que estaba adentro). Puedes revisarla: $LocalData\BakinData"
LangString dataLeft ${LANG_ENGLISH} "Some Bakin data stayed in its folder (for example, a download folder that was inside it). You can look at it: $LocalData\BakinData"
LangString dataNoExe ${LANG_SPANISH} "No se pudieron borrar tus datos porque falta bakin.exe. Siguen en $LocalData\BakinData; puedes borrarlos a mano."
LangString dataNoExe ${LANG_ENGLISH} "Your data couldn't be deleted because bakin.exe is missing. It's still in $LocalData\BakinData; you can delete it by hand."
LangString badTestRoot ${LANG_SPANISH} "/TESTROOT tiene que ser una carpeta dentro de %TEMP%, y la instalación tiene que ir adentro."
LangString badTestRoot ${LANG_ENGLISH} "/TESTROOT must be a folder inside %TEMP%, and the install must go inside it."

; ------------------------------------------------------------------ helpers (installer and uninstaller)

; ${StrHas} $out "haystack" "needle": 1 when needle is in haystack (case-insensitive), else 0
!macro _StrHas result hay needle
  Push `${hay}`
  Push `${needle}`
  !ifdef __UNINSTALL__
    Call un.StrHasFn
  !else
    Call StrHasFn
  !endif
  Pop ${result}
!macroend
!define StrHas "!insertmacro _StrHas"

!macro ContainsFn UN
Function ${UN}StrHasFn
  Exch $R1
  Exch
  Exch $R0
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  StrLen $R2 $R1
  StrCpy $R3 0
  StrCpy $R5 0
  ${If} $R2 > 0
    ${Do}
      StrCpy $R4 $R0 $R2 $R3
      ${If} $R4 == ""
        ${Break}
      ${EndIf}
      ${If} $R4 == $R1
        StrCpy $R5 1
        ${Break}
      ${EndIf}
      IntOp $R3 $R3 + 1
    ${Loop}
  ${EndIf}
  StrCpy $R0 $R5
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Exch
  Pop $R1
  Exch $R0
FunctionEnd
!macroend
!insertmacro ContainsFn ""
!insertmacro ContainsFn "un."

; Where things go: the real places, or folders and a registry branch of a test run.
!macro SetupRootsFn UN
Function ${UN}SetupRoots
  ${If} $TestRoot != ""
    GetFullPathName $TestRoot $TestRoot
    GetFullPathName $0 $TEMP
    StrLen $1 $0
    StrCpy $2 $TestRoot $1
    StrCpy $3 $TestRoot 1 $1
    ${If} $2 != $0
    ${OrIf} $3 != "\"
      MessageBox MB_ICONSTOP "$(badTestRoot)" /SD IDOK
      SetErrorLevel 5
      Quit
    ${EndIf}
    ${GetFileName} $TestRoot $0
    StrCpy $RegBase "Software\BakinTest\$0\Software"
    StrCpy $StartDir "$TestRoot\StartMenu"
    StrCpy $DesktopDir "$TestRoot\Desktop"
    StrCpy $PinnedDir "$TestRoot\Pinned"
    StrCpy $LocalData "$TestRoot\LocalAppData"
    System::Call 'Kernel32::SetEnvironmentVariable(t "BAKIN_HOME", t "$TestRoot\home")'
  ${Else}
    StrCpy $RegBase "Software"
    StrCpy $StartDir $SMPROGRAMS
    StrCpy $DesktopDir $DESKTOP
    StrCpy $PinnedDir "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
    StrCpy $LocalData $LOCALAPPDATA
  ${EndIf}
FunctionEnd
!macroend
!insertmacro SetupRootsFn ""
!insertmacro SetupRootsFn "un."

; The install folder of a test run must be inside its root.
!macro CheckTestDirFn UN
Function ${UN}CheckTestDir
  ${If} $TestRoot != ""
    StrLen $1 "$TestRoot\"
    StrCpy $2 $INSTDIR $1
    ${If} $2 != "$TestRoot\"
      MessageBox MB_ICONSTOP "$(badTestRoot)" /SD IDOK
      SetErrorLevel 5
      Quit
    ${EndIf}
  ${EndIf}
FunctionEnd
!macroend
!insertmacro CheckTestDirFn ""
!insertmacro CheckTestDirFn "un."

; Closes Bakin (main exe, the old one, the engine) when it runs from $INSTDIR: asks first with a
; window, closes by itself when silent or passive. $Problem = "" when nothing runs anymore.
!macro CloseBakinFn UN
Function ${UN}CloseBakin
  StrCpy $Problem ""
  !insertmacro RestartManager_StartSession $R0
  ${If} $R0 == ""
    Return
  ${EndIf}
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\${EXE}"
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\${OLDEXE}"
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\engine\bakin-engine.exe"
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\engine\bakin-catalog\bakin-catalog.exe"
  System::Call 'RSTRTMGR::RmGetList(p R0, *i .r1, *i .r2, p 0, *i .r3) i .r0'
  ${If} $0 = 234 ; ERROR_MORE_DATA: something of Bakin runs
    ${IfNot} ${Silent}
    ${AndIf} $Passive != 1
      MessageBox MB_OKCANCEL|MB_ICONINFORMATION "$(appRunning)" IDOK close_it
      StrCpy $Problem "$(cantClose)"
      Goto done
    ${EndIf}
    close_it:
    System::Call 'RSTRTMGR::RmShutdown(p R0, i ${RmForceShutdown}, p 0) i .r0'
    ${If} $0 <> 0
      StrCpy $Problem "$(cantClose)"
    ${EndIf}
  ${EndIf}
  done:
  !insertmacro RestartManager_EndSession $R0
FunctionEnd
!macroend
!insertmacro CloseBakinFn ""
!insertmacro CloseBakinFn "un."

!define /ifndef MAX_PATH 260
!define /ifndef SLGP_RAWPATH 0x4

; Pushes 1 when the shortcut's target is `target`, else 0 (changes $0–$3).
!macro IsShortcutTarget shortcut target
  StrCpy $3 0
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}", .r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READ})'
      System::Alloc ${MAX_PATH}
      Pop $2
      ${IShellLink::GetPath} $0 '(.r2, ${MAX_PATH}, 0, ${SLGP_RAWPATH})'
      ${If} $2 == "${target}"
        StrCpy $3 1
      ${EndIf}
      System::Free $2
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
  Push $3
!macroend

!macro SetShortcutTarget shortcut target
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READWRITE})'
      ${IShellLink::SetPath} $0 '(w "${target}")'
      ${IPersistFile::Save} $1 '("${shortcut}",1)'
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; The shortcut carries Bakin's AppUserModelID: what makes Windows' notifications Bakin's.
!macro SetLnkAppUserModelId shortcut
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READWRITE})'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'Oleaut32::SysAllocString(w "${AUMID}") i.r3'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r4'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_BSTR},,&i4 $3)p.r5'
        ${IPropertyStore::SetValue} $2 '($4,$5)'
        System::Call 'Oleaut32::SysFreeString($3)'
        System::Free $4
        System::Free $5
        ${IPropertyStore::Commit} $2 ""
        ${IUnknown::Release} $2 ""
        ${IPersistFile::Save} $1 '("${shortcut}",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

!macro UnpinShortcut shortcut
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_StartMenuPin} ${IID_IStartMenuPinnedList} r0 ""
  ${If} $0 P<> 0
    System::Call 'SHELL32::SHCreateItemFromParsingName(ws, p0, g "${IID_IShellItem}", *p0r1)' "${shortcut}"
    ${If} $1 P<> 0
      ${IStartMenuPinnedList::RemoveFromList} $0 '(r1)'
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; ------------------------------------------------------------------ install

Function .onInit
  SetShellVarContext current
  ${If} ${RunningX64}
    SetRegView 64
  ${EndIf}
  StrCpy $Passive 0
  StrCpy $UpdateMode 0
  StrCpy $NoShortcut 0
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/P" $0
  ${IfNot} ${Errors}
    StrCpy $Passive 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/NS" $0
  ${IfNot} ${Errors}
    StrCpy $NoShortcut 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/TESTROOT=" $TestRoot
  ${If} ${Errors}
    StrCpy $TestRoot ""
  ${Else}
    ; a test never shows a window (no focus taken), also when it runs the updater's /P
    SetSilent silent
  ${EndIf}
  Call SetupRoots

  ; where: /D wins; else where Bakin already is; else the usual folder
  StrCpy $Upgrading 0
  StrCpy $MovedFrom ""
  ReadRegStr $PrevDir HKCU "$RegBase\${PRODUCTKEY}" ""
  ${If} $INSTDIR == "${PLACEHOLDER}"
    StrCpy $INSTDIR "$LocalData\Programs\${PRODUCT}"
    ${If} $PrevDir != ""
      ${If} ${FileExists} "$PrevDir\uninstall.exe"
      ${OrIf} ${FileExists} "$PrevDir\${EXE}"
      ${OrIf} ${FileExists} "$PrevDir\${OLDEXE}"
        StrCpy $INSTDIR $PrevDir
      ${Else}
        ; moved or deleted by hand: say so, never guess where it went
        StrCpy $MovedFrom $PrevDir
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\${EXE}"
  ${OrIf} ${FileExists} "$INSTDIR\${OLDEXE}"
    StrCpy $Upgrading 1
  ${EndIf}
  Call CheckTestDir
FunctionEnd

Function SkipIfPassive
  ${If} $Passive = 1
    Abort
  ${EndIf}
FunctionEnd

Function un.SkipIfPassive
  ${If} $Passive = 1
    Abort
  ${EndIf}
FunctionEnd

Function DirectoryPre
  ${If} $Passive = 1
  ${OrIf} $Upgrading = 1
    Abort ; an upgrade stays where Bakin is
  ${EndIf}
  ${If} $MovedFrom != ""
    MessageBox MB_OK|MB_ICONINFORMATION "$(moved)"
  ${EndIf}
FunctionEnd

; the folder the user picked: a Bakin already there is an upgrade (its files move aside); anything
; else there is theirs and is never moved or deleted (B5, QA C594)
Function DirectoryLeave
  StrCpy $Upgrading 0
  ${If} ${FileExists} "$INSTDIR\${EXE}"
  ${OrIf} ${FileExists} "$INSTDIR\${OLDEXE}"
    StrCpy $Upgrading 1
  ${EndIf}
FunctionEnd

Function RunBakin
  ${If} $TestRoot == ""
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

Function DesktopShortcut
  CreateDirectory "$DesktopDir"
  CreateShortcut "$DesktopDir\${PRODUCT}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
  !insertmacro SetLnkAppUserModelId "$DesktopDir\${PRODUCT}.lnk"
FunctionEnd

; What a 0.24 or 1.x install has at its root (what moves aside during the swap).
!macro ForEachItem MACRO
  !insertmacro ${MACRO} "${EXE}"
  !insertmacro ${MACRO} "${OLDEXE}"
  !insertmacro ${MACRO} "bakin.png"
  !insertmacro ${MACRO} "engine"
  !insertmacro ${MACRO} "extension"
  !insertmacro ${MACRO} "licenses"
  !insertmacro ${MACRO} "native-host"
  !insertmacro ${MACRO} "LICENSE.txt"
  !insertmacro ${MACRO} "THIRD-PARTY-NOTICES.md"
  !insertmacro ${MACRO} "uninstall.exe"
!macroend

; Only over a Bakin that is there (B5, QA C594): a fresh install into a folder the user picked never
; moves (and then deletes with .install-old) a «engine» or «LICENSE.txt» of theirs; if one is in
; the way, MoveIn fails and the install stops with everything as it was.
!macro MoveAside item
  ${If} $Problem == ""
  ${AndIf} $Upgrading = 1
  ${AndIf} ${FileExists} "$INSTDIR\${item}"
    ClearErrors
    Rename "$INSTDIR\${item}" "$INSTDIR\.install-old\${item}"
    ${If} ${Errors}
      StrCpy $Problem "$(swapFailed)"
      DetailPrint "in use: $INSTDIR\${item}"
    ${EndIf}
  ${EndIf}
!macroend

!macro MoveIn item
  ${If} $Problem == ""
  ${AndIf} ${FileExists} "$INSTDIR\.install-new\${item}"
    ClearErrors
    Rename "$INSTDIR\.install-new\${item}" "$INSTDIR\${item}"
    ${If} ${Errors}
      StrCpy $Problem "$(swapFailed)"
      DetailPrint "can't place: $INSTDIR\${item}"
    ${EndIf}
  ${EndIf}
!macroend

; the way back: what was moved in goes back to staging, what was moved aside comes back
!macro MoveBack item
  ${If} ${FileExists} "$INSTDIR\.install-old\${item}"
    ${If} ${FileExists} "$INSTDIR\${item}"
      Rename "$INSTDIR\${item}" "$INSTDIR\.install-new\${item}.placed"
    ${EndIf}
    Rename "$INSTDIR\.install-old\${item}" "$INSTDIR\${item}"
  ${EndIf}
!macroend

; after a cut install: only what's missing comes back
!macro Restore item
  ${If} ${FileExists} "$INSTDIR\.install-old\${item}"
  ${AndIfNot} ${FileExists} "$INSTDIR\${item}"
    Rename "$INSTDIR\.install-old\${item}" "$INSTDIR\${item}"
  ${EndIf}
!macroend

; The exe a Run value starts: «"C:\x\bakin.exe" --background» or «C:\x\bakin.exe --background».
Function RunExe
  Exch $R0
  Push $R1
  Push $R2
  Push $R3
  StrCpy $R1 $R0 1
  ${If} $R1 == '"'
    StrCpy $R0 $R0 "" 1
    StrCpy $R3 '"'
  ${Else}
    StrCpy $R3 " "
  ${EndIf}
  StrCpy $R2 0
  ${Do}
    StrCpy $R1 $R0 1 $R2
    ${If} $R1 == ""
    ${OrIf} $R1 == $R3
      ${Break}
    ${EndIf}
    IntOp $R2 $R2 + 1
  ${Loop}
  StrCpy $R0 $R0 $R2
  Pop $R3
  Pop $R2
  Pop $R1
  Exch $R0
FunctionEnd

Function Abandon
  RMDir /r "$INSTDIR\.install-new"
  ${If} ${Silent}
    SetErrorLevel 2
  ${Else}
    MessageBox MB_ICONEXCLAMATION "$Problem"
  ${EndIf}
  DetailPrint "$Problem"
  ; an updater's run: the Bakin that was there opens again (it's as it was)
  Call RelaunchIfAsked
  Abort "$Problem"
FunctionEnd

; One native-messaging manifest. ASCII only (the browsers read UTF-8 and FileWrite writes the ANSI
; code page): the exe's path is relative to the manifest, which Chrome, Edge, Brave and Firefox
; accept on Windows, so a user name with accents in the install path needs no escaping.
!macro Manifest file allowed
  FileOpen $0 "${file}" w
  FileWrite $0 '{$\r$\n  "name": "${NMHOST}",$\r$\n  "description": "Bakin: YouTube cookies from its browser extension",$\r$\n  "path": "..\\${EXE}",$\r$\n  "type": "stdio",$\r$\n  ${allowed}$\r$\n}$\r$\n'
  FileClose $0
!macroend

; a shortcut to the old app here, or to a Bakin that isn't where the registry said anymore
!macro RetargetOld lnk
  ${If} ${FileExists} "${lnk}"
    !insertmacro IsShortcutTarget "${lnk}" "$INSTDIR\${OLDEXE}"
    Pop $R2
    ${If} $MovedFrom != ""
      !insertmacro IsShortcutTarget "${lnk}" "$MovedFrom\${EXE}"
      Pop $0
      IntOp $R2 $R2 | $0
      !insertmacro IsShortcutTarget "${lnk}" "$MovedFrom\${OLDEXE}"
      Pop $0
      IntOp $R2 $R2 | $0
    ${EndIf}
    StrCpy $0 $R2
    ${If} $0 = 1
      !insertmacro SetShortcutTarget "${lnk}" "$INSTDIR\${EXE}"
      !insertmacro SetLnkAppUserModelId "${lnk}"
      DetailPrint "shortcut now opens bakin.exe: ${lnk}"
    ${EndIf}
  ${EndIf}
!macroend

Section Install
  StrCpy $Problem ""
  ReadRegStr $OldMain HKCU "$RegBase\${UNINSTKEY}" "MainBinaryName"

  ; 1. an install that was cut halfway: finish it (new exe in place) or put the old one back
  ${If} ${FileExists} "$INSTDIR\.install-old\*.*"
    ${IfNot} ${FileExists} "$INSTDIR\${EXE}"
      !insertmacro ForEachItem Restore
    ${EndIf}
    RMDir /r "$INSTDIR\.install-old"
    DetailPrint "$(resumed)"
  ${EndIf}
  ; a Bakin put back above is one to replace (MoveAside moves only over a Bakin: B5, C594)
  ${If} ${FileExists} "$INSTDIR\${EXE}"
  ${OrIf} ${FileExists} "$INSTDIR\${OLDEXE}"
    StrCpy $Upgrading 1
  ${EndIf}
  RMDir /r "$INSTDIR\.install-new"
  ${If} ${FileExists} "$INSTDIR\.install-new"
    StrCpy $Problem "$(stageFailed)"
    Call Abandon
  ${EndIf}

  ; 2. everything new, unpacked beside the old install (nothing of it changes yet)
  ClearErrors
  CreateDirectory "$INSTDIR\.install-new"
  SetOutPath "$INSTDIR\.install-new"
  File "/oname=${EXE}" "${SRCEXE}"
  File "/oname=bakin.png" "${ICONS}\128x128.png"
  File "/oname=LICENSE.txt" "${ROOT}\LICENSE"
  File "/oname=THIRD-PARTY-NOTICES.md" "${ROOT}\THIRD-PARTY-NOTICES.md"
  SetOutPath "$INSTDIR\.install-new\licenses"
  File /r "${ROOT}\licenses\*.*"
  SetOutPath "$INSTDIR\.install-new\extension"
  File /r "${ROOT}\extension\*.*"
  !ifdef CATALOGDIR
    ; the catalogue engine (bakin-catalog.exe), where bakin.exe looks for it (app/src/engine.rs)
    SetOutPath "$INSTDIR\.install-new\engine\bakin-catalog"
    File /r "${CATALOGDIR}\*.*"
  !endif
  WriteUninstaller "$INSTDIR\.install-new\uninstall.exe"
  SetOutPath "$INSTDIR"
  ${If} ${Errors}
  ${OrIfNot} ${FileExists} "$INSTDIR\.install-new\${EXE}"
  ${OrIfNot} ${FileExists} "$INSTDIR\.install-new\uninstall.exe"
    StrCpy $Problem "$(stageFailed)"
    Call Abandon
  ${EndIf}

  ; 3. Bakin closes (asked first with a window)
  Call CloseBakin
  ${If} $Problem != ""
    Call Abandon
  ${EndIf}

  ; 4. the swap, with its way back
  CreateDirectory "$INSTDIR\.install-old"
  !insertmacro ForEachItem MoveAside
  !insertmacro ForEachItem MoveIn
  ${If} $Problem != ""
    !insertmacro ForEachItem MoveBack
    RMDir /r "$INSTDIR\.install-old"
    Call Abandon
  ${EndIf}
  RMDir /r "$INSTDIR\.install-old"
  RMDir /r "$INSTDIR\.install-new"
  ${If} $TestRoot != ""
    FileOpen $0 "$INSTDIR\install-test-root.txt" w
    FileWrite $0 "$TestRoot"
    FileClose $0
  ${EndIf}

  ; 5. Windows learns where Bakin is (only now: a failed copy above left the old keys as they were)
  WriteRegStr HKCU "$RegBase\${PRODUCTKEY}" "" "$INSTDIR"
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "DisplayIcon" '"$INSTDIR\${EXE}"'
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "$RegBase\${UNINSTKEY}" "MainBinaryName" "${EXE}"
  WriteRegDWORD HKCU "$RegBase\${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "$RegBase\${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K /G=1" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "$RegBase\${UNINSTKEY}" "EstimatedSize" "$0"

  ; bakin:// (links from the extension, the phone, a click on a notification)
  WriteRegStr HKCU "$RegBase\${CLASSKEY}" "" "URL:${AUMID} protocol"
  WriteRegStr HKCU "$RegBase\${CLASSKEY}" "URL Protocol" ""
  WriteRegStr HKCU "$RegBase\${CLASSKEY}\DefaultIcon" "" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "$RegBase\${CLASSKEY}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'

  ; the notifications' name and icon
  WriteRegStr HKCU "$RegBase\${AUMIDKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "$RegBase\${AUMIDKEY}" "IconUri" "$INSTDIR\bakin.png"

  ; the browser extension's host: manifests next to the exe, one key per browser
  CreateDirectory "$INSTDIR\native-host"
  !insertmacro Manifest "$INSTDIR\native-host\chromium.json" '"allowed_origins": ["chrome-extension://mekgdfenkaoklmelenfjnjkghahpnbhp/"]'
  !insertmacro Manifest "$INSTDIR\native-host\firefox.json" '"allowed_extensions": ["bakin@bladeholy"]'
  WriteRegStr HKCU "$RegBase\Google\Chrome\NativeMessagingHosts\${NMHOST}" "" "$INSTDIR\native-host\chromium.json"
  WriteRegStr HKCU "$RegBase\BraveSoftware\Brave-Browser\NativeMessagingHosts\${NMHOST}" "" "$INSTDIR\native-host\chromium.json"
  WriteRegStr HKCU "$RegBase\Microsoft\Edge\NativeMessagingHosts\${NMHOST}" "" "$INSTDIR\native-host\chromium.json"
  WriteRegStr HKCU "$RegBase\Chromium\NativeMessagingHosts\${NMHOST}" "" "$INSTDIR\native-host\chromium.json"
  WriteRegStr HKCU "$RegBase\Mozilla\NativeMessagingHosts\${NMHOST}" "" "$INSTDIR\native-host\firefox.json"

  ; «Iniciar con Windows» stays as the user left it, now with the new exe (also when the exe it
  ; started was moved or deleted: the user wanted Bakin at start, and this is Bakin now)
  ReadRegStr $0 HKCU "$RegBase\${RUNKEY}" "${PRODUCT}"
  ${If} $0 != ""
    ${StrHas} $1 $0 "$INSTDIR\${OLDEXE}"
    Push $0
    Call RunExe
    Pop $2
    ${IfNot} ${FileExists} "$2"
      StrCpy $1 1
    ${EndIf}
    ${If} $1 = 1
      WriteRegStr HKCU "$RegBase\${RUNKEY}" "${PRODUCT}" '"$INSTDIR\${EXE}" --background'
      DetailPrint "Iniciar con Windows: bakin.exe"
    ${EndIf}
  ${EndIf}

  ; shortcuts and a taskbar pin of the old app open the new one; the Start menu one always exists
  !insertmacro RetargetOld "$StartDir\${PRODUCT}.lnk"
  !insertmacro RetargetOld "$DesktopDir\${PRODUCT}.lnk"
  !insertmacro RetargetOld "$PinnedDir\${PRODUCT}.lnk"
  ${If} $NoShortcut != 1
  ${OrIf} ${FileExists} "$StartDir\${PRODUCT}.lnk"
    CreateDirectory "$StartDir"
    CreateShortcut "$StartDir\${PRODUCT}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
    !insertmacro SetLnkAppUserModelId "$StartDir\${PRODUCT}.lnk"
  ${EndIf}

  ; 6. the old app's leftovers: its WebView2 profile (the user's data is in BakinData, untouched)
  ${If} $OldMain == "${OLDEXE}"
  ${AndIf} ${FileExists} "$LocalData\${AUMID}\*.*"
    RMDir /r "$LocalData\${AUMID}"
    DetailPrint "removed the old WebView2 profile: $LocalData\${AUMID}"
  ${EndIf}
  ${If} $MovedFrom != ""
    DetailPrint "$(moved)"
  ${EndIf}

  ${If} $Passive = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ${If} $Passive = 1
  ${OrIf} ${Silent}
    Call RelaunchIfAsked
  ${EndIf}
FunctionEnd

; /R (an updater ran us: the 0.24's tauri-plugin-updater passes /P /UPDATE /R /ARGS <its args>, and
; the 0.24 has already quit): Bakin starts again with the args it had (e.g. --background), the new
; one after a good install or the one still in place after a failed one, so the user is never left
; without Bakin (QA C536). A test run writes what it would start to <TESTROOT>\would-run.txt.
Function RelaunchIfAsked
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/R" $0
  ${If} ${Errors}
    Return
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/ARGS" $1
  ${If} ${Errors}
    StrCpy $1 ""
  ${EndIf}
  StrCpy $2 "$INSTDIR\${EXE}"
  ${IfNot} ${FileExists} "$2"
    StrCpy $2 "$INSTDIR\${OLDEXE}"
  ${EndIf}
  ${IfNot} ${FileExists} "$2"
    Return
  ${EndIf}
  ${If} $TestRoot != ""
    FileOpen $3 "$TestRoot\would-run.txt" w
    FileWrite $3 '"$2" $1'
    FileClose $3
  ${Else}
    Exec '"$2" $1'
  ${EndIf}
FunctionEnd

; ------------------------------------------------------------------ uninstall

Function un.onInit
  SetShellVarContext current
  ${If} ${RunningX64}
    SetRegView 64
  ${EndIf}
  StrCpy $Passive 0
  StrCpy $UpdateMode 0
  StrCpy $DeleteData 0
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/P" $0
  ${IfNot} ${Errors}
    StrCpy $Passive 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/DELETEDATA" $0
  ${IfNot} ${Errors}
    StrCpy $DeleteData 1
  ${EndIf}
  ; an install made by a test stays a test (its uninstaller can't reach the real keys)
  StrCpy $TestRoot ""
  ${If} ${FileExists} "$INSTDIR\install-test-root.txt"
    FileOpen $0 "$INSTDIR\install-test-root.txt" r
    FileRead $0 $TestRoot
    FileClose $0
  ${EndIf}
  Call un.SetupRoots
  Call un.CheckTestDir
FunctionEnd

; a browser's key goes when it points into this install, or (when this install is the registered
; one) at the manifests an older Bakin kept in its data folder
!macro RemoveKeyIfOurs key
  ReadRegStr $0 HKCU "$RegBase\${key}\${NMHOST}" ""
  ${StrHas} $1 $0 "$INSTDIR\"
  ${StrHas} $2 $0 "\BakinData\native-host\"
  ${If} $Owner = 1
  ${AndIf} $2 = 1
    StrCpy $1 1
  ${EndIf}
  ${If} $1 = 1
    DeleteRegKey HKCU "$RegBase\${key}\${NMHOST}"
  ${EndIf}
!macroend

!macro RemoveShortcutIfOurs lnk
  ${If} ${FileExists} "${lnk}"
    !insertmacro IsShortcutTarget "${lnk}" "$INSTDIR\${EXE}"
    Pop $0
    ${If} $0 = 1
      ${If} $TestRoot == ""
        !insertmacro UnpinShortcut "${lnk}"
      ${EndIf}
      Delete "${lnk}"
    ${EndIf}
  ${EndIf}
!macroend

Var Owner ; 1: the «Aplicaciones» entry is this install's

Section Uninstall
  ; the data: asked, never assumed (a silent uninstall keeps it unless /DELETEDATA)
  ${IfNot} ${Silent}
  ${AndIf} $Passive != 1
  ${AndIf} $UpdateMode != 1
    MessageBox MB_YESNOCANCEL|MB_ICONQUESTION|MB_DEFBUTTON2 "$(askData)" IDYES data_yes IDNO data_no
    Abort
    data_yes:
    StrCpy $DeleteData 1
    Goto data_asked
    data_no:
    StrCpy $DeleteData 0
    data_asked:
  ${EndIf}
  ${If} $UpdateMode = 1
    StrCpy $DeleteData 0
  ${EndIf}

  Call un.CloseBakin
  ${If} $Problem != ""
    ${IfNot} ${Silent}
      MessageBox MB_ICONEXCLAMATION "$Problem"
    ${EndIf}
    SetErrorLevel 2
    Abort "$Problem"
  ${EndIf}

  ${If} $DeleteData = 1
    ${If} ${FileExists} "$INSTDIR\${EXE}"
      ${If} $TestRoot != ""
        ExecWait '"$INSTDIR\${EXE}" --forget-data --test-only' $0
      ${Else}
        ExecWait '"$INSTDIR\${EXE}" --forget-data' $0
      ${EndIf}
      ${If} $0 <> 0
        DetailPrint "$(dataLeft)"
        ${IfNot} ${Silent}
          MessageBox MB_ICONINFORMATION "$(dataLeft)"
        ${EndIf}
      ${EndIf}
    ${Else}
      DetailPrint "$(dataNoExe)"
      ${IfNot} ${Silent}
        MessageBox MB_ICONINFORMATION "$(dataNoExe)"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; the keys: only what points at this install
  StrCpy $Owner 0
  ReadRegStr $0 HKCU "$RegBase\${UNINSTKEY}" "InstallLocation"
  ${If} $0 == '"$INSTDIR"'
  ${OrIf} $0 == "$INSTDIR"
    StrCpy $Owner 1
  ${EndIf}
  ReadRegStr $0 HKCU "$RegBase\${CLASSKEY}\shell\open\command" ""
  ${StrHas} $1 $0 "$INSTDIR\"
  ${If} $1 = 1
    DeleteRegKey HKCU "$RegBase\${CLASSKEY}"
  ${EndIf}
  ReadRegStr $0 HKCU "$RegBase\${AUMIDKEY}" "IconUri"
  ${StrHas} $1 $0 "$INSTDIR\"
  ${If} $1 = 1
  ${OrIf} $Owner = 1
    DeleteRegKey HKCU "$RegBase\${AUMIDKEY}"
  ${EndIf}
  !insertmacro RemoveKeyIfOurs "Google\Chrome\NativeMessagingHosts"
  !insertmacro RemoveKeyIfOurs "BraveSoftware\Brave-Browser\NativeMessagingHosts"
  !insertmacro RemoveKeyIfOurs "Microsoft\Edge\NativeMessagingHosts"
  !insertmacro RemoveKeyIfOurs "Chromium\NativeMessagingHosts"
  !insertmacro RemoveKeyIfOurs "Mozilla\NativeMessagingHosts"
  ${If} $UpdateMode != 1
    ReadRegStr $0 HKCU "$RegBase\${RUNKEY}" "${PRODUCT}"
    ${StrHas} $1 $0 "$INSTDIR\"
    ${If} $1 = 1
      DeleteRegValue HKCU "$RegBase\${RUNKEY}" "${PRODUCT}"
    ${EndIf}
    !insertmacro RemoveShortcutIfOurs "$StartDir\${PRODUCT}.lnk"
    !insertmacro RemoveShortcutIfOurs "$DesktopDir\${PRODUCT}.lnk"
    !insertmacro RemoveShortcutIfOurs "$PinnedDir\${PRODUCT}.lnk"
    ${If} $Owner = 1
    ${AndIf} $TestRoot == ""
      ; the jump list and recent items of the AUMID
      !insertmacro ComHlpr_CreateInProcInstance ${CLSID_DestinationList} ${IID_ICustomDestinationList} r1 ""
      ${If} $1 P<> 0
        ${ICustomDestinationList::DeleteList} $1 '("${AUMID}")'
        ${IUnknown::Release} $1 ""
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $Owner = 1
    DeleteRegKey HKCU "$RegBase\${UNINSTKEY}"
  ${EndIf}
  ReadRegStr $0 HKCU "$RegBase\${PRODUCTKEY}" ""
  ${If} $0 == "$INSTDIR"
    DeleteRegKey HKCU "$RegBase\${PRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "$RegBase\${MANUKEY}"
  ${EndIf}

  ; the files: only Bakin's own (anything else the user put in the folder stays, and the folder too)
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${OLDEXE}"
  Delete "$INSTDIR\bakin.png"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.md"
  RMDir /r "$INSTDIR\engine"
  RMDir /r "$INSTDIR\extension"
  RMDir /r "$INSTDIR\licenses"
  RMDir /r "$INSTDIR\native-host"
  RMDir /r "$INSTDIR\.install-new"
  RMDir /r "$INSTDIR\.install-old"
  Delete "$INSTDIR\install-test-root.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  ${If} $Passive = 1
  ${OrIf} $UpdateMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd
