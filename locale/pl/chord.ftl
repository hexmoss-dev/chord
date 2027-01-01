window-title = Edytor tekstu
about-summary = Edytuj pliki tekstowe
translator-credits = sachesi

untitled-document = Dokument bez tytułu
editor-accessible-name = Edytor dokumentu
empty-title = Utwórz lub otwórz dokument
empty-description = Utwórz nowy dokument tekstowy lub otwórz istniejący plik.

action-new-document = Nowy dokument
action-new-window = Nowe okno
action-open = Otwórz
action-open-ellipsis = Otwórz…
action-save = Zapisz
action-save-as = Zapisz jako…
action-close-tab = Zamknij kartę
action-close-others = Zamknij pozostałe karty
action-move-to-new-window = Przenieś do nowego okna
action-reload = Wczytaj ponownie
action-undo = Cofnij
action-redo = Ponów
action-cut = Wytnij
action-copy = Kopiuj
action-paste = Wklej
action-select-all = Zaznacz wszystko
action-find = Znajdź
action-find-replace = Znajdź i zamień
action-go-to-line = Przejdź do wiersza…
action-wrap-text = Zawijaj tekst
action-show-line-numbers = Pokaż numery wierszy
action-preferences = Preferencje
menu-file = Plik
menu-edit = Edycja
menu-view = Widok
menu-window = Okno
action-cancel = Anuluj
action-discard = Odrzuć
action-discard-all = Odrzuć wszystko
action-save-all = Zapisz wszystko
action-replace = Zamień
action-replace-all = Zamień wszystko
action-go = Przejdź
action-close-search = Zamknij wyszukiwanie
action-previous-match = Poprzednie dopasowanie
action-next-match = Następne dopasowanie
action-toggle-replace = Przełącz zamianę
action-match-case = Rozróżniaj wielkość liter
action-whole-words = Całe słowa
action-regex = Wyrażenia regularne

dialog-open-files = Otwórz pliki
dialog-filter-text = Pliki tekstowe
dialog-filter-all = Wszystkie pliki
dialog-save-as = Zapisz jako

notice-file-changed = Plik zmienił się na dysku
notice-file-changed-unsaved = Plik zmienił się na dysku; ponowne wczytanie odrzuci wprowadzone zmiany
notice-file-deleted = Plik nie istnieje już na dysku; zapisanie utworzy go ponownie
notice-lossy-utf8 = Części tego pliku nie są prawidłowym UTF-8 i wyświetlają znaki zastępcze; zapisanie utrwali je w tej postaci

error-open-file = Nie udało się otworzyć „{ $name }”: { $reason }
error-save-file = Nie udało się zapisać „{ $name }”: { $reason }
error-reload-file = Nie udało się ponownie wczytać „{ $name }”: { $reason }
error-chooser = Błąd okna wyboru plików: { $reason }

alert-save-changes-title = Zapisać zmiany?
alert-save-changes-single = „{ $name }” ma niezapisane zmiany. Zamknięcie bez zapisania spowoduje ich utratę.
alert-save-changes-many =
    { $count ->
        [one] { $count } dokument ma niezapisane zmiany. Zamknięcie bez zapisania spowoduje ich utratę.
        [few] { $count } dokumenty mają niezapisane zmiany. Zamknięcie bez zapisania spowoduje ich utratę.
        [many] { $count } dokumentów ma niezapisane zmiany. Zamknięcie bez zapisania spowoduje ich utratę.
       *[other] { $count } dokumentów ma niezapisane zmiany. Zamknięcie bez zapisania spowoduje ich utratę.
    }

alert-overwrite-title = Zastąpić plik na dysku?
alert-overwrite-body = „{ $name }” został zmieniony przez inny program po otwarciu go tutaj. Zapisanie zastąpi tamte zmiany.

goto-title = Przejdź do wiersza
goto-hint = Kursor znajduje się w wierszu { $line } z { $total }.
goto-placeholder = Wiersz lub wiersz:kolumna
goto-invalid = Wpisz dodatni numer wiersza lub wiersz:kolumna.

search-find-placeholder = Znajdź
search-replace-placeholder = Zamień
search-no-results = Brak wyników
search-invalid-regex = Nieprawidłowe wyrażenie regularne
search-match-of = { $current } z { $total }
search-results-count =
    { $count ->
        [one] { $count } wynik
        [few] { $count } wyniki
        [many] { $count } wyników
       *[other] { $count } wyników
    }

status-line-col = Wrs { $line }, Kol { $col }
status-spaces = Spacje: { $width }
status-tabs = Tabulatory: { $width }
status-zoom = { $percent }%

prefs-title = Preferencje
prefs-page-editor = Edytor
prefs-section-font = Czcionka
prefs-font-family = Czcionka edytora
prefs-font-family-subtitle = Czcionka o stałej szerokości używana w widoku tekstu
prefs-font-size = Rozmiar czcionki
prefs-font-size-subtitle = Podstawowy rozmiar tekstu w punktach
prefs-section-display = Wyświetlanie
prefs-show-line-numbers = Pokaż numery wierszy
prefs-highlight-current-line = Wyróżnij bieżący wiersz
prefs-wrap-text = Zawijaj tekst
prefs-shade-alternate-lines = Cieniuj co drugi wiersz
prefs-section-indentation = Wcięcia
prefs-tab-width = Szerokość tabulatora
prefs-insert-spaces = Wstawiaj spacje zamiast tabulatorów
prefs-insert-spaces-subtitle = Pliki Makefile zawsze używają tabulatorów, ponieważ wymaga ich make
prefs-auto-indent = Automatyczne wcięcia
prefs-auto-indent-subtitle = Rozpoczynaj nowy wiersz z takim samym wcięciem jak poprzedni

shortcuts-documents = Dokumenty
shortcuts-editing = Edycja
shortcuts-view = Widok
shortcuts-general = Ogólne
shortcut-next-tab = Następny dokument
shortcut-previous-tab = Poprzedni dokument
shortcut-find-next = Następne dopasowanie
shortcut-find-previous = Poprzednie dopasowanie
shortcut-zoom-in = Powiększ
shortcut-zoom-out = Pomniejsz
shortcut-zoom-reset = Normalny rozmiar
shortcut-close-window = Zamknij okno
shortcut-quit = Zakończ
