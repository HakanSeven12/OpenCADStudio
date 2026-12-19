### OpenCAD LISP & IDE — Français (fr-FR)
### Conservez les noms de commandes CAD (OCIDE, APPLOAD, LSPLIST, etc.),
### les symboles LISP et les marqueurs { $variable } sans les traduire.

## Language Selector
language-auto = Follow OpenCAD Studio / System

## Ribbon
ribbon-tab-title = OpenCAD LISP
ribbon-group-scripting = Scripts OpenCAD LISP
ribbon-tool-ide = IDE OpenCAD LISP
ribbon-tool-appload = Appload
ribbon-tool-scripts = Scripts
ribbon-tool-reload = Recharger
ribbon-tool-folder = Dossier

## Plugin Command-Line Messages
cmd-loaded = OpenCAD LISP chargé (scripts .lsp de { $scripts } dans { $dir }, { $commands } c:commands enregistrées)
cmd-reloaded = Réexécution de l'exécuteur OpenCAD LISP : scripts .lsp de { $scripts } dans { $dir }, { $commands } nouvelles c:commands enregistrées
cmd-reload-failed = Échec de la relecture du répertoire des scripts : { $error }
cmd-scripts-dir = Répertoire des scripts : { $dir }
cmd-opening-ide = Ouverture de l’IDE OpenCAD LISP (OCIDE)...
cmd-usage-lsprun = Utilisation : LSPRUN <lisp_code> ou (commande ...)
cmd-usage-lsp = Utilisation : LSP <script_name_or_file> ou APPLOAD [<path>]
cmd-registered-commands = Commandes OpenCAD LISP enregistrées ({ $count }) :
cmd-no-scripts-found = Aucun fichier OpenCAD LISP (.lsp) trouvé dans { $dir }
cmd-available-scripts = Fichiers OpenCAD LISP (.lsp) disponibles ({ $count }) :
cmd-no-errors = Aucune erreur OpenCAD LISP n'a été enregistrée dans cette session.
cmd-last-error-title = Dernière erreur OpenCAD LISP
cmd-python-shelved = La prise en charge de Python est actuellement suspendue. Utilisez OpenCAD LISP (LSP, APPLOAD, LSPRUN ou des expressions S directes).

## APPLOAD Dialog
appload-title = Charger/Décharger des applications (APPLOAD)
appload-btn-ok = OK
appload-btn-cancel = Annuler
appload-filter-lisp = Fichiers LISP OpenCAD (*.lsp ; *.lisp)
appload-section-load = Charger dans le dessin actuel
appload-label-load-file = Fichier LISP OpenCAD à charger :
appload-checkbox-add-startup = Ajouter également ce fichier aux scripts de démarrage (chargement automatique dans chaque dessin)
appload-section-startup = Scripts de démarrage (chargés automatiquement à chaque nouveau dessin)
appload-label-pick-startup = Choisissez un script à ajouter aux scripts de démarrage :
appload-info-auto-add = Les scripts sélectionnés ci-dessus sont automatiquement ajoutés à la liste ci-dessous.
appload-table-remembered = Scripts de démarrage mémorisés :
appload-col-path = Chemin des fichiers chargés automatiquement
appload-status-added = Ajout de "{ $file }" aux scripts de démarrage.
appload-status-removed = Suppression de "{ $file }" des scripts de démarrage.
appload-err-not-found = APPLOAD : script de démarrage introuvable : { $path }
appload-err-load-failed = Erreur de chargement OpenCAD LISP dans { $path } : { $error }
appload-err-save-failed = APPLOAD : Échec de l'enregistrement des scripts de démarrage : { $error }
appload-info-updated = { $count ->
    [one] APPLOAD : Scripts de démarrage mis à jour ({ $count } fichier mémorisé).
   *[other] APPLOAD : Scripts de démarrage mis à jour ({ $count } fichiers mémorisés).
}

## OCIDE Window & Welcome
ide-window-title = Environnement de développement intégré OpenCAD LISP (OCIDE) - { $tab }
ide-welcome = === Environnement de développement intégré OpenCAD LISP (OCIDE) ===
    Saisissez du code OpenCAD LISP ci-dessus, puis cliquez sur "Charger le script" (F5) ou "Charger la sélection" (F8).
    Utilisez la ligne de saisie REPL ci-dessous pour l'évaluation interactive du code OpenCAD LISP.

