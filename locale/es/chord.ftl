window-title = Editor de texto
about-summary = Editar archivos de texto
translator-credits = sachesi

untitled-document = Documento sin título
editor-accessible-name = Editor de documentos
empty-title = Crear o abrir un documento
empty-description = Cree un documento de texto nuevo o abra un archivo existente.

action-new-document = Nuevo documento
action-new-window = Nueva ventana
action-open = Abrir
action-open-ellipsis = Abrir…
action-save = Guardar
action-save-as = Guardar como…
action-close-tab = Cerrar pestaña
action-close-others = Cerrar otras pestañas
action-move-to-new-window = Mover a una ventana nueva
action-reload = Recargar
action-undo = Deshacer
action-redo = Rehacer
action-cut = Cortar
action-copy = Copiar
action-paste = Pegar
action-select-all = Seleccionar todo
action-find = Buscar
action-find-replace = Buscar y reemplazar
action-go-to-line = Ir a la línea…
action-wrap-text = Ajustar texto
action-show-line-numbers = Mostrar números de línea
action-preferences = Preferencias
menu-file = Archivo
menu-edit = Editar
menu-view = Ver
menu-window = Ventana
action-cancel = Cancelar
action-discard = Descartar
action-discard-all = Descartar todo
action-save-all = Guardar todo
action-replace = Reemplazar
action-replace-all = Reemplazar todo
action-go = Ir
action-close-search = Cerrar búsqueda
action-previous-match = Coincidencia anterior
action-next-match = Coincidencia siguiente
action-toggle-replace = Alternar reemplazo
action-match-case = Distinguir mayúsculas
action-whole-words = Solo palabras completas
action-regex = Expresiones regulares

dialog-open-files = Abrir archivos
dialog-filter-text = Archivos de texto
dialog-filter-all = Todos los archivos
dialog-save-as = Guardar como

notice-file-changed = El archivo cambió en el disco
notice-file-changed-unsaved = El archivo cambió en el disco; recargarlo descartará sus cambios
notice-file-deleted = El archivo ya no está en el disco; al guardarlo se volverá a escribir
notice-lossy-utf8 = Partes de este archivo no son UTF-8 válido y muestran caracteres de sustitución; al guardar se escribirán tal como aparecen

error-open-file = No se pudo abrir «{ $name }»: { $reason }
error-save-file = No se pudo guardar «{ $name }»: { $reason }
error-reload-file = No se pudo recargar «{ $name }»: { $reason }
error-chooser = Error en el selector de archivos: { $reason }

alert-save-changes-title = ¿Guardar cambios?
alert-save-changes-single = «{ $name }» tiene cambios sin guardar. Si cierra sin guardar, se perderán.
alert-save-changes-many =
    { $count ->
        [one] { $count } documento tiene cambios sin guardar. Si cierra sin guardar, se perderán.
       *[other] { $count } documentos tienen cambios sin guardar. Si cierra sin guardar, se perderán.
    }

alert-overwrite-title = ¿Reemplazar el archivo en el disco?
alert-overwrite-body = «{ $name }» fue modificado por otro programa después de abrirse aquí. Al guardar se reemplazarán esos cambios.

goto-title = Ir a la línea
goto-hint = El cursor está en la línea { $line } de { $total }.
goto-placeholder = Línea o línea:columna
goto-invalid = Introduzca un número de línea positivo o línea:columna.

search-find-placeholder = Buscar
search-replace-placeholder = Reemplazar
search-no-results = Sin resultados
search-invalid-regex = Expresión regular no válida
search-match-of = { $current } de { $total }
search-results-count =
    { $count ->
        [one] { $count } resultado
       *[other] { $count } resultados
    }

status-line-col = Lín { $line }, Col { $col }
status-spaces = Espacios: { $width }
status-tabs = Tabulaciones: { $width }
status-zoom = { $percent }%

prefs-title = Preferencias
prefs-page-editor = Editor
prefs-section-font = Tipografía
prefs-font-family = Tipo de letra del editor
prefs-font-family-subtitle = Tipografía monoespaciada usada en la vista de texto
prefs-font-size = Tamaño de letra
prefs-font-size-subtitle = Tamaño base del texto en puntos
prefs-section-display = Visualización
prefs-show-line-numbers = Mostrar números de línea
prefs-highlight-current-line = Resaltar línea actual
prefs-wrap-text = Ajustar texto
prefs-shade-alternate-lines = Sombrear líneas alternas
prefs-section-indentation = Sangría
prefs-tab-width = Ancho de tabulación
prefs-insert-spaces = Insertar espacios en lugar de tabulaciones
prefs-insert-spaces-subtitle = Los archivos Makefile siempre usan tabulaciones, ya que make las requiere
prefs-auto-indent = Sangría automática
prefs-auto-indent-subtitle = Iniciar una nueva línea con la misma sangría que la anterior

shortcuts-documents = Documentos
shortcuts-editing = Edición
shortcuts-view = Ver
shortcuts-general = General
shortcut-next-tab = Documento siguiente
shortcut-previous-tab = Documento anterior
shortcut-find-next = Coincidencia siguiente
shortcut-find-previous = Coincidencia anterior
shortcut-zoom-in = Acercar
shortcut-zoom-out = Alejar
shortcut-zoom-reset = Tamaño normal
shortcut-close-window = Cerrar ventana
shortcut-quit = Salir
