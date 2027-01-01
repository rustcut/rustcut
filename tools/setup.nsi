; The installer for Windows, made by tools/setup.sh out of the same folder as the zip. For one user and without asking for rights:
; rustcut replaces its own files when it updates itself, and could not do that in Program Files.
; /S installs without a window, /D=C:\folder (last, without quotes) says where.
Target amd64-unicode
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include TextFunc.nsh

!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\rustcut"
Name rustcut
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\rustcut"
InstallDirRegKey HKCU "${KEY}" InstallLocation
BrandingText "rustcut ${VERSION}"
VIProductVersion 0.0.0.0
VIAddVersionKey ProductName rustcut
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "rustcut setup"
VIAddVersionKey LegalCopyright "GPL-3.0-only"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CanWrite
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\rustcut.exe"
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DESKTOP)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION Shortcut
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES
; the one of the system is taken, the first when there is none
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "Hindi"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "Indonesian"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Polish"
LangString RUNNING ${LANG_ENGLISH} "rustcut is running. Close it and try again."
LangString CLOSED ${LANG_ENGLISH} "Windows does not let this folder be written to. Choose another one."
LangString DESKTOP ${LANG_ENGLISH} "Desktop shortcut"
LangString MODELS ${LANG_ENGLISH} "Downloaded models and temporary files"
LangString SETTINGS ${LANG_ENGLISH} "Settings, own presets, drafts and backups of projects"
LangString RUNNING ${LANG_RUSSIAN} "rustcut запущен. Закройте его и повторите."
LangString CLOSED ${LANG_RUSSIAN} "Windows не разрешает писать в эту папку. Выберите другую."
LangString DESKTOP ${LANG_RUSSIAN} "Ярлык на рабочем столе"
LangString MODELS ${LANG_RUSSIAN} "Скачанные модели и временные файлы"
LangString SETTINGS ${LANG_RUSSIAN} "Настройки, свои пресеты, черновики и копии проектов"
LangString RUNNING ${LANG_SIMPCHINESE} "rustcut 正在运行。请关闭后重试。"
LangString CLOSED ${LANG_SIMPCHINESE} "Windows 不允许写入此文件夹，请选择其他文件夹。"
LangString DESKTOP ${LANG_SIMPCHINESE} "桌面快捷方式"
LangString MODELS ${LANG_SIMPCHINESE} "已下载的模型和临时文件"
LangString SETTINGS ${LANG_SIMPCHINESE} "设置、自定义预设、草稿和项目备份"
LangString RUNNING ${LANG_HINDI} "rustcut चल रहा है। इसे बंद करके फिर कोशिश करें।"
LangString CLOSED ${LANG_HINDI} "Windows इस फ़ोल्डर में लिखने नहीं देता। कोई दूसरा चुनें।"
LangString DESKTOP ${LANG_HINDI} "डेस्कटॉप शॉर्टकट"
LangString MODELS ${LANG_HINDI} "डाउनलोड किए गए मॉडल और अस्थायी फ़ाइलें"
LangString SETTINGS ${LANG_HINDI} "सेटिंग, अपने प्रीसेट, ड्राफ़्ट और प्रोजेक्ट के बैकअप"
LangString RUNNING ${LANG_SPANISH} "rustcut está abierto. Ciérralo e inténtalo de nuevo."
LangString CLOSED ${LANG_SPANISH} "Windows no permite escribir en esta carpeta. Elige otra."
LangString DESKTOP ${LANG_SPANISH} "Acceso directo en el escritorio"
LangString MODELS ${LANG_SPANISH} "Modelos descargados y archivos temporales"
LangString SETTINGS ${LANG_SPANISH} "Ajustes, preajustes propios, borradores y copias de proyectos"
LangString RUNNING ${LANG_FRENCH} "rustcut est ouvert. Fermez-le et réessayez."
LangString CLOSED ${LANG_FRENCH} "Windows ne permet pas d’écrire dans ce dossier. Choisissez-en un autre."
LangString DESKTOP ${LANG_FRENCH} "Raccourci sur le bureau"
LangString MODELS ${LANG_FRENCH} "Modèles téléchargés et fichiers temporaires"
LangString SETTINGS ${LANG_FRENCH} "Réglages, préréglages, brouillons et sauvegardes des projets"
LangString RUNNING ${LANG_PORTUGUESEBR} "O rustcut está aberto. Feche-o e tente de novo."
LangString CLOSED ${LANG_PORTUGUESEBR} "O Windows não permite gravar nesta pasta. Escolha outra."
LangString DESKTOP ${LANG_PORTUGUESEBR} "Atalho na área de trabalho"
LangString MODELS ${LANG_PORTUGUESEBR} "Modelos baixados e arquivos temporários"
LangString SETTINGS ${LANG_PORTUGUESEBR} "Configurações, predefinições, rascunhos e cópias de projetos"
LangString RUNNING ${LANG_INDONESIAN} "rustcut sedang berjalan. Tutup dulu, lalu coba lagi."
LangString CLOSED ${LANG_INDONESIAN} "Windows tidak mengizinkan penulisan ke folder ini. Pilih yang lain."
LangString DESKTOP ${LANG_INDONESIAN} "Pintasan di desktop"
LangString MODELS ${LANG_INDONESIAN} "Model yang diunduh dan file sementara"
LangString SETTINGS ${LANG_INDONESIAN} "Pengaturan, preset sendiri, draf, dan cadangan proyek"
LangString RUNNING ${LANG_GERMAN} "rustcut läuft noch. Schließ es und versuch es noch einmal."
LangString CLOSED ${LANG_GERMAN} "Windows lässt in diesem Ordner nichts speichern. Wähl einen anderen."
LangString DESKTOP ${LANG_GERMAN} "Verknüpfung auf dem Desktop"
LangString MODELS ${LANG_GERMAN} "Geladene Modelle und temporäre Dateien"
LangString SETTINGS ${LANG_GERMAN} "Einstellungen, eigene Vorlagen, Entwürfe und Sicherungen der Projekte"
LangString RUNNING ${LANG_JAPANESE} "rustcut が起動中です。終了してからやり直してください。"
LangString CLOSED ${LANG_JAPANESE} "このフォルダーには書き込めません。別のフォルダーを選んでください。"
LangString DESKTOP ${LANG_JAPANESE} "デスクトップのショートカット"
LangString MODELS ${LANG_JAPANESE} "ダウンロードしたモデルと一時ファイル"
LangString SETTINGS ${LANG_JAPANESE} "設定、自作プリセット、下書き、プロジェクトのバックアップ"
LangString RUNNING ${LANG_POLISH} "rustcut jest uruchomiony. Zamknij go i spróbuj ponownie."
LangString CLOSED ${LANG_POLISH} "Windows nie pozwala zapisywać w tym folderze. Wybierz inny."
LangString DESKTOP ${LANG_POLISH} "Skrót na pulpicie"
LangString MODELS ${LANG_POLISH} "Pobrane modele i pliki tymczasowe"
LangString SETTINGS ${LANG_POLISH} "Ustawienia, własne presety, szkice i kopie projektów"