## OCIDE Menu Bar
menu-file = Fichier
menu-file-new = Nouveau
menu-file-open = Ouvrir...
menu-file-save = Enregistrer
menu-file-save-as = Enregistrer sous...
menu-file-import-dcl-dialog = Importer DCL en tant que boîte de dialogue...
menu-file-import-dcl-panel = Importer DCL en tant que panneau...
menu-file-close = Fermer
menu-edit = Édition
menu-edit-undo = Annuler
menu-edit-redo = Rétablir
menu-edit-find = Rechercher...
menu-edit-format = Format
menu-sidebars = Barres latérales
menu-sidebars-variables = Variables
menu-sidebars-function-list = Liste des fonctions λ

## OCIDE Toolbar
toolbar-continue-tip = Continuer (F5)
toolbar-step-over-tip = Passer à l'instruction suivante (F10)
toolbar-step-into-tip = Entrer dans la fonction (F11)
toolbar-step-out-tip = Sortir de la fonction (Maj+F11)
toolbar-restart-tip = Redémarrer (Ctrl+Maj+F5)
toolbar-restart-rerun-tip = Redémarrer / Relancer (Ctrl+Maj+F5)
toolbar-stop-tip = Arrêter (Maj+F5)
toolbar-debugging-badge = ● DÉBOGAGE
toolbar-load-script-tip = Charger le script (F5)
toolbar-load-selection-tip = Charger la sélection (F8)
toolbar-start-debugging-tip = Démarrer le débogage
toolbar-new = Nouveau
toolbar-new-tab-tip = Nouvel onglet de script
toolbar-clear-output = Effacer la sortie
toolbar-clear-output-tip = Effacer la console de sortie
toolbar-switch-to-cad = Basculer vers la CAO
toolbar-transparency-tip = Activer/désactiver la transparence de la fenêtre
toolbar-settings = Paramètres
toolbar-settings-tip = Ouvrir les paramètres de l'IDE
toolbar-help = Aide
toolbar-help-tip = Aide et tutoriels

## Editor, Context Menu & Autocomplete
editor-no-open-file = Aucun fichier ouvert
editor-no-active-file = Aucun fichier actif
ctx-copy = Copier (Ctrl+C)
ctx-paste = Coller (Ctrl+V)
ctx-find = Rechercher (Ctrl+F)
ctx-replace = Remplacer (Ctrl+H)
ctx-format-selection = Mettre en forme la sélection (Ctrl+Maj+F)
ctx-format-document = Mettre en forme le document (Maj+Alt+F)
ctx-add-watch = Ajouter à la liste de surveillance (Maj+F9)
ctx-add-watch-ident = Ajouter à la liste de surveillance : '{ $ident }' (Maj+F9)
ctx-toggle-bp-preview = Activer/désactiver le point d'arrêt : { $preview } (F9)
ctx-toggle-bp-line = Activer/désactiver le point d'arrêt (Ligne { $line }, F9)
autocomplete-custom = Personnalisé
autocomplete-navigate = ↑/↓ Naviguer
autocomplete-complete = Compléter avec la touche Tab

## Find & Replace Overlay
find-placeholder = Rechercher...
find-replace-placeholder = Remplacer par...
find-no-results = Aucun résultat
find-match-of = { $current } sur { $total }
find-match-count = { $count ->
    [one] { $count } occurrence
   *[other] { $count } occurrences
}
find-btn-replace = Remplacer
find-btn-all = Tout

## Status Bar
status-paused-span = ▶ EN PAUSE à la ligne { $line }, colonne { $col } { $expr }  |  F5 : Continuer  |  F10 : Passer  |  F11 : Entrer  |  Maj+F11 : Sortir  |  Maj+F5 : Arrêt  |  { $count ->
    [one] { $count } point d'arrêt
   *[other] { $count } points d'arrêt
}
status-paused-line = ▶ EN PAUSE à la ligne { $line }  |  F5 : Continuer  |  F10 : Passer par-dessus  |  F11 : Entrer dans la fonction  |  Maj+F11 : Sortir de la fonction  |  Maj+F5 : Arrêter  |  { $count ->
    [one] { $count } point d'arrêt
   *[other] { $count } points d'arrêt
}
status-debugging-active = 🐞 DÉBOGAGE actif  |  { $count ->
    [one] { $count } point d'arrêt
   *[other] { $count } points d'arrêt
} (F9: Toggle BP)
status-breakpoints-list = Points d'arrêt : [{ $list }]
status-no-breakpoints = Aucun point d'arrêt
status-ready = Lg { $line }, Col { $col }  |  { $lines ->
    [one] { $lines } ligne
   *[other] { $lines } lignes
}  |  { $bps }  |  OpenCAD LISP  |  F5: Run, F9: Breakpoint, Shift+Alt+F: Format

