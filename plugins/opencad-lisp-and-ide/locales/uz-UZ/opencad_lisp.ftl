### OpenCAD LISP va IDE — Özbek (uz-UZ) tarjimasi
### CAD buyruq nomlari (OCIDE, APPLOAD, LSPLIST va h.k.), LISP belgilari
### hamda { $variable } örinbosarlari tarjima qilinmasdan qoldirilsin.

## Til tanlagiçi
language-auto = OpenCAD Studio / Tizim tiliga amal qiliş

## Lenta
ribbon-tab-title = OpenCAD LISP
ribbon-group-scripting = OpenCAD LISP skriptlaş
ribbon-tool-ide = OpenCAD LISP IDE
ribbon-tool-appload = Appload
ribbon-tool-scripts = Skriptlar
ribbon-tool-reload = Qayta yuklaş
ribbon-tool-folder = Jild

## Plagin buyruq satri xabarlari
cmd-loaded = OpenCAD LISP yuklandi ({ $dir } jildida { $scripts } ta .lsp skript, { $commands } ta c:commands röyxatdan ötkazildi)
cmd-reloaded = OpenCAD LISP ijroçisi qayta yuklandi: { $dir } jildida { $scripts } ta .lsp skript, { $commands } ta yangi c:commands röyxatdan ötkazildi
cmd-reload-failed = Skriptlar jildini qayta yuklaş amalga oşmadi: { $error }
cmd-scripts-dir = Skriptlar jildi: { $dir }
cmd-opening-ide = OpenCAD LISP IDE (OCIDE) oçilmoqda...
cmd-usage-lsprun = Foydalaniş: LSPRUN <lisp_kodi> yoki (command ...)
cmd-usage-lsp = Foydalaniş: LSP <skript_nomi_yoki_fayl> yoki APPLOAD [<yöl>]
cmd-registered-commands = Röyxatdan ötkazilgan OpenCAD LISP buyruqlari ({ $count }):
cmd-no-scripts-found = { $dir } jildida OpenCAD LISP (.lsp) fayllari topilmadi
cmd-available-scripts = Mavjud OpenCAD LISP (.lsp) fayllari ({ $count }):
cmd-no-errors = Uşbu sessiyada OpenCAD LISP xatolari qayd etilmadi.
cmd-last-error-title = Oxirgi OpenCAD LISP xatosi
cmd-python-shelved = Python qöllab-quvvatlaşi hozirça töxtatilgan. OpenCAD LISP’dan (LSP, APPLOAD, LSPRUN yoki töğridan-töğri S-ifodalardan) foydalaning.

## APPLOAD muloqot oynasi
appload-title = Ilovalarni yuklaş/tuşiriş (APPLOAD)
appload-btn-ok = OK
appload-btn-cancel = Bekor qiliş
appload-filter-lisp = OpenCAD LISP fayllari (*.lsp;*.lisp)
appload-section-load = Joriy çizmaga yuklaş
appload-label-load-file = Yuklanadigan OpenCAD LISP fayli:
appload-checkbox-add-startup = Uşbu faylni işga tuşiriş skriptlariga ham qöşiş (har bir çizmada avtomatik yuklaş)
appload-section-startup = İşga tuşiriş skriptlari (har bir yangi çizma bilan avtomatik yuklanadi)
appload-label-pick-startup = İşga tuşiriş skriptlariga qöşiş uçun skript tanlang:
appload-info-auto-add = Yuqorida tanlangan skriptlar quyidagi röyxatga avtomatik qöşiladi.
appload-table-remembered = Eslab qolingan işga tuşiriş skriptlari:
appload-col-path = Avtomatik yuklanadigan fayl yöli
appload-status-added = "{ $file }" işga tuşiriş skriptlariga qöşildi.
appload-status-removed = "{ $file }" işga tuşiriş skriptlaridan olib taşlandi.
appload-err-not-found = APPLOAD: İşga tuşiriş skripti topilmadi: { $path }
appload-err-load-failed = { $path } faylida OpenCAD LISP yuklaş xatosi: { $error }
appload-err-save-failed = APPLOAD: İşga tuşiriş skriptlarini saqlaş amalga oşmadi: { $error }
appload-info-updated = { $count ->
    [one] APPLOAD: İşga tuşiriş skriptlari yangilandi ({ $count } ta fayl eslab qolindi).
   *[other] APPLOAD: İşga tuşiriş skriptlari yangilandi ({ $count } ta fayl eslab qolindi).
}