Function CanWrite
    CreateDirectory $INSTDIR
    ClearErrors
    FileOpen $0 "$INSTDIR\.write" w
    ${If} ${Errors}
        MessageBox MB_ICONEXCLAMATION "$(CLOSED)" /SD IDOK
        Abort
    ${EndIf}
    FileClose $0
    Delete "$INSTDIR\.write"
FunctionEnd

Function Shortcut
    CreateShortcut "$DESKTOP\rustcut.lnk" "$INSTDIR\rustcut.exe"
FunctionEnd

; Windows lets nobody write to a program that runs
!macro WAIT_UNTIL_CLOSED
    again:
    ${If} ${FileExists} "$INSTDIR\rustcut.exe"
        ClearErrors
        FileOpen $0 "$INSTDIR\rustcut.exe" a
        ${If} ${Errors}
            MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(RUNNING)" /SD IDCANCEL IDRETRY again
            SetErrorLevel 2
            Quit
        ${EndIf}
        FileClose $0
    ${EndIf}
!macroend

; Only what came with rustcut: somebody may have chosen a folder with other things in it. files.txt belongs to the package, so an
; update from inside of rustcut brings a new one
!macro REMOVE_OURS
    ClearErrors
    FileOpen $0 "$INSTDIR\files.txt" r
    ${IfNot} ${Errors}
        ${Do}
            ClearErrors
            FileReadUTF16LE $0 $1
            ${If} ${Errors}
                ${ExitDo}
            ${EndIf}
            ${TrimNewLines} $1 $1
            ${If} $1 != ""
                Delete "$INSTDIR\$1"
            ${EndIf}
        ${Loop}
        FileClose $0
        Delete "$INSTDIR\files.txt"
        RMDir "$INSTDIR\speech"
    ${EndIf}
