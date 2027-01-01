window-title = Texteditor
about-summary = Textdateien bearbeiten
translator-credits = sachesi

untitled-document = Unbenanntes Dokument
editor-accessible-name = Dokumenteditor
empty-title = Dokument erstellen oder öffnen
empty-description = Erstellen Sie ein neues Textdokument oder öffnen Sie eine vorhandene Datei.

action-new-document = Neues Dokument
action-new-window = Neues Fenster
action-open = Öffnen
action-open-ellipsis = Öffnen…
action-save = Speichern
action-save-as = Speichern unter…
action-close-tab = Tab schließen
action-close-others = Andere Tabs schließen
action-move-to-new-window = In neues Fenster verschieben
action-reload = Neu laden
action-undo = Rückgängig
action-redo = Wiederholen
action-cut = Ausschneiden
action-copy = Kopieren
action-paste = Einfügen
action-select-all = Alles auswählen
action-find = Suchen
action-find-replace = Suchen und ersetzen
action-go-to-line = Gehe zu Zeile…
action-wrap-text = Text umbrechen
action-show-line-numbers = Zeilennummern anzeigen
action-preferences = Einstellungen
menu-file = Datei
menu-edit = Bearbeiten
menu-view = Ansicht
menu-window = Fenster
action-cancel = Abbrechen
action-discard = Verwerfen
action-discard-all = Alle verwerfen
action-save-all = Alle speichern
action-replace = Ersetzen
action-replace-all = Alle ersetzen
action-go = Gehe zu
action-close-search = Suche schließen
action-previous-match = Vorheriger Treffer
action-next-match = Nächster Treffer
action-toggle-replace = Ersetzen umschalten
action-match-case = Groß-/Kleinschreibung beachten
action-whole-words = Nur ganze Wörter
action-regex = Reguläre Ausdrücke

dialog-open-files = Dateien öffnen
dialog-filter-text = Textdateien
dialog-filter-all = Alle Dateien
dialog-save-as = Speichern unter

notice-file-changed = Die Datei wurde auf dem Datenträger geändert
notice-file-changed-unsaved = Die Datei wurde auf dem Datenträger geändert; beim Neuladen gehen Ihre Änderungen verloren
notice-file-deleted = Die Datei ist nicht mehr auf dem Datenträger vorhanden; beim Speichern wird sie erneut geschrieben
notice-lossy-utf8 = Teile dieser Datei sind kein gültiges UTF-8 und zeigen Ersatzzeichen; beim Speichern werden sie wie angezeigt geschrieben

error-open-file = „{ $name }“ konnte nicht geöffnet werden: { $reason }
error-save-file = „{ $name }“ konnte nicht gespeichert werden: { $reason }
error-reload-file = „{ $name }“ konnte nicht neu geladen werden: { $reason }
error-chooser = Dateiauswahl fehlgeschlagen: { $reason }

alert-save-changes-title = Änderungen speichern?
alert-save-changes-single = „{ $name }“ enthält ungespeicherte Änderungen. Beim Schließen ohne Speichern gehen sie verloren.
alert-save-changes-many =
    { $count ->
        [one] { $count } Dokument enthält ungespeicherte Änderungen. Beim Schließen ohne Speichern gehen sie verloren.
       *[other] { $count } Dokumente enthalten ungespeicherte Änderungen. Beim Schließen ohne Speichern gehen sie verloren.
    }

alert-overwrite-title = Datei auf dem Datenträger ersetzen?
alert-overwrite-body = „{ $name }“ wurde von einem anderen Programm geändert, nachdem es hier geöffnet wurde. Beim Speichern werden diese Änderungen überschrieben.

goto-title = Gehe zu Zeile
goto-hint = Der Cursor steht in Zeile { $line } von { $total }.
goto-placeholder = Zeile oder Zeile:Spalte
goto-invalid = Geben Sie eine positive Zeilennummer oder Zeile:Spalte ein.

search-find-placeholder = Suchen
search-replace-placeholder = Ersetzen
search-no-results = Keine Ergebnisse
search-invalid-regex = Ungültiger regulärer Ausdruck
search-match-of = { $current } von { $total }
search-results-count =
    { $count ->
        [one] { $count } Ergebnis
       *[other] { $count } Ergebnisse
    }

status-line-col = Zl { $line }, Sp { $col }
status-spaces = Leerzeichen: { $width }
status-tabs = Tabulatoren: { $width }
status-zoom = { $percent }%

prefs-title = Einstellungen
prefs-page-editor = Editor
prefs-section-font = Schriftart
prefs-font-family = Editorschriftart
prefs-font-family-subtitle = Monospace-Schriftart für die Textansicht
prefs-font-size = Schriftgröße
prefs-font-size-subtitle = Grundschriftgröße in Punkt
prefs-section-display = Darstellung
prefs-show-line-numbers = Zeilennummern anzeigen
prefs-highlight-current-line = Aktuelle Zeile hervorheben
prefs-wrap-text = Text umbrechen
prefs-shade-alternate-lines = Jede zweite Zeile schattieren
prefs-section-indentation = Einrückung
prefs-tab-width = Tabulatorbreite
prefs-insert-spaces = Leerzeichen statt Tabulatoren einfügen
prefs-insert-spaces-subtitle = Makefiles verwenden immer Tabulatoren, da make sie benötigt
prefs-auto-indent = Automatische Einrückung
prefs-auto-indent-subtitle = Neue Zeile mit derselben Einrückung wie die vorherige beginnen

shortcuts-documents = Dokumente
shortcuts-editing = Bearbeiten
shortcuts-view = Ansicht
shortcuts-general = Allgemein
shortcut-next-tab = Nächstes Dokument
shortcut-previous-tab = Vorheriges Dokument
shortcut-find-next = Nächster Treffer
shortcut-find-previous = Vorheriger Treffer
shortcut-zoom-in = Vergrößern
shortcut-zoom-out = Verkleinern
shortcut-zoom-reset = Normale Größe
shortcut-close-window = Fenster schließen
shortcut-quit = Beenden
