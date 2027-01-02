### OpenCAD LISP & IDE — Russian (ru-RU)
### Keep CAD command names (OCIDE, APPLOAD, LSPLIST, etc.), LISP symbols,
### and { $variable } placeholders untranslated.

## Language Selector
language-auto = Как в OpenCAD Studio или в системе

## Ribbon
ribbon-tab-title = OpenCAD LISP
ribbon-group-scripting = Скрипты OpenCAD LISP
ribbon-tool-ide = Редактор OpenCAD LISP
ribbon-tool-appload = Загрузка приложений
ribbon-tool-scripts = Скрипты
ribbon-tool-reload = Обновить
ribbon-tool-folder = Папка

## Plugin Command-Line Messages
cmd-loaded = OpenCAD LISP загружен. Файлов .lsp в каталоге { $dir } — { $scripts }. Зарегистрировано команд c: { $commands }.
cmd-reloaded = Интерпретатор OpenCAD LISP перезагружен. Файлов .lsp в каталоге { $dir } — { $scripts }. Новых команд c: { $commands }.
cmd-reload-failed = Не удалось перезагрузить каталог скриптов: { $error }
cmd-scripts-dir = Каталог скриптов: { $dir }
cmd-opening-ide = Открывается IDE OpenCAD LISP (OCIDE)...
cmd-usage-lsprun = Формат команды: LSPRUN <lisp_code> или (command ...)
cmd-usage-lsp = Формат команды: LSP <script_name_or_file> или APPLOAD [<path>]
cmd-registered-commands = Зарегистрированные команды OpenCAD LISP ({ $count }):
cmd-no-scripts-found = В каталоге { $dir } не найдено файлов OpenCAD LISP (.lsp)
cmd-available-scripts = Доступные файлы OpenCAD LISP (.lsp) ({ $count }):
cmd-no-errors = В этой сессии не зафиксировано ошибок OpenCAD LISP.
cmd-last-error-title = Последняя ошибка OpenCAD LISP
cmd-python-shelved = Поддержка Python временно отключена. Используйте OpenCAD LISP (LSP, APPLOAD, LSPRUN или прямые S-выражения).

## APPLOAD Dialog
appload-title = Загрузка/выгрузка приложений (APPLOAD)
appload-btn-ok = ОК
appload-btn-cancel = Отмена
appload-filter-lisp = Файлы OpenCAD LISP (*.lsp;*.lisp)
appload-section-load = Загрузить в текущий чертёж
appload-label-load-file = Файл OpenCAD LISP для загрузки:
appload-checkbox-add-startup = Добавить файл в список автозагрузки для каждого чертежа
appload-section-startup = Автозагрузка скриптов для каждого нового чертежа
appload-label-pick-startup = Выберите скрипт для автозагрузки:
appload-info-auto-add = Выбранные выше скрипты автоматически попадают в список ниже.
appload-table-remembered = Скрипты в списке автозагрузки:
appload-col-path = Путь к автозагружаемому файлу
appload-status-added = Файл «{ $file }» добавлен в список автозагрузки.
appload-status-removed = Файл «{ $file }» удалён из списка автозагрузки.
appload-err-not-found = APPLOAD: скрипт из списка автозагрузки не найден: { $path }
appload-err-load-failed = Ошибка загрузки OpenCAD LISP в { $path }: { $error }
appload-err-save-failed = APPLOAD: не удалось сохранить список автозагрузки: { $error }
appload-info-updated = { $count ->
        [one] APPLOAD: список автозагрузки обновлён ({ $count } файл).
        [few] APPLOAD: список автозагрузки обновлён ({ $count } файла).
        [many] APPLOAD: список автозагрузки обновлён ({ $count } файлов).
       *[other] APPLOAD: список автозагрузки обновлён ({ $count } файла).
    }

## OCIDE Window & Welcome
ide-window-title = Среда разработки OpenCAD LISP (OCIDE) — { $tab }
ide-welcome =
    === Среда разработки OpenCAD LISP (OCIDE) ===
    Введите код OpenCAD LISP в редакторе выше и нажмите «Загрузить скрипт» (F5) или «Загрузить выделенный фрагмент» (F8).

