;; ============================================================================
;; OpenCAD LISP — New UI Controls & Pure-Alist Showcase
;; ============================================================================
;; Commands:
;;   TESTCONTROLS  - Modal dialog exercising every Phase 1 + API v37 control,
;;                   pure property-alist live updates, submit validation,
;;                   double-click ListBox, and in-place ReplaceDialog.
;;   TESTPANEL     - Dockable side panel with the same native controls and
;;                   live `oc-panel-update` property-alist updates.
;; ============================================================================

;; Build the Step 2 summary dialog returned directly for in-place ReplaceDialog
(defun testcontrols-build-step2 (values / w h mat layers)
  (setq w      (oc-get-real "eb_width" values))
  (setq h      (oc-get-real "eb_height" values))
  (setq mat    (oc-get-str  "rb_material" values))
  (setq layers (oc-get      "lb_layers" values))
  (oc-dialog "New Controls Showcase — Step 2 (Replaced In-Place)"
    '((width . 460.0) (submit . "Finish") (cancel . "Cancel"))
    (oc-styled-text "In-Place ReplaceDialog Active" '((style . "heading")))
    (oc-styled-text
      (strcat "Material: " mat " | Size: " (rtos w 2 1) " x " (rtos h 2 1) " mm")
      '((style . "success")))
    (oc-info (strcat "Selected layers: " (if layers (vl-princ-to-string layers) "none")))
    (oc-checkbox "chk_confirm" "Confirm geometry creation" T)
    (oc-button "btn_back" "Back to Step 1")))

;; Build the primary modal dialog
(defun testcontrols-build-step1 ()
  (oc-dialog "New Controls Showcase (API v37)"
    '((width . 520.0) (submit . "Apply") (cancel . "Cancel") (validate . T))

    (oc-styled-text "OpenCAD Native Controls Demo" '((style . "heading")))
    (oc-styled-text "Pure association-list parameters, live property updates, and submit validation."
      '((style . "muted")))

    ;; Declarative LISP SVG vector preview (no raw HTML/XML required)
    (oc-svg "svg_section"
      '((width . 240) (height . 72) (background . "#1e2228")
        (shapes . (
          (rect 20 12 200 10 ((fill . "#4a90d9") (stroke . "#8abef0")))
          (rect 114 22 12 28 ((fill . "#4a90d9") (stroke . "#8abef0")))
          (rect 20 50 200 10 ((fill . "#4a90d9") (stroke . "#8abef0")))
          (text 120 40 "I-BEAM" ((fill . "#e6edf3") (size . 11) (anchor . "middle")))))))

    (oc-fields "sec_dims" "Dimensions & Range"
      (oc-row
        (oc-number "eb_width"  "Width (mm)"  250.0 '((min . 0.0) (max . 2000.0)))
        (oc-number "eb_height" "Height (mm)" 400.0 '((min . 0.0) (max . 2000.0))))
      (oc-checkbox "chk_lock_h" "Disable height input (property-alist test)" nil)
      (oc-slider "sl_opacity" "Hatch Opacity"
        '((default . 75.0) (min . 0.0) (max . 100.0) (step . 5.0))))

    (oc-fields "sec_choices" "Selection Controls"
      (oc-radio "rb_material" "Material" '("Steel" "Concrete" "Timber")
        '((default . "Steel") (orientation . "horizontal")))
      (oc-choice "cmb_grade" "Grade" '("S235" "S275" "S355") '((default . "S355")))
      (oc-listbox "lb_layers" "Target Layers (multi-select, double-click logs)"
        '("0" "BEAMS" "COLUMNS" "DIMS" "NOTES")
        '((multi-select . T) (selected . (1 3)) (height . 100.0))))

    (oc-fields "sec_meta" "Paths, Date & Security"
      (oc-folder "dir_export" "Export Folder" "")
      (oc-date "dt_issue" "Issue Date" "2026-12-01" '((format . "YYYY-MM-DD")))
      (oc-password "pw_pin" "Approval PIN" '((default . "1234"))))

    (oc-row
      (oc-svg-button "btn_pick_icon"
        '((label . "Crosshair Action") (width . 24) (height . 24)
          (shapes . (
            (circle 12 12 8 ((stroke . "#5af") (fill . "none") (stroke-width . 1.5)))
            (line 12 2 12 22 ((stroke . "#5af") (stroke-width . 1.5)))
            (line 2 12 22 12 ((stroke . "#5af") (stroke-width . 1.5)))))))
      (oc-button "btn_step2" "Wizard Step 2 (ReplaceDialog)"))

    (oc-label "lbl_status" "Ready.")
    (oc-label "lbl_error"  "")))

;; Reactive callback for TESTCONTROLS
(defun testcontrols-on-action (ctrl-id action values / locked mat w pin)
  (cond
    ;; Submit validation (dispatched because dialog has '((validate . T)))
    ((and (= ctrl-id "accept") (= action "submit"))
      (setq w   (oc-get-real "eb_width" values))
      (setq pin (oc-get-str  "pw_pin" values))
      (cond
        ((<= w 0.0)
          (list (cons "lbl_error" "Validation failed: Width must be greater than 0.")))
        ((= pin "")
          (list (cons "lbl_error" "Validation failed: Approval PIN is required.")))
        (T 'SUBMIT)))

    ;; Property-alist enable/disable toggle on sibling control
    ((= ctrl-id "chk_lock_h")
      (setq locked (oc-get-bool "chk_lock_h" values))
      (list
        (cons "eb_height" (list (cons 'enabled (not locked))))
        (cons "lbl_status" (if locked "Height input disabled." "Height input enabled."))))

    ;; Dynamically swap dropdown options + selection via pure property alist
    ((= ctrl-id "rb_material")
      (setq mat (oc-get-str "rb_material" values))
      (cond
        ((= mat "Concrete")
          (list
            (cons "cmb_grade" '((options . ("C25/30" "C30/37" "C40/50")) (selected . 1)))
            (cons "lbl_status" "Switched grades to Concrete classes.")))
        ((= mat "Timber")
          (list
            (cons "cmb_grade" '((options . ("C16" "C24" "GL28h")) (selected . 1)))
            (cons "lbl_status" "Switched grades to Timber classes.")))
        (T
          (list
            (cons "cmb_grade" '((options . ("S235" "S275" "S355")) (selected . 2)))
            (cons "lbl_status" "Switched grades to Steel classes.")))))

    ;; Live slider feedback
    ((= ctrl-id "sl_opacity")
      (list (cons "lbl_status"
        (strcat "Opacity set to " (rtos (oc-get-real "sl_opacity" values) 2 0) "%"))))

    ;; ListBox click / double-click
    ((= ctrl-id "lb_layers")
      (list (cons "lbl_status"
        (strcat "ListBox (" action "): "
                (vl-princ-to-string (oc-get "lb_layers" values))))))

    ;; ImageButton click
    ((= ctrl-id "btn_pick_icon")
      (list (cons "lbl_status" "SVG ImageButton clicked!")))

    ;; In-place ReplaceDialog transitions
    ((= ctrl-id "btn_step2")
      (setq *testcontrols-step1-values* values)
      (testcontrols-build-step2 values))
    ((= ctrl-id "btn_back")
      (setq *testcontrols-step1-values* nil)
      (testcontrols-build-step1))

    (T nil)))

;; Command: TESTCONTROLS
(defun c:testcontrols (/ dlg res data confirmed)
  (setq *testcontrols-step1-values* nil)
  (setq dlg (testcontrols-build-step1))
  (setq res (oc-dialog-show dlg 'testcontrols-on-action))
  (if res
    (progn
      ;; If submitted from Step 2 (ReplaceDialog), read Step 1 fields from the
      ;; saved Step 1 snapshot and `chk_confirm` from Step 2's `res`.
      (setq data (if *testcontrols-step1-values* *testcontrols-step1-values* res))
      (setq confirmed (oc-get-bool "chk_confirm" res))
      (princ "\n--- TESTCONTROLS Submitted ---")
      (princ (strcat "\n  Width:     " (rtos (or (oc-get-real "eb_width" data) 0.0) 2 2)))
      (princ (strcat "\n  Height:    " (rtos (or (oc-get-real "eb_height" data) 0.0) 2 2)))
      (princ (strcat "\n  Opacity:   " (rtos (or (oc-get-real "sl_opacity" data) 0.0) 2 1) "%"))
      (princ (strcat "\n  Material:  " (oc-get-str  "rb_material" data)))
      (princ (strcat "\n  Grade:     " (oc-get-str  "cmb_grade" data)))
      (princ (strcat "\n  Layers:    " (vl-princ-to-string (oc-get "lb_layers" data))))
      (princ (strcat "\n  Folder:    " (oc-get-str  "dir_export" data)))
      (princ (strcat "\n  Date:      " (oc-get-str  "dt_issue" data)))
      (princ (strcat "\n  PIN len:   " (itoa (strlen (oc-get-str "pw_pin" data)))))
      (if *testcontrols-step1-values*
        (princ (strcat "\n  Confirmed: " (if confirmed "Yes" "No")))))
    (princ "\nTESTCONTROLS cancelled."))
  (princ))

;; ============================================================================
;; Dockable Panel Demo: TESTPANEL
;; ============================================================================

(defun c:testpanel-apply (/ op mat layers dt dir)
  (setq op     (oc-panel-get-real "test_controls_panel" "sl_opacity"))
  (setq mat    (oc-panel-get-str  "test_controls_panel" "rb_material"))
  (setq layers (oc-panel-get      "test_controls_panel" "lb_layers"))
  (setq dt     (oc-panel-get-str  "test_controls_panel" "dt_issue"))
  (setq dir    (oc-panel-get-str  "test_controls_panel" "dir_export"))
  (oc-panel-update "test_controls_panel"
    (list
      (cons "lbl_status"
        (strcat "Applied: " mat " @ " (rtos op 2 0) "% (" dt ")"))))
  (princ (strcat "\nTESTPANEL Apply -> Material=" mat
                 " Opacity=" (rtos op 2 0) "%"
                 " Layers=" (vl-princ-to-string layers)
                 " Date=" dt
                 " Folder=" dir))
  (princ))

(defun c:testpanel-toggle-pin (/ locked)
  (setq *testpanel-pin-disabled* (not *testpanel-pin-disabled*))
  (setq locked *testpanel-pin-disabled*)
  (oc-panel-update "test_controls_panel"
    (list
      (cons "pw_pin" (list (cons 'enabled (not locked))))
      (cons "lbl_status" (if locked "PIN field disabled." "PIN field enabled."))))
  (princ))

(defun c:testpanel ()
  (setq *testpanel-pin-disabled* nil)
  (oc-panel-register "test_controls_panel" "Controls Showcase"
    '((command . "TESTPANEL") (style . "form"))
    (oc-styled-text "Native API v37 Panel Controls" '((style . "heading")))
    (oc-svg "svg_badge"
      '((width . 180) (height . 44) (background . "#1e2228")
        (shapes . (
          (rect 4 4 172 36 ((stroke . "#5af") (fill . "none") (rx . 4)))
          (text 90 26 "LIVE PANEL" ((fill . "#5af") (size . 12) (anchor . "middle")))))))
    (oc-slider "sl_opacity" "Opacity"
      '((default . 60.0) (min . 0.0) (max . 100.0) (step . 5.0)))
    (oc-radio "rb_material" "Material" '("Steel" "Concrete" "Timber")
      '((default . "Steel") (orientation . "horizontal")))
    (oc-listbox "lb_layers" "Layers" '("0" "BEAMS" "COLUMNS" "DIMS")
      '((multi-select . T) (selected . (0 1)) (height . 96.0)))
    (oc-folder "dir_export" "Export Folder" "")
    (oc-date "dt_issue" "Issue Date" "2026-12-01" '((format . "YYYY-MM-DD")))
    (oc-password "pw_pin" "PIN" '((default . "1234")))
    (oc-row
      (oc-svg-button "btn_apply_icon"
        '((label . "Apply") (width . 20) (height . 20) (action . "(c:testpanel-apply)")
          (shapes . (
            (polyline ((3 10) (8 15) (17 5)) ((stroke . "#5c5") (stroke-width . 2)))))))
      (oc-button "btn_toggle_pin" "Toggle PIN Enabled" '((action . "(c:testpanel-toggle-pin)"))))
    (oc-label "lbl_status" "Ready."))
  (oc-panel-toggle "test_controls_panel" T)
  (princ "\nOpened Controls Showcase panel.")
  (princ))

(princ "\nLoaded test_new_controls.lsp — run TESTCONTROLS (modal) or TESTPANEL (dock panel).")
(princ)