!macroend

Section
    !insertmacro WAIT_UNTIL_CLOSED
    !insertmacro REMOVE_OURS
    SetOutPath $INSTDIR
    File /r "${FROM}\*"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\rustcut.lnk" "$INSTDIR\rustcut.exe"
    WriteRegStr HKCU "${KEY}" DisplayName rustcut
    WriteRegStr HKCU "${KEY}" DisplayVersion "${VERSION}"
    WriteRegStr HKCU "${KEY}" DisplayIcon "$INSTDIR\rustcut.exe"
    WriteRegStr HKCU "${KEY}" Publisher rustcut
    WriteRegStr HKCU "${KEY}" URLInfoAbout "https://rustcut.github.io"
    WriteRegStr HKCU "${KEY}" InstallLocation $INSTDIR
    WriteRegStr HKCU "${KEY}" UninstallString '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKCU "${KEY}" QuietUninstallString '"$INSTDIR\uninstall.exe" /S'
    WriteRegDWORD HKCU "${KEY}" NoModify 1
    WriteRegDWORD HKCU "${KEY}" NoRepair 1
    ${GetSize} $INSTDIR "/S=0K" $0 $1 $2
    WriteRegDWORD HKCU "${KEY}" EstimatedSize $0
SectionEnd

; What rustcut told Windows about itself (src/opens.rs), unless another copy of it has done so since
!macro FORGET CLASS
    ReadRegStr $0 HKCU "Software\Classes\${CLASS}\shell\open\command" ""
    StrLen $1 '"$INSTDIR\'
    StrCpy $0 $0 $1
    ${If} $0 == '"$INSTDIR\'
        DeleteRegKey HKCU "Software\Classes\${CLASS}"
        !if "${CLASS}" == "rustcut.project"
            ReadRegStr $0 HKCU "Software\Classes\.rustcut" ""
            ${If} $0 == "rustcut.project"
                DeleteRegValue HKCU "Software\Classes\.rustcut" ""
                DeleteRegKey /ifempty HKCU "Software\Classes\.rustcut"
            ${EndIf}
        !endif
    ${EndIf}
!macroend

Section "un.rustcut"
    SectionIn RO
    !insertmacro WAIT_UNTIL_CLOSED
    !insertmacro REMOVE_OURS
    ; made while rustcut updates itself
    RMDir /r "$INSTDIR\.update"
    Delete "$INSTDIR\uninstall.exe"
    SetOutPath $TEMP
    RMDir $INSTDIR
    Delete "$SMPROGRAMS\rustcut.lnk"
    Delete "$DESKTOP\rustcut.lnk"
    !insertmacro FORGET "rustcut.project"
    !insertmacro FORGET "Applications\rustcut.exe"
    DeleteRegKey HKCU "${KEY}"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
Section "un.$(MODELS)"
    RMDir /r "$LOCALAPPDATA\rustcut"
SectionEnd
; Off until somebody wants it, and never without a window: drafts are in there
Section /o "un.$(SETTINGS)"
    RMDir /r "$APPDATA\rustcut"
SectionEnd