## OCIDE Menu Bar
menu-file = Файл
menu-file-new = Создать
menu-file-open = Открыть...
menu-file-save = Сохранить
menu-file-save-as = Сохранить как...
menu-file-import-dcl-dialog = Импортировать DCL как диалог...
menu-file-import-dcl-panel = Импортировать DCL как панель...
menu-file-close = Закрыть
menu-edit = Правка
menu-edit-undo = Отменить
menu-edit-redo = Повторить
menu-edit-find = Найти...
menu-edit-format = Форматировать
menu-sidebars = Панели
menu-sidebars-variables = Переменные
menu-sidebars-function-list = Список функций λ

## OCIDE Toolbar
toolbar-continue-tip = Продолжить (F5)
toolbar-step-over-tip = Шаг с обходом (F10)
toolbar-step-into-tip = Шаг с заходом (F11)
toolbar-step-out-tip = Шаг с выходом (Shift+F11)
toolbar-restart-tip = Перезапустить (Ctrl+Shift+F5)
toolbar-restart-rerun-tip = Перезапустить / Запустить снова (Ctrl+Shift+F5)
toolbar-stop-tip = Остановить (Shift+F5)
toolbar-debugging-badge = ● ОТЛАДКА
toolbar-load-script-tip = Загрузить скрипт (F5)
toolbar-load-selection-tip = Загрузить выделенный фрагмент (F8)
toolbar-start-debugging-tip = Запустить отладку
toolbar-new = Создать
toolbar-new-tab-tip = Новая вкладка скрипта
toolbar-clear-output = Очистить вывод
toolbar-clear-output-tip = Очистить консоль вывода
toolbar-switch-to-cad = Перейти в САПР
toolbar-transparency-tip = Включить прозрачность окна
toolbar-settings = Параметры
toolbar-settings-tip = Открыть настройки среды разработки
toolbar-help = Справка
toolbar-help-tip = Помощь и руководства

## Editor, Context Menu & Autocomplete
editor-no-open-file = Нет открытого файла
editor-no-active-file = Нет активного файла
ctx-copy = Скопировать (Ctrl+C)
ctx-paste = Вставить (Ctrl+V)
ctx-find = Найти (Ctrl+F)
ctx-replace = Заменить (Ctrl+H)
ctx-format-selection = Форматировать выделенный фрагмент (Ctrl+Shift+F)
ctx-format-document = Форматировать документ (Shift+Alt+F)
ctx-add-watch = Добавить в список наблюдения (Shift+F9)
ctx-add-watch-ident = Добавить «{ $ident }» в список наблюдения (Shift+F9)
ctx-toggle-bp-preview = Установить или снять точку останова: { $preview } (F9)
ctx-toggle-bp-line = Установить или снять точку останова (строка { $line }, F9)
autocomplete-custom = Пользовательский
autocomplete-navigate = ↑/↓ Перемещение
autocomplete-complete = Дополнение с помощью Tab

## Find & Replace Overlay
find-placeholder = Найти...
find-replace-placeholder = Заменить на...
find-no-results = Результатов нет
find-match-of = { $current } из { $total }
find-match-count = { $count ->
        [one] { $count } совпадение
        [few] { $count } совпадения
        [many] { $count } совпадений
       *[other] { $count } совпадения
    }
find-btn-replace = Заменить
find-btn-all = Все

## Status Bar
status-paused-span = ▶ Пауза на строке { $line }, столбец { $col } { $expr }  |  F5: Продолжить  |  F10: Шаг с обходом  |  F11: Шаг с заходом  |  Shift+F11: Шаг с выходом  |  Shift+F5: Остановить  |  { $count ->
        [one] { $count } точка останова
        [few] { $count } точки останова
        [many] { $count } точек останова
       *[other] { $count } точки останова
    }
status-paused-line = ▶ Пауза на строке { $line }  |  F5: Продолжить  |  F10: Шаг с обходом  |  F11: Шаг с заходом  |  Shift+F11: Шаг с выходом  |  Shift+F5: Остановить  |  { $count ->
        [one] { $count } точка останова
        [few] { $count } точки останова
        [many] { $count } точек останова
       *[other] { $count } точки останова
    }
status-debugging-active = 🐞 Идёт отладка  |  { $count ->
        [one] { $count } точка останова
        [few] { $count } точки останова
        [many] { $count } точек останова
       *[other] { $count } точки останова
    } (F9 — установить или снять точку останова)
