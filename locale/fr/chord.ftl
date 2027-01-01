window-title = Éditeur de texte
about-summary = Modifier des fichiers texte
translator-credits = sachesi

untitled-document = Document sans titre
editor-accessible-name = Éditeur de document
empty-title = Créer ou ouvrir un document
empty-description = Créez un nouveau document texte ou ouvrez un fichier existant.

action-new-document = Nouveau document
action-new-window = Nouvelle fenêtre
action-open = Ouvrir
action-open-ellipsis = Ouvrir…
action-save = Enregistrer
action-save-as = Enregistrer sous…
action-close-tab = Fermer l’onglet
action-close-others = Fermer les autres onglets
action-move-to-new-window = Déplacer dans une nouvelle fenêtre
action-reload = Recharger
action-undo = Annuler
action-redo = Rétablir
action-cut = Couper
action-copy = Copier
action-paste = Coller
action-select-all = Tout sélectionner
action-find = Rechercher
action-find-replace = Rechercher et remplacer
action-go-to-line = Aller à la ligne…
action-wrap-text = Retour à la ligne
action-show-line-numbers = Afficher les numéros de ligne
action-preferences = Préférences
menu-file = Fichier
menu-edit = Édition
menu-view = Affichage
menu-window = Fenêtre
action-cancel = Annuler
action-discard = Ignorer
action-discard-all = Tout ignorer
action-save-all = Tout enregistrer
action-replace = Remplacer
action-replace-all = Tout remplacer
action-go = Aller
action-close-search = Fermer la recherche
action-previous-match = Occurrence précédente
action-next-match = Occurrence suivante
action-toggle-replace = Afficher ou masquer le remplacement
action-match-case = Respecter la casse
action-whole-words = Mots entiers
action-regex = Expressions régulières

dialog-open-files = Ouvrir des fichiers
dialog-filter-text = Fichiers texte
dialog-filter-all = Tous les fichiers
dialog-save-as = Enregistrer sous

notice-file-changed = Le fichier a été modifié sur le disque
notice-file-changed-unsaved = Le fichier a été modifié sur le disque ; le rechargement annulera vos modifications
notice-file-deleted = Le fichier n’existe plus sur le disque ; l’enregistrement le recréera
notice-lossy-utf8 = Certaines parties de ce fichier ne sont pas en UTF-8 valide et affichent des caractères de remplacement ; l’enregistrement les écrira tels qu’affichés

error-open-file = Impossible d’ouvrir « { $name } » : { $reason }
error-save-file = Impossible d’enregistrer « { $name } » : { $reason }
error-reload-file = Impossible de recharger « { $name } » : { $reason }
error-chooser = Échec du sélecteur de fichiers : { $reason }

alert-save-changes-title = Enregistrer les modifications ?
alert-save-changes-single = « { $name } » contient des modifications non enregistrées. Fermer sans enregistrer les perdra.
alert-save-changes-many =
    { $count ->
        [one] { $count } document contient des modifications non enregistrées. Fermer sans enregistrer les perdra.
       *[other] { $count } documents contiennent des modifications non enregistrées. Fermer sans enregistrer les perdra.
    }

alert-overwrite-title = Remplacer le fichier sur le disque ?
alert-overwrite-body = « { $name } » a été modifié par un autre programme après son ouverture ici. L’enregistrement remplacera ces modifications.

goto-title = Aller à la ligne
goto-hint = Le curseur est à la ligne { $line } sur { $total }.
goto-placeholder = Ligne ou ligne:colonne
goto-invalid = Saisissez un numéro de ligne positif ou ligne:colonne.

search-find-placeholder = Rechercher
search-replace-placeholder = Remplacer
search-no-results = Aucun résultat
search-invalid-regex = Expression régulière invalide
search-match-of = { $current } sur { $total }
search-results-count =
    { $count ->
        [one] { $count } résultat
       *[other] { $count } résultats
    }

status-line-col = Ln { $line }, Col { $col }
status-spaces = Espaces : { $width }
status-tabs = Tabulations : { $width }
status-zoom = { $percent } %

prefs-title = Préférences
prefs-page-editor = Éditeur
prefs-section-font = Police
prefs-font-family = Police de l’éditeur
prefs-font-family-subtitle = Police à chasse fixe utilisée dans la vue texte
prefs-font-size = Taille de police
prefs-font-size-subtitle = Taille de base du texte en points
prefs-section-display = Affichage
prefs-show-line-numbers = Afficher les numéros de ligne
prefs-highlight-current-line = Mettre en évidence la ligne actuelle
prefs-wrap-text = Retour à la ligne
prefs-shade-alternate-lines = Griser une ligne sur deux
prefs-section-indentation = Indentation
prefs-tab-width = Largeur de tabulation
prefs-insert-spaces = Insérer des espaces au lieu de tabulations
prefs-insert-spaces-subtitle = Les fichiers Makefile utilisent toujours des tabulations, car make l’exige
prefs-auto-indent = Indentation automatique
prefs-auto-indent-subtitle = Commencer une nouvelle ligne avec la même indentation que la précédente

shortcuts-documents = Documents
shortcuts-editing = Édition
shortcuts-view = Affichage
shortcuts-general = Général
shortcut-next-tab = Document suivant
shortcut-previous-tab = Document précédent
shortcut-find-next = Occurrence suivante
shortcut-find-previous = Occurrence précédente
shortcut-zoom-in = Zoom avant
shortcut-zoom-out = Zoom arrière
shortcut-zoom-reset = Taille normale
shortcut-close-window = Fermer la fenêtre
shortcut-quit = Quitter
