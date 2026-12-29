# Using Chord

## Opening files and windows

```bash
chord [FILE…]                # open files in the running window
chord --new-window [FILE…]   # open an independent window (-w for short)
chord --version              # print version and exit
```

Running `chord` while another instance is open forwards files to the running window, and a file that is already open in any window is brought forward instead of opening a second copy. Passing a path that does not exist yet opens an empty tab and creates the file on save. Dragging files from a file manager onto a Chord window opens them as tabs.

## Tabs

Documents open in tabs with unsaved-change indicators. Closing a modified tab or window prompts to cancel, discard changes, or save.

Right-clicking a tab opens a menu to move it to a new window, close other tabs, or close the tab. Dragging a tab reorders it within the window, moves it onto another Chord window's tab bar, or detaches it into a new independent window when dragged outside the bar.

## Editing and syntax highlighting

Chord highlights syntax across common programming and configuration languages using `syntect`, following the desktop light or dark style. It preserves each file's UTF-8 encoding (including UTF-8 BOM) and line endings (`LF` or `CRLF`). If a file contains bytes that are not valid UTF-8, Chord opens it with replacement characters and shows a warning banner noting that saving writes them as shown.

Makefiles always use tabs regardless of the spaces preference. Long lines wrap to the editor width by default, and word wrap can be toggled from the window menu or Preferences. The status bar displays the cursor line and column, active indentation (`Spaces` or `Tabs` and width), and current zoom percentage.

## Find, replace, and go to line

Press `Ctrl+F` to open the search bar or `Ctrl+H` to open Find and Replace. Matches highlight as you type, with toggles for Match Case, Match Whole Words, and Regular Expressions. Step through matches with `Ctrl+G` and `Ctrl+Shift+G`, or apply Replace and Replace All.

Press `Ctrl+L` to open Go to Line, which accepts a line number (for example `42`) or a `line:column` target (for example `12:4`).

## External disk changes

When another program modifies an open file on disk, Chord displays a banner above the editor offering to reload it (warning if reloading would discard unsaved changes). If the file is deleted on disk, a banner notes that saving writes it again. Saving over an external disk change asks before overwriting.

## Preferences

Open Preferences (`Ctrl+,`) to configure the monospace editor font family, base font size (6 to 72 pt), line numbers, current-line highlight, word wrap, alternate-line shading, tab width (1 to 16), inserting spaces instead of tabs, and automatic indentation. Settings are saved in `~/.config/org.hexmoss.Chord/config.toml`.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+T` or `Ctrl+N` | New document |
| `Ctrl+O` | Open files |
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` | Save As |
| `Ctrl+W` | Close tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous document |
| `Ctrl+F` | Find |
| `Ctrl+H` | Find and Replace |
| `Ctrl+G` / `Ctrl+Shift+G` | Next / previous match |
| `Ctrl+L` | Go to Line |
| `Ctrl++`, `Ctrl+=`, `Ctrl+KP_Add` | Zoom in |
| `Ctrl+-`, `Ctrl+KP_Subtract` | Zoom out |
| `Ctrl+0`, `Ctrl+KP_0` | Reset zoom to 100% |
| `Ctrl+Shift+N` | New window |
| `Ctrl+,` | Preferences |
| `F10` | Menu bar, or window menu when no global menu is shown |
| `Ctrl+Shift+W` | Close window |
| `Ctrl+Q` | Quit |
