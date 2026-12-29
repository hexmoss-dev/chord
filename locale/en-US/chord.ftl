window-title = Text Editor
about-summary = Edit text files
translator-credits = translator-credits

untitled-document = Untitled Document
editor-accessible-name = Document Editor
empty-title = Start or Open a Document
empty-description = Create a new text document or open an existing file.

action-new-document = New Document
action-new-window = New Window
action-open = Open
action-open-ellipsis = Open…
action-save = Save
action-save-as = Save As…
action-close-tab = Close Tab
action-close-others = Close Other Tabs
action-move-to-new-window = Move to New Window
action-reload = Reload
action-undo = Undo
action-redo = Redo
action-cut = Cut
action-copy = Copy
action-paste = Paste
action-select-all = Select All
action-find = Find
action-find-replace = Find and Replace
action-go-to-line = Go to Line…
action-wrap-text = Wrap Text
action-show-line-numbers = Show Line Numbers
action-preferences = Preferences
menu-file = File
menu-edit = Edit
menu-view = View
menu-window = Window
action-cancel = Cancel
action-discard = Discard
action-discard-all = Discard All
action-save-all = Save All
action-replace = Replace
action-replace-all = Replace All
action-go = Go
action-close-search = Close Search
action-previous-match = Previous Match
action-next-match = Next Match
action-toggle-replace = Toggle Replace
action-match-case = Match Case
action-whole-words = Match Whole Words
action-regex = Regular Expressions

dialog-open-files = Open Files
dialog-filter-text = Text Files
dialog-filter-all = All Files
dialog-save-as = Save As

notice-file-changed = The file changed on disk
notice-file-changed-unsaved = The file changed on disk; reloading discards your changes
notice-file-deleted = The file is no longer on disk; saving writes it again
notice-lossy-utf8 = Parts of this file are not valid UTF-8 and show replacement characters; saving writes them as shown

error-open-file = Could not open “{ $name }”: { $reason }
error-save-file = Could not save “{ $name }”: { $reason }
error-reload-file = Could not reload “{ $name }”: { $reason }
error-chooser = File chooser failed: { $reason }

alert-save-changes-title = Save Changes?
alert-save-changes-single = “{ $name }” has changes that are not saved. Closing without saving loses them.
alert-save-changes-many =
    { $count ->
        [one] { $count } document has changes that are not saved. Closing without saving loses them.
       *[other] { $count } documents have changes that are not saved. Closing without saving loses them.
    }

alert-overwrite-title = Replace the File on Disk?
alert-overwrite-body = “{ $name }” was changed by another program after it was opened here. Saving replaces those changes.

goto-title = Go to Line
goto-hint = The cursor is on line { $line } of { $total }.
goto-placeholder = Line or line:column
goto-invalid = Enter a positive line number, or line:column.

search-find-placeholder = Find
search-replace-placeholder = Replace
search-no-results = No results
search-invalid-regex = Invalid regex
search-match-of = { $current } of { $total }
search-results-count =
    { $count ->
        [one] { $count } result
       *[other] { $count } results
    }

status-line-col = Ln { $line }, Col { $col }
status-spaces = Spaces: { $width }
status-tabs = Tabs: { $width }
status-zoom = { $percent }%

prefs-title = Preferences
prefs-page-editor = Editor
prefs-section-font = Font
prefs-font-family = Editor Font
prefs-font-family-subtitle = Monospace font used in the text view
prefs-font-size = Font Size
prefs-font-size-subtitle = Base text size in points
prefs-section-display = Display
prefs-show-line-numbers = Show Line Numbers
prefs-highlight-current-line = Highlight Current Line
prefs-wrap-text = Wrap Text
prefs-shade-alternate-lines = Shade Alternate Lines
prefs-section-indentation = Indentation
prefs-tab-width = Tab Width
prefs-insert-spaces = Insert Spaces Instead of Tabs
prefs-insert-spaces-subtitle = Makefiles always use tabs, since make requires them
prefs-auto-indent = Automatic Indentation
prefs-auto-indent-subtitle = Start a new line with the same indentation as the one before it

shortcuts-documents = Documents
shortcuts-editing = Editing
shortcuts-view = View
shortcuts-general = General
shortcut-next-tab = Next Document
shortcut-previous-tab = Previous Document
shortcut-find-next = Next Match
shortcut-find-previous = Previous Match
shortcut-zoom-in = Zoom In
shortcut-zoom-out = Zoom Out
shortcut-zoom-reset = Normal Size
shortcut-close-window = Close Window
shortcut-quit = Quit