## OCIDE oynasi va xuş kelibsiz xabari
ide-window-title = OpenCAD LISP IDE (OCIDE) - { $tab }
ide-welcome = === OpenCAD LISP IDE (OCIDE) ===
    Yuqoriga OpenCAD LISP kodini kiriting va «Skriptni yuklaş» (F5) yoki «Tanlanganini yuklaş» (F8) tugmasini bosing.
    Interaktiv OpenCAD LISP bajarilişi uçun quyidagi REPL kiritiş satridan foydalaning.

## OCIDE menyu satri
menu-file = Fayl
menu-file-new = Yangi
menu-file-open = Oçiş...
menu-file-save = Saqlaş
menu-file-save-as = Boşqa nom bilan saqlaş...
menu-file-import-dcl-dialog = DCL’ni muloqot oynasi sifatida import qiliş...
menu-file-import-dcl-panel = DCL’ni panel sifatida import qiliş...
menu-file-close = Yopiş
menu-edit = Tahrirlaş
menu-edit-undo = Bekor qiliş
menu-edit-redo = Qaytariş
menu-edit-find = Topiş...
menu-edit-format = Formatlaş
menu-sidebars = Yon panellar
menu-sidebars-variables = Özgaruvçilar
menu-sidebars-function-list = λ Funksiyalar röyxati

## OCIDE asboblar paneli
toolbar-continue-tip = Davom etiş (F5)
toolbar-step-over-tip = Ustidan ötiş (F10)
toolbar-step-into-tip = İçiga kiriş (F11)
toolbar-step-out-tip = Çiqiş (Shift+F11)
toolbar-restart-tip = Qayta işga tuşiriş (Ctrl+Shift+F5)
toolbar-restart-rerun-tip = Qayta işga tuşiriş / Qayta bajariş (Ctrl+Shift+F5)
toolbar-stop-tip = Töxtatiş (Shift+F5)
toolbar-debugging-badge = ● SOZLAŞ
toolbar-load-script-tip = Skriptni yuklaş (F5)
toolbar-load-selection-tip = Tanlanganini yuklaş (F8)
toolbar-start-debugging-tip = Sozlaşni başlaş
toolbar-new = Yangi
toolbar-new-tab-tip = Yangi skript varaqasi
toolbar-clear-output = Çiqişni tozalaş
toolbar-clear-output-tip = Çiqiş konsolini tozalaş
toolbar-switch-to-cad = CAD’ga ötiş
toolbar-transparency-tip = Oyna şaffofligini almaştiriş
toolbar-settings = Sozlamalar
toolbar-settings-tip = IDE sozlamalarini oçiş
toolbar-help = Yordam
toolbar-help-tip = Yordam va qöllanmalar

## Muharrir, kontekst menyusi va avtotöldiriş
editor-no-open-file = Oçiq fayl yöq
editor-no-active-file = Faol fayl yöq
ctx-copy = Nusxalaş (Ctrl+C)
ctx-paste = Qöyiş (Ctrl+V)
ctx-find = Topiş (Ctrl+F)
ctx-replace = Almaştiriş (Ctrl+H)
ctx-format-selection = Tanlanganini formatlaş (Ctrl+Shift+F)
ctx-format-document = Hujjatni formatlaş (Shift+Alt+F)
ctx-add-watch = Kuzatuvga qöşiş (Shift+F9)
ctx-add-watch-ident = Kuzatuvga qöşiş: '{ $ident }' (Shift+F9)
ctx-toggle-bp-preview = Töxtov nuqtasini yoqiş/öçiriş: { $preview } (F9)
ctx-toggle-bp-line = Töxtov nuqtasini yoqiş/öçiriş ({ $line }-satr, F9)
autocomplete-custom = Maxsus
autocomplete-navigate = ↑/↓ Harakatlaniş
autocomplete-complete = Tab Töldiriş

