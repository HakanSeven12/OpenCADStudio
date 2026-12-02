;; ============================================================================
;; Companion Legacy DCL Driver for `test_dcl_import.dcl`
;; ============================================================================
;; NOT meant to run directly — this sibling `.lsp` is automatically scanned
;; (read-only AST walk) when you import `test_dcl_import.dcl` via:
;;   - OCIDE: File -> Import DCL as Dialog... / Import DCL as Panel...
;;   - LISP:  (oc-dcl->lisp ".../test_dcl_import.dcl")
;;   - CLI:   opencad_lisp_ide --translate-dcl test_dcl_import.dcl
;; ============================================================================

(defun c:legacy-beam-builder (/ dcl-id status)
  (setq dcl-id (load_dialog "test_dcl_import.dcl"))
  (if (not (new_dialog "beam_builder" dcl-id))
    (exit))

  ;; Populates `lb_layers` options in the translated `oc-listbox`
  (start_list "lb_layers")
  (mapcar 'add_list '("0" "BEAMS" "COLUMNS" "DIMS" "NOTES"))
  (end_list)

  ;; Initial defaults (eb_width already has value="200" in DCL; set_tile provides fallback)
  (set_tile "eb_width" "250")
  (set_tile "lb_layers" "1 3")

  ;; Reactive enable/disable hint -> generates pure property-alist template
  (action_tile "chk_lock_h"
    "(if (= $value \"1\") (mode_tile \"eb_height\" 1) (mode_tile \"eb_height\" 0))")

  ;; Hide-dialog-to-pick pattern -> emits migration note in translated command
  (action_tile "img_pick" "(done_dialog 2)")

  ;; Accept validation + numeric parsing hints:
  ;;   - `atof (get_tile "eb_width")` & `eb_height` -> upgrades both to `oc-number`
  ;;   - `action_tile "accept"` -> enables `'((validate . T))` on `oc-dialog`
  (action_tile "accept"
    "(if (or (<= (atof (get_tile \"eb_width\")) 0) (<= (atof (get_tile \"eb_height\")) 0))
         (set_tile \"error\" \"Width and height must be positive.\")
         (done_dialog 1))")

  (setq status (start_dialog))
  (unload_dialog dcl-id)
  (princ))