status-breakpoints-list = Точки останова: [{ $list }]
status-no-breakpoints = Точек останова нет
status-ready = Стр. { $line }, стлб. { $col }  |  { $lines ->
        [one] { $lines } строка
        [few] { $lines } строки
        [many] { $lines } строк
       *[other] { $lines } строки
    }  |  { $bps }  |  OpenCAD LISP  |  F5: Запуск, F9: Точка останова, Shift+Alt+F: Форматирование

## Console & REPL
console-title = Консоль / Вывод
console-repl-hint = Интерактивный OpenCAD LISP REPL (Нажмите Enter, чтобы выполнить, Ctrl+Enter — новая строка)
repl-placeholder-lisp = OpenCAD LISP-код / выражение (например: (+ 1 2) или (getpoint) — нажмите Enter, чтобы выполнить, Ctrl+Enter — новая строка)...
repl-placeholder-python = Код Python / выражение (нажмите Enter, чтобы выполнить, Ctrl+Enter — новая строка)...
repl-btn-run = Запустить
repl-btn-run-lisp-tip = Запустить OpenCAD LISP-код (нажмите Enter, чтобы выполнить, Ctrl+Enter — новая строка)
repl-btn-run-python-tip = Запустить Python-код (нажмите Enter, чтобы выполнить, Ctrl+Enter — новая строка)
repl-btn-clear = Очистить
repl-btn-clear-tip = Очистить ввод REPL