## Topiş va almaştiriş paneli
find-placeholder = Topiş...
find-replace-placeholder = Bilan almaştiriş...
find-no-results = Natija yöq
find-match-of = { $total } tadan { $current }-si
find-match-count = { $count ->
    [one] { $count } ta moslik
   *[other] { $count } ta moslik
}
find-btn-replace = Almaştiriş
find-btn-all = Barçasi

## Holat satri
status-paused-span = ▶ TÖXTATILDI: Satr { $line }, Ust { $col } { $expr }  |  F5: Davom etiş  |  F10: Ustidan ötiş  |  F11: İçiga kiriş  |  Shift+F11: Çiqiş  |  Shift+F5: Töxtatiş  |  { $count ->
    [one] { $count } ta töxtov nuqtasi
   *[other] { $count } ta töxtov nuqtasi
}
status-paused-line = ▶ TÖXTATILDI: { $line }-satr  |  F5: Davom etiş  |  F10: Ustidan ötiş  |  F11: İçiga kiriş  |  Shift+F11: Çiqiş  |  Shift+F5: Töxtatiş  |  { $count ->
    [one] { $count } ta töxtov nuqtasi
   *[other] { $count } ta töxtov nuqtasi
}
status-debugging-active = 🐞 SOZLAŞ faol  |  { $count ->
    [one] { $count } ta töxtov nuqtasi
   *[other] { $count } ta töxtov nuqtasi
} (F9: Töxtov nuqtasini yoqiş/öçiriş)
status-breakpoints-list = Töxtov nuqtalari: [{ $list }]
status-no-breakpoints = Töxtov nuqtalari yöq
status-ready = Satr { $line }, Ust { $col }  |  { $lines ->
    [one] { $lines } satr
   *[other] { $lines } satr
}  |  { $bps }  |  OpenCAD LISP  |  F5: İşga tuşiriş, F9: Töxtov nuqtasi, Shift+Alt+F: Formatlaş

## Konsol va REPL
console-title = Konsol / Çiqiş
console-repl-hint = Interaktiv OpenCAD LISP REPL (bajariş uçun Enter, yangi satr uçun Ctrl+Enter)
repl-placeholder-lisp = OpenCAD LISP kodi / ifodasi (masalan, (+ 1 2) yoki (getpoint) - bajariş uçun Enter, yangi satr uçun Ctrl+Enter)...
repl-placeholder-python = Python kodi / ifodasi (bajariş uçun Enter, yangi satr uçun Ctrl+Enter)...
repl-btn-run = Bajariş
repl-btn-run-lisp-tip = OpenCAD LISP kodini bajariş (bajariş uçun Enter, yangi satr uçun Ctrl+Enter)
repl-btn-run-python-tip = Python kodini bajariş (bajariş uçun Enter, yangi satr uçun Ctrl+Enter)
repl-btn-clear = Tozalaş
repl-btn-clear-tip = REPL kiritiş maydonini tozalaş

## Sozlaş inspektori paneli
debug-inspector-title = Sozlaş inspektori
debug-watch-title = Kuzatuv ifodalari
debug-col-expression = Ifoda
debug-col-value = Qiymat
debug-btn-clear = Tozalaş
debug-watch-empty = Kuzatuv ifodalari yöq (özgaruvçida öng tugmani bosing yoki Shift+F9)
debug-not-in-scope = <köriniş sohasida emas>
debug-not-debugging = <sozlanmayapti>
debug-locals-title = Mahalliy özgaruvçilar
debug-col-name = Nom
debug-col-type = Tur
debug-locals-empty-debugging = Kadrda mahalliy özgaruvçilar yöq
debug-locals-empty-idle = Özgaruvçilarni köriş uçun sozlaşni başlang
debug-stack-title = Çaqiruvlar steki
debug-col-function = Funksiya
debug-col-line = Satr
debug-col-file = Fayl
debug-stack-empty-debugging = Çaqiruvlar steki böş
debug-stack-empty-idle = Faol çaqiruvlar steki yöq
debug-breakpoints-title = Töxtov nuqtalari
debug-breakpoints-empty = Töxtov nuqtalari belgilanmagan ('(' yoki S-ifodada F9 bosing)

