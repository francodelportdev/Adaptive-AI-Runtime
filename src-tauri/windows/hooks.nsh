; Hooks for the NSIS installer that Tauri generates.
; The uninstaller's "delete app data" checkbox removes $APPDATA\<id>, which also holds the
; downloaded models. When it is checked, ask separately whether to keep the models: they are
; large and slow to download again. Kept models are moved aside before the deletion and back after.

!define MODELS_DIR "$APPDATA\${BUNDLEID}\models"
!define MODELS_KEPT "$APPDATA\${BUNDLEID}.models-kept"

; This file is included before the language constants exist, so the prompt picks its text at
; run time from $LANGUAGE (1034 is Spanish; anything else gets English)
!define KEEP_MODELS_EN "Also delete the downloaded AI models?$\r$\n$\r$\nChoose No to keep them in ${MODELS_DIR}, so a later install can use them without downloading again."
!define KEEP_MODELS_ES "¿Eliminar también los modelos de IA descargados?$\r$\n$\r$\nElige No para conservarlos en ${MODELS_DIR}, así una instalación futura puede usarlos sin descargarlos de nuevo."

!macro NSIS_HOOK_PREUNINSTALL
  ; Empty in silent uninstalls, which never delete app data
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} ${FileExists} "${MODELS_DIR}\*.*"
    ${If} $LANGUAGE = 1034
      MessageBox MB_YESNO|MB_ICONQUESTION "${KEEP_MODELS_ES}" IDYES delete_models
    ${Else}
      MessageBox MB_YESNO|MB_ICONQUESTION "${KEEP_MODELS_EN}" IDYES delete_models
    ${EndIf}
    RMDir /r "${MODELS_KEPT}"
    Rename "${MODELS_DIR}" "${MODELS_KEPT}"
    delete_models:
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} ${FileExists} "${MODELS_KEPT}\*.*"
    CreateDirectory "$APPDATA\${BUNDLEID}"
    Rename "${MODELS_KEPT}" "${MODELS_DIR}"
  ${EndIf}
!macroend
