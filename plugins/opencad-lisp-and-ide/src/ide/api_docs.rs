//! OpenCAD LISP, Extended LISP, Object Model, and OpenCAD Native UI API Reference Catalog.
//!
//! Provides function signatures, required vs [optional] parameter conventions,
//! descriptions, snippets, and minimum required DXF group codes for CAD entities.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiDoc {
    pub name: &'static str,
    pub signature: &'static str,
    pub description: &'static str,
    pub snippet: &'static str,
    pub category: &'static str,
    pub dxf_summary: Option<&'static str>,
}

pub const ENTITY_DXF_SUMMARY: &str = "\
Minimum DXF Codes by Entity:
• LINE:        (0 . \"LINE\") (10 x y z) (11 x y z)
• RAY / XLINE: (0 . \"RAY\"|\"XLINE\") (10 base) (11 dir)
• CIRCLE:      (0 . \"CIRCLE\") (10 x y z) (40 . radius)
• ARC:         (0 . \"ARC\") (10 x y z) (40 . radius) (50 . start_rad) (51 . end_rad)
• ELLIPSE:     (0 . \"ELLIPSE\") (100 . \"AcDbEntity\") (100 . \"AcDbEllipse\") (10 center) (11 major_axis) (40 . ratio)
• LWPOLYLINE:  (0 . \"LWPOLYLINE\") (70 . flag) (90 . n) (10 x y)... [(42 . bulge)]
• POLYLINE:    (0 . \"POLYLINE\") (66 . 1) [(70 . 8 for 3D)], then (0 . \"VERTEX\") (10 x y z)..., then (0 . \"SEQEND\")
• SPLINE:      (0 . \"SPLINE\") (71 . deg) (11 fit_pt)... | (10 ctrl_pt)... (40 . knot)...
• POINT:       (0 . \"POINT\") (10 x y z) [(50 . angle_rad)]
• SOLID:       (0 . \"SOLID\") (10 p1) (11 p2) (12 p3) (13 p4)
• 3DFACE:      (0 . \"3DFACE\") (10 p1) (11 p2) (12 p3) [(13 p4) (70 . invis_flags)]
• HATCH:       (0 . \"HATCH\") (2 . pattern) (70 . solid) (91 . loops) ...
• WIPEOUT:     (0 . \"WIPEOUT\") (10 origin) (11 u) (12 v) (71 . 2) (14 x y)...
• TEXT:        (0 . \"TEXT\") (1 . \"str\") (10 x y z) (40 . height) [(50 . rot_rad)]
• MTEXT:       (0 . \"MTEXT\") (1 . \"str\") (10 x y z) (40 . height) [(11 direction) | (50 . rot_rad)]
• ATTDEF:      (0 . \"ATTDEF\") (1 . \"default\") (2 . \"TAG\") (3 . \"prompt\") (10 x y z) (40 . height) [(70 . flags) (72 . h) (74 . v) (11 x y z) (280 . lock)]
               several lines: then (71 . 4) (101 . \"Embedded Object\") (41 . width) (1 . \"text\")
• INSERT:      (0 . \"INSERT\") (2 . \"BLOCK\") (10 x y z) [(41 . sx) (42 . sy) (50 . rot_rad)]
• LEADER:      (0 . \"LEADER\") (10 p1) (10 p2)... [(3 . style) (71 . arrow) (72 . path)]
• MULTILEADER: (0 . \"MULTILEADER\") (10 arrow) (10 elbow) (304 . \"text\") [(40 . height)]
• TOLERANCE:   (0 . \"TOLERANCE\") (10 pt) (1 . \"fcf_text\") [(3 . style) (11 dir)]
• DIMENSION:   (0 . \"DIMENSION\") (70 . type 0..6) (10 def) ... | ARC_DIMENSION | LARGE_RADIAL_DIMENSION
• DICTIONARY:  (0 . \"DICTIONARY\") (100 . \"AcDbDictionary\")
• XRECORD:     (0 . \"XRECORD\") (100 . \"AcDbXrecord\") [(1 . \"str\") (40 . real) ...]
• -3 XDATA:    (-3 (\"APPID\" (1000 . \"str\") (1040 . real) (1070 . int) (1010 x y z)))";

pub const ENTMOD_DXF_SUMMARY: &str = "\
Minimum DXF Codes for In-Place Modification:
• (5 . \"HANDLE\") or -1 ename — Target entity identifier (required)
• (0 . \"TYPE\") — Entity type verification
• Updated properties only:
  - (10 x y z) / (11 x y z) — Move points
  - (40 . radius_or_height) — Resize circle, arc, or text
  - (8 . \"LAYER\") — Change layer assignment
  - (62 . aci_color) — Change ACI color index (1=Red, 2=Yellow, etc.)
  - (-3 (\"APPID\" ...)) — Attach or update extended entity data (XDATA)";

pub const API_DOCS: &[ApiDoc] = &[
    // ── 1. CAD Database & Entity Manipulation (ent*) ────────────────────────
    ApiDoc {
        name: "entmake",
        signature: "(entmake dxf-alist) -> dxf-alist | nil",
        description: "Creates a new CAD entity from a DXF association list. Returns the alist if successful, nil on error.",
        snippet: "(entmake (list '(0 . \"CIRCLE\") (cons 10 '(0.0 0.0 0.0)) (cons 40 25.0) '(8 . \"0\")))\n",
        category: "CAD Database",
        dxf_summary: Some(ENTITY_DXF_SUMMARY),
    },
    ApiDoc {
        name: "entmakex",
        signature: "(entmakex dxf-alist) -> ename | nil",
        description: "Creates a new CAD entity from a DXF association list and returns its entity name (ENAME) directly.",
        snippet: "(setq e (entmakex (list '(0 . \"LINE\") (cons 10 '(0.0 0.0 0.0)) (cons 11 '(100.0 50.0 0.0))))))\n",
        category: "CAD Database",
        dxf_summary: Some(ENTITY_DXF_SUMMARY),
    },
    ApiDoc {
        name: "entmod",
        signature: "(entmod dxf-alist) -> dxf-alist | nil",
        description: "Modifies an existing entity in the drawing database using an updated DXF association list.",
        snippet: "(setq ent (entget (entlast)))\n(entmod (subst '(40 . 50.0) (assoc 40 ent) ent))\n",
        category: "CAD Database",
        dxf_summary: Some(ENTMOD_DXF_SUMMARY),
    },
    ApiDoc {
        name: "entget",
        signature: "(entget ename [app-list]) -> dxf-alist",
        description: "Retrieves the DXF definition data of an entity. If app-list is supplied, includes registered -3 XDATA.",
        snippet: "(setq data (entget (entlast)))\n(setq rad (cdr (assoc 40 data)))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "entdel",
        signature: "(entdel ename) -> ename | nil",
        description: "Deletes the specified entity from the drawing or un-deletes it if previously deleted.",
        snippet: "(entdel (entlast))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "entlast",
        signature: "(entlast) -> ename | nil",
        description: "Returns the entity name (ENAME) of the last non-deleted main entity created in the drawing.",
        snippet: "(setq last-ent (entlast))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "entnext",
        signature: "(entnext [ename]) -> ename | nil",
        description: "Returns the first non-deleted entity name in the drawing, or the entity following the specified ename. From a block definition (tblobjname, or group -2 of its tblsearch record) it goes through the entities of the block and ends with nil.",
        snippet: "(setq cur (entnext))\n(while cur\n  (princ (cdr (assoc 0 (entget cur))))\n  (setq cur (entnext cur))\n)\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "entupd",
        signature: "(entupd ename) -> ename",
        description: "Refreshes the on-screen display of an entity after modification with entmod.",
        snippet: "(entupd (entlast))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "handent",
        signature: "(handent handle-str) -> ename | nil",
        description: "Finds an entity name (ENAME) associated with a persistent hexadecimal handle string.",
        snippet: "(setq ent (handent \"2B\"))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "regapp",
        signature: "(regapp application-name) -> application-name | nil",
        description: "Registers an extended data (XDATA) application name in the drawing database.",
        snippet: "(regapp \"MY_APP_NAME\")\n",
        category: "CAD Database",
        dxf_summary: None,
    },

    // ── 2. CAD Commands & Host Control ──────────────────────────────────────
    ApiDoc {
        name: "command",
        signature: "(command [cmd-token1 ...]) -> nil",
        description: "Executes CAD host commands step-by-step. Dual-mode commands automatically run their command-line (-) variant unless (initdia 1) is called first. Supports point lists, strings, PAUSE, and \"\" for Enter.",
        snippet: "(command \"_.LINE\" '(0 0 0) '(100 50 0) \"\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "command-s",
        signature: "(command-s [cmd-token1 ...]) -> nil",
        description: "Synchronously executes CAD host commands using command-line mode by default unless (initdia 1) is called first.",
        snippet: "(command-s \"_.LAYER\" \"_M\" \"Walls\" \"\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-cmdf",
        signature: "(vl-cmdf [cmd-token1 ...]) -> T | nil",
        description: "Evaluates all arguments and executes CAD host commands step-by-step, returning T when completed. Dual-mode commands run their command-line (-) variant unless (initdia 1) is called.",
        snippet: "(vl-cmdf \"_.INSERT\" \"MyBlock\" '(0 0 0) 1 1 0)\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "initdia",
        signature: "(initdia [dialogflag]) -> nil",
        description: "Forces the next CAD command invoked by (command ...) to display its GUI dialog box when dialogflag is omitted or non-zero, or suppresses it when 0 or nil.",
        snippet: "(initdia 1)\n(command \"LAYER\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "layoutlist",
        signature: "(layoutlist) -> list",
        description: "Returns the names of the paper space layouts in tab order.",
        snippet: "(foreach name (layoutlist) (print name))\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getvar",
        signature: "(getvar var-name) -> value",
        description: "Reads the current value of an OpenCAD Studio system variable (e.g. \"CLAYER\", \"OSMODE\").",
        snippet: "(setq cur-layer (getvar \"CLAYER\"))\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "setvar",
        signature: "(setvar var-name value) -> value",
        description: "Updates an OpenCAD Studio system variable (e.g. \"CLAYER\", \"OSMODE\").",
        snippet: "(setvar \"CLAYER\" \"0\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "alert",
        signature: "(alert message-str) -> nil",
        description: "Displays an informational dialog box with an OK button to the user.",
        snippet: "(alert \"Operation completed successfully!\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "add-line",
        signature: "(add-line pt1 pt2 [layer]) -> ename",
        description: "Direct host API helper: creates a line entity between pt1 and pt2 on optional layer.",
        snippet: "(add-line '(0.0 0.0 0.0) '(100.0 50.0 0.0) \"0\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "add-circle",
        signature: "(add-circle center radius [layer]) -> ename",
        description: "Direct host API helper: creates a circle entity at center with radius on optional layer.",
        snippet: "(add-circle '(50.0 50.0 0.0) 25.0 \"0\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },

    // ── 3. Interactive User Prompts ─────────────────────────────────────────
    ApiDoc {
        name: "getpoint",
        signature: "(getpoint [base-pt] [prompt-str]) -> (x y z) | nil",
        description: "Prompts the user to pick a coordinate point in the viewport with optional rubber-band line.",
        snippet: "(setq pt (getpoint \"\\nSpecify insertion point: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getcorner",
        signature: "(getcorner base-pt [prompt-str]) -> (x y z) | nil",
        description: "Prompts the user to pick the opposite corner of a rectangle from base-pt with live rubber-band box.",
        snippet: "(setq p1 (getpoint \"\\nPick first corner: \"))\n(setq p2 (getcorner p1 \"\\nPick opposite corner: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getdist",
        signature: "(getdist [base-pt] [prompt-str]) -> real | nil",
        description: "Prompts the user to specify a distance by entering a number or picking two points.",
        snippet: "(setq dist (getdist pt \"\\nSpecify offset distance: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getangle",
        signature: "(getangle [base-pt] [prompt-str]) -> real | nil",
        description: "Prompts the user for an angle in radians measured counter-clockwise from current 0-angle.",
        snippet: "(setq ang (getangle pt \"\\nSpecify rotation angle: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getorient",
        signature: "(getorient [base-pt] [prompt-str]) -> real | nil",
        description: "Prompts the user for an absolute orientation angle in radians (0 always east).",
        snippet: "(setq ang (getorient pt \"\\nSpecify orientation: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getstring",
        signature: "(getstring [has-spaces-flag] [prompt-str]) -> string",
        description: "Prompts the user to enter a text string at the command line. If has-spaces-flag is T, spaces are allowed.",
        snippet: "(setq name (getstring T \"\\nEnter part label: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getint",
        signature: "(getint [prompt-str]) -> integer | nil",
        description: "Prompts the user to enter a whole integer value.",
        snippet: "(setq count (getint \"\\nEnter number of items: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getreal",
        signature: "(getreal [prompt-str]) -> real | nil",
        description: "Prompts the user to enter a floating-point real number.",
        snippet: "(setq scale (getreal \"\\nEnter scale factor <1.0>: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getkword",
        signature: "(getkword [prompt-str]) -> string | nil",
        description: "Prompts the user for one of the keywords previously established by (initget).",
        snippet: "(initget 1 \"Yes No\")\n(setq ans (getkword \"\\nProceed? [Yes/No]: \"))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "initget",
        signature: "(initget [bits] [keywords-str]) -> nil",
        description: "Initializes input constraints (bits: 1=no null, 2=no zero, 4=no negative) and keywords for next get* call.",
        snippet: "(initget (+ 1 2 4) \"Red Green Blue\")\n",
        category: "Interactive",
        dxf_summary: None,
    },

    // ── 4. Selection Sets (ss*) & Entity Picking ────────────────────────────
    ApiDoc {
        name: "entsel",
        signature: "(entsel [prompt-str]) -> (ename (x y z)) | kw-str | nil",
        description: "Prompts the user to select a single entity in the viewport and returns (ename pick-pt), a matched keyword string if established via initget (bits are ignored), or nil on Enter/cancel (setting ERRNO to 52).",
        snippet: "(if (setq sel (entsel \"\\nSelect object: \"))\n  (progn\n    (setq ent (car sel))\n    (setq pt  (cadr sel))\n    (entget ent)\n  )\n)\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "nentsel",
        signature: "(nentsel [prompt-str]) -> (ename (x y z)) | nil",
        description: "Prompts the user to select a single entity or nested subentity in the viewport and returns its entity name and pick point coordinates, or nil on cancel.",
        snippet: "(if (setq sel (nentsel \"\\nSelect entity: \"))\n  (entget (car sel))\n)\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "nentselp",
        signature: "(nentselp [prompt-str] [pt]) -> (ename (x y z)) | nil",
        description: "Prompts the user to select an entity or nested subentity (with optional prompt string and pick point) and returns its entity name and pick point, or nil.",
        snippet: "(if (setq sel (nentselp \"\\nSelect entity: \"))\n  (car sel)\n)\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ssget",
        signature: "(ssget [mode] [pt1 [pt2]] [filter-alist]) -> pickset | nil",
        description: "Creates a selection set of entities matching interactive picks, windows (\"W\"), crossing (\"C\"), or \"X\" with DXF filter.",
        snippet: "(setq ss (ssget \"X\" '((0 . \"CIRCLE\") (8 . \"WALLS\"))))\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "sslength",
        signature: "(sslength pickset) -> integer",
        description: "Returns the number of entity names contained in selection set pickset.",
        snippet: "(setq count (sslength ss))\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ssname",
        signature: "(ssname pickset index) -> ename | nil",
        description: "Returns the entity name (ENAME) at 0-based index in the selection set.",
        snippet: "(setq ent (ssname ss 0))\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ssadd",
        signature: "(ssadd [ename [pickset]]) -> pickset",
        description: "Creates an empty selection set, or adds ename to an existing selection set.",
        snippet: "(setq ss (ssadd (entlast) ss))\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ssdel",
        signature: "(ssdel ename pickset) -> pickset | nil",
        description: "Removes an entity name from a selection set.",
        snippet: "(ssdel (entlast) ss)\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ssmemb",
        signature: "(ssmemb ename pickset) -> ename | nil",
        description: "Tests whether an entity name belongs to the selection set. Returns ename if present, nil otherwise.",
        snippet: "(if (ssmemb ent ss) (princ \"\\nIn selection\"))\n",
        category: "Selection Sets",
        dxf_summary: None,
    },

    // ── 5. Special Forms & Flow Control ─────────────────────────────────────
    ApiDoc {
        name: "defun",
        signature: "(defun name ([param ...] [/ local ...]) expr ...) -> symbol",
        description: "Defines a function. Prefixing name with c: (e.g. c:mycmd) exposes it as a top-level CAD command.",
        snippet: "(defun c:drawbox (/ p1 p2)\n  (setq p1 (getpoint \"\\nFirst corner: \"))\n  (setq p2 (getcorner p1 \"\\nOther corner: \"))\n  (command \"_.RECTANG\" p1 p2)\n  (princ)\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "setq",
        signature: "(setq sym1 expr1 [sym2 expr2 ...]) -> value",
        description: "Assigns the result of evaluating each expression to its preceding symbol and returns the last value.",
        snippet: "(setq r 25.0\n      area (* pi r r))\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "set",
        signature: "(set sym-expr val-expr) -> value",
        description: "Evaluates sym-expr to obtain a symbol and assigns val-expr to it.",
        snippet: "(set (read \"MY_VAR\") 42)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "function",
        signature: "(function sym | lambda-expr) -> function",
        description: "Same as quote, for a function passed as an argument.",
        snippet: "(mapcar (function (lambda (x) (* x x))) '(1 2 3))\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "quote",
        signature: "(quote expr) -> expr",
        description: "Returns expr unevaluated without computing it. Abbreviated as 'expr.",
        snippet: "'(10 20 30)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "lambda",
        signature: "(lambda ([param ...] [/ local ...]) expr ...) -> closure",
        description: "Creates an anonymous function closure, commonly used with mapcar, apply, or vl-remove-if.",
        snippet: "(mapcar '(lambda (x) (* x 2)) '(1 2 3 4))\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "if",
        signature: "(if test-expr then-expr [else-expr]) -> value",
        description: "Evaluates test-expr. If non-nil, returns then-expr; otherwise evaluates and returns optional else-expr.",
        snippet: "(if (> radius 0.0)\n  (princ \"\\nValid radius\")\n  (princ \"\\nInvalid radius\")\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "cond",
        signature: "(cond (test1 expr ...) [(test2 expr ...) ...]) -> value",
        description: "Evaluates test clauses in sequence until one is non-nil, then evaluates and returns that clause's expressions.",
        snippet: "(cond\n  ((= typ \"LINE\") (princ \"\\nLine\"))\n  ((= typ \"CIRCLE\") (princ \"\\nCircle\"))\n  (t (princ \"\\nOther\"))\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "while",
        signature: "(while test-expr body-expr ...) -> value",
        description: "Repeatedly executes body-expr expressions as long as test-expr evaluates to non-nil.",
        snippet: "(setq i 0)\n(while (< i 10)\n  (princ i)\n  (setq i (1+ i))\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "repeat",
        signature: "(repeat count-int body-expr ...) -> value",
        description: "Executes body-expr expressions count times.",
        snippet: "(repeat 5\n  (princ \"*\")\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "foreach",
        signature: "(foreach var list body-expr ...) -> value",
        description: "Iterates through each element in list, binding var to each item and evaluating body-expr.",
        snippet: "(foreach item '(\"A\" \"B\" \"C\")\n  (princ item)\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "progn",
        signature: "(progn body-expr ...) -> value",
        description: "Evaluates multiple expressions sequentially and returns the result of the final expression.",
        snippet: "(if flag\n  (progn\n    (princ \"\\nTrue: \")\n    (setq count (1+ count))\n  )\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "and",
        signature: "(and expr ...) -> boolean",
        description: "Evaluates expressions from left to right; returns nil immediately if any evaluates to nil, else returns T.",
        snippet: "(if (and (> x 0) (< x 100)) (princ \"\\nIn range\"))\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "or",
        signature: "(or expr ...) -> boolean",
        description: "Evaluates expressions from left to right; returns T immediately if any is non-nil, else returns nil.",
        snippet: "(if (or (= c \"R\") (= c \"Red\")) (princ \"\\nRed chosen\"))\n",
        category: "Control Flow",
        dxf_summary: None,
    },

    // ── 6. Evaluation, Logic & Predicates ───────────────────────────────────
    ApiDoc {
        name: "eval",
        signature: "(eval expr) -> value",
        description: "Evaluates an expression and returns the result.",
        snippet: "(eval '(+ 10 20))\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "apply",
        signature: "(apply func arg-list) -> value",
        description: "Applies a function to a list of arguments.",
        snippet: "(apply '+ '(1 2 3 4 5))\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "mapcar",
        signature: "(mapcar func list1 [list2 ...]) -> list",
        description: "Applies func element-wise across one or more lists and returns a list of the results.",
        snippet: "(mapcar '+ '(1 2 3) '(10 20 30))\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "boundp",
        signature: "(boundp sym) -> boolean",
        description: "Returns T if symbol is bound to a non-nil value in current environment, nil otherwise.",
        snippet: "(if (boundp 'my-var) (princ \"\\nBound\"))\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "null",
        signature: "(null expr) -> boolean",
        description: "Returns T if expr evaluates to nil, nil otherwise.",
        snippet: "(if (null ss) (princ \"\\nNothing selected\"))\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "not",
        signature: "(not expr) -> boolean",
        description: "Returns T if expr is nil, nil if expr is non-nil.",
        snippet: "(if (not (= a b)) (princ \"\\nNot equal\"))\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "type",
        signature: "(type expr) -> symbol",
        description: "Returns symbol representing the data type of expr (e.g. REAL, INT, STR, LIST, ENAME, PICKSET).",
        snippet: "(setq t (type 42)) ; => INT\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "=",
        signature: "(= num1 num2 ...) -> boolean",
        description: "Returns T if all numerical or string arguments are equal.",
        snippet: "(= 10 10.0)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "/=",
        signature: "(/= expr1 expr2 ...) -> boolean",
        description: "Returns T if arguments are not equal.",
        snippet: "(/= a b)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "<",
        signature: "(< num1 num2 ...) -> boolean",
        description: "Returns T if each argument is strictly less than the following argument.",
        snippet: "(< 1 2 3)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "<=",
        signature: "(<= num1 num2 ...) -> boolean",
        description: "Returns T if each argument is less than or equal to the following argument.",
        snippet: "(<= 1 1 2)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: ">",
        signature: "(> num1 num2 ...) -> boolean",
        description: "Returns T if each argument is strictly greater than the following argument.",
        snippet: "(> 3 2 1)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: ">=",
        signature: "(>= num1 num2 ...) -> boolean",
        description: "Returns T if each argument is greater than or equal to the following argument.",
        snippet: "(>= 2 2 1)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "eq",
        signature: "(eq expr1 expr2) -> boolean",
        description: "Returns T if expr1 and expr2 are identical (point to identical memory address or atom).",
        snippet: "(eq a a)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "equal",
        signature: "(equal expr1 expr2 [fuzz]) -> boolean",
        description: "Returns T if expr1 and expr2 evaluate to the same value within optional numerical tolerance fuzz.",
        snippet: "(equal 1.000001 1.0 1e-4)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "atom",
        signature: "(atom expr) -> boolean",
        description: "Returns T if expr is not a list (or is nil), nil otherwise.",
        snippet: "(atom \"hello\") ; => T\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "listp",
        signature: "(listp expr) -> boolean",
        description: "Returns T if expr is a list or nil, nil otherwise.",
        snippet: "(listp '(1 2))\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "numberp",
        signature: "(numberp expr) -> boolean",
        description: "Returns T if expr is an integer or real number.",
        snippet: "(numberp 3.14)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "zerop",
        signature: "(zerop num) -> boolean",
        description: "Returns T if num evaluates to zero (integer or float), nil otherwise.",
        snippet: "(zerop 0.0)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "minusp",
        signature: "(minusp num) -> boolean",
        description: "Returns T if num evaluates to a negative number.",
        snippet: "(minusp -5.2)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },

    // ── 7. Math & Geometry ──────────────────────────────────────────────────
    ApiDoc {
        name: "+",
        signature: "(+ [num1 num2 ...]) -> number",
        description: "Returns the sum of all arguments.",
        snippet: "(+ 10 20 30)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "-",
        signature: "(- num1 [num2 ...]) -> number",
        description: "Subtracts subsequent numbers from num1, or negates num1 if only one argument is provided.",
        snippet: "(- 100 25 10)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "*",
        signature: "(* [num1 num2 ...]) -> number",
        description: "Returns the product of all arguments.",
        snippet: "(* 2 3 4)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "/",
        signature: "(/ [num1 num2 ...]) -> number",
        description: "Divides num1 by subsequent numbers. Note: integer division produces integer result unless a float is involved.",
        snippet: "(/ 100.0 4.0)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "1+",
        signature: "(1+ num) -> number",
        description: "Increments num by 1.",
        snippet: "(1+ i)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "1-",
        signature: "(1- num) -> number",
        description: "Decrements num by 1.",
        snippet: "(1- i)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "abs",
        signature: "(abs num) -> number",
        description: "Returns the absolute value of num.",
        snippet: "(abs -42.5)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "max",
        signature: "(max num1 num2 ...) -> number",
        description: "Returns the largest numerical value among arguments.",
        snippet: "(max 10 25 5)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "min",
        signature: "(min num1 num2 ...) -> number",
        description: "Returns the smallest numerical value among arguments.",
        snippet: "(min 10 25 5)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "rem",
        signature: "(rem [num1 num2 ...]) -> number",
        description: "Returns remainder of num1 divided by num2 (modulo); more numbers divide each remainder by the next one.",
        snippet: "(rem 10 3) ; => 1\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "sqrt",
        signature: "(sqrt num) -> real",
        description: "Returns the square root of num.",
        snippet: "(sqrt 144.0)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "expt",
        signature: "(expt base power) -> number",
        description: "Returns base raised to the power exponent.",
        snippet: "(expt 2 8) ; => 256\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "sin",
        signature: "(sin angle-rad) -> real",
        description: "Returns the sine of an angle specified in radians.",
        snippet: "(sin (/ pi 2.0))\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "cos",
        signature: "(cos angle-rad) -> real",
        description: "Returns the cosine of an angle specified in radians.",
        snippet: "(cos pi)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "atan",
        signature: "(atan y [x]) -> real",
        description: "Returns arc-tangent of y, or two-argument atan2(y, x) in radians.",
        snippet: "(atan 1.0 1.0) ; => (/ pi 4.0)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "distance",
        signature: "(distance pt1 pt2) -> real",
        description: "Calculates the 2D or 3D Euclidean distance between two point lists.",
        snippet: "(setq d (distance '(0 0 0) '(100 50 0)))\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "angle",
        signature: "(angle pt1 pt2) -> real",
        description: "Calculates the angle in radians from pt1 to pt2 measured counter-clockwise from the X axis.",
        snippet: "(setq a (angle '(0 0) '(10 10)))\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "polar",
        signature: "(polar pt angle-rad distance) -> (x y [z])",
        description: "Returns a point offset from pt at angle-rad by distance.",
        snippet: "(setq next-pt (polar pt (* 0.5 pi) 50.0))\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "inters",
        signature: "(inters pt1 pt2 pt3 pt4 [on-segment-flag]) -> (x y z) | nil",
        description: "Finds the intersection point of two lines. If on-segment-flag is non-nil or omitted, restricts to segments.",
        snippet: "(setq int-pt (inters '(0 0) '(100 100) '(0 100) '(100 0)))\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },

    // ── 8. List Manipulation ────────────────────────────────────────────────
    ApiDoc {
        name: "car",
        signature: "(car list) -> first-elem",
        description: "Returns the first element of a list.",
        snippet: "(car '(10 20 30)) ; => 10\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "cdr",
        signature: "(cdr list) -> tail-list",
        description: "Returns all elements of list following the first element, or value of a dotted pair.",
        snippet: "(cdr '(10 20 30)) ; => (20 30)\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "cadr",
        signature: "(cadr list) -> second-elem",
        description: "Returns the second element of list (car of cdr).",
        snippet: "(cadr '(10 20 30)) ; => 20\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "caddr",
        signature: "(caddr list) -> third-elem",
        description: "Returns the third element of list (car of cdr of cdr).",
        snippet: "(caddr '(10 20 30)) ; => 30\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "cons",
        signature: "(cons elem list-or-elem) -> list | dotted-pair",
        description: "Prepends elem to list, or constructs a dotted pair (a . b) if second argument is an atom.",
        snippet: "(cons 10 '(20.0 30.0 0.0))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "list",
        signature: "(list [elem1 elem2 ...]) -> list",
        description: "Constructs and returns a new list containing the evaluated arguments.",
        snippet: "(list '(0 . \"LINE\") (cons 10 p1) (cons 11 p2))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "append",
        signature: "(append [list1 list2 ...]) -> list",
        description: "Combines multiple lists into a single flat list.",
        snippet: "(append '(1 2) '(3 4))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "reverse",
        signature: "(reverse list) -> list",
        description: "Returns a copy of list with elements in reverse order.",
        snippet: "(reverse '(1 2 3))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "length",
        signature: "(length list) -> integer",
        description: "Returns the total number of elements in list.",
        snippet: "(length '(1 2 3 4))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "nth",
        signature: "(nth index list) -> element | nil",
        description: "Returns the element at 0-based index in list.",
        snippet: "(nth 1 '(\"A\" \"B\" \"C\")) ; => \"B\"\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "last",
        signature: "(last list) -> element",
        description: "Returns the last element of list.",
        snippet: "(last '(1 2 3 4)) ; => 4\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "assoc",
        signature: "(assoc key alist) -> pair | nil",
        description: "Searches an association list for the first pair whose car matches key. Crucial for reading DXF codes.",
        snippet: "(cdr (assoc 40 (entget (entlast))))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "member",
        signature: "(member expr list) -> tail-list | nil",
        description: "Returns the tail of list starting with the first element matching expr, or nil if not found.",
        snippet: "(member 'B '(A B C))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "subst",
        signature: "(subst new-elem old-elem list) -> list",
        description: "Returns a copy of list with every occurrence of old-elem replaced by new-elem. Crucial for entmod updates.",
        snippet: "(setq ent (subst '(40 . 50.0) (assoc 40 ent) ent))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },

    // ── 9. Strings & Conversions ────────────────────────────────────────────
    ApiDoc {
        name: "strcat",
        signature: "(strcat [str1 str2 ...]) -> string",
        description: "Concatenates multiple strings into a single string.",
        snippet: "(strcat \"Layer: \" \"WALLS\")\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "strlen",
        signature: "(strlen [str1 ...]) -> integer",
        description: "Returns the total number of characters in the string(s).",
        snippet: "(strlen \"OpenCAD\") ; => 7\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "substr",
        signature: "(substr str start [length]) -> string",
        description: "Extracts a substring starting at 1-based index start for optional length characters.",
        snippet: "(substr \"OpenCAD\" 1 4) ; => \"Open\"\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "strcase",
        signature: "(strcase str [which]) -> string",
        description: "Converts str to uppercase (default), or lowercase if which is non-nil.",
        snippet: "(strcase \"Walls\" T) ; => \"walls\"\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "itoa",
        signature: "(itoa integer) -> string",
        description: "Converts an integer to a string representation.",
        snippet: "(itoa 42) ; => \"42\"\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "atoi",
        signature: "(atoi string) -> integer",
        description: "Parses a string into an integer.",
        snippet: "(atoi \"42\") ; => 42\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "atof",
        signature: "(atof string) -> real",
        description: "Parses a string into a floating-point real number.",
        snippet: "(atof \"3.14159\")\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "rtos",
        signature: "(rtos num [mode [precision]]) -> string",
        description: "Formats a real number as a string. mode: 1=scientific, 2=decimal (default). precision defaults to 4.",
        snippet: "(rtos 25.1256 2 2) ; => \"25.13\"\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "angtos",
        signature: "(angtos ang-rad [mode [precision]]) -> string",
        description: "Formats an angle in radians as a string. mode: 0=degrees, 1=deg/min/sec, 2=grads, 3=radians.",
        snippet: "(angtos pi 0 1) ; => \"180.0\"\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "angtof",
        signature: "(angtof str [mode]) -> real | nil",
        description: "Parses a formatted angle string into radians.",
        snippet: "(angtof \"90\" 0) ; => 1.5707963267948966\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "distof",
        signature: "(distof str [mode]) -> real | nil",
        description: "Parses a distance string into a real number.",
        snippet: "(distof \"12.5\") ; => 12.5\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ascii",
        signature: "(ascii str) -> integer",
        description: "Returns the ASCII integer code of the first character in str.",
        snippet: "(ascii \"A\") ; => 65\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "chr",
        signature: "(chr int) -> string",
        description: "Converts an ASCII integer code to a single-character string.",
        snippet: "(chr 65) ; => \"A\"\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "read",
        signature: "(read str) -> atom | list",
        description: "Parses the first Lisp expression from str without evaluating it.",
        snippet: "(read \"(10 20 30)\")\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "wcmatch",
        signature: "(wcmatch str pattern) -> boolean",
        description: "Performs wild-card pattern matching on str using *, ?, #, ~, and comma-separated patterns.",
        snippet: "(wcmatch \"WALL-10\" \"WALL*\") ; => T\n",
        category: "Strings",
        dxf_summary: None,
    },

    // ── 10. Console, Files & Environment ────────────────────────────────────
    ApiDoc {
        name: "princ",
        signature: "(princ [expr [file-desc]]) -> expr",
        description: "Prints expression to the command line without escaping strings. (princ) suppresses echo.",
        snippet: "(princ \"\\nDone.\")\n(princ)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "prin1",
        signature: "(prin1 [expr [file-desc]]) -> expr",
        description: "Prints expression to the command line escaping strings with quotes and control characters.",
        snippet: "(prin1 '(10 \"text\" 3.14))\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "print",
        signature: "(print [expr [file-desc]]) -> expr",
        description: "Prints a newline, then prin1 of expr, followed by a trailing space.",
        snippet: "(print val)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "prompt",
        signature: "(prompt msg-str) -> nil",
        description: "Displays a prompt message on the command line.",
        snippet: "(prompt \"\\nStarting process...\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "open",
        signature: "(open filename-str mode-str) -> file-desc | nil",
        description: "Opens a file for reading (\"r\"), writing (\"w\"), or appending (\"a\"). Returns nil if the file cannot be opened.",
        snippet: "(setq f (open \"data.txt\" \"w\"))\n(write-line \"Point,10,20\" f)\n(close f)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "close",
        signature: "(close file-desc) -> nil",
        description: "Closes an open file descriptor.",
        snippet: "(close f)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "read-line",
        signature: "(read-line [file-desc]) -> string | nil",
        description: "Reads a line of text from file-desc or standard input. A line that is not UTF-8 is read as Windows-1252, as load reads source files.",
        snippet: "(setq line (read-line f))\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "write-line",
        signature: "(write-line str [file-desc]) -> string",
        description: "Writes a string followed by a newline to file-desc or standard output.",
        snippet: "(write-line \"Header\" f)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "findfile",
        signature: "(findfile filename-str) -> path-str | nil",
        description: "Searches the system paths for filename and returns its full path if found.",
        snippet: "(setq path (findfile \"myscript.lsp\"))\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "load",
        signature: "(load filename-str [onfailure]) -> value",
        description: "Loads and evaluates an OpenCAD LISP file (.lsp).",
        snippet: "(load \"myscript\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getenv",
        signature: "(getenv var-name) -> string | nil",
        description: "Retrieves the value of an operating system environment variable.",
        snippet: "(getenv \"APPDATA\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "startapp",
        signature: "(startapp appcmd [file]) -> integer | nil",
        description: "Starts a program (found on PATH when not a full path), opening file with it. Returns a positive integer when it started, nil when it did not.",
        snippet: "(startapp \"notepad\" \"C:/Temp/notes.txt\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "setenv",
        signature: "(setenv var-name value) -> string",
        description: "Sets the value of an operating system environment variable.",
        snippet: "(setenv \"MY_CONFIG\" \"C:/Config\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },

    // ── 11. Extended LISP Functions (vl-*) ───────────────────────────────────
    ApiDoc {
        name: "vl-load-com",
        signature: "(vl-load-com) -> T",
        description: "Initializes extended LISP and object model environment.",
        snippet: "(vl-load-com)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "gc",
        signature: "(gc) -> nil",
        description: "Kept for older programs: memory is freed as values go out of use, so it does nothing.",
        snippet: "(gc)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "acet-str-format",
        signature: "(acet-str-format format [arg ...]) -> string",
        description: "Returns format with each %1 to %9 replaced by that argument, as princ shows it.",
        snippet: "(acet-str-format \"%1 objects on layer %2\" 12 \"WALLS\")\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-search",
        signature: "(vl-string-search pattern str [start-pos]) -> integer | nil",
        description: "Returns 0-based index of pattern in str, or nil if not found.",
        snippet: "(vl-string-search \"CAD\" \"OpenCAD\") ; => 4\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-subst",
        signature: "(vl-string-subst new-str pattern str [start-pos]) -> string",
        description: "Replaces the first occurrence of pattern in str with new-str.",
        snippet: "(vl-string-subst \"2D\" \"3D\" \"3D Model\") ; => \"2D Model\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-trim",
        signature: "(vl-string-trim char-set str) -> string",
        description: "Strips characters in char-set from both ends of str.",
        snippet: "(vl-string-trim \" \\t\\n\" \"  hello  \") ; => \"hello\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-left-trim",
        signature: "(vl-string-left-trim char-set str) -> string",
        description: "Strips characters in char-set from the beginning of str.",
        snippet: "(vl-string-left-trim \" \" \"  abc\") ; => \"abc\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-right-trim",
        signature: "(vl-string-right-trim char-set str) -> string",
        description: "Strips characters in char-set from the end of str.",
        snippet: "(vl-string-right-trim \" \" \"abc  \") ; => \"abc\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-translate",
        signature: "(vl-string-translate src-set dest-set str) -> string",
        description: "Replaces characters in str matching src-set with corresponding characters in dest-set.",
        snippet: "(vl-string-translate \"abc\" \"123\" \"cab\") ; => \"312\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string->list",
        signature: "(vl-string->list str) -> integer-list",
        description: "Converts a string into a list of ASCII character codes.",
        snippet: "(vl-string->list \"AB\") ; => (65 66)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-list->string",
        signature: "(vl-list->string int-list) -> string",
        description: "Converts a list of ASCII integer codes into a string.",
        snippet: "(vl-list->string '(65 66)) ; => \"AB\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-remove",
        signature: "(vl-remove elem list) -> list",
        description: "Removes all elements equal to elem from list.",
        snippet: "(vl-remove 0 '(1 0 2 0 3)) ; => (1 2 3)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-remove-if",
        signature: "(vl-remove-if predicate-fn list) -> list",
        description: "Removes all elements from list for which predicate-fn returns non-nil.",
        snippet: "(vl-remove-if 'minusp '(-1 2 -3 4)) ; => (2 4)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-remove-if-not",
        signature: "(vl-remove-if-not predicate-fn list) -> list",
        description: "Keeps only elements from list for which predicate-fn returns non-nil (filter).",
        snippet: "(vl-remove-if-not 'numberp '(1 \"A\" 2 \"B\")) ; => (1 2)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-position",
        signature: "(vl-position elem list) -> integer | nil",
        description: "Returns the 0-based index of elem in list, or nil if not found.",
        snippet: "(vl-position \"B\" '(\"A\" \"B\" \"C\")) ; => 1\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-sort",
        signature: "(vl-sort list compare-fn) -> sorted-list",
        description: "Sorts list using the provided comparison function.",
        snippet: "(vl-sort '(5 2 8 1) '<) ; => (1 2 5 8)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-sort-i",
        signature: "(vl-sort-i list compare-fn) -> index-list",
        description: "Returns a list of 0-based indices corresponding to the sorted order of elements in list.",
        snippet: "(vl-sort-i '(50 20 80) '<) ; => (1 0 2)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-bb-set",
        signature: "(vl-bb-set 'sym value) -> value",
        description: "Stores value under sym on the blackboard, which all open drawings share.",
        snippet: "(vl-bb-set '*last-scale* 50.0)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-bb-ref",
        signature: "(vl-bb-ref 'sym) -> value | nil",
        description: "Returns the value stored under sym on the blackboard, or nil.",
        snippet: "(setq sc (vl-bb-ref '*last-scale*))\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-doc-set",
        signature: "(vl-doc-set 'sym value) -> value",
        description: "Sets sym in the current drawing's namespace.",
        snippet: "(vl-doc-set 'my-var 10)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-doc-ref",
        signature: "(vl-doc-ref 'sym) -> value | nil",
        description: "Returns the value of sym in the current drawing's namespace, or nil.",
        snippet: "(vl-doc-ref 'my-var)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-every",
        signature: "(vl-every predicate-fn list1 [list2 ...]) -> boolean",
        description: "Returns T if predicate-fn returns non-nil for every element in list(s).",
        snippet: "(vl-every 'numberp '(1 2 3))\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-some",
        signature: "(vl-some predicate-fn list1 [list2 ...]) -> value",
        description: "Returns the first non-nil result of predicate-fn applied to elements of list(s).",
        snippet: "(vl-some 'minusp '(1 -2 3)) ; => T\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-filename-base",
        signature: "(vl-filename-base filepath-str) -> string",
        description: "Extracts the base file name from a path without directory or extension.",
        snippet: "(vl-filename-base \"C:/drawings/part.dwg\") ; => \"part\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-filename-directory",
        signature: "(vl-filename-directory filepath-str) -> string | nil",
        description: "Extracts the directory portion of a file path.",
        snippet: "(vl-filename-directory \"C:/drawings/part.dwg\") ; => \"C:/drawings\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-filename-extension",
        signature: "(vl-filename-extension filepath-str) -> string | nil",
        description: "Extracts the extension from a file path including the leading dot (e.g. \".dwg\").",
        snippet: "(vl-filename-extension \"part.dwg\") ; => \".dwg\"\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-file-copy",
        signature: "(vl-file-copy src-path dst-path [append-flag]) -> integer | nil",
        description: "Copies or appends a file on disk.",
        snippet: "(vl-file-copy \"src.txt\" \"dst.txt\")\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-file-delete",
        signature: "(vl-file-delete filepath-str) -> boolean",
        description: "Deletes a file from the disk.",
        snippet: "(vl-file-delete \"temp.txt\")\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-file-size",
        signature: "(vl-file-size filepath-str) -> integer | nil",
        description: "Returns the size of a file in bytes, or nil if file not found.",
        snippet: "(vl-file-size \"part.dxf\")\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-directory-files",
        signature: "(vl-directory-files [dir [pattern [mode]]]) -> string-list",
        description: "Lists files or folders in dir. mode: -1=dirs only, 1=files only, 0=all.",
        snippet: "(vl-directory-files \".\" \"*.lsp\" 1)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-catch-all-apply",
        signature: "(vl-catch-all-apply func arg-list) -> value | error-object",
        description: "Safely invokes func with args catching any execution error without aborting.",
        snippet: "(setq res (vl-catch-all-apply '/ '(10 0)))\n(if (vl-catch-all-error-p res)\n  (princ (vl-catch-all-error-message res))\n)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-catch-all-error-p",
        signature: "(vl-catch-all-error-p obj) -> boolean",
        description: "Returns T if obj is an error object returned by vl-catch-all-apply, nil otherwise.",
        snippet: "(vl-catch-all-error-p res)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-catch-all-error-message",
        signature: "(vl-catch-all-error-message error-obj) -> string",
        description: "Extracts the error message string from an error object returned by vl-catch-all-apply.",
        snippet: "(princ (vl-catch-all-error-message res))\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },

    // ── 12. Object Model Emulation (vlax-* / vla-*) ─────────────────────────
    ApiDoc {
        name: "vlax-get-acad-object",
        signature: "(vlax-get-acad-object) -> vla-object",
        description: "Returns the top-level CAD application VLA object.",
        snippet: "(setq app (vlax-get-acad-object))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-ActiveDocument",
        signature: "(vla-get-ActiveDocument app) -> vla-object",
        description: "Returns the active drawing document VLA object for app.",
        snippet: "(setq doc (vla-get-ActiveDocument (vlax-get-acad-object)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-StartUndoMark",
        signature: "(vla-StartUndoMark doc) -> nil",
        description: "Begins a grouped undo mark on doc so subsequent drawing edits undo as a single step until vla-EndUndoMark is called.",
        snippet: "(vla-StartUndoMark doc)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-EndUndoMark",
        signature: "(vla-EndUndoMark doc) -> nil",
        description: "Ends the current grouped undo mark started by vla-StartUndoMark on doc.",
        snippet: "(vla-EndUndoMark doc)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-ename->vla-object",
        signature: "(vlax-ename->vla-object ename) -> vla-object",
        description: "Converts an OpenCAD LISP entity name (ENAME) to a VLA object wrapper.",
        snippet: "(setq obj (vlax-ename->vla-object (entlast)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-vla-object->ename",
        signature: "(vlax-vla-object->ename vla-obj) -> ename",
        description: "Converts a VLA object wrapper back to an OpenCAD LISP entity name (ENAME).",
        snippet: "(setq ent (vlax-vla-object->ename obj))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-get-property",
        signature: "(vlax-get-property vla-obj prop-sym) -> value",
        description: "Retrieves an object property (e.g. 'Layer, 'Radius, 'Center, 'Area, 'Length) from vla-obj.",
        snippet: "(setq r (vlax-get-property obj 'Radius))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-put-property",
        signature: "(vlax-put-property vla-obj prop-sym value) -> nil",
        description: "Sets an object property (e.g. 'Layer, 'Radius, 'Color) on vla-obj.",
        snippet: "(vlax-put-property obj 'Layer \"WALLS\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-get",
        signature: "(vlax-get vla-obj prop-sym) -> value",
        description: "Shorthand alias for vlax-get-property with automatic type conversion.",
        snippet: "(setq r (vlax-get obj 'Radius))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-put",
        signature: "(vlax-put vla-obj prop-sym value) -> nil",
        description: "Shorthand alias for vlax-put-property with automatic type conversion.",
        snippet: "(vlax-put obj 'Layer \"0\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-invoke-method",
        signature: "(vlax-invoke-method vla-obj method-sym [args ...]) -> value",
        description: "Invokes an object method (e.g. 'Delete, 'Update) on vla-obj.",
        snippet: "(vlax-invoke-method obj 'Delete)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-invoke",
        signature: "(vlax-invoke vla-obj method-sym [args ...]) -> value",
        description: "Shorthand alias for vlax-invoke-method with automatic argument conversion.",
        snippet: "(vlax-invoke surface 'FindElevationAtXY 1250.0 830.0) ; level of a civil TIN surface\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-ldata-get",
        signature: "(vlax-ldata-get dict-or-object item-key [default-val [private]]) -> value",
        description: "Retrieves Lisp data stored under dict-key and item-key in the drawing's extension dictionary.",
        snippet: "(setq val (vlax-ldata-get \"MyApp\" \"Scale\" 1.0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-ldata-put",
        signature: "(vlax-ldata-put dict-or-object item-key value [private]) -> value",
        description: "Stores arbitrary Lisp data persistently in the drawing under dict-key and item-key.",
        snippet: "(vlax-ldata-put \"MyApp\" \"Scale\" 2.5)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-ldata-delete",
        signature: "(vlax-ldata-delete dict-or-object item-key [private]) -> boolean",
        description: "Deletes an LData item from the drawing dictionary.",
        snippet: "(vlax-ldata-delete \"MyApp\" \"Scale\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-ldata-list",
        signature: "(vlax-ldata-list dict-or-object [private]) -> alist",
        description: "Lists all (key . value) pairs stored under dict-key.",
        snippet: "(vlax-ldata-list \"MyApp\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getstartpoint",
        signature: "(vlax-curve-getstartpoint curve-ent) -> (x y z)",
        description: "Returns the 3D start point of a curve entity (Line, Arc, Polyline, Circle).",
        snippet: "(setq p1 (vlax-curve-getstartpoint (entlast)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getendpoint",
        signature: "(vlax-curve-getendpoint curve-ent) -> (x y z)",
        description: "Returns the 3D end point of a curve entity (Line, Arc, Polyline, Circle).",
        snippet: "(setq p2 (vlax-curve-getendpoint (entlast)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-make-variant",
        signature: "(vlax-make-variant [value [type-int]]) -> variant",
        description: "Wraps a Lisp value into a variant container.",
        snippet: "(setq var (vlax-make-variant 100.0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-variant-value",
        signature: "(vlax-variant-value variant) -> value",
        description: "Unwraps and returns the raw Lisp value from a variant.",
        snippet: "(vlax-variant-value var)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-make-safearray",
        signature: "(vlax-make-safearray type-int bounds-list) -> safearray",
        description: "Creates a SafeArray container.",
        snippet: "(vlax-make-safearray 5 '(0 . 2))\n",
        category: "Object Model",
        dxf_summary: None,
    },

    // ── DCL dialogs ──────────────────────────────────────────────────────────
    ApiDoc {
        name: "load_dialog",
        signature: "(load_dialog file) -> int",
        description: "Reads a DCL file (\".dcl\" is added when there is no extension) and returns its id, or a negative number when it cannot be read.",
        snippet: "(setq id (load_dialog \"my_tool\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "unload_dialog",
        signature: "(unload_dialog id) -> nil",
        description: "Forgets a DCL file read by load_dialog.",
        snippet: "(unload_dialog id)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "new_dialog",
        signature: "(new_dialog name id [action]) -> T | nil",
        description: "Opens the dialog with that name from a loaded DCL file. start_dialog shows it.
- [action] (string): the action of the tiles that have none of their own",
        snippet: "(if (new_dialog \"main\" id)
  (start_dialog)
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "start_dialog",
        signature: "(start_dialog) -> int",
        description: "Shows the dialog and waits until it is closed. Returns 1 for OK, 0 for Cancel, or the number given to done_dialog.",
        snippet: "(setq status (start_dialog))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "done_dialog",
        signature: "(done_dialog [status])",
        description: "Closes the dialog. Called from an action.",
        snippet: "(action_tile \"pick\" \"(done_dialog 2)\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "term_dialog",
        signature: "(term_dialog) -> nil",
        description: "Closes all open dialogs.",
        snippet: "(term_dialog)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "action_tile",
        signature: "(action_tile key action) -> T | nil",
        description: "Sets the LISP code (a string) that runs when the tile is used. It can read $key, $value, $data and $reason.",
        snippet: "(action_tile \"width\" \"(setq width (atof $value))\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "client_data_tile",
        signature: "(client_data_tile key data) -> nil",
        description: "Keeps a string with the tile. The action of the tile reads it as $data.",
        snippet: "(client_data_tile \"width\" \"mm\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "set_tile",
        signature: "(set_tile key value) -> value | nil",
        description: "Sets the value of a tile. Values are strings: \"1\" and \"0\" for a toggle, the index for a list.",
        snippet: "(set_tile \"width\" \"25\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "get_tile",
        signature: "(get_tile key) -> string | nil",
        description: "Returns the present value of a tile.",
        snippet: "(atof (get_tile \"width\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "get_attr",
        signature: "(get_attr key attribute) -> string",
        description: "Returns an attribute of a tile as it is in the DCL file.",
        snippet: "(get_attr \"width\" \"label\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "mode_tile",
        signature: "(mode_tile key mode) -> nil",
        description: "Enables (0) or disables (1) a tile. The other modes (focus, select, highlight) do nothing.",
        snippet: "(mode_tile \"width\" 1)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "start_list",
        signature: "(start_list key [operation [index]])",
        description: "Starts to change the entries of a list tile: 1 changes the entry at the index, 2 adds entries, 3 replaces all (the default).",
        snippet: "(start_list \"names\")
(mapcar 'add_list '(\"A\" \"B\"))
(end_list)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "add_list",
        signature: "(add_list string) -> string",
        description: "Adds or changes an entry of the list opened by start_list.",
        snippet: "(add_list \"A\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "end_list",
        signature: "(end_list) -> nil",
        description: "Ends the change started by start_list.",
        snippet: "(end_list)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dimx_tile",
        signature: "(dimx_tile key) -> int",
        description: "Returns the last x coordinate of an image tile.",
        snippet: "(dimx_tile \"picture\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dimy_tile",
        signature: "(dimy_tile key) -> int",
        description: "Returns the last y coordinate of an image tile.",
        snippet: "(dimy_tile \"picture\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "start_image",
        signature: "(start_image key)",
        description: "Starts to draw in an image tile.",
        snippet: "(start_image \"picture\")
(fill_image 0 0 (dimx_tile \"picture\") (dimy_tile \"picture\") 5)
(end_image)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "fill_image",
        signature: "(fill_image x y width height color) -> int",
        description: "Draws a filled rectangle in the image tile opened by start_image.",
        snippet: "(fill_image 0 0 20 10 1)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vector_image",
        signature: "(vector_image x1 y1 x2 y2 color) -> int",
        description: "Draws a line in the image tile opened by start_image.",
        snippet: "(vector_image 0 0 20 10 7)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "slide_image",
        signature: "(slide_image x y width height name)",
        description: "Draws a frame where the slide would be. Slide files are not read.",
        snippet: "(slide_image 0 0 20 10 \"my_slide\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "end_image",
        signature: "(end_image) -> nil",
        description: "Ends the drawing started by start_image.",
        snippet: "(end_image)
",
        category: "UI & Panels",
        dxf_summary: None,
    },

    // ── 13. OpenCAD Native UI Dialogs & Panels (oc-*) ──────────────────────
    ApiDoc {
        name: "oc-dialog",
        signature: "(oc-dialog title [options] row1 [row2 ...]) -> dialog-def",
        description: "Constructs a modal dialog definition with interactive controls. Parameters:
- title (string): Dialog window title
- [options] (optional alist): '((width . 400.0) (submit . \"OK\") (cancel . \"Cancel\") (validate . T|nil)) — pass (cancel . \"\") for OK-only dialogs; pass (validate . T) to dispatch (\"accept\" \"submit\" values) to your callback before closing
- row1 [row2 ...] (controls): One or more rows, columns, or controls",
        snippet: "(setq dlg (oc-dialog \"Parameters\"
  '((width . 400.0) (validate . T))
  (oc-row (oc-number \"rad\" \"Radius\" 25.0 '((min . 1.0) (max . 100.0))))
  (oc-row (oc-checkbox \"draw_x\" \"Draw X\" nil))
))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-dialog-show",
        signature: "(oc-dialog-show dialog-def [action_callback]) -> alist | nil",
        description: "Displays a dialog modally and returns an alist of (id . value) pairs if submitted, or nil on Cancel. Parameters:
- dialog-def: Dialog object from oc-dialog
- [action_callback] (optional symbol or lambda): (callback control-id action current-values) for two-way reactive interactivity without closing. The callback may return:
  - nil / 'NONE: no change
  - 'SUBMIT / 'CLOSE: submit or cancel the dialog
  - an (oc-dialog ...) definition: replace the open dialog layout in place
  - an update alist: ((\"id\" . new-val) ...) or property alists ((\"id\" . ((enabled . T|nil) (visible . T|nil) (selected . idx) (options . list) (value . v))) ...)",
        snippet: "(setq res (oc-dialog-show dlg))
(if res
  (princ (oc-get-real \"rad\" res))
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-get",
        signature: "(oc-get key-str alist) -> value",
        description: "Retrieves raw control value by key from the result alist returned by oc-dialog-show. Parameters:
- key-str (string | symbol): Control ID key
- alist: Association list returned by oc-dialog-show",
        snippet: "(setq v (oc-get \"rad\" res))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-get-real",
        signature: "(oc-get-real key-str alist) -> real",
        description: "Retrieves a numeric floating-point value by key from dialog results. Parameters:
- key-str (string | symbol): Control ID key
- alist: Association list returned by oc-dialog-show",
        snippet: "(setq r (oc-get-real \"rad\" res))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-get-str",
        signature: "(oc-get-str key-str alist) -> string",
        description: "Retrieves a text string value by key from dialog results. Parameters:
- key-str (string | symbol): Control ID key
- alist: Association list returned by oc-dialog-show",
        snippet: "(setq s (oc-get-str \"label\" res))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-get-bool",
        signature: "(oc-get-bool key-str alist) -> boolean",
        description: "Retrieves a boolean flag (T or nil) by key from dialog results. Parameters:
- key-str (string | symbol): Control ID key
- alist: Association list returned by oc-dialog-show",
        snippet: "(setq b (oc-get-bool \"draw_x\" res))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-get-int",
        signature: "(oc-get-int key-str alist) -> integer",
        description: "Retrieves an integer value by key from dialog results. Parameters:
- key-str (string | symbol): Control ID key
- alist: Association list returned by oc-dialog-show",
        snippet: "(setq n (oc-get-int \"count\" res))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-register",
        signature: "(oc-panel-register panel-id title [options] ctrl1 [ctrl2 ...]) -> boolean",
        description: "Registers a persistent dockable side panel in OpenCAD Studio. Parameters:
- panel-id (string | symbol): Unique panel ID
- title (string | symbol): Header title on panel tab
- [options] (optional alist): '((width . 260.0) (command . \"MYCMD\") (style . \"palette\")) — style defaults to \"dialog\" / \"form\" (dialog-like form style); pass \"palette\" for the compact Properties-grid style
- ctrl1 [ctrl2 ...] (controls): Controls placed vertically in panel",
        snippet: "(oc-panel-register \"my_panel\" \"Tools\"
  '((width . 260.0))
  (oc-choice \"col\" \"Color\" '(\"Red\" \"Blue\") \"Red\")
  (oc-button \"btn\" \"Execute\" \"(c:run)\")
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-toggle",
        signature: "(oc-panel-toggle panel-id [show-bool]) -> boolean",
        description: "Toggles or sets visibility of a registered dockable side panel. Parameters:
- panel-id (string | symbol): Identifier of registered panel
- [show-bool] (optional boolean): T to show, nil to hide; toggles if omitted",
        snippet: "(oc-panel-toggle \"my_panel\" T)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-update",
        signature: "(oc-panel-update panel-id values-alist) -> boolean",
        description: "Updates control values or state properties in a live dockable side panel without re-registering. Parameters:
- panel-id (string | symbol): Identifier of registered panel
- values-alist: Alist of ((\"control_id\" . new-value) ...) or property alists ((\"control_id\" . ((enabled . T|nil) (visible . T|nil) (selected . idx) (options . list) (value . v))) ...)",
        snippet: "(oc-panel-update \"my_panel\"
  (list
    (cons \"col\" '((selected . 1)))
    (cons \"width\" '((enabled . nil) (value . 250.0))))
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-get",
        signature: "(oc-panel-get panel-id control-id) -> value",
        description: "Reads the current live value of a control inside a dockable side panel. Parameters:
- panel-id (string | symbol): Side panel ID
- control-id (string | symbol): Control ID inside panel",
        snippet: "(setq val (oc-panel-get \"my_panel\" \"col\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-get-num",
        signature: "(oc-panel-get-num panel-id control-id) -> real",
        description: "Reads the current numeric value of a control inside a dockable side panel. Parameters:
- panel-id (string | symbol): Side panel ID
- control-id (string | symbol): Numeric control ID inside panel",
        snippet: "(setq n (oc-panel-get-num \"my_panel\" \"radius\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-get-real",
        signature: "(oc-panel-get-real panel-id control-id) -> real",
        description: "Reads the current real numeric value of a control inside a dockable side panel (alias of oc-panel-get-num). Parameters:
- panel-id (string | symbol): Side panel ID
- control-id (string | symbol): Numeric control ID inside panel",
        snippet: "(setq r (oc-panel-get-real \"my_panel\" \"radius\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-get-str",
        signature: "(oc-panel-get-str panel-id control-id) -> string",
        description: "Reads the current string or selected choice text of a control inside a dockable side panel. Parameters:
- panel-id (string | symbol): Side panel ID
- control-id (string | symbol): Control ID inside panel",
        snippet: "(setq s (oc-panel-get-str \"my_panel\" \"color\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-panel-get-bool",
        signature: "(oc-panel-get-bool panel-id control-id) -> boolean",
        description: "Reads the current boolean checkbox state (T or nil) of a control inside a dockable side panel. Parameters:
- panel-id (string | symbol): Side panel ID
- control-id (string | symbol): Checkbox control ID inside panel",
        snippet: "(if (oc-panel-get-bool \"my_panel\" \"chk_close\") (princ \"Closed\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-row",
        signature: "(oc-row [options] ctrl1 [ctrl2 ...]) -> row-def",
        description: "Groups multiple controls horizontally in a single row within a dialog. Parameters:
- [options] (optional alist): '((align-h . \"left\"|\"center\"|\"right\") (align-v . \"top\"|\"middle\"|\"bottom\"))
- ctrl1 [ctrl2 ...] (controls): Child controls in row",
        snippet: "(oc-row '((align-h . \"center\") (align-v . \"middle\"))
  (oc-number \"w\" \"Width\" 10.0)
  (oc-number \"h\" \"Height\" 20.0)
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-column",
        signature: "(oc-column [options] ctrl1 [ctrl2 ...]) -> control-def",
        description: "Groups multiple controls vertically in a single column container. Parameters:
- [options] (optional alist): '((align-h . \"left\"|\"center\"|\"right\") (align-v . \"top\"|\"middle\"|\"bottom\"))
- ctrl1 [ctrl2 ...] (controls): Stacked child controls",
        snippet: "(oc-column '((align-h . \"center\") (align-v . \"top\"))
  (oc-text \"txt1\" \"Label\" \"Val\")
  (oc-button \"btn1\" \"Submit\")
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-text",
        signature: "(oc-text id-str label-str [default-str]) -> control-def",
        description: "UI Control: Creates a single-line text input field. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-str] (optional string, default \"\"): Initial text value",
        snippet: "(oc-text \"txt_name\" \"Name\" \"Part-1\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-number",
        signature: "(oc-number id-str label-str [default-num] [options]) -> control-def",
        description: "UI Control: Creates a numeric input field with spinner constraints. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-num] (optional number or alist, default 0.0): Initial value or options alist
- [options] (optional alist): '((min . 0.0) (max . 100.0) (step . 1.0) (default . 0.0))",
        snippet: "(oc-number \"rad\" \"Radius\" 25.0 '((min . 1.0) (max . 100.0) (step . 0.5)))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-checkbox",
        signature: "(oc-checkbox id-str label-str [default-bool] [options]) -> control-def",
        description: "UI Control: Creates a boolean checkbox toggle. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-bool] (optional boolean, default nil): Initial state (T or nil)
- [options] (optional alist): '((align-h . \"left\"|\"center\"|\"right\") (align-v . \"top\"|\"middle\"|\"bottom\"))",
        snippet: "(oc-checkbox \"chk_close\" \"Close Shape\" T)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-choice",
        signature: "(oc-choice id-str label-str options-list [default-choice]) -> control-def",
        description: "UI Control: Creates a dropdown selector menu. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- options-list (list of strings): Dropdown items list
- [default-choice] (optional int, string, or alist, default 0): 0-based index, string match, or '((default . 0))",
        snippet: "(oc-choice \"cmb_layer\" \"Layer\" '(\"0\" \"WALLS\" \"DIMS\") \"0\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-color",
        signature: "(oc-color id-str label-str [default-rgb]) -> control-def",
        description: "UI Control: Creates an RGB color picker. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-rgb] (optional list of 3 ints, default '(0 0 0)): RGB values (0..255)",
        snippet: "(oc-color \"clr\" \"Color\" '(255 0 0))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-file",
        signature: "(oc-file id-str label-str [default-path] [options]) -> control-def",
        description: "UI Control: Creates a native file open/save browser control. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-path] (optional string, default \"\"): Initial path
- [options] (optional alist): '((filter . \"DXF Files (*.dxf)\") (extensions . (\"dxf\")) (save . T|nil))",
        snippet: "(oc-file \"out_file\" \"DXF File\" \"output.dxf\" '((filter . \"DXF Files (*.dxf)\") (extensions . (\"dxf\")) (save . T)))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-table",
        signature: "(oc-table id-str label-str headers-list [rows-list] [options]) -> control-def",
        description: "UI Control: Creates an interactive data table grid with row add/remove buttons. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Table title
- headers-list (list of strings): Column header titles
- [rows-list] (optional list of row lists): Initial 2D table data
- [options] (optional alist): '((allow_add . T|nil) (allow_delete . T|nil))",
        snippet: "(oc-table \"tbl_pts\" \"Coordinates\" '(\"X\" \"Y\" \"Z\") '((\"0.0\" \"0.0\" \"0.0\")) '((allow_add . T) (allow_delete . T)))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-fields",
        signature: "(oc-fields [id-str] title-str [options] ctrl1 [ctrl2 ...]) -> control-def",
        description: "UI Control: Creates a collapsible property group box. Parameters:
- [id-str] (optional string | symbol): Section ID
- title-str (string | symbol): Header title on group box
- [options] (optional alist): '((collapsed . T|nil))
- ctrl1 [ctrl2 ...] (controls): Nested controls",
        snippet: "(oc-fields \"Geometry\"
  '((collapsed . nil))
  (oc-number \"len\" \"Length\" 50.0)
  (oc-number \"wid\" \"Width\" 30.0)
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-button",
        signature: "(oc-button id-str label-str [action] [options]) -> control-def",
        description: "UI Control: Creates a clickable button. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Button text
- [action] (optional string or alist, default \"click\"): Command string in panels; action ID in dialogs
- [options] (optional alist): '((action . \"...\") (align-h . \"left\"|\"center\"|\"right\") (width . 140.0))",
        snippet: "(oc-button \"btn_draw\" \"Draw Shape\" \"(c:draw-shape)\" '((align-h . \"center\") (width . 140.0)))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-info",
        signature: "(oc-info [id-str] text-str [options]) -> control-def",
        description: "UI Control: Displays read-only instructional or descriptive text. Parameters:
- [id-str] (optional string | symbol): Optional control ID for live updates
- text-str (string | symbol): Label text
- [options] (optional alist): '((align-h . \"left\"|\"center\"|\"right\"))",
        snippet: "(oc-info \"Specify dimensions in millimeters below:\" '((align-h . \"center\")))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-styled-text",
        signature: "(oc-styled-text text-str [options]) -> control-def",
        description: "UI Control: Displays static text with semantic theme emphasis. Parameters:
- text-str (string | symbol): Display text
- [options] (optional alist): '((style . \"normal\"|\"muted\"|\"strong\"|\"heading\"|\"success\"|\"warning\"|\"danger\") (align-h . \"left\"|\"center\"|\"right\"))",
        snippet: "(oc-styled-text \"Check passed\" '((style . \"success\") (align-h . \"center\")))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-svg",
        signature: "(oc-svg id-str options) -> control-def",
        description: "UI Control: Displays a static vector SVG graphic loaded from a file or built declaratively from LISP shapes. Parameters:
- id-str (string | symbol): Control ID
- options (alist):
  - '((file . \"diagram.svg\") (height . 180.0)) to load an SVG file
  - '((width . 200) (height . 120) (background . \"#1e1e1e\") (shapes . ((rect x y w h props) (line x1 y1 x2 y2 props) (circle cx cy r props) ...)))
  - '((svg . \"...\") (height . 180.0)) for raw SVG markup",
        snippet: "(oc-svg \"preview\"
  '((width . 200) (height . 120) (background . \"#1e1e1e\")
    (shapes . (
      (rect 10 10 180 100 ((stroke . \"#ccc\") (fill . \"none\")))
      (circle 100 60 30 ((stroke . \"#5af\") (fill . \"none\"))))))
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-folder",
        signature: "(oc-folder id-str label-str [default-path]) -> control-def",
        description: "UI Control: Directory/folder picker with a path field and native Browse button. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-path] (optional string or options alist): Initial folder path",
        snippet: "(oc-folder \"out_dir\" \"Export Folder\" \"C:/temp\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-date",
        signature: "(oc-date id-str label-str [default-str] [options]) -> control-def",
        description: "UI Control: Date input field with a popup month calendar picker. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-str] (optional string): Initial date string
- [options] (optional alist): '((format . \"YYYY-MM-DD\")) (DD, MM, YYYY tokens; empty defaults to YYYY-MM-DD)",
        snippet: "(oc-date \"issue_date\" \"Issue Date\" \"2026-12-01\" '((format . \"YYYY-MM-DD\")))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-slider",
        signature: "(oc-slider id-str label-str [options]) -> control-def",
        description: "UI Control: Native bounded numeric slider with live readout. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [options] (optional alist): '((default . 50.0) (min . 0.0) (max . 100.0) (step . 1.0))",
        snippet: "(oc-slider \"opacity\" \"Opacity\" '((default . 50.0) (min . 0.0) (max . 100.0) (step . 5.0)))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-radio",
        signature: "(oc-radio id-str label-str options-list [options]) -> control-def",
        description: "UI Control: Native mutually exclusive radio button group. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Group label
- options-list (list of strings): Radio button labels
- [options] (optional alist): '((default . 0|\"Label\") (orientation . \"vertical\"|\"horizontal\"))",
        snippet: "(oc-radio \"mat\" \"Material\" '(\"Steel\" \"Concrete\" \"Timber\") '((default . \"Steel\") (orientation . \"horizontal\")))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-listbox",
        signature: "(oc-listbox id-str label-str options-list [options]) -> control-def",
        description: "UI Control: Native scrollable single- or multi-select list box emitting \"change\" on click and \"double_click\" on double-click. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- options-list (list of strings): List items
- [options] (optional alist): '((selected . 0|(0 2)) (multi-select . T|nil) (height . 140.0))",
        snippet: "(oc-listbox \"layers\" \"Layers\" '(\"0\" \"WALLS\" \"DIMS\") '((multi-select . T) (selected . (0 2)) (height . 140.0)))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-password",
        signature: "(oc-password id-str label-str [default-or-options]) -> control-def",
        description: "UI Control: Masked single-line password input field. Parameters:
- id-str (string | symbol): Control ID
- label-str (string | symbol): Field label
- [default-or-options] (optional string or alist): Initial text or '((default . \"...\"))",
        snippet: "(oc-password \"api_key\" \"API Key\")
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-svg-button",
        signature: "(oc-svg-button id-str options) -> control-def",
        description: "UI Control: Clickable SVG image button with optional label and action. Parameters:
- id-str (string | symbol): Control ID
- options (alist): '((file . \"icon.svg\") | (shapes . (...)) (label . \"Pick\") (width . 32) (height . 32) (action . \"pick_pt\"))",
        snippet: "(oc-svg-button \"btn_pick\"
  '((label . \"Pick\") (width . 24) (height . 24) (action . \"pick_pt\")
    (shapes . ((line 12 2 12 22 ((stroke . \"#5af\"))) (line 2 12 22 12 ((stroke . \"#5af\"))))))
)
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-dcl->lisp",
        signature: "(oc-dcl->lisp dcl-path [options]) -> lisp-code-str",
        description: "One-time DCL translator: converts a legacy .dcl file into idiomatic OpenCAD LISP (oc-dialog or oc-panel-register), auto-scanning any sibling .lsp file for defaults, list items, and action hints. Parameters:
- dcl-path (string): Path to the source .dcl file
- [options] (optional alist): '((mode . \"dialog\"|\"panel\") (dialog . \"dlg_name\") (out . \"output.lsp\") (lsp . \"companion.lsp\") (style . \"form\"|\"palette\"))",
        snippet: "(oc-dcl->lisp \"C:/scripts/beam.dcl\" '((mode . \"dialog\") (out . \"C:/scripts/beam_ui.lsp\")))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "msgbox",
        signature: "(msgbox prompt-str [title-str] [buttons-spec]) -> button-id",
        description: "Displays a native message box dialog. Parameters:
- prompt-str (string | any): Dialog message text
- [title-str] (optional string, default \"OpenCAD Studio\"): Title bar text
- [buttons-spec] (optional int, symbol, or alist): \"OK\", \"OKCANCEL\", \"YESNO\", \"RETRYCANCEL\", \"ABORTRETRYIGNORE\", \"YESNOCANCEL\". Returns: 1=OK, 2=Cancel, 3=Abort, 4=Retry, 5=Ignore, 6=Yes, 7=No",
        snippet: "(if (= 6 (msgbox \"Delete entity?\" \"Confirm\" \"YESNO\")) (entdel ent))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "oc-msgbox",
        signature: "(oc-msgbox prompt-str [title-str] [buttons-spec]) -> button-id",
        description: "Displays a native message box dialog. Parameters:
- prompt-str (string | any): Dialog message text
- [title-str] (optional string, default \"OpenCAD Studio\"): Title bar text
- [buttons-spec] (optional int, symbol, or alist): \"OK\", \"OKCANCEL\", \"YESNO\", \"RETRYCANCEL\", \"ABORTRETRYIGNORE\", \"YESNOCANCEL\", or alist '((buttons . yesno) (title . \"...\") (icon . warning)). Returns: 1=OK, 2=Cancel, 3=Abort, 4=Retry, 5=Ignore, 6=Yes, 7=No",
        snippet: "(if (= 6 (oc-msgbox \"Proceed?\" \"Notice\" \"YESNO\")) (princ \"Confirmed\"))
",
        category: "UI & Panels",
        dxf_summary: None,
    },
    // ── Tables & Dictionaries ────────────────────────────────────────────────
    ApiDoc {
        name: "tblsearch",
        signature: "(tblsearch table-name symbol [setnext]) -> dxf-alist | nil",
        description: "Searches a drawing symbol table (LAYER, LTYPE, STYLE, BLOCK, DIMSTYLE, APPID, VIEW, VPORT, UCS) for the named symbol and returns its DXF association list.",
        snippet: "(tblsearch \"LAYER\" \"0\")\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "tblnext",
        signature: "(tblnext table-name [rewind]) -> dxf-alist | nil",
        description: "Iterates through entries in a symbol table. Pass non-nil rewind on the first call to start from the beginning.",
        snippet: "(setq rec (tblnext \"LAYER\" T))\n(while rec\n  (princ (cdr (assoc 2 rec)))\n  (setq rec (tblnext \"LAYER\"))\n)\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "tblobjname",
        signature: "(tblobjname table-name symbol) -> ename | nil",
        description: "Returns the entity name (ENAME) of a symbol table entry so it can be inspected with entget.",
        snippet: "(entget (tblobjname \"LAYER\" \"0\"))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "namedobjdict",
        signature: "(namedobjdict) -> ename",
        description: "Returns the entity name (ENAME) of the drawing's root named-object dictionary.",
        snippet: "(setq root (namedobjdict))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dictsearch",
        signature: "(dictsearch dict-ename key [setnext]) -> dxf-alist | nil",
        description: "Looks up an entry by case-insensitive key in a dictionary and returns the target object's DXF data. If setnext is non-nil, positions dictnext at the following entry.",
        snippet: "(dictsearch (namedobjdict) \"MY_APP_DICT\")\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dictadd",
        signature: "(dictadd dict-ename key new-obj-ename) -> ename | nil",
        description: "Adds a non-graphical object (such as an XRECORD or sub-DICTIONARY created with entmakex) to a dictionary under a unique key. Returns nil if the key already exists.",
        snippet: "(setq xr (entmakex '((0 . \"XRECORD\") (100 . \"AcDbXrecord\") (1 . \"Data\"))))\n(dictadd (namedobjdict) \"MY_XREC\" xr)\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dictnext",
        signature: "(dictnext dict-ename [rewind]) -> dxf-alist | nil",
        description: "Returns the DXF data of the next entry in a dictionary, or rewinds to the first entry when rewind is non-nil.",
        snippet: "(setq item (dictnext sub T))\n(while item\n  (princ (cdr (assoc 1 item)))\n  (setq item (dictnext sub))\n)\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dictremove",
        signature: "(dictremove dict-ename key) -> ename | nil",
        description: "Removes an entry from a dictionary by key and returns the removed object's ENAME, or nil if not found.",
        snippet: "(dictremove sub \"MY_KEY\")\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dictrename",
        signature: "(dictrename dict-ename old-key new-key) -> new-key | nil",
        description: "Renames an entry in a dictionary. Returns new-key on success, or nil if old-key is missing or new-key already exists.",
        snippet: "(dictrename sub \"OLD_KEY\" \"NEW_KEY\")\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    // ── Selection Sets & Coordinates ─────────────────────────────────────────
    ApiDoc {
        name: "sssetfirst",
        signature: "(sssetfirst gripset [pickset]) -> (gripset pickset)",
        description: "Sets which objects are selected and gripped in the editor (pickfirst selection). Pass (sssetfirst nil nil) to clear.",
        snippet: "(sssetfirst nil ss)\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ssgetfirst",
        signature: "(ssgetfirst) -> (nil pickset)",
        description: "Returns the currently selected (pickfirst) objects in the drawing as a two-element list.",
        snippet: "(setq pick (cadr (ssgetfirst)))\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ssnamex",
        signature: "(ssnamex ss [index]) -> list | nil",
        description: "Returns selection method metadata tuples (method ename gsmarker) for all items in a selection set, or a single tuple at index.",
        snippet: "(ssnamex ss 0)\n",
        category: "Selection Sets",
        dxf_summary: None,
    },
    ApiDoc {
        name: "trans",
        signature: "(trans pt from to [disp]) -> point",
        description: "Translates a point or 3D displacement vector between coordinate systems: 0=WCS, 1=UCS, 2=DCS, 3=PSDCS, an ENAME, or a 3D OCS extrusion vector.",
        snippet: "(trans '(10.0 0.0 0.0) 1 0)\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "osnap",
        signature: "(osnap pt mode-string) -> point | nil",
        description: "Returns the 3D point obtained by applying comma-separated object snap modes (END, MID, CEN, QUA, NOD, INS, INT, NEA, PER) near pt.",
        snippet: "(osnap pt \"END,MID,INT\")\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "cvunit",
        signature: "(cvunit value from-unit to-unit) -> real | point | nil",
        description: "Converts a number or 2D/3D point between standard length, angle, area, mass, time, and temperature units.",
        snippet: "(cvunit 1.0 \"inch\" \"mm\")\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    ApiDoc {
        name: "textbox",
        signature: "(textbox text-elist) -> (min-pt max-pt)",
        description: "Measures a text entity definition list and returns its local lower-left and upper-right bounding box corners.",
        snippet: "(textbox '((1 . \"HELLO\") (40 . 2.5)))\n",
        category: "Math & Geometry",
        dxf_summary: None,
    },
    // ── Transient Graphics & File Picker ─────────────────────────────────────
    ApiDoc {
        name: "redraw",
        signature: "(redraw [ename [mode]]) -> nil",
        description: "Redraws the viewport (clearing transient grdraw/grvecs vectors when called with no arguments) or refreshes a specific entity.",
        snippet: "(redraw)\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "grdraw",
        signature: "(grdraw from to color [highlight]) -> nil",
        description: "Draws a temporary transient vector between two points in the specified ACI color.",
        snippet: "(grdraw '(0 0 0) '(10 10 0) 1)\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "grvecs",
        signature: "(grvecs vlist [trans-matrix]) -> nil",
        description: "Draws multiple transient vectors from a list of color integers and point pairs, optionally transformed by a 4x4 matrix.",
        snippet: "(grvecs '(1 (0 0) (10 0) 3 (10 0) (10 10)))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "grread",
        signature: "(grread [track [allkeys [curtype]]]) -> (type value) | nil",
        description: "Reads raw input events during interactive commands: (2 keycode), (3 click-pt), (5 cursor-move-pt), or (11 right-click-pt). Returns nil in headless mode.",
        snippet: "(setq ev (grread T))\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "grclear",
        signature: "(grclear) -> nil",
        description: "Clears transient graphics vectors from the active viewport.",
        snippet: "(grclear)\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "grtext",
        signature: "(grtext [box text [highlight]]) -> text | nil",
        description: "Writes text to a status/screen area or restores defaults when called with no arguments.",
        snippet: "(grtext -1 \"Ready\")\n",
        category: "Interactive",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getfiled",
        signature: "(getfiled title default ext flags) -> path-str | nil",
        description: "Prompts the user for a file path with an Open or Save dialog (bit 1 of flags = Save). Returns the selected path or nil if cancelled/headless.",
        snippet: "(getfiled \"Select Drawing\" \"\" \"dwg;dxf\" 0)\n",
        category: "Interactive",
        dxf_summary: None,
    },
    // ── Extended Strings, Lists, Symbols, Files & Emulated Registry ──────────
    ApiDoc {
        name: "vl-string-position",
        signature: "(vl-string-position char-code str [start-pos [from-end-p]]) -> int | nil",
        description: "Searches str for the specified character code starting from start-pos (or backward from end down to start-pos when from-end-p is non-nil).",
        snippet: "(vl-string-position (ascii \"a\") \"abracadabra\" 1)\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-elt",
        signature: "(vl-string-elt str pos) -> int",
        description: "Returns the character code of the character at 0-based index pos in str.",
        snippet: "(vl-string-elt \"ABC\" 0)\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-string-mismatch",
        signature: "(vl-string-mismatch str1 str2 [pos1 [pos2 [ignore-case-p]]]) -> int",
        description: "Returns the length of the longest common prefix of str1 (from pos1) and str2 (from pos2).",
        snippet: "(vl-string-mismatch \"vl-fun\" \"vl-var\")\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "snvalid",
        signature: "(snvalid sym-name [flag]) -> T | nil",
        description: "Validates whether sym-name is a legal CAD symbol table name. Pass flag=1 to permit a single internal '|' xref separator.",
        snippet: "(snvalid \"Layer_01\")\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "acad_strlsort",
        signature: "(acad_strlsort string-list) -> sorted-list | nil",
        description: "Sorts a list of strings in ascending alphabetical order.",
        snippet: "(acad_strlsort '(\"c\" \"a\" \"b\"))\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-list*",
        signature: "(vl-list* obj1 [obj2 ...]) -> list | dotted-pair | obj",
        description: "Constructs a list whose final argument becomes the cdr of the last cons cell (producing a proper list if the last argument is a list).",
        snippet: "(vl-list* 1 2 '(3 4))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-list-length",
        signature: "(vl-list-length list) -> int | nil",
        description: "Returns the length of a proper list, or nil if the argument is a dotted/improper list.",
        snippet: "(vl-list-length '(1 2 3))\n",
        category: "List Manipulation",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-symbolp",
        signature: "(vl-symbolp obj) -> T | nil",
        description: "Returns T if obj is a symbol (including T and nil), otherwise nil.",
        snippet: "(vl-symbolp 'my-var)\n",
        category: "Logic & Predicates",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-symbol-value",
        signature: "(vl-symbol-value sym) -> value | nil",
        description: "Returns the current value bound to symbol sym in the environment, or nil if unbound.",
        snippet: "(vl-symbol-value 'my-var)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-symbol-name",
        signature: "(vl-symbol-name sym) -> str",
        description: "Returns the name of a symbol as a string.",
        snippet: "(vl-symbol-name 'my-sym)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-prin1-to-string",
        signature: "(vl-prin1-to-string data) -> str",
        description: "Returns the string representation of data as prin1 would format it (with quotes around strings).",
        snippet: "(vl-prin1-to-string '(1 \"a\"))\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-princ-to-string",
        signature: "(vl-princ-to-string data) -> str",
        description: "Returns the string representation of data as princ would format it (without quotes around strings).",
        snippet: "(vl-princ-to-string \"hello\")\n",
        category: "Strings",
        dxf_summary: None,
    },
    ApiDoc {
        name: "terpri",
        signature: "(terpri) -> nil",
        description: "Prints a newline to the command line and returns nil.",
        snippet: "(terpri)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "textpage",
        signature: "(textpage) -> nil",
        description: "Switches to the text console display and returns nil.",
        snippet: "(textpage)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "textscr",
        signature: "(textscr) -> nil",
        description: "Switches to the text console window and returns nil.",
        snippet: "(textscr)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "graphscr",
        signature: "(graphscr) -> nil",
        description: "Switches to the graphics viewport window and returns nil.",
        snippet: "(graphscr)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "menucmd",
        signature: "(menucmd string) -> str",
        description: "Evaluates a DIESEL expression and returns the resulting string. Functions: + - * / = != < > <= >= and or xor if eq eval fix getenv getvar index nth strlen substr upper rtos angtos edtime (time 0 = now, local time).",
        snippet: "(menucmd \"m=$(edtime,0,yyyy-mo-dd)\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-file-directory-p",
        signature: "(vl-file-directory-p path) -> T | nil",
        description: "Returns T if path names an existing directory, otherwise nil.",
        snippet: "(vl-file-directory-p \"C:/temp\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-filename-mktemp",
        signature: "(vl-filename-mktemp [pattern [directory [extension]]]) -> path-str",
        description: "Generates a unique temporary file path using optional pattern, directory, and extension.",
        snippet: "(vl-filename-mktemp \"ocs\" nil \".tmp\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-mkdir",
        signature: "(vl-mkdir dirname) -> T | nil",
        description: "Creates a new directory at dirname. Returns T on success, or nil if it already exists or cannot be created.",
        snippet: "(vl-mkdir \"C:/temp/my_dir\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-registry-read",
        signature: "(vl-registry-read reg-key [val-name]) -> value | nil",
        description: "Reads a value from the portable cross-platform emulated JSON registry store (lisp_registry.json). Case-insensitive and accepts both '/' and '\\\\' separators.",
        snippet: "(vl-registry-read \"HKEY_CURRENT_USER\\\\Software\\\\MyApp\" \"Setting\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-registry-write",
        signature: "(vl-registry-write reg-key [val-name [val-data]]) -> value | reg-key",
        description: "Writes a key or typed value (string, int, real) to the portable cross-platform emulated JSON registry store without touching the host OS registry.",
        snippet: "(vl-registry-write \"HKEY_CURRENT_USER\\\\Software\\\\MyApp\" \"Setting\" \"value\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-registry-delete",
        signature: "(vl-registry-delete reg-key [val-name]) -> T | nil",
        description: "Deletes a value (when val-name is provided) or an empty leaf key from the portable emulated registry store.",
        snippet: "(vl-registry-delete \"HKEY_CURRENT_USER\\\\Software\\\\MyApp\" \"Setting\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-registry-descendents",
        signature: "(vl-registry-descendents reg-key [val-names]) -> list | nil",
        description: "Lists subkey names under reg-key, or value names under reg-key when val-names is non-nil.",
        snippet: "(vl-registry-descendents \"HKEY_CURRENT_USER\\\\Software\\\\MyApp\" T)\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "acet-ui-message",
        signature: "(acet-ui-message message [caption [type]]) -> button-id",
        description: "Displays a message box dialog with optional caption and button flags and returns the clicked button ID.",
        snippet: "(acet-ui-message \"Operation complete.\" \"Notice\" 0)\n",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "acet-sys-shift-down",
        signature: "(acet-sys-shift-down) -> T | nil",
        description: "Queries whether the Shift key is held (returns nil safely in headless/non-polled contexts).",
        snippet: "(acet-sys-shift-down)\n",
        category: "Interactive",
        dxf_summary: None,
    },
    // ── Object Model (ActiveX & Analytic Curves) ─────────────────────────────
    ApiDoc {
        name: "vlax-map-collection",
        signature: "(vlax-map-collection collection function) -> collection",
        description: "Calls function with every object in an ActiveX collection.",
        snippet: "(vlax-map-collection layers '(lambda (lyr) (princ (vla-get-name lyr))))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-for",
        signature: "(vlax-for sym collection body...) -> last-result",
        description: "Special form that iterates sym over every object in an ActiveX collection (ModelSpace, PaperSpace, Layers, Blocks, Layouts) or list.",
        snippet: "(vlax-for lyr (vla-get-layers (vla-get-activedocument (vlax-get-acad-object)))\n  (princ (vla-get-name lyr))\n)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-3d-point",
        signature: "(vlax-3d-point pt-list | x y [z]) -> 3d-point",
        description: "Creates a 3D real coordinate point compatible with vla-* methods and safearray helpers.",
        snippet: "(vlax-3d-point 10.0 20.0 0.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-tmatrix",
        signature: "(vlax-tmatrix 4x4-list) -> tmatrix",
        description: "Validates and converts a 4x4 list of numbers into a transformation matrix for vla-transformby.",
        snippet: "(vlax-tmatrix '((1 0 0 10) (0 1 0 5) (0 0 1 0) (0 0 0 1)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-safearray->list",
        signature: "(vlax-safearray->list safearray) -> list",
        description: "Converts an ActiveX safearray into a standard LISP list.",
        snippet: "(vlax-safearray->list (vlax-variant-value (vla-get-startpoint obj)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-safearray-get-element",
        signature: "(vlax-safearray-get-element safearray index) -> value",
        description: "Returns one element of a safearray; the first has the index 0.",
        snippet: "(vla-GetBoundingBox obj 'bbmin 'bbmax)\n(vlax-safearray-get-element bbmin 0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-safearray-fill",
        signature: "(vlax-safearray-fill safearray value-list) -> safearray",
        description: "Populates a safearray with the elements of value-list and returns it.",
        snippet: "(vlax-safearray-fill (vlax-make-safearray vlax-vbDouble '(0 . 3)) '(0 0 10 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-variant-type",
        signature: "(vlax-variant-type var) -> int",
        description: "Returns the ActiveX variant type code (vlax-vbEmpty=0, vlax-vbLong=3, vlax-vbDouble=5, vlax-vbString=8, vlax-vbObject=9, vlax-vbBoolean=11, vlax-vbArray=8192 + element type).",
        snippet: "(vlax-variant-type (vlax-make-variant 3.14))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-erased-p",
        signature: "(vlax-erased-p vla-object) -> T | nil",
        description: "Returns T if the entity referenced by vla-object has been erased, otherwise nil.",
        snippet: "(vlax-erased-p obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-release-object",
        signature: "(vlax-release-object vla-object) -> nil",
        description: "Releases a VLA object reference so vlax-object-released-p returns T.",
        snippet: "(vlax-release-object obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-object-released-p",
        signature: "(vlax-object-released-p vla-object) -> T | nil",
        description: "Returns T if vla-object has been released with vlax-release-object, otherwise nil.",
        snippet: "(vlax-object-released-p obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-read-enabled-p",
        signature: "(vlax-read-enabled-p vla-object) -> T | nil",
        description: "Returns T if vla-object is live and readable (not released or erased), otherwise nil.",
        snippet: "(vlax-read-enabled-p obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-write-enabled-p",
        signature: "(vlax-write-enabled-p vla-object) -> T | nil",
        description: "Returns T if vla-object is live, unreleased, and not on a locked layer, otherwise nil.",
        snippet: "(vlax-write-enabled-p obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-property-available-p",
        signature: "(vlax-property-available-p vla-object prop-sym [check-writable]) -> T | nil",
        description: "Tests whether prop-sym exists on vla-object (and is writable when check-writable is non-nil).",
        snippet: "(vlax-property-available-p obj 'Layer T)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-method-applicable-p",
        signature: "(vlax-method-applicable-p vla-object method-sym) -> T | nil",
        description: "Tests whether method-sym can be invoked on vla-object.",
        snippet: "(vlax-method-applicable-p obj 'TransformBy)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-ModelSpace",
        signature: "(vla-get-ModelSpace doc) -> vla-object",
        description: "Returns the ModelSpace block collection of the given document.",
        snippet: "(setq ms (vla-get-ModelSpace (vla-get-ActiveDocument (vlax-get-acad-object))))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-Layers",
        signature: "(vla-get-Layers doc) -> vla-object",
        description: "Returns the Layers collection of the given document.",
        snippet: "(setq lyrs (vla-get-Layers doc))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-Linetypes",
        signature: "(vla-get-Linetypes doc) -> vla-object",
        description: "Returns the Linetypes collection of the given document. Its members have Name and Description.",
        snippet: "(vlax-for lt (vla-get-Linetypes doc) (print (vla-get-Name lt)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-Plottable",
        signature: "(vla-put-Plottable layer bool) -> nil",
        description: "Sets whether a layer is plotted, :vlax-true or :vlax-false. vla-get-Plottable reads it.",
        snippet: "(vla-put-Plottable lay :vlax-false)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-Description",
        signature: "(vla-put-Description layer str) -> nil",
        description: "Sets the description of a layer. vla-get-Description reads it.",
        snippet: "(vla-put-Description lay \"Cable trays\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-Lineweight",
        signature: "(vla-put-Lineweight layer int) -> nil",
        description: "Sets the lineweight of a layer in hundredths of a millimetre, -3 for the default. vla-get-Lineweight reads it.",
        snippet: "(vla-put-Lineweight lay 35)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-Name",
        signature: "(vla-put-Name obj str) -> nil",
        description: "Renames a layer or a paper-space layout. vla-get-Name reads the name.",
        snippet: "(vla-put-Name lay \"Trays\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-TabOrder",
        signature: "(vla-put-TabOrder layout int) -> nil",
        description: "Moves a paper-space layout to a tab position, counted from 1; Model is always 0. vla-get-TabOrder reads it.",
        snippet: "(vla-put-TabOrder layout 1)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-ObjectName",
        signature: "(vla-get-ObjectName obj) -> str",
        description: "Returns the standard ActiveX class name of the object (e.g. \"AcDbLine\", \"AcDbPolyline\", \"AcDbBlockReference\").",
        snippet: "(vla-get-ObjectName obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetAttributes",
        signature: "(vla-GetAttributes insert) -> list",
        description: "Returns the attributes of a block reference as a list of VLA objects.",
        snippet: "(foreach a (vlax-invoke insert 'GetAttributes) (princ (vla-get-TagString a)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-TagString",
        signature: "(vla-get-TagString attribute) -> str",
        description: "Returns the tag of a block attribute. Its value is TextString.",
        snippet: "(vla-get-TagString attribute)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-EffectiveName",
        signature: "(vla-get-EffectiveName insert) -> str",
        description: "Returns the name of the block a reference was made from, also when a dynamic block points to an anonymous copy.",
        snippet: "(vla-get-EffectiveName insert)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-IsDynamicBlock",
        signature: "(vla-get-IsDynamicBlock insert-or-block) -> :vlax-true | :vlax-false",
        description: "Tells whether a block reference or definition is a dynamic block.",
        snippet: "(vla-get-IsDynamicBlock insert)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetDynamicBlockProperties",
        signature: "(vla-GetDynamicBlockProperties insert) -> list",
        description: "Returns the properties of a dynamic block reference as a list of VLA objects with PropertyName, Value, AllowedValues, Description, ReadOnly, Show and UnitsType. Value can be read; only a visibility state can be changed, to one of AllowedValues. Empty for a plain block.",
        snippet: "(foreach p (vlax-invoke insert 'GetDynamicBlockProperties) (print (list (vla-get-PropertyName p) (vla-get-Value p))))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetExtensionDictionary",
        signature: "(vla-GetExtensionDictionary object) -> vla-object",
        description: "Returns the extension dictionary of an entity or block definition, for dictsearch and dictnext. Check HasExtensionDictionary first: one that is missing is not made.",
        snippet: "(if (= (vla-get-HasExtensionDictionary obj) :vlax-true) (vlax-vla-object->ename (vla-GetExtensionDictionary obj)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-Alignment",
        signature: "(vla-put-Alignment text alignment) -> nil",
        description: "Sets the justification of a TEXT or an attribute, 0 to 14 or an acAlignment constant. Move justified text with TextAlignmentPoint.",
        snippet: "(vla-put-Alignment text acAlignmentMiddleCenter)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-TextAlignmentPoint",
        signature: "(vla-put-TextAlignmentPoint text pt) -> nil",
        description: "Moves a justified TEXT or attribute to a point. Left-aligned text uses InsertionPoint.",
        snippet: "(vla-put-TextAlignmentPoint text (vlax-3d-point 10 5 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddLine",
        signature: "(vla-AddLine space start-pt end-pt) -> vla-object",
        description: "Creates a LINE entity in ModelSpace/PaperSpace and returns its VLA object.",
        snippet: "(vla-AddLine ms (vlax-3d-point 0 0 0) (vlax-3d-point 10 0 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddCircle",
        signature: "(vla-AddCircle space center radius) -> vla-object",
        description: "Creates a CIRCLE entity in ModelSpace/PaperSpace and returns its VLA object.",
        snippet: "(vla-AddCircle ms (vlax-3d-point 0 0 0) 5.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddDimAligned",
        signature: "(vla-AddDimAligned space ext-pt1 ext-pt2 line-pt) -> vla-object",
        description: "Adds an aligned dimension in the current dimension style, its dimension line through line-pt.",
        snippet: "(vla-AddDimAligned ms (vlax-3d-point 0 0 0) (vlax-3d-point 5 0 0) (vlax-3d-point 0 2 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddDimRotated",
        signature: "(vla-AddDimRotated space ext-pt1 ext-pt2 line-pt angle) -> vla-object",
        description: "Adds a linear dimension in the current dimension style that measures along angle (radians), its dimension line through line-pt.",
        snippet: "(vla-AddDimRotated ms (vlax-3d-point 0 0 0) (vlax-3d-point 5 3 0) (vlax-3d-point 0 5 0) 0.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddTable",
        signature: "(vla-AddTable space insertion-pt rows columns row-height column-width) -> vla-object",
        description: "Creates a TABLE in the current table style and returns its VLA object. Rows and columns count from 0; the title row is merged when the style has one.",
        snippet: "(vla-AddTable ms (vlax-3d-point 0 0 0) 5 3 6.0 20.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddHatch",
        signature: "(vla-AddHatch space pattern-type pattern-name associative) -> vla-object",
        description: "Creates a hatch without a boundary and returns its VLA object. The type is acHatchPatternTypePreDefined or acHatchPatternTypeCustomDefined; the pattern is one from the pattern files, or SOLID. Add a boundary with vla-AppendOuterLoop, then call vla-Evaluate.",
        snippet: "(vla-AddHatch ms acHatchPatternTypePreDefined \"ANSI31\" :vlax-true)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AppendOuterLoop",
        signature: "(vla-AppendOuterLoop hatch objects) -> nil",
        description: "Adds an outer boundary from a list of lines, arcs, circles, ellipses, splines or lightweight polylines that close together. (vla-AppendInnerLoop hatch objects) adds an island.",
        snippet: "(vla-AppendOuterLoop hat (list pline))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Evaluate",
        signature: "(vla-Evaluate hatch) -> nil",
        description: "Finishes a hatch after its boundary was added. A hatch without a boundary is an error.",
        snippet: "(vla-Evaluate hat)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetPattern",
        signature: "(vla-SetPattern hatch pattern-type pattern-name) -> nil",
        description: "Gives a hatch another pattern. The properties PatternScale, PatternAngle, HatchStyle and AssociativeHatch can be set; PatternName, PatternType, NumberOfLoops and Area are read only.",
        snippet: "(vla-SetPattern hat acHatchPatternTypePreDefined \"ANSI32\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-HitTest",
        signature: "(vla-HitTest table point view-direction 'row 'column) -> :vlax-true or :vlax-false",
        description: "Whether a cell of the table lies under point; if so its row and column go into the two variables. A merged cell gives its top-left cell.",
        snippet: "(vla-HitTest tbl (vlax-3d-point pt) (vlax-3d-point '(0 0 1)) 'row 'col)
",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetText",
        signature: "(vla-SetText table row column text) -> nil",
        description: "Writes the text of a table cell. (vla-GetText table row column) reads it.",
        snippet: "(vla-SetText tbl 0 0 \"Title\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetRowHeight",
        signature: "(vla-SetRowHeight table row height) -> nil",
        description: "Sets the height of a table row. (vla-GetRowHeight table row) reads it.",
        snippet: "(vla-SetRowHeight tbl 0 8.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetColumnWidth",
        signature: "(vla-SetColumnWidth table column width) -> nil",
        description: "Sets the width of a table column. (vla-GetColumnWidth table column) reads it.",
        snippet: "(vla-SetColumnWidth tbl 0 25.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetCellTextHeight",
        signature: "(vla-SetCellTextHeight table row column height) -> nil",
        description: "Sets the text height of one table cell.",
        snippet: "(vla-SetCellTextHeight tbl 0 0 3.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetCellTextStyle",
        signature: "(vla-SetCellTextStyle table row column style) -> nil",
        description: "Sets the text style of one table cell; the style must exist.",
        snippet: "(vla-SetCellTextStyle tbl 0 0 \"Standard\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetCellAlignment",
        signature: "(vla-SetCellAlignment table row column alignment) -> nil",
        description: "Sets the alignment of one table cell: 1-9 from top left to bottom right, 5 is middle centre.",
        snippet: "(vla-SetCellAlignment tbl 0 0 5)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetCellAlignment",
        signature: "(vla-GetCellAlignment table row column) -> integer",
        description: "The alignment of one table cell: 1-9 from top left to bottom right, 5 is middle centre.",
        snippet: "(vla-GetCellAlignment tbl 0 0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-MergeCells",
        signature: "(vla-MergeCells table min-row max-row min-column max-column) -> nil",
        description: "Merges a block of table cells. vla-UnmergeCells takes the same arguments and splits them again.",
        snippet: "(vla-MergeCells tbl 0 0 0 2)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetTextHeight",
        signature: "(vla-SetTextHeight table row-types height) -> nil",
        description: "Sets the text height of all rows of a kind: 1 data, 2 title, 4 header, or a sum. (vla-GetTextHeight table row-type) reads it.",
        snippet: "(vla-SetTextHeight tbl 7 2.5)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetTextStyle",
        signature: "(vla-SetTextStyle table row-types style) -> nil",
        description: "Sets the text style of all rows of a kind: 1 data, 2 title, 4 header, or a sum. (vla-GetTextStyle table row-type) reads it.",
        snippet: "(vla-SetTextStyle tbl 7 \"Standard\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddArc",
        signature: "(vla-AddArc space center radius start-rad end-rad) -> vla-object",
        description: "Creates an ARC entity in ModelSpace/PaperSpace using radian angles and returns its VLA object.",
        snippet: "(vla-AddArc ms (vlax-3d-point 0 0 0) 5.0 0.0 (/ pi 2.0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Move",
        signature: "(vla-Move obj from-pt to-pt) -> nil",
        description: "Translates an entity from from-pt to to-pt.",
        snippet: "(vla-Move obj '(0 0 0) '(10 5 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Copy",
        signature: "(vla-Copy obj) -> vla-object",
        description: "Duplicates an entity in the drawing and returns the new VLA object.",
        snippet: "(setq dup (vla-Copy obj))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Rotate",
        signature: "(vla-Rotate obj base-pt angle-rad) -> nil",
        description: "Rotates an entity around base-pt by angle-rad radians.",
        snippet: "(vla-Rotate obj '(0 0 0) (/ pi 2.0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-ScaleEntity",
        signature: "(vla-ScaleEntity obj base-pt scale-factor) -> nil",
        description: "Scales an entity uniformly about base-pt.",
        snippet: "(vla-ScaleEntity obj '(0 0 0) 2.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Mirror",
        signature: "(vla-Mirror obj pt1 pt2) -> vla-object",
        description: "Mirrors an entity across the line through pt1 and pt2 and returns the mirrored copy.",
        snippet: "(setq mir (vla-Mirror obj '(0 0 0) '(0 10 0)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-TransformBy",
        signature: "(vla-TransformBy obj tmatrix) -> nil",
        description: "Applies a 4x4 transformation matrix (created with vlax-tmatrix) to an entity in place.",
        snippet: "(vla-TransformBy obj (vlax-tmatrix '((1 0 0 5) (0 1 0 0) (0 0 1 0) (0 0 0 1))))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetBoundingBox",
        signature: "(vla-GetBoundingBox obj 'min-sym 'max-sym) -> nil",
        description: "Computes the entity's axis-aligned bounding box and binds its lower-left and upper-right points to min-sym and max-sym as safearrays. A block reference is measured by the box of its definition, turned and scaled with it, and by its visible attributes. The width of text is an estimate.",
        snippet: "(vla-GetBoundingBox obj 'bbmin 'bbmax)\n(setq bbmin (vlax-safearray->list bbmin) bbmax (vlax-safearray->list bbmax))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-SummaryInfo",
        signature: "(vla-get-SummaryInfo doc) -> vla-object",
        description: "The drawing properties: Title, Subject, Author, Keywords, Comments, LastSavedBy, RevisionNumber and HyperlinkBase to read, and the custom properties.",
        snippet: "(vla-get-SummaryInfo doc)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetCustomByKey",
        signature: "(vla-GetCustomByKey si key 'value-sym) -> nil",
        description: "Binds the value of a custom drawing property to value-sym. A name that does not exist is an error.",
        snippet: "(vla-GetCustomByKey si \"Client\" 'value)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetCustomByKey",
        signature: "(vla-SetCustomByKey si key value) -> nil",
        description: "Changes the value of an existing custom drawing property, in one undo step.",
        snippet: "(vla-SetCustomByKey si \"Client\" \"A\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddCustomInfo",
        signature: "(vla-AddCustomInfo si key value) -> nil",
        description: "Adds a custom drawing property, in one undo step. A name that exists already is an error.",
        snippet: "(vla-AddCustomInfo si \"Client\" \"A\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Delete",
        signature: "(vla-Delete obj) -> nil",
        description: "Erases the entity from the drawing.",
        snippet: "(vla-Delete obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetXData",
        signature: "(vla-GetXData obj app-name 'type-sym 'val-sym) -> nil",
        description: "Reads extended entity data (XDATA) for app-name (or \"\" for all apps) into ByRef output symbols as integer and variant safearrays, or nil when absent.",
        snippet: "(vla-GetXData obj \"MYAPP\" 'xtype 'xval)\n(if xval (vlax-safearray->list xval))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetXData",
        signature: "(vla-SetXData obj xtype xval) -> nil",
        description: "Writes extended entity data (XDATA) from parallel group-code and value safearrays or lists, auto-registering each 1001 app name; passing only (1001) clears that app.",
        snippet: "(vla-SetXData obj '(1001 1000) '(\"MYAPP\" \"value\"))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetInterfaceObject",
        signature: "(vla-GetInterfaceObject app prog-id) -> vla-object",
        description: "Creates an ActiveX helper object by ProgID (supports AcCmColor color objects for RGB/ACI/color-book conversion).",
        snippet: "(setq col (vla-GetInterfaceObject (vlax-get-acad-object) \"AutoCAD.AcCmColor.24\"))\n(vla-SetRGB col 255 128 0)\n(vla-get-ColorIndex col)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetRGB",
        signature: "(vla-SetRGB color-obj r g b) -> nil",
        description: "Sets the RGB components (0-255) on an AcCmColor object and updates its nearest ACI ColorIndex.",
        snippet: "(vla-SetRGB col 255 0 0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetNames",
        signature: "(vla-SetNames color-obj color-name book-name) -> nil",
        description: "Sets the ColorName and BookName metadata on an AcCmColor object.",
        snippet: "(vla-SetNames col \"Red\" \"RAL\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SetColorBookColor",
        signature: "(vla-SetColorBookColor color-obj book-name color-name) -> nil",
        description: "Stores the color book and color names on an AcCmColor object (stores names only; call vla-SetRGB first to set the RGB value).",
        snippet: "(vla-SetRGB col 200 40 40)\n(vla-SetColorBookColor col \"PANTONE\" \"437 C\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-TrueColor",
        signature: "(vla-get-TrueColor obj) -> color-obj",
        description: "Returns a detached AcCmColor object representing the entity's current ACI/RGB/color-book color. vla-put-TrueColor applies it back.",
        snippet: "(setq col (vla-get-TrueColor obj))\n(vla-SetRGB col 0 180 255)\n(vla-put-TrueColor obj col)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-ActiveLayout",
        signature: "(vla-get-ActiveLayout doc) -> vla-object",
        description: "Returns the active layout object of the document (matching CTAB). vla-put-ActiveLayout switches the active layout.",
        snippet: "(vla-get-Name (vla-get-ActiveLayout doc))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-put-ActiveLayout",
        signature: "(vla-put-ActiveLayout doc layout-or-name) -> nil",
        description: "Switches the document's active layout to the given layout object or layout name.",
        snippet: "(vla-put-ActiveLayout doc \"Model\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Save",
        signature: "(vla-Save doc) -> nil",
        description: "Saves the document to its current file path. Raises an error if the document has not been saved yet (use vla-SaveAs).",
        snippet: "(vla-Save doc)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-SendCommand",
        signature: "(vla-SendCommand doc command-str) -> nil",
        description: "Executes a command string in the document. A space or a line end is an Enter.",
        snippet: "(vla-SendCommand doc \"REGEN \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-PurgeAll",
        signature: "(vla-PurgeAll doc) -> nil",
        description: "Purges all unused named references (blocks, layers, linetypes, styles) from the document.",
        snippet: "(vla-PurgeAll doc)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-HandleToObject",
        signature: "(vla-HandleToObject doc handle-str) -> vla-object",
        description: "Returns the VLA object corresponding to the given hexadecimal DXF handle string.",
        snippet: "(vla-HandleToObject doc \"1A\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-ObjectIdToObject",
        signature: "(vla-ObjectIdToObject doc object-id) -> vla-object",
        description: "Returns the VLA object corresponding to the given numeric object ID (also available as vla-ObjectIdToObject32).",
        snippet: "(vla-ObjectIdToObject doc (vla-get-ObjectID obj))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-Utility",
        signature: "(vla-get-Utility doc) -> vla-object",
        description: "Returns the IAcadUtility object for interactive user prompts and geometric helper calculations.",
        snippet: "(setq util (vla-get-Utility doc))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Prompt",
        signature: "(vla-Prompt util message) -> nil",
        description: "Prints a message string to the command line.",
        snippet: "(vla-Prompt util \"Select objects:\\n\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-InitializeUserInput",
        signature: "(vla-InitializeUserInput util bits [keywords]) -> nil",
        description: "Sets input control bits and allowed keywords for the next Utility prompt (equivalent to initget).",
        snippet: "(vla-InitializeUserInput util 1 \"Yes No\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetPoint",
        signature: "(vla-GetPoint util [base-pt] [prompt]) -> safearray | string | nil",
        description: "Prompts the user to pick a 3D point and returns it as a 3-element double safearray, or a keyword string.",
        snippet: "(vla-GetPoint util nil \"Pick point: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetCorner",
        signature: "(vla-GetCorner util base-pt [prompt]) -> safearray | string | nil",
        description: "Prompts the user for the opposite corner of a rectangle anchored at base-pt.",
        snippet: "(vla-GetCorner util '(0 0 0) \"Other corner: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetDistance",
        signature: "(vla-GetDistance util [base-pt] [prompt]) -> real | string | nil",
        description: "Prompts the user for a distance and returns it as a real number.",
        snippet: "(vla-GetDistance util '(0 0 0) \"Distance: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetAngle",
        signature: "(vla-GetAngle util [base-pt] [prompt]) -> real | string | nil",
        description: "Prompts the user for an angle (in radians) respecting ANGBASE and ANGDIR.",
        snippet: "(vla-GetAngle util '(0 0 0) \"Angle: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetInteger",
        signature: "(vla-GetInteger util [prompt]) -> int | string | nil",
        description: "Prompts the user for an integer value.",
        snippet: "(vla-GetInteger util \"Count: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetReal",
        signature: "(vla-GetReal util [prompt]) -> real | string | nil",
        description: "Prompts the user for a real number.",
        snippet: "(vla-GetReal util \"Radius: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetString",
        signature: "(vla-GetString util has-spaces [prompt]) -> string | nil",
        description: "Prompts the user for a string; non-zero or non-nil has-spaces allows spaces.",
        snippet: "(vla-GetString util 1 \"Label: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetKeyword",
        signature: "(vla-GetKeyword util [prompt]) -> string | nil",
        description: "Prompts the user for a keyword configured via vla-InitializeUserInput.",
        snippet: "(vla-GetKeyword util \"Option [Yes/No]: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-GetEntity",
        signature: "(vla-GetEntity util 'obj-sym 'pt-sym [prompt]) -> nil",
        description: "Prompts the user to pick an entity, binding the chosen VLA object to obj-sym and the pick point safearray to pt-sym.",
        snippet: "(vla-GetEntity util 'ent 'pt \"Select entity: \")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-PolarPoint",
        signature: "(vla-PolarPoint util pt angle-rad distance) -> safearray",
        description: "Returns a 3D point offset from pt by distance at angle-rad radians in the XY plane.",
        snippet: "(vla-PolarPoint util '(0 0 0) 0.0 10.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AngleFromXAxis",
        signature: "(vla-AngleFromXAxis util pt1 pt2) -> real",
        description: "Returns the XY-plane angle in radians [0, 2*pi) from pt1 to pt2.",
        snippet: "(vla-AngleFromXAxis util '(0 0 0) '(0 5 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Distance",
        signature: "(vla-Distance util pt1 pt2) -> real",
        description: "Returns the 3D Euclidean distance between pt1 and pt2.",
        snippet: "(vla-Distance util '(0 0 0) '(3 4 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddEllipse",
        signature: "(vla-AddEllipse space center major-axis radius-ratio) -> vla-object",
        description: "Creates an ELLIPSE entity with center, major-axis vector, and minor-to-major radius ratio in (0, 1].",
        snippet: "(vla-AddEllipse ms '(0 0 0) '(10 0 0) 0.5)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddRay",
        signature: "(vla-AddRay space pt1 pt2) -> vla-object",
        description: "Creates a semi-infinite RAY starting at pt1 passing through pt2.",
        snippet: "(vla-AddRay ms '(0 0 0) '(10 0 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddXline",
        signature: "(vla-AddXline space pt1 pt2) -> vla-object",
        description: "Creates an infinite construction line (XLINE) passing through pt1 and pt2.",
        snippet: "(vla-AddXline ms '(0 0 0) '(10 10 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddSolid",
        signature: "(vla-AddSolid space pt1 pt2 pt3 [pt4]) -> vla-object",
        description: "Creates a filled 2D SOLID entity from 3 or 4 corner points.",
        snippet: "(vla-AddSolid ms '(0 0 0) '(10 0 0) '(0 10 0) '(10 10 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Add3DFace",
        signature: "(vla-Add3DFace space pt1 pt2 pt3 [pt4]) -> vla-object",
        description: "Creates a 3DFACE entity from 3 or 4 corner points.",
        snippet: "(vla-Add3DFace ms '(0 0 0) '(10 0 0) '(10 10 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddPolyline",
        signature: "(vla-AddPolyline space vertices-3d) -> vla-object",
        description: "Creates a heavy 2D POLYLINE entity from a flat list or safearray of 3D coordinates (x0 y0 z0 ...).",
        snippet: "(vla-AddPolyline ms '(0 0 0 10 0 0 10 10 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Add3DPoly",
        signature: "(vla-Add3DPoly space vertices-3d) -> vla-object",
        description: "Creates a 3D POLYLINE entity from a flat list or safearray of 3D coordinates (x0 y0 z0 ...).",
        snippet: "(vla-Add3DPoly ms '(0 0 0 10 0 5 10 10 10))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddSpline",
        signature: "(vla-AddSpline space fit-points start-tangent end-tangent) -> vla-object",
        description: "Creates a cubic SPLINE entity through the given flat 3D fit points with start and end tangent vectors.",
        snippet: "(vla-AddSpline ms '(0 0 0 5 5 0 10 0 0) '(1 0 0) '(1 0 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddAttribute",
        signature: "(vla-AddAttribute space height mode prompt insertion-pt tag value) -> vla-object",
        description: "Creates an attribute definition (ATTDEF) entity.",
        snippet: "(vla-AddAttribute ms 2.5 0 \"Enter tag:\" '(0 0 0) \"TAG1\" \"DEFAULT\")\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-AddLeader",
        signature: "(vla-AddLeader space points-3d annotation leader-type) -> vla-object",
        description: "Creates a LEADER entity from flat 3D vertices, an optional annotation VLA object (or nil), and leader type (0-3).",
        snippet: "(vla-AddLeader ms '(0 0 0 5 5 0) nil 2)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-ArrayRectangular",
        signature: "(vla-ArrayRectangular obj rows cols levels dist-rows dist-cols dist-levels) -> safearray",
        description: "Creates a 2D or 3D rectangular array of copies of obj and returns a safearray of the newly created VLA objects.",
        snippet: "(vla-ArrayRectangular obj 2 3 1 5.0 10.0 0.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-ArrayPolar",
        signature: "(vla-ArrayPolar obj count angle-to-fill center-pt) -> safearray",
        description: "Creates a polar array of rotated copies of obj about center-pt and returns a safearray of the newly created VLA objects.",
        snippet: "(vla-ArrayPolar obj 6 (* 2.0 pi) '(0 0 0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Rotate3D",
        signature: "(vla-Rotate3D obj pt1 pt2 angle-rad) -> nil",
        description: "Rotates an entity in 3D space about the axis passing through pt1 and pt2 by angle-rad radians. A flat entity (circle, text, block) turns about an axis parallel to Z only.",
        snippet: "(vla-Rotate3D obj '(0 0 0) '(0 0 1) (/ pi 2.0))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Mirror3D",
        signature: "(vla-Mirror3D obj pt1 pt2 pt3) -> vla-object",
        description: "Mirrors an entity across the 3D plane defined by three non-collinear points and returns the mirrored copy. A flat entity (circle, text, block) needs an upright plane.",
        snippet: "(vla-Mirror3D obj '(5 0 0) '(5 1 0) '(5 0 1))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Offset",
        signature: "(vla-Offset obj distance) -> safearray",
        description: "Creates an offset copy of a LINE, CIRCLE, ARC, or LWPOLYLINE without arcs and returns it in a safearray. A positive distance makes a circle or an arc larger and goes to the right of the direction of a line or polyline.",
        snippet: "(vla-Offset obj 2.5)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-IntersectWith",
        signature: "(vla-IntersectWith obj other-obj extend-option) -> safearray",
        description: "Computes the intersections of two entities (LINE, RAY, XLINE, CIRCLE, ARC, LWPOLYLINE, POLYLINE) at the same height with extend option 0-3 (acExtendNone..acExtendBoth), returning a flat double safearray.",
        snippet: "(vlax-safearray->list (vla-IntersectWith ln1 ln2 acExtendNone))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-Angle",
        signature: "(vla-get-Angle line-obj) -> real",
        description: "Returns the XY-plane angle of a LINE entity in radians [0, 2*pi).",
        snippet: "(vla-get-Angle ln)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-Delta",
        signature: "(vla-get-Delta line-obj) -> point",
        description: "Returns the 3D displacement vector (EndPoint - StartPoint) of a LINE entity.",
        snippet: "(vla-get-Delta ln)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-DirectionVector",
        signature: "(vla-get-DirectionVector ray-or-xline) -> point",
        description: "Returns the unit direction vector of a RAY or XLINE. vla-put-DirectionVector normalizes and updates it.",
        snippet: "(vla-get-DirectionVector ray)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-SecondPoint",
        signature: "(vla-get-SecondPoint ray-or-xline) -> point",
        description: "Returns a point along a RAY or XLINE (BasePoint + DirectionVector). vla-put-SecondPoint updates the direction.",
        snippet: "(vla-get-SecondPoint ray)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-MajorAxis",
        signature: "(vla-get-MajorAxis ellipse-obj) -> point",
        description: "Returns the major-axis vector of an ELLIPSE relative to its center. vla-put-MajorAxis updates it.",
        snippet: "(vla-get-MajorAxis el)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-RadiusRatio",
        signature: "(vla-get-RadiusRatio ellipse-obj) -> real",
        description: "Returns the minor-to-major radius ratio of an ELLIPSE. vla-put-RadiusRatio updates it in (0, 1].",
        snippet: "(vla-get-RadiusRatio el)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-Degree",
        signature: "(vla-get-Degree spline-obj) -> int",
        description: "Returns the polynomial degree of a SPLINE entity.",
        snippet: "(vla-get-Degree sp)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-ControlPoints",
        signature: "(vla-get-ControlPoints spline-obj) -> list",
        description: "Returns the flat 3D control point coordinates of a SPLINE entity (see also vla-get-NumberOfControlPoints).",
        snippet: "(vla-get-ControlPoints sp)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-FitPoints",
        signature: "(vla-get-FitPoints spline-obj) -> list",
        description: "Returns the flat 3D fit point coordinates of a SPLINE entity (see also vla-get-NumberOfFitPoints).",
        snippet: "(vla-get-FitPoints sp)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-CopyObjects",
        signature: "(vla-CopyObjects doc obj-array [owner]) -> variant-array",
        description: "Copies an array or list of VLA objects into the specified owner (ModelSpace, PaperSpace, or a block definition).",
        snippet: "(vla-CopyObjects doc (vlax-safearray-fill (vlax-make-safearray vlax-vbObject '(0 . 0)) (list obj)) blk)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-Explode",
        signature: "(vla-Explode obj) -> safearray",
        description: "Explodes a non-array block reference (INSERT) into its component entities, honoring non-uniform scales, normals, and block base points.",
        snippet: "(setq parts (vlax-safearray->list (vlax-variant-value (vla-Explode ins))))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-ActiveSpace",
        signature: "(vla-get-ActiveSpace doc) -> 0 | 1",
        description: "Returns 1 (acModelSpace) when TILEMODE is 1 or 0 (acPaperSpace) when TILEMODE is 0. vla-put-ActiveSpace switches spaces.",
        snippet: "(vla-get-ActiveSpace (vla-get-ActiveDocument (vlax-get-acad-object)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-MSpace",
        signature: "(vla-get-MSpace doc) -> :vlax-true | :vlax-false",
        description: "Returns :vlax-true when floating model space is active (CVPORT != 1) and :vlax-false in paper space. vla-put-MSpace toggles it.",
        snippet: "(vla-get-MSpace (vla-get-ActiveDocument (vlax-get-acad-object)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vla-get-TextStyles",
        signature: "(vla-get-TextStyles doc) -> vla-object",
        description: "Returns the TextStyles collection (IAcadTextStyles) of the document; items expose Name, Height, Width, ObliqueAngle, FontFile, and BigFontFile.",
        snippet: "(vlax-for ts (vla-get-TextStyles doc) (princ (vla-get-Name ts)))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getStartParam",
        signature: "(vlax-curve-getStartParam curve) -> real",
        description: "Returns the start parameter of a curve (0.0 for LINE/CIRCLE/LWPOLYLINE, start angle in radians for ARC).",
        snippet: "(vlax-curve-getStartParam ent)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getEndParam",
        signature: "(vlax-curve-getEndParam curve) -> real",
        description: "Returns the end parameter of a curve (length for LINE, 2*pi for CIRCLE, start+sweep for ARC, segment count for LWPOLYLINE).",
        snippet: "(vlax-curve-getEndParam ent)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getPointAtParam",
        signature: "(vlax-curve-getPointAtParam curve param) -> point | nil",
        description: "Returns the 3D point on the curve at param, or nil if param is out of range.",
        snippet: "(vlax-curve-getPointAtParam ent 0.5)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getPointAtDist",
        signature: "(vlax-curve-getPointAtDist curve dist) -> point | nil",
        description: "Returns the 3D point at arc-length distance dist along the curve, or nil if dist is out of range.",
        snippet: "(vlax-curve-getPointAtDist ent 10.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getDistAtParam",
        signature: "(vlax-curve-getDistAtParam curve param) -> real | nil",
        description: "Returns the arc-length distance from the curve start to param, or nil if param is out of range.",
        snippet: "(vlax-curve-getDistAtParam ent (vlax-curve-getEndParam ent))\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getParamAtDist",
        signature: "(vlax-curve-getParamAtDist curve dist) -> real | nil",
        description: "Returns the curve parameter at arc-length distance dist, or nil if dist is out of range.",
        snippet: "(vlax-curve-getParamAtDist ent 10.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getParamAtPoint",
        signature: "(vlax-curve-getParamAtPoint curve pt) -> real | nil",
        description: "Returns the curve parameter at pt if pt lies on the curve within tolerance, otherwise nil.",
        snippet: "(vlax-curve-getParamAtPoint ent pt)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getDistAtPoint",
        signature: "(vlax-curve-getDistAtPoint curve pt) -> real | nil",
        description: "Returns the arc-length distance from the start of curve to pt if pt lies on the curve, otherwise nil.",
        snippet: "(vlax-curve-getDistAtPoint ent pt)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getFirstDeriv",
        signature: "(vlax-curve-getFirstDeriv curve param) -> vector | nil",
        description: "Returns the first derivative (tangent vector) of the curve at param, or nil if out of range.",
        snippet: "(vlax-curve-getFirstDeriv ent 0.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getSecondDeriv",
        signature: "(vlax-curve-getSecondDeriv curve param) -> vector | nil",
        description: "Returns the second derivative vector of the curve at param, or nil if out of range.",
        snippet: "(vlax-curve-getSecondDeriv ent 0.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getClosestPointTo",
        signature: "(vlax-curve-getClosestPointTo curve pt [extend]) -> point",
        description: "Returns the closest point on curve to pt. When extend is non-nil, extends open LINE/ARC/LWPOLYLINE geometry.",
        snippet: "(vlax-curve-getClosestPointTo ent pt T)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-getArea",
        signature: "(vlax-curve-getArea curve) -> real",
        description: "Returns the analytic enclosed area of a CIRCLE, ARC, or LWPOLYLINE (including bulged arc segments).",
        snippet: "(vlax-curve-getArea ent)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-isClosed",
        signature: "(vlax-curve-isClosed curve) -> T | nil",
        description: "Returns T if the curve is closed (CIRCLE or closed LWPOLYLINE), otherwise nil.",
        snippet: "(vlax-curve-isClosed ent)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-isPlanar",
        signature: "(vlax-curve-isPlanar curve) -> T | nil",
        description: "Returns T if the curve lies in a single plane.",
        snippet: "(vlax-curve-isPlanar ent)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-curve-isPeriodic",
        signature: "(vlax-curve-isPeriodic curve) -> T | nil",
        description: "Returns T if the curve is periodic (e.g. CIRCLE), otherwise nil.",
        snippet: "(vlax-curve-isPeriodic ent)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-command-reactor",
        signature: "(vlr-command-reactor data callbacks) -> reactor",
        description: "Makes a reactor for command events (:vlr-commandWillStart, :vlr-commandEnded, :vlr-commandCancelled, :vlr-commandFailed). Each callback is called as (callback reactor args).",
        snippet: "(vlr-command-reactor \"my-app\" '((:vlr-commandEnded . my-ended)))\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-lisp-reactor",
        signature: "(vlr-lisp-reactor data callbacks) -> reactor",
        description: "Makes a reactor for LISP events: :vlr-lispWillStart gets the expression as (\"(c:cmd)\"), then :vlr-lispEnded, or :vlr-lispCancelled when the code failed.",
        snippet: "(vlr-lisp-reactor \"my-app\" '((:vlr-lispWillStart . my-start)))\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-miscellaneous-reactor",
        signature: "(vlr-miscellaneous-reactor data callbacks) -> reactor",
        description: "Makes a reactor for other editor events such as :vlr-pickfirstModified.",
        snippet: "(vlr-miscellaneous-reactor \"my-app\" '((:vlr-pickfirstModified . my-pick)))\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-object-reactor",
        signature: "(vlr-object-reactor owners data callbacks) -> reactor",
        description: "Makes a reactor for changes to the owner objects (:vlr-modified, :vlr-erased). Each callback is called as (callback owner reactor args).",
        snippet: "(vlr-object-reactor (list obj) \"my-app\" '((:vlr-modified . my-modified)))\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-add",
        signature: "(vlr-add reactor) -> reactor",
        description: "Turns a removed reactor back on.",
        snippet: "(vlr-add r)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-remove",
        signature: "(vlr-remove reactor) -> reactor",
        description: "Turns a reactor off; it is still listed by vlr-reactors and can be added again.",
        snippet: "(vlr-remove r)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-remove-all",
        signature: "(vlr-remove-all [reactor-type]) -> nil",
        description: "Turns off all reactors of the drawing, or those of one type.",
        snippet: "(vlr-remove-all :vlr-command-reactor)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-reactors",
        signature: "(vlr-reactors [reactor-type ...]) -> list",
        description: "Lists the drawing's reactors grouped by type: ((:VLR-COMMAND-REACTOR r1 r2) ...).",
        snippet: "(vlr-reactors :vlr-command-reactor)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-data",
        signature: "(vlr-data reactor) -> value",
        description: "Returns the data given when the reactor was made.",
        snippet: "(vlr-data r)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-data-set",
        signature: "(vlr-data-set reactor data) -> data",
        description: "Replaces the reactor's data.",
        snippet: "(vlr-data-set r \"new\")\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-owners",
        signature: "(vlr-owners reactor) -> list",
        description: "Returns the owner objects of an object reactor.",
        snippet: "(vlr-owners r)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-owner-add",
        signature: "(vlr-owner-add reactor owner) -> owner",
        description: "Adds an owner object to an object reactor.",
        snippet: "(vlr-owner-add r obj)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-owner-remove",
        signature: "(vlr-owner-remove reactor owner) -> owner",
        description: "Removes an owner object from an object reactor.",
        snippet: "(vlr-owner-remove r obj)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-current-reaction-name",
        signature: "(vlr-current-reaction-name) -> symbol | nil",
        description: "Inside a callback, the event that called it; nil elsewhere.",
        snippet: "(vlr-current-reaction-name)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-beep-reaction",
        signature: "(vlr-beep-reaction [args ...]) -> nil",
        description: "Predefined reactor callback that emits an audible/console beep notification.",
        snippet: "(vlr-beep-reaction)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-trace-reaction",
        signature: "(vlr-trace-reaction [args ...]) -> nil",
        description: "Predefined reactor callback that prints its arguments to the trace output.",
        snippet: "(vlr-trace-reaction)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-notification",
        signature: "(vlr-notification reactor) -> symbol",
        description: "Returns 'ACTIVE-DOCUMENT-ONLY or 'ALL-DOCUMENTS for the reactor's document firing scope.",
        snippet: "(vlr-notification r)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlr-set-notification",
        signature: "(vlr-set-notification reactor 'active-document-only | 'all-documents) -> reactor",
        description: "Sets whether the reactor fires only in its owning drawing tab or across all open tabs.",
        snippet: "(vlr-set-notification r 'active-document-only)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-load-reactors",
        signature: "(vl-load-reactors) -> nil",
        description: "Ensures reactor support functions are loaded and available.",
        snippet: "(vl-load-reactors)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-load-all",
        signature: "(vl-load-all filename) -> nil",
        description: "Loads an OpenCAD LISP file into all open drawing tabs and into any tab opened later in the session.",
        snippet: "(vl-load-all \"utils.lsp\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-exit-with-error",
        signature: "(vl-exit-with-error msg) -> !",
        description: "Immediately aborts evaluation with the given error string (catchable by vl-catch-all-apply).",
        snippet: "(vl-exit-with-error \"Invalid input\")\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-exit-with-value",
        signature: "(vl-exit-with-value value) -> value",
        description: "Unwinds the current call stack without invoking *error* and returns value to the enclosing top-level or catch boundary.",
        snippet: "(vl-exit-with-value nil)\n",
        category: "Control Flow",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-2d-point",
        signature: "(vlax-2d-point x y | pt-list) -> variant",
        description: "Creates a 2-element double-array variant (2D point) from X, Y coordinates or a point list.",
        snippet: "(vlax-2d-point 10.0 20.0)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-dump-object",
        signature: "(vlax-dump-object vla-obj [show-methods]) -> T",
        description: "Prints all available properties (and optionally methods when show-methods is non-nil) of a VLA object.",
        snippet: "(vlax-dump-object obj T)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-typeinfo-available-p",
        signature: "(vlax-typeinfo-available-p vla-obj) -> T | nil",
        description: "Returns T if type and property metadata is available for a live VLA object, or nil otherwise.",
        snippet: "(vlax-typeinfo-available-p obj)\n",
        category: "Object Model",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-product-key",
        signature: "(vlax-product-key) -> str",
        description: "Returns the OpenCAD Studio registry product key path.",
        snippet: "(vlax-product-key)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-machine-product-key",
        signature: "(vlax-machine-product-key) -> str",
        description: "Returns the full HKLM machine registry product key path for OpenCAD Studio.",
        snippet: "(vlax-machine-product-key)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-user-product-key",
        signature: "(vlax-user-product-key) -> str",
        description: "Returns the full HKCU user registry product key path for OpenCAD Studio.",
        snippet: "(vlax-user-product-key)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-add-cmd",
        signature: "(vlax-add-cmd global-name func-sym [local-name [cmd-flags]]) -> str",
        description: "Registers an OpenCAD LISP function symbol as a CAD command (with optional localized alias and command flags).",
        snippet: "(vlax-add-cmd \"MYCMD\" 'my-cmd-fn)\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vlax-remove-cmd",
        signature: "(vlax-remove-cmd global-name) -> T | nil",
        description: "Unregisters a command (and any paired localized alias) previously added with vlax-add-cmd.",
        snippet: "(vlax-remove-cmd \"MYCMD\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-acad-defun",
        signature: "(vl-acad-defun sym) -> T",
        description: "Marks an OpenCAD LISP function symbol as exported to the drawing command namespace.",
        snippet: "(vl-acad-defun 'c:mycmd)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vl-acad-undefun",
        signature: "(vl-acad-undefun sym) -> T | nil",
        description: "Unmarks a function symbol previously exported with vl-acad-defun.",
        snippet: "(vl-acad-undefun 'c:mycmd)\n",
        category: "LISP Extensions",
        dxf_summary: None,
    },
    ApiDoc {
        name: "vports",
        signature: "(vports) -> list",
        description: "Returns a list of active viewport descriptors ((id (llx lly) (urx ury)) ...) for the current space.",
        snippet: "(vports)\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "setview",
        signature: "(setview view-descriptor [vport-id]) -> list | nil",
        description: "Applies a VIEW table DXF association list to the specified or active viewport.",
        snippet: "(setview (tblsearch \"VIEW\" \"PLAN1\"))\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getcname",
        signature: "(getcname cname) -> str | nil",
        description: "Translates between localized and underscore-prefixed global CAD command names.",
        snippet: "(getcname \"_LINE\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
    ApiDoc {
        name: "findtrustedfile",
        signature: "(findtrustedfile filename) -> str | nil",
        description: "Searches the drawing and support paths for a trusted file and returns its full path.",
        snippet: "(findtrustedfile \"helper.lsp\")\n",
        category: "Console & Files",
        dxf_summary: None,
    },
    ApiDoc {
        name: "getpropertyvalue",
        signature: "(getpropertyvalue ename propname [index [subprop]]) -> value",
        description: "Reads an entity property (including /X|Y|Z components and LWPOLYLINE \"Vertices\" collection items).",
        snippet: "(getpropertyvalue ent \"Layer\")\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "setpropertyvalue",
        signature: "(setpropertyvalue ename propname value [index] | ename coll index subprop value) -> nil",
        description: "Updates an entity property (including /X|Y|Z components and LWPOLYLINE \"Vertices\" collection items).",
        snippet: "(setpropertyvalue ent \"Color\" 3)\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "ispropertyreadonly",
        signature: "(ispropertyreadonly ename propname) -> T | nil",
        description: "Returns T if the named entity property is read-only, or nil if writable.",
        snippet: "(ispropertyreadonly ent \"Length\")\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "dumpallproperties",
        signature: "(dumpallproperties ename [context]) -> nil",
        description: "Prints all readable properties and their current values for an entity.",
        snippet: "(dumpallproperties ent)\n",
        category: "CAD Database",
        dxf_summary: None,
    },
    ApiDoc {
        name: "menugroup",
        signature: "(menugroup groupname) -> str | nil",
        description: "Returns groupname if the specified menu customization group is loaded, or nil otherwise.",
        snippet: "(menugroup \"OPENCAD\")\n",
        category: "UI & Panels",
        dxf_summary: None,
    },
    ApiDoc {
        name: "setfunhelp",
        signature: "(setfunhelp \"C:fname\" [helpfile [topic [command]]]) -> str | nil",
        description: "Associates (or clears) help topic metadata for a user-defined C: command function.",
        snippet: "(setfunhelp \"C:MYCMD\" \"myhelp.html\" \"mycmd\")\n",
        category: "CAD Commands",
        dxf_summary: None,
    },
];

/// Tests whether a character is valid in an OpenCAD LISP symbol identifier.
pub fn is_lisp_ident_char(c: char) -> bool {
    c.is_alphanumeric()
        || c == '-'
        || c == '_'
        || c == '*'
        || c == '+'
        || c == '/'
        || c == '='
        || c == '<'
        || c == '>'
        || c == ':'
        || c == '~'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_api_docs_completeness_and_categories() {
        assert!(API_DOCS.len() >= 90, "Expected at least 90 OpenCAD LISP functions documented, got {}", API_DOCS.len());

        let categories: std::collections::HashSet<&str> = API_DOCS.iter().map(|d| d.category).collect();
        assert!(categories.contains("CAD Database"));
        assert!(categories.contains("CAD Commands"));
        assert!(categories.contains("Interactive"));
        assert!(categories.contains("Selection Sets"));
        assert!(categories.contains("Control Flow"));
        assert!(categories.contains("Logic & Predicates"));
        assert!(categories.contains("Math & Geometry"));
        assert!(categories.contains("List Manipulation"));
        assert!(categories.contains("Strings"));
        assert!(categories.contains("Console & Files"));
        assert!(categories.contains("LISP Extensions"));
        assert!(categories.contains("Object Model"));
        assert!(categories.contains("UI & Panels"));
    }

    #[test]
    fn test_is_lisp_ident_char() {
        assert!(is_lisp_ident_char('a'));
        assert!(is_lisp_ident_char('Z'));
        assert!(is_lisp_ident_char('0'));
        assert!(is_lisp_ident_char('-'));
        assert!(is_lisp_ident_char('_'));
        assert!(is_lisp_ident_char('*'));
        assert!(is_lisp_ident_char('+'));
        assert!(is_lisp_ident_char('/'));
        assert!(is_lisp_ident_char(':'));
        assert!(is_lisp_ident_char('~'));

        // Delimiters
        assert!(!is_lisp_ident_char('.'));
        assert!(!is_lisp_ident_char('('));
        assert!(!is_lisp_ident_char(')'));
        assert!(!is_lisp_ident_char(' '));
        assert!(!is_lisp_ident_char('"'));
        assert!(!is_lisp_ident_char('\''));
    }
}