## API ma’lumotnomasi paneli
api-drawer-title = λ OpenCAD LISP funksiyalar röyxati va ma’lumotnomasi
api-search-placeholder = OpenCAD LISP va DXF API’ni qidiriş...
api-btn-insert = + Joylaş
api-active-prefix = λ Faol: { $name }
api-active-none = Faol qamrov: (Kursorda yöq)

## Sozlamalar oynasi
settings-title = ⚙ IDE sozlamalari
settings-btn-done = Tayyor
settings-tab-general = ⚙ Umumiy va sozlagiç
settings-tab-editor = 🎨 Muharrir, şrift va sintaksis
settings-tab-formatting = 📐 OpenCAD LISP formatlaş
settings-language-title = Interfeys tili
settings-language-label = Til:
settings-language-note = Özgarişlar OCIDE’ga darhol qöllaniladi. Lenta yorliqlarini yangilaş uçun OpenCAD Studio’ni qayta işga tuşiring.
settings-bp-color-title = Töxtov nuqtasi satri rangi
settings-exec-color-title = Joriy bajariliş satri rangi
settings-transparency-label = Şaffoflik darajasi:
settings-debugger-automation-title = Sozlagiçni avtomatlaştiriş
settings-auto-transparency = Sozlaş vaqtida IDE’ni avtomatik ravişda şaffof qiliş (tugagandan söng tiklaş)
settings-scripts-dir-title = Standart skriptlar joylaşuvi
settings-btn-browse = 📂 Köriş...
settings-btn-reset = ↺ Tiklaş
settings-backup-title = Sozlamalarni zaxiralaş va tiklaş
settings-backup-note = OCIDE sozlamalaringiz nusxasini istalgan jildga saqlang yoki avval saqlangan zaxira nusxasini yuklang.
settings-btn-backup = 💾 Sozlamalarni zaxiralaş...
settings-btn-load-backup = 📂 Sozlamalarni yuklaş...
settings-backup-saved = Sozlamalar { $path } manziliga zaxiralandi
settings-backup-save-failed = Sozlamalarni zaxiralaş amalga oşmadi ({ $path }): { $error }
settings-backup-loaded = Sozlamalar { $path } manzilidan yuklandi
settings-backup-load-failed = Sozlamalarni yuklaş amalga oşmadi ({ $path }): { $error }
dialog-title-backup-settings = OCIDE sozlamalarini zaxiralaş
dialog-title-load-settings = OCIDE sozlamalari zaxirasini yuklaş
dialog-filter-json = JSON sozlamalari (*.json)
settings-editor-font-label = Muharrir şrifti:
settings-font-size-label = Ölçami:
settings-btn-default-font = ↺ Standart şrift
settings-theme-label = Mavzu:
settings-theme-new-placeholder = Yangi mavzu nomi...
settings-btn-save = 💾 Saqlaş
settings-btn-reset-defaults = ↺ Barçasini standartga tiklaş
settings-syntax-elements-title = Sintaksis elementlari
settings-syntax-bg = Muharrir foni
settings-syntax-default-text = Standart matn
settings-syntax-comments = Izohlar (;)
settings-syntax-comments-short = Izohlar
settings-syntax-strings = Satrlar ("...")
settings-syntax-strings-short = Satrlar
settings-syntax-keywords = Kalit sözlar va formalar
settings-syntax-native-funcs = Örnatilgan funksiyalar
settings-syntax-custom-funcs = Maxsus funksiyalar
settings-syntax-user-custom-funcs = Foydalanuvçi maxsus funksiyalari
settings-syntax-numbers = Raqamlar
settings-syntax-parens = Qavslar ()
settings-syntax-parens-short = Qavslar
settings-adjust-color = Rangni sozlaş: { $target }
settings-hex-label = Hex:
settings-btn-apply = Qöllaş
settings-quick-palette = Tezkor palitra:
settings-custom-funcs-empty = Hali maxsus funksiyalar qöşilmagan.
settings-custom-funcs-placeholder = Yangi funksiya nomi...
settings-btn-add = + Qöşiş
settings-btn-remove = − Olib taşlaş
settings-custom-funcs-selected = Tanlangan: { $name }
settings-custom-funcs-select-hint = Olib taşlaş uçun röyxatdan element tanlang
settings-color-mode-label = Rang rejimi:
settings-color-mode-native = Örnatilgan bilan bir xil
settings-color-mode-dedicated = Alohida maxsus rang
settings-manage-func-names = Funksiya nomlarini boşqariş:
settings-live-preview-title = Jonli sintaksis körişi
settings-formatting-title = OpenCAD LISP formatlaş qoidalari
settings-formatting-subtitle = Klassik LISP va standart CAD talablariga mos avtomatik xatboşi, belgilar registri va tekislaş qoidalarini sozlang.
settings-indent-label = Xatboşi ölçami:
settings-indent-2 = 2 ta boşliq (standart)
settings-indent-3 = 3 ta boşliq
settings-indent-4 = 4 ta boşliq
settings-reflow-label = Tuzilmaviy qayta taqsimlaş: Ifodalarni satrlar orasida köçiriş (klassik LISP ajratişlari va birlaştirişlari)
settings-reflow-note = defun tanalari, progn, while/repeat sikllari, köp juftli setq va cond bandlarini alohida satrlarga yoyadi; bölaklangan atomlar va qavslarni bitta satrga yiğadi.
settings-downcase-label = Örnatilgan kalit sözlar va funksiyalarni kiçik harflarga ötkaziş (defun, setq, getpoint, princ va h.k.)
settings-downcase-note = Foydalanuvçi özgaruvçilari va satrlarning asl registrini saqlagan holda til kalit sözlari va örnatilgan funksiyalarni kiçik harflarga, mantiqiy konstantalarni esa T va nil’ga standartlaştiradi.
settings-wide-label = Keng uslub: Köp satrli funksiya çaqiruvi argumentlarini birinçi argument ostida tekislaş
settings-wide-note = (command "_.LINE" ...) yoki (strcat ...) kabi oddiy funksiya çaqiruvlari uçun keyingi satrlar 1-satrdagi birinçi argument ostida vertikal ravişda tekislanadi.
settings-align-setq-label = (setq ...) bloklarida özgaruvçi-qiymat juftliklarini tekislaş
settings-align-setq-note = Köp satrli (setq ...) tayinlaşlarida keyingi özgaruvçi nomlari birinçi özgaruvçi ostida vertikal ravişda tekislanadi.
settings-shortcuts-title = Klaviatura va kontekst tezkor tugmalari:
settings-shortcut-format-doc-label = • Butun hujjatni formatlaş:
settings-shortcut-format-doc-keys = Shift+Alt+F  yoki  Ctrl+Alt+F (standart)
settings-shortcut-format-sel-label = • Tanlanganini formatlaş:
settings-shortcut-format-sel-keys = Ctrl+Shift+F  yoki  Öng tugma → Tanlanganini formatlaş
settings-shortcut-smart-enter-label = • Enter bosilganda aqlli xatboşi:
settings-shortcut-smart-enter-desc = Enter joriy qoidalar asosida xatboşini avtomatik hisoblaydi
settings-shortcut-comments-label = • Izohlar:
settings-shortcut-comments-desc = ;;; 0-ustunda qoladi  |  ;; kod bloki bilan tekislanadi
settings-btn-format-now = ⚡ Faol hujjatni hozir formatlaş