## Console & REPL
console-title = Console / Sortie
console-repl-hint = REPL LISP interactif d'OpenCAD (Appuyez sur Entrée pour exécuter, Ctrl+Entrée pour passer à la ligne)
repl-placeholder-lisp = Code / expression LISP d'OpenCAD (par ex. (+ 1 2) ou (getpoint) - Appuyez sur Entrée pour exécuter, Ctrl+Entrée pour passer à la ligne)...
repl-placeholder-python = Code / expression Python (Appuyez sur Entrée pour exécuter, Ctrl+Entrée pour passer à la ligne suivante)...
repl-btn-run = Exécuter
repl-btn-run-lisp-tip = Exécuter le code OpenCAD LISP (Appuyez sur Entrée pour exécuter, Ctrl+Entrée pour passer à la ligne suivante)
repl-btn-run-python-tip = Exécuter le code Python (Appuyez sur Entrée pour exécuter, Ctrl+Entrée pour passer à la ligne suivante)
repl-btn-clear = Effacer
repl-btn-clear-tip = Effacer la saisie REPL

## Debug Inspector Drawer
debug-inspector-title = Inspecteur de débogage
debug-watch-title = Expressions surveillées
debug-col-expression = Expression
debug-col-value = Valeur
debug-btn-clear = Effacer
debug-watch-empty = Aucune expression surveillée (clic droit ou Maj+F9 sur une variable)
debug-not-in-scope = <not in scope>
debug-not-debugging = <not debugging>
debug-locals-title = Variables locales
debug-col-name = Nom
debug-col-type = Type
debug-locals-empty-debugging = Aucune variable locale dans la trame
debug-locals-empty-idle = Lancez le débogage pour inspecter les variables
debug-stack-title = Pile d'appels
debug-col-function = Fonction
debug-col-line = Ligne
debug-col-file = Fichier
debug-stack-empty-debugging = Pile d'appels vide
debug-stack-empty-idle = Aucune pile d'appels active
debug-breakpoints-title = Points d'arrêt
debug-breakpoints-empty = Aucun point d'arrêt défini (Appuyez sur F9 sur '(' ou S-expr)

## API Reference Drawer
api-drawer-title = λ Liste et référence des fonctions LISP d'OpenCAD
api-search-placeholder = Rechercher dans les API LISP et DXF d'OpenCAD...
api-btn-insert = + Insérer
api-active-prefix = λ Actif : { $name }
api-active-none = Enveloppe active : (Aucune au niveau du curseur)

## Settings Dialog
settings-title = ⚙ Paramètres de l'IDE
settings-btn-done = Terminé
settings-tab-general = ⚙ Généralités et débogueur
settings-tab-editor = 🎨 Éditeur, police et syntaxe
settings-tab-formatting = 📐 Mise en forme OpenCAD LISP
settings-language-title = Langue de l'interface
settings-language-label = Langue :
settings-language-note = Les modifications s’appliquent immédiatement à OCIDE. Redémarrez OpenCAD Studio pour actualiser les libellés du ruban.
settings-bp-color-title = Couleur de la ligne de point d’arrêt
settings-exec-color-title = Couleur de la ligne d’exécution actuelle
settings-transparency-label = Niveau de transparence :
settings-debugger-automation-title = Automatisation du débogueur
settings-auto-transparency = Rendre automatiquement l'IDE transparent lors du débogage (et le rétablir une fois terminé)
settings-scripts-dir-title = Emplacement par défaut des scripts
settings-btn-browse = 📂 Parcourir...
settings-btn-reset = ↺ Réinitialiser
settings-backup-title = Sauvegarde et restauration des paramètres
settings-backup-note = Enregistrez une copie de vos paramètres OCIDE dans n'importe quel dossier, ou chargez une sauvegarde précédemment enregistrée.
settings-btn-backup = 💾 Sauvegarder les paramètres...
settings-btn-load-backup = 📂 Charger les paramètres...
settings-backup-saved = Paramètres sauvegardés dans { $path }
settings-backup-save-failed = Échec de la sauvegarde des paramètres ({ $path }) : { $error }
settings-backup-loaded = Paramètres chargés depuis { $path }
settings-backup-load-failed = Échec du chargement des paramètres ({ $path }) : { $error }
dialog-title-backup-settings = Sauvegarder les paramètres OCIDE
dialog-title-load-settings = Charger la sauvegarde des paramètres OCIDE
dialog-filter-json = Paramètres JSON (*.json)
settings-editor-font-label = Police de l'éditeur :
settings-font-size-label = Taille :
settings-btn-default-font = ↺ Police par défaut
settings-theme-label = Thème :
settings-theme-new-placeholder = Nom du nouveau thème...
settings-btn-save = 💾 Enregistrer
settings-btn-reset-defaults = ↺ Réinitialiser tous les paramètres par défaut
settings-syntax-elements-title = Éléments de syntaxe
settings-syntax-bg = Arrière-plan de l'éditeur
settings-syntax-default-text = Texte par défaut
settings-syntax-comments = Commentaires (;)
settings-syntax-comments-short = Commentaires
settings-syntax-strings = Chaînes de caractères ("...")
settings-syntax-strings-short = Chaînes
settings-syntax-keywords = Mots-clés et formes
settings-syntax-native-funcs = Fonctions natives
settings-syntax-custom-funcs = Fonctions personnalisées
settings-syntax-user-custom-funcs = Fonctions personnalisées par l'utilisateur
settings-syntax-numbers = Nombres
settings-syntax-parens = Parenthèses ()
settings-syntax-parens-short = Parenthèses
settings-adjust-color = Ajuster la couleur : { $target }
settings-hex-label = Hexadécimal :
settings-btn-apply = Appliquer
settings-quick-palette = Palette rapide :
settings-custom-funcs-empty = Aucune fonction personnalisée n’a encore été ajoutée.
settings-custom-funcs-placeholder = Nom de la nouvelle fonction...
settings-btn-add = + Ajouter
settings-btn-remove = − Supprimer
settings-custom-funcs-selected = Sélectionné : { $name }
settings-custom-funcs-select-hint = Sélectionnez un élément dans la liste pour le supprimer
settings-color-mode-label = Mode couleur :
settings-color-mode-native = Identique au mode natif
settings-color-mode-dedicated = Couleur personnalisée dédiée
settings-manage-func-names = Gérer les noms de fonctions :
settings-live-preview-title = Aperçu syntaxique en temps réel
settings-formatting-title = Directives de mise en forme OpenCAD LISP
settings-formatting-subtitle = Configurez les règles d'indentation automatique, de casse des symboles et d'alignement conformément aux spécifications LISP classiques et aux normes CAO.
settings-indent-label = Taille de l'indentation :
settings-indent-2 = 2 espaces (par défaut)
settings-indent-3 = 3 espaces
settings-indent-4 = 4 espaces
settings-reflow-label = Réorganisation structurelle : déplacer les expressions d'une ligne à l'autre (coupures et jonctions classiques de LISP)
settings-reflow-note = Développe les corps des fonctions `defun`, les blocs `progn`, les boucles `while`/`repeat`, les `setq` à paires multiples et les clauses `cond` sur des lignes distinctes ; condense les atomes et parenthèses fragmentés en une seule ligne.
settings-downcase-label = Convertit les mots-clés et fonctions intégrés en minuscules (defun, setq, getpoint, princ, etc.)
settings-downcase-note = Normalise les mots-clés du langage et les fonctions intégrées en minuscules, et les constantes booléennes en T et nil, tout en conservant la casse d'origine pour les variables utilisateur et les chaînes de caractères.
settings-wide-label = Style Wide : aligne les arguments d’appel de fonction sur plusieurs lignes sous le premier argument
settings-wide-note = Pour les appels de fonction classiques tels que (command "_.LINE" ...) ou (strcat ...), les lignes suivantes s’alignent verticalement sous le premier argument de la ligne 1.
settings-align-setq-label = Aligner les paires variable-valeur dans les blocs (setq ...)
settings-align-setq-note = Dans les affectations (setq ...) sur plusieurs lignes, les noms de variables suivants s'alignent verticalement sous la première variable.
settings-shortcuts-title = Raccourcis clavier et contextuels :
settings-shortcut-format-doc-label = • Mettre en forme l’ensemble du document :
settings-shortcut-format-doc-keys = Maj+Alt+F  ou  Ctrl+Alt+F (par défaut)
settings-shortcut-format-sel-label = • Mettre en forme la sélection :
settings-shortcut-format-sel-keys = Ctrl+Maj+F  ou  Clic droit → Mettre en forme la sélection
settings-shortcut-smart-enter-label = • Indentation intelligente à la touche Entrée :
settings-shortcut-smart-enter-desc = La touche Entrée calcule automatiquement l'indentation selon les règles en vigueur
settings-shortcut-comments-label = • Commentaires :
settings-shortcut-comments-desc = ;;; reste à la colonne 0  |  ;; s'aligne sur le bloc de code
settings-btn-format-now = ⚡ Formater le document actif maintenant

## Save Confirmation Dialog
save-dialog-title = 💾 Modifications non enregistrées
save-dialog-prompt-single = Voulez-vous enregistrer les modifications apportées à « { $file } » ?
save-dialog-prompt-multi = Voulez-vous enregistrer les modifications apportées à { $count } fichiers avant de fermer ?
save-dialog-warning = Vos modifications seront perdues si vous ne les enregistrez pas.
save-dialog-btn-save = Enregistrer
save-dialog-btn-dont-save = Ne pas enregistrer
save-dialog-btn-cancel = Annuler

## Find & Replace Tooltips
find-toggle-replace-tip = Activer/désactiver le remplacement
find-prev-tip = Résultat précédent (Maj+F3)
find-next-tip = Résultat suivant (F3)
find-case-tip = Recherche sensible à la casse
find-word-tip = Recherche du mot entier
find-close-tip = Fermer (Échap)

## OCIDE File Dialog Filters & Console Status Messages
dialog-filter-lisp = Routine LISP OpenCAD (*.lsp, *.lisp)
dialog-filter-dcl = Langage de contrôle des boîtes de dialogue (*.dcl)
dialog-filter-all = Tous les fichiers (*.*)
console-debug-paused = [DEBUG] Mise en pause à { $file }:{ $line }: { $col }
console-debug-paused-expr = [DEBUG] Mise en pause à { $file }:{ $line }:{ $col } -> { $expr }
console-debug-finished = [DEBUG] Exécution terminée.
console-debug-error = [DEBUG ERROR] { $error }
console-cad-selection = { $count ->
    [one] [Sélection CAO] { $count } entité sélectionnée : { $handles }
   *[other] [Sélection CAO] { $count } entités sélectionnées : { $handles }
}
console-ide-opened = [IDE] Ouverture de { $path }
console-ide-saved = [IDE] Enregistrement de { $file }
console-repl-mode-switched = [Mode REPL basculé vers { $mode }]
console-cleared = === Console effacée ===
console-loading-script = --- Chargement du script : { $file } ---
console-help-open-failed = Impossible d'ouvrir la page d'aide : { $error }

## Settings Color Swatch Tooltips
color-dark-red-default = Rouge foncé (par défaut)
color-crimson = Cramoisi
color-burgundy = Bordeaux
color-purple = Violet
color-orange = Orange
color-navy-blue = Bleu marine
color-charcoal = Anthracite
color-teal = Bleu sarcelle
color-green-default = Vert (Par défaut)
color-emerald = Émeraude
color-lime = Citron vert
color-yellow-gold = Jaune / Or
color-cyan = Cyan
color-sky-blue = Bleu ciel
color-mocha-default = Mocha par défaut (Base16)
color-pure-white = Blanc pur (#FFFFFF)
color-soft-cream = Crème douce (#F8F8F2)
color-light-gray = Gris clair (#D0C8C6)
color-muted-gray = Gris doux (#839496)
color-charcoal-hex = Charbon (#272822)
color-mocha-bg = Fond moka (#202225)
color-pure-black = Noir pur (#000000)
color-solarized-dark = Solarized foncé (#002B36)
color-red-coral = Rouge / Corail (#FF5555)
color-orange-hex = Orange (#FFB86C)
color-gold-yellow = Or / Jaune (#F1FA8C)
color-emerald-green = Vert émeraude (#50FA7B)
color-cyan-teal = Cyan / Bleu sarcelle (#8BE9FD)
color-classic-blue = Bleu classique (#0000FF)
color-navy-hex = Bleu marine (#000080)
color-sky-blue-hex = Bleu ciel (#82AAFF)
color-purple-lavender = Violet / Lavande (#BD93F9)
color-magenta = Magenta (#FF79C6)
color-classic-purple = Violet classique (#800080)
color-sienna-brown = Brun sienne (#A0522D)

## Experimental Notice Dialog
experimental-notice-title = Avis concernant le plugin expérimental
experimental-notice-heading = ⚠ OpenCAD LISP est encore en phase expérimentale
experimental-notice-body = Ce plugin est encore en phase expérimentale et en cours de développement actif. Vous rencontrerez probablement des fonctions ou des commandes LISP qui ne fonctionnent pas encore correctement. Si vous en trouvez une, veuillez ouvrir un ticket dans le dépôt afin qu'elle puisse être corrigée.
experimental-notice-issues-label = Ouvrir un ticket sur GitHub :
experimental-notice-btn-dismiss = Fermer
