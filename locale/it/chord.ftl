window-title = Editor di testo
about-summary = Modifica file di testo
translator-credits = sachesi

untitled-document = Documento senza titolo
editor-accessible-name = Editor del documento
empty-title = Crea o apri un documento
empty-description = Crea un nuovo documento di testo o apri un file esistente.

action-new-document = Nuovo documento
action-new-window = Nuova finestra
action-open = Apri
action-open-ellipsis = Apri…
action-save = Salva
action-save-as = Salva con nome…
action-close-tab = Chiudi scheda
action-close-others = Chiudi altre schede
action-move-to-new-window = Sposta in una nuova finestra
action-reload = Ricarica
action-undo = Annulla
action-redo = Ripeti
action-cut = Taglia
action-copy = Copia
action-paste = Incolla
action-select-all = Seleziona tutto
action-find = Trova
action-find-replace = Trova e sostituisci
action-go-to-line = Vai alla riga…
action-wrap-text = A capo automatico
action-show-line-numbers = Mostra numeri di riga
action-preferences = Preferenze
menu-file = File
menu-edit = Modifica
menu-view = Visualizza
menu-window = Finestra
action-cancel = Annulla
action-discard = Scarta
action-discard-all = Scarta tutto
action-save-all = Salva tutto
action-replace = Sostituisci
action-replace-all = Sostituisci tutto
action-go = Vai
action-close-search = Chiudi ricerca
action-previous-match = Corrispondenza precedente
action-next-match = Corrispondenza successiva
action-toggle-replace = Mostra o nascondi sostituzione
action-match-case = Maiuscole/minuscole
action-whole-words = Solo parole intere
action-regex = Espressioni regolari

dialog-open-files = Apri file
dialog-filter-text = File di testo
dialog-filter-all = Tutti i file
dialog-save-as = Salva con nome

notice-file-changed = Il file è cambiato su disco
notice-file-changed-unsaved = Il file è cambiato su disco; ricaricarlo scarterà le modifiche
notice-file-deleted = Il file non esiste più su disco; il salvataggio lo scriverà di nuovo
notice-lossy-utf8 = Parti di questo file non sono UTF-8 valido e mostrano caratteri sostitutivi; il salvataggio li scriverà come mostrato

error-open-file = Impossibile aprire «{ $name }»: { $reason }
error-save-file = Impossibile salvare «{ $name }»: { $reason }
error-reload-file = Impossibile ricaricare «{ $name }»: { $reason }
error-chooser = Errore del selettore file: { $reason }

alert-save-changes-title = Salvare le modifiche?
alert-save-changes-single = «{ $name }» contiene modifiche non salvate. Chiudendo senza salvare andranno perse.
alert-save-changes-many =
    { $count ->
        [one] { $count } documento contiene modifiche non salvate. Chiudendo senza salvare andranno perse.
       *[other] { $count } documenti contengono modifiche non salvate. Chiudendo senza salvare andranno perse.
    }

alert-overwrite-title = Sostituire il file su disco?
alert-overwrite-body = «{ $name }» è stato modificato da un altro programma dopo l’apertura qui. Il salvataggio sostituirà tali modifiche.

goto-title = Vai alla riga
goto-hint = Il cursore è alla riga { $line } di { $total }.
goto-placeholder = Riga o riga:colonna
goto-invalid = Inserisci un numero di riga positivo oppure riga:colonna.

search-find-placeholder = Trova
search-replace-placeholder = Sostituisci
search-no-results = Nessun risultato
search-invalid-regex = Espressione regolare non valida
search-match-of = { $current } di { $total }
search-results-count =
    { $count ->
        [one] { $count } risultato
       *[other] { $count } risultati
    }

status-line-col = Riga { $line }, Col { $col }
status-spaces = Spazi: { $width }
status-tabs = Tabulazioni: { $width }
status-zoom = { $percent }%

prefs-title = Preferenze
prefs-page-editor = Editor
prefs-section-font = Carattere
prefs-font-family = Carattere dell’editor
prefs-font-family-subtitle = Carattere a spaziatura fissa usato nella vista testo
prefs-font-size = Dimensione carattere
prefs-font-size-subtitle = Dimensione base del testo in punti
prefs-section-display = Visualizzazione
prefs-show-line-numbers = Mostra numeri di riga
prefs-highlight-current-line = Evidenzia riga corrente
prefs-wrap-text = A capo automatico
prefs-shade-alternate-lines = Sfuma righe alternate
prefs-section-indentation = Rientro
prefs-tab-width = Larghezza tabulazione
prefs-insert-spaces = Inserisci spazi invece di tabulazioni
prefs-insert-spaces-subtitle = I Makefile usano sempre le tabulazioni, poiché make le richiede
prefs-auto-indent = Rientro automatico
prefs-auto-indent-subtitle = Inizia una nuova riga con lo stesso rientro della precedente

shortcuts-documents = Documenti
shortcuts-editing = Modifica
shortcuts-view = Visualizza
shortcuts-general = Generali
shortcut-next-tab = Documento successivo
shortcut-previous-tab = Documento precedente
shortcut-find-next = Corrispondenza successiva
shortcut-find-previous = Corrispondenza precedente
shortcut-zoom-in = Ingrandisci
shortcut-zoom-out = Riduci
shortcut-zoom-reset = Dimensione normale
shortcut-close-window = Chiudi finestra
shortcut-quit = Esci