## Debug Inspector Drawer
debug-inspector-title = Инспектор отладки
debug-watch-title = Контрольные выражения
debug-col-expression = Выражение
debug-col-value = Значение
debug-btn-clear = Очистить
debug-watch-empty = Нет выражений для отслеживания (ПКМ или Shift+F9 по переменной)
debug-not-in-scope = <вне области видимости>
debug-not-debugging = <отладка не запущена>
debug-locals-title = Локальные переменные
debug-col-name = Имя
debug-col-type = Тип
debug-locals-empty-debugging = Нет локальных переменных в кадре
debug-locals-empty-idle = Для просмотра переменных запустите отладку
debug-stack-title = Стек вызовов
debug-col-function = Функция
debug-col-line = Строка
debug-col-file = Файл
debug-stack-empty-debugging = Стек вызовов пуст
debug-stack-empty-idle = Нет активного стека вызовов
debug-breakpoints-title = Точки останова
debug-breakpoints-empty = Точек останова нет. Поставьте курсор на «(» или S-выражение и нажмите F9.

## API Reference Drawer
api-drawer-title = λ Список и справочник функций OpenCAD LISP
api-search-placeholder = Поиск OpenCAD LISP и DXF API...
api-btn-insert = + Вставка
api-active-prefix = λ Активна: { $name }
api-active-none = Активная область: (Отсутствует в курсоре)

## Settings Dialog
settings-title = ⚙ Настройки IDE
settings-btn-done = Готово
settings-tab-general = ⚙ Общие настройки и отладчик
settings-tab-editor = 🎨 Редактор, шрифт и синтаксис
settings-tab-formatting = 📐 Форматирование OpenCAD LISP
settings-language-title = Язык интерфейса
settings-language-label = Язык:
settings-language-note = Язык OCIDE меняется сразу. Чтобы обновить подписи на ленте, перезапустите OpenCAD Studio.
settings-bp-color-title = Цвет линии точки останова
settings-exec-color-title = Цвет текущей строки выполнения
settings-transparency-label = Уровень прозрачности:
settings-debugger-automation-title = Автоматизация отладчика
settings-auto-transparency = Автоматически переключать IDE на прозрачный режим при отладке (и восстанавливать при завершении)
settings-scripts-dir-title = Расположение по умолчанию скриптов
settings-btn-browse = 📂 Пробросить...
settings-btn-reset = ↺ Сброс
settings-backup-title = Резервное копирование и восстановление настроек
settings-backup-note = Сохраните копию настроек OCIDE в любую папку или загрузите ранее сохранённую резервную копию.
settings-btn-backup = 💾 Резервное копирование настроек...
settings-btn-load-backup = 📂 Загрузить настройки...
settings-backup-saved = Настройки резервированы в { $path }
settings-backup-save-failed = Ошибка при резервировании настроек ({ $path }): { $error }
settings-backup-loaded = Настройки загружены из { $path }
settings-backup-load-failed = Ошибка при загрузке настроек ({ $path }): { $error }
dialog-title-backup-settings = Резервное копирование настроек OCIDE
dialog-title-load-settings = Загрузка резервной копии настроек OCIDE
dialog-filter-json = JSON-настройки (*.json)
settings-editor-font-label = Шрифт редактора:
settings-font-size-label = Размер:
settings-btn-default-font = ↺ Шрифт по умолчанию
settings-theme-label = Тема:
settings-theme-new-placeholder = Новое имя темы...
settings-btn-save = 💾 Сохранить
settings-btn-reset-defaults = ↺ Очистить все параметры по умолчанию
settings-syntax-elements-title = Элементы синтаксиса
settings-syntax-bg = Фон редактора
settings-syntax-default-text = Шрифт по умолчанию
settings-syntax-comments = Комментарии (;)
settings-syntax-comments-short = Комментарии
settings-syntax-strings = Строки ("...")
settings-syntax-strings-short = Строки
settings-syntax-keywords = Ключевые слова и формы
settings-syntax-native-funcs = Встроенные функции
settings-syntax-custom-funcs = Пользовательские функции
settings-syntax-user-custom-funcs = Пользовательские функции
settings-syntax-numbers = Числа
settings-syntax-parens = Скобки ()
settings-syntax-parens-short = Скобки
settings-adjust-color = Изменение цвета: { $target }
settings-hex-label = Шестнадцатеричный:
settings-btn-apply = Применить
settings-quick-palette = Быстрая палитра:
settings-custom-funcs-empty = Пока пользовательские функции не добавлены.
settings-custom-funcs-placeholder = Новое имя функции...
settings-btn-add = + Добавить
settings-btn-remove = − Удалить
settings-custom-funcs-selected = Выбрано: { $name }
settings-custom-funcs-select-hint = Выберите элемент из списка для удаления
settings-color-mode-label = Режим цвета:
settings-color-mode-native = Так же как у оригинальной реализации
settings-color-mode-dedicated = Отдельный цвет пользователя
settings-manage-func-names = Управление именами функций:
settings-live-preview-title = Превью синтаксиса в режиме работы
settings-formatting-title = Руководства по форматированию LISP для OpenCAD
settings-formatting-subtitle = Настройте автоматические отступы, регистр символов и выравнивание кода в соответствии с традициями LISP и стандартами САПР.
settings-indent-label = Размер отступа:
settings-indent-2 = 2 пробела (по умолчанию)
settings-indent-3 = 3 пробела
settings-indent-4 = 4 пробела
settings-reflow-label = Структурное перестроение: перемещение выражений между строками (классический LISP разрыв и соединение)
settings-reflow-note = Раскрывает тела defun, progn, циклы while/repeat, множественные пары setq и условия cond на отдельные строки; сжимает разрозненные атомы/скобки в одну строку.
settings-downcase-label = Преобразует встроенные ключевые слова и функции в нижний регистр (defun, setq, getpoint, princ и т.д.)
settings-downcase-note = Стандартизирует ключевые слова языка и встроенные функции в нижний регистр, а логические константы — в T и nil, при этом сохраняет исходный регистр для пользовательских переменных и строк.
settings-wide-label = Широкий стиль: выравнивание аргументов многострочных вызовов функций под первый аргумент
settings-wide-note = Для обычных вызовов функций, таких как (command "_.LINE" ...) или (strcat ...), последующие строки выравниваются вертикально под первым аргументом на строке 1.
settings-align-setq-label = Выравнивание пар переменная-значение в блоках (setq ...)
settings-align-setq-note = В многострочном присвоении (setq ...) последующие имена переменных выравниваются вертикально под первой переменной.
settings-shortcuts-title = Клавиатурные и контекстные сочетания клавиш:
settings-shortcut-format-doc-label = • Форматирование всего документа:
settings-shortcut-format-doc-keys = Shift+Alt+F  или  Ctrl+Alt+F (по умолчанию)
settings-shortcut-format-sel-label = • Форматирование выделенного:
settings-shortcut-format-sel-keys = Ctrl+Shift+F  или  ПКМ → Форматирование выделенного
settings-shortcut-smart-enter-label = • Автоматический отступ при нажатии Enter:
settings-shortcut-smart-enter-desc = При нажатии Enter автоматически вычисляется отступ на основе текущих правил
settings-shortcut-comments-label = • Комментарии:
settings-shortcut-comments-desc = ;;; остаётся в столбце 0  |  ;; выравнивается по блоку кода
settings-btn-format-now = ⚡ Форматировать активный документ сейчас

## Save Confirmation Dialog
save-dialog-title = 💾 Несохранённые изменения
save-dialog-prompt-single = Хотите сохранить изменения в "{ $file }"?
save-dialog-prompt-multi = Сохранить изменения перед закрытием? Файлов с изменениями — { $count }.
save-dialog-warning = Ваши изменения будут потеряны, если вы их не сохраните.
save-dialog-btn-save = Сохранить
save-dialog-btn-dont-save = Не сохранять
save-dialog-btn-cancel = Отмена

## Find & Replace Tooltips
find-toggle-replace-tip = Переключить замену
find-prev-tip = Предыдущее совпадение (Shift+F3)
find-next-tip = Следующее совпадение (F3)
find-case-tip = Учитывать регистр
find-word-tip = Слово целиком
find-close-tip = Закрыть (Esc)

## OCIDE File Dialog Filters & Console Status Messages
dialog-filter-lisp = Программа OpenCAD LISP (*.lsp, *.lisp)
dialog-filter-dcl = Язык управления диалогом (*.dcl)
dialog-filter-all = Все файлы (*.*)
console-debug-paused = [DEBUG] Пауза в { $file }:{ $line }:{ $col }
console-debug-paused-expr = [DEBUG] Пауза в { $file }:{ $line }:{ $col } -> { $expr }
console-debug-finished = [DEBUG] Выполнение завершено.
console-debug-error = [ОШИБКА ОТЛАДКИ] { $error }
console-cad-selection = { $count ->
        [one] [Выбор в САПР] Выбран { $count } объект: { $handles }
        [few] [Выбор в САПР] Выбрано { $count } объекта: { $handles }
        [many] [Выбор в САПР] Выбрано { $count } объектов: { $handles }
       *[other] [Выбор в САПР] Выбрано { $count } объекта: { $handles }
    }
console-ide-opened = [IDE] Открыт { $path }
console-ide-saved = [IDE] Сохранено { $file }
console-repl-mode-switched = [Режим REPL изменён на { $mode }]
console-cleared = === Консоль очищена ===
console-loading-script = --- Загрузка скрипта: { $file } ---
console-help-open-failed = Не удалось открыть страницу справки: { $error }

## Settings Color Swatch Tooltips
color-dark-red-default = Тёмно-красный (по умолчанию)
color-crimson = Красный
color-burgundy = Бургундский
color-purple = Фиолетовый
color-orange = Оранжевый
color-navy-blue = Глубокий синий
color-charcoal = Чёрный
color-teal = Сине-зелёный
color-green-default = Зелёный (по умолчанию)
color-emerald = Имперский зелёный
color-lime = Лимонный
color-yellow-gold = Жёлтый / Золотой
color-cyan = Циан
color-sky-blue = Голубой небесный
color-mocha-default = Base16 Mocha по умолчанию
color-pure-white = П чистый белый (#FFFFFF)
color-soft-cream = Мягкий кремовый (#F8F8F2)
color-light-gray = Светло-серый (#D0C8C6)
color-muted-gray = Тусклый серый (#839496)
color-charcoal-hex = Черный графит (#272822)
color-mocha-bg = Фон Mocha (#202225)
color-pure-black = П чистый черный (#000000)
color-solarized-dark = Солнечный темный (#002B36)
color-red-coral = Красный / коралловый (#FF5555)
color-orange-hex = Оранжевый (#FFB86C)
color-gold-yellow = Золото / жёлтый (#F1FA8C)
color-emerald-green = Изумрудно-зелёный (#50FA7B)
color-cyan-teal = Циан / телесный (#8BE9FD)
color-classic-blue = Классический синий (#0000FF)
color-navy-hex = Морской синий (#000080)
color-sky-blue-hex = Небесный синий (#82AAFF)
color-purple-lavender = Фиолетовый / лавандовый (#BD93F9)
color-magenta = Пурпурный (#FF79C6)
color-classic-purple = Классический фиолетовый (#800080)
color-sienna-brown = Сиенский бурый (#A0522D)

cui-own-file = ваши настройки
cui-loaded = Загружены файлы LISP из «{ $group }»: { $files }
cui-err-not-found = Файл LISP из файла адаптации не найден: { $path }
cui-err-changed = Не загружен, так как изменился после вашего разрешения: { $path }. Разрешите его на странице LISP в CUI.
cui-err-load-failed = Не удалось загрузить { $path }: { $error }