## Saqlaşni tasdiqlaş oynasi
save-dialog-title = 💾 Saqlanmagan özgarişlar
save-dialog-prompt-single = "{ $file }" fayliga kiritilgan özgarişlarni saqlaşni istaysizmi?
save-dialog-prompt-multi = Yopişdan oldin { $count } ta fayldagi özgarişlarni saqlaşni istaysizmi?
save-dialog-warning = Agar saqlamasangiz, özgarişlaringiz yöqoladi.
save-dialog-btn-save = Saqlaş
save-dialog-btn-dont-save = Saqlamaslik
save-dialog-btn-cancel = Bekor qiliş

## Topiş va almaştiriş maslahatlari
find-toggle-replace-tip = Almaştirişni yoqiş/öçiriş
find-prev-tip = Oldingi moslik (Shift+F3)
find-next-tip = Keyingi moslik (F3)
find-case-tip = Registrni hisobga oliş
find-word-tip = Butun sözni topiş
find-close-tip = Yopiş (Esc)

## OCIDE fayl oynasi filtrlari va konsol holati xabarlari
dialog-filter-lisp = OpenCAD LISP dasturi (*.lsp, *.lisp)
dialog-filter-dcl = Dialog Control Language (*.dcl)
dialog-filter-all = Barça fayllar (*.*)
console-debug-paused = [DEBUG] Töxtatildi: { $file }:{ $line }:{ $col }
console-debug-paused-expr = [DEBUG] Töxtatildi: { $file }:{ $line }:{ $col } -> { $expr }
console-debug-finished = [DEBUG] Bajariliş yakunlandi.
console-debug-error = [DEBUG XATOSI] { $error }
console-cad-selection = { $count ->
    [one] [CAD Tanlov] { $count } ta obyekt tanlandi: { $handles }
   *[other] [CAD Tanlov] { $count } ta obyekt tanlandi: { $handles }
}
console-ide-opened = [IDE] Oçildi: { $path }
console-ide-saved = [IDE] Saqlandi: { $file }
console-repl-mode-switched = [REPL rejimi { $mode } rejimiga ötkazildi]
console-cleared = === Konsol tozalandi ===
console-loading-script = --- Skript yuklanmoqda: { $file } ---
console-help-open-failed = Yordam sahifasini oçib bölmadi: { $error }

