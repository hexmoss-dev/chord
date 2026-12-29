window-title = Текстовый редактор
about-summary = Редактирование текстовых файлов
translator-credits = sachesi

untitled-document = Документ без названия
editor-accessible-name = Редактор документа
empty-title = Создайте или откройте документ
empty-description = Создайте новый текстовый документ или откройте существующий файл.

action-new-document = Новый документ
action-new-window = Новое окно
action-open = Открыть
action-open-ellipsis = Открыть…
action-save = Сохранить
action-save-as = Сохранить как…
action-close-tab = Закрыть вкладку
action-close-others = Закрыть другие вкладки
action-move-to-new-window = Перенести в новое окно
action-reload = Перезагрузить
action-undo = Отменить
action-redo = Повторить
action-cut = Вырезать
action-copy = Копировать
action-paste = Вставить
action-select-all = Выделить всё
action-find = Найти
action-find-replace = Найти и заменить
action-go-to-line = Перейти к строке…
action-wrap-text = Переносить текст
action-show-line-numbers = Показывать номера строк
action-preferences = Параметры
menu-file = Файл
menu-edit = Правка
menu-view = Вид
menu-window = Окно
action-cancel = Отмена
action-discard = Не сохранять
action-discard-all = Не сохранять все
action-save-all = Сохранить все
action-replace = Заменить
action-replace-all = Заменить все
action-go = Перейти
action-close-search = Закрыть поиск
action-previous-match = Предыдущее совпадение
action-next-match = Следующее совпадение
action-toggle-replace = Переключить замену
action-match-case = Учитывать регистр
action-whole-words = Только целые слова
action-regex = Регулярные выражения

dialog-open-files = Открыть файлы
dialog-filter-text = Текстовые файлы
dialog-filter-all = Все файлы
dialog-save-as = Сохранить как

notice-file-changed = Файл изменён на диске
notice-file-changed-unsaved = Файл изменён на диске; перезагрузка отменит ваши изменения
notice-file-deleted = Файла больше нет на диске; сохранение запишет его снова
notice-lossy-utf8 = Часть этого файла не является корректным UTF-8 и показана символами замены; сохранение запишет их как показано

error-open-file = Не удалось открыть «{ $name }»: { $reason }
error-save-file = Не удалось сохранить «{ $name }»: { $reason }
error-reload-file = Не удалось перезагрузить «{ $name }»: { $reason }
error-chooser = Ошибка выбора файлов: { $reason }

alert-save-changes-title = Сохранить изменения?
alert-save-changes-single = В «{ $name }» есть несохранённые изменения. Закрытие без сохранения приведёт к их потере.
alert-save-changes-many =
    { $count ->
        [one] { $count } документ содержит несохранённые изменения. Закрытие без сохранения приведёт к их потере.
        [few] { $count } документа содержат несохранённые изменения. Закрытие без сохранения приведёт к их потере.
       *[other] { $count } документов содержат несохранённые изменения. Закрытие без сохранения приведёт к их потере.
    }

alert-overwrite-title = Заменить файл на диске?
alert-overwrite-body = Файл «{ $name }» был изменён другой программой после открытия здесь. Сохранение заменит эти изменения.

goto-title = Перейти к строке
goto-hint = Курсор на строке { $line } из { $total }.
goto-placeholder = Строка или строка:столбец
goto-invalid = Введите положительный номер строки или строка:столбец.

search-find-placeholder = Найти
search-replace-placeholder = Заменить
search-no-results = Ничего не найдено
search-invalid-regex = Некорректное регулярное выражение
search-match-of = { $current } из { $total }
search-results-count =
    { $count ->
        [one] { $count } результат
        [few] { $count } результата
       *[other] { $count } результатов
    }

status-line-col = Стр { $line }, Стб { $col }
status-spaces = Пробелы: { $width }
status-tabs = Табуляция: { $width }
status-zoom = { $percent }%

prefs-title = Параметры
prefs-page-editor = Редактор
prefs-section-font = Шрифт
prefs-font-family = Шрифт редактора
prefs-font-family-subtitle = Моноширинный шрифт для текстового поля
prefs-font-size = Размер шрифта
prefs-font-size-subtitle = Базовый размер текста в пунктах
prefs-section-display = Отображение
prefs-show-line-numbers = Показывать номера строк
prefs-highlight-current-line = Подсвечивать текущую строку
prefs-wrap-text = Переносить текст
prefs-shade-alternate-lines = Чередовать заливку строк
prefs-section-indentation = Отступы
prefs-tab-width = Ширина табуляции
prefs-insert-spaces = Пробелы вместо табуляции
prefs-insert-spaces-subtitle = В Makefile всегда используется табуляция, так как её требует make
prefs-auto-indent = Автоматический отступ
prefs-auto-indent-subtitle = Начинать новую строку с тем же отступом, что и предыдущая

shortcuts-documents = Документы
shortcuts-editing = Редактирование
shortcuts-view = Вид
shortcuts-general = Общие
shortcut-next-tab = Следующий документ
shortcut-previous-tab = Предыдущий документ
shortcut-find-next = Следующее совпадение
shortcut-find-previous = Предыдущее совпадение
shortcut-zoom-in = Увеличить
shortcut-zoom-out = Уменьшить
shortcut-zoom-reset = Обычный размер
shortcut-close-window = Закрыть окно
shortcut-quit = Выйти
