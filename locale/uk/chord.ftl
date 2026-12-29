window-title = Текстовий редактор
about-summary = Редагування текстових файлів
translator-credits = sachesi

untitled-document = Документ без назви
editor-accessible-name = Редактор документа
empty-title = Створіть або відкрийте документ
empty-description = Створіть новий текстовий документ або відкрийте наявний файл.

action-new-document = Новий документ
action-new-window = Нове вікно
action-open = Відкрити
action-open-ellipsis = Відкрити…
action-save = Зберегти
action-save-as = Зберегти як…
action-close-tab = Закрити вкладку
action-close-others = Закрити інші вкладки
action-move-to-new-window = Перенести в нове вікно
action-reload = Перезавантажити
action-undo = Скасувати
action-redo = Повторити
action-cut = Вирізати
action-copy = Копіювати
action-paste = Вставити
action-select-all = Виділити все
action-find = Знайти
action-find-replace = Знайти й замінити
action-go-to-line = Перейти до рядка…
action-wrap-text = Переносити текст
action-show-line-numbers = Номери рядків
action-preferences = Параметри
menu-file = Файл
menu-edit = Редагування
menu-view = Перегляд
menu-window = Вікно
action-cancel = Скасувати
action-discard = Відкинути
action-discard-all = Відкинути все
action-save-all = Зберегти все
action-replace = Замінити
action-replace-all = Замінити все
action-go = Перейти
action-close-search = Закрити пошук
action-previous-match = Попередній збіг
action-next-match = Наступний збіг
action-toggle-replace = Перемкнути заміну
action-match-case = Враховувати регістр
action-whole-words = Лише цілі слова
action-regex = Регулярні вирази

dialog-open-files = Відкрити файли
dialog-filter-text = Текстові файли
dialog-filter-all = Усі файли
dialog-save-as = Зберегти як

notice-file-changed = Файл змінився на диску
notice-file-changed-unsaved = Файл змінився на диску; перезавантаження скасує ваші зміни
notice-file-deleted = Файлу більше немає на диску; збереження запише його знову
notice-lossy-utf8 = Частина цього файлу не є коректним UTF-8 і показана символами заміни; збереження запише їх як показано

error-open-file = Не вдалося відкрити «{ $name }»: { $reason }
error-save-file = Не вдалося зберегти «{ $name }»: { $reason }
error-reload-file = Не вдалося перезавантажити «{ $name }»: { $reason }
error-chooser = Помилка діалогу вибору файлів: { $reason }

alert-save-changes-title = Зберегти зміни?
alert-save-changes-single = У «{ $name }» є незбережені зміни. Якщо закрити без збереження, їх буде втрачено.
alert-save-changes-many =
    { $count ->
        [one] { $count } документ має незбережені зміни. Якщо закрити без збереження, їх буде втрачено.
        [few] { $count } документи мають незбережені зміни. Якщо закрити без збереження, їх буде втрачено.
       *[other] { $count } документів мають незбережені зміни. Якщо закрити без збереження, їх буде втрачено.
    }

alert-overwrite-title = Замінити файл на диску?
alert-overwrite-body = Файл «{ $name }» змінила інша програма після того, як його відкрили тут. Збереження замінить ці зміни.

goto-title = Перейти до рядка
goto-hint = Курсор у рядку { $line } з { $total }.
goto-placeholder = Рядок або рядок:стовпчик
goto-invalid = Введіть додатний номер рядка або рядок:стовпчик.

search-find-placeholder = Знайти
search-replace-placeholder = Замінити
search-no-results = Нічого не знайдено
search-invalid-regex = Некоректний регулярний вираз
search-match-of = { $current } з { $total }
search-results-count =
    { $count ->
        [one] { $count } результат
        [few] { $count } результати
       *[other] { $count } результатів
    }

status-line-col = Ряд { $line }, Ствп { $col }
status-spaces = Пробіли: { $width }
status-tabs = Табуляція: { $width }
status-zoom = { $percent }%

prefs-title = Параметри
prefs-page-editor = Редактор
prefs-section-font = Шрифт
prefs-font-family = Шрифт редактора
prefs-font-family-subtitle = Моноширинний шрифт для текстового поля
prefs-font-size = Розмір шрифту
prefs-font-size-subtitle = Базовий розмір тексту в пунктах
prefs-section-display = Відображення
prefs-show-line-numbers = Показувати номери рядків
prefs-highlight-current-line = Підсвічувати поточний рядок
prefs-wrap-text = Переносити текст
prefs-shade-alternate-lines = Затінювати рядки через один
prefs-section-indentation = Відступи
prefs-tab-width = Ширина табуляції
prefs-insert-spaces = Пробіли замість табуляції
prefs-insert-spaces-subtitle = У Makefile завжди вставляється табуляція, бо її потребує make
prefs-auto-indent = Автоматичний відступ
prefs-auto-indent-subtitle = Починати новий рядок із тим самим відступом, що й попередній

shortcuts-documents = Документи
shortcuts-editing = Редагування
shortcuts-view = Перегляд
shortcuts-general = Загальне
shortcut-next-tab = Наступний документ
shortcut-previous-tab = Попередній документ
shortcut-find-next = Наступний збіг
shortcut-find-previous = Попередній збіг
shortcut-zoom-in = Збільшити
shortcut-zoom-out = Зменшити
shortcut-zoom-reset = Звичайний розмір
shortcut-close-window = Закрити вікно
shortcut-quit = Вийти