## Sozlamalar rang namunalari maslahatlari
color-dark-red-default = Töq qizil (standart)
color-crimson = Alvon
color-burgundy = Bordo
color-purple = Binafşa
color-orange = Narinji
color-navy-blue = Töq kök
color-charcoal = Kömirsifat kulrang
color-teal = Moviy-yaşil
color-green-default = Yaşil (standart)
color-emerald = Zumrad
color-lime = Laym
color-yellow-gold = Sariq / Oltin
color-cyan = Moviy
color-sky-blue = Osmon rangi
color-mocha-default = Base16 Mocha standarti
color-pure-white = Sof oq (#FFFFFF)
color-soft-cream = Yumşoq qaymoq rang (#F8F8F2)
color-light-gray = Oç kulrang (#D0C8C6)
color-muted-gray = Xira kulrang (#839496)
color-charcoal-hex = Kömirsifat kulrang (#272822)
color-mocha-bg = Mocha foni (#202225)
color-pure-black = Sof qora (#000000)
color-solarized-dark = Solarized Dark (#002B36)
color-red-coral = Qizil / Marjon (#FF5555)
color-orange-hex = Narinji (#FFB86C)
color-gold-yellow = Oltin / Sariq (#F1FA8C)
color-emerald-green = Zumrad yaşil (#50FA7B)
color-cyan-teal = Moviy / Moviy-yaşil (#8BE9FD)
color-classic-blue = Klassik kök (#0000FF)
color-navy-hex = Töq kök (#000080)
color-sky-blue-hex = Osmon rangi (#82AAFF)
color-purple-lavender = Binafşa / Lavanda (#BD93F9)
color-magenta = Puşti-binafşa (#FF79C6)
color-classic-purple = Klassik binafşa (#800080)
color-sienna-brown = Siyena jigarrang (#A0522D)

## Tajribaviy plagin ogohlantiriş oynasi
experimental-notice-title = Tajribaviy plagin haqida ogohlantiriş
experimental-notice-heading = ⚠ OpenCAD LISP hali tajribaviy bosqiçda
experimental-notice-body = Uşbu plagin hali tajribaviy bosqiçda va faol rivojlantirilmoqda. Ehtimol, hali töğri işlamaydigan LISP funksiyalari yoki buyruqlariga duç kelasiz. Agar şunday holatga duç kelsangiz, uni tuzatişimiz uçun repozitoriyda muammo (issue) oçing.
experimental-notice-issues-label = GitHub’da muammo oçiş:
experimental-notice-btn-dismiss = Yopiş
