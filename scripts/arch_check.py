#!/usr/bin/env python3
"""Report dependencies that point up the module and crate layers.

Every top-level module under src/ is assigned a layer (LAYERS below; the
reasons are in docs/architecture/RULES.md). Code may use modules in its own
layer or lower ones. A reference from a module to one in a higher layer is an
upward dependency. The same check runs inside the src/ of each crate planned
in docs/architecture/TARGET.md (CRATES below); there a module LAYERS does not
name is in the crate's layer.

Every workspace crate has a layer too (CRATES and OTHER_CRATES). A crate may
depend on the crates of a lower layer and on the same-layer crates in
MAY_USE; its dev-dependencies may also use TEST_MAY_USE. Any other dependency
between workspace crates is an upward dependency. The root package may depend
on every crate. The dependencies are read with `cargo metadata`, so the check
needs cargo; a checkout with no Cargo.toml has no crates to check.

  python3 scripts/arch_check.py report [--markdown]
      Count the upward dependencies in this checkout.

  python3 scripts/arch_check.py diff BASE_DIR [--markdown]
      Compare this checkout with another one (for CI, the pull request's base
      commit) and list the upward dependencies added and removed. Exits 1 if
      any were added or a module or crate has no layer; CI fails the change
      then (the `architecture` job).

  python3 scripts/arch_check.py readiness [--markdown]
      For each crate planned in docs/architecture/TARGET.md (CRATES below),
      list what its modules use that is neither in the crate nor in a crate
      below it. Production code and test code are counted apart, because the
      tests move with their crate. Never fails.

Counts are files: a file that refers to a higher module five times counts
once for that pair. A crate dependency counts as its Cargo.toml. Test code is skipped: files named tests.rs,
test_support.rs or *_tests.rs, files under a tests/ or *_tests/ folder,
#[cfg(test)] mod blocks, and files declared with `#[cfg(test)] mod name;`.
Comments and string contents are ignored.

The upward check reads `crate::module` paths only. The readiness report also
reads what that check does not see: items in the crate root (src/lib.rs),
`super::` paths that climb out of a top-level module, and the macros that
src/ exports (`crate::t!` is a use of `i18n`).
"""
import json
import os
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

# ---- Rules as data -------------------------------------------------------

# Layer per top-level module. A module may use its own layer or lower.
LAYERS = {
    # 0 foundations: no knowledge of CAD or the app
    "par": 0, "perf": 0, "sys": 0, "sysinfo": 0, "i18n": 0, "config": 0,
    "network": 0, "schema_validation": 0, "xml_depth": 0, "wildcard": 0, "paths": 0, "icon_assets": 0,
    "text_match": 0,
    # 1 drawing model and geometry behaviour
    "entities": 1, "display": 1, "text": 1, "parametric": 1,
    "filter": 1, "calc": 1, "catalog": 1, "media": 1,
    # 2 file formats and rendering
    "io": 2, "scene": 2, "snap": 2, "gpu_backend": 2, "ifc_plan": 2,
    # 3 the tool contract, and drawing output through the renderer
    "command": 3, "plugin_catalog": 3, "output": 3, "loader": 3,
    # 4 features: tools and ribbon tabs
    "modules": 4, "entity_creation": 4,
    # 5 presentation
    "ui": 5, "input": 5,
    # 6 the app shell and its front doors
    "app": 6, "plugin": 6, "mcp": 6, "mcp_http": 6, "mcp_intent": 6, "mcp_ops": 6, "rest": 6,
    "cli": 6,
    "discussions": 6, "patreon": 6, "videos": 6,
    # the drawing model's tests that need the scene or the file code
    "model_tests": 6, "io_tests": 6, "scene_tests": 6, "commands_tests": 6, "ui_tests": 6,
}

# Same-layer pairs that are still upward: rendering must not depend on file
# formats, or the two become a cycle.
SAME_LAYER_UPWARD = {("scene", "io")}

# Items a lower module may use from a higher one by design. The views in `ui`
# return the application's message type; that is how iced works.
ALLOWED = {}

# The crates planned in docs/architecture/TARGET.md, lowest first: name,
# layer, modules. The modules TARGET.md names are in their crate; each other
# module of layers 0-5 is in the crate of its layer. Layer 2 has three crates:
# file formats in ocs_io, rendering in ocs_render, and `catalog`, which both
# use, in none yet. A crate may use the crates of a lower layer and the ones in
# MAY_USE. Layer 6 is the root package.
CRATES = [
    ("ocs_base", 0, ["par", "perf", "i18n", "config", "network", "wildcard", "xml_depth",
                     "schema_validation", "sys", "sysinfo", "paths", "icon_assets", "text_match"]),
    ("ocs_model", 1, ["entities", "parametric", "filter", "calc", "display", "text", "catalog",
                      "media"]),
    ("ocs_ifc", 2, ["ifc_plan"]),  # headless IFC adapter; ocs_io re-exports it
    ("ocs_io", 2, ["io"]),
    ("ocs_session", 2, []),  # made by splitting `Scene` (TARGET.md, step 6)
    ("ocs_render", 2, ["scene", "gpu_backend", "snap"]),
    ("ocs_commands", 3, ["command", "plugin_catalog", "modules", "entity_creation", "loader", "output"]),
    ("ocs_ui", 5, ["ui", "input"]),
]

# The layer of each workspace crate that TARGET.md does not plan. The
# libraries the model is built on sit at 0; the crates nothing else uses (the
# user profile, the web worker, the Windows thumbnail handler, the Android
# app) sit with the root package at 6.
OTHER_CRATES = {
    "ocs_plugin_api": 0, "ocs_geom": 0, "ocs_solid": 0, "ocs_constraints": 0, "ocs_expr": 0, "ocs_files": 0, "ocs_text": 0,
    "ocs_save": 0, "ocs_survey": 0, "ocs_tin": 0, "ocs_corridor": 0, "ocs_cloud_align": 0, "step-export": 0, "dwg-thumbnailer": 0, "rfd_android": 0,
    "ocs_prefs": 6, "ocs_web_worker": 6, "dwg-thumbnailer-win": 6, "ocs_mcp": 6, "ocs-android": 6,
}

# Same-layer crates a crate may use: rendering reads a session, the base sets
# the language of the plugin processes and on Android takes its file
# dialogs from rfd_android, and solids are built on the geometry
# crate. File import reuses the session's document-only owned-object copy
# kernel so imported instance clips share clipboard ownership/remap rules.
MAY_USE = {
    ("ocs_render", "ocs_session"),
    ("ocs_io", "ocs_session"),
    ("ocs_io", "ocs_ifc"),
    ("ocs_base", "ocs_files"),
    ("ocs_text", "ocs_files"),
    ("ocs_base", "ocs_plugin_api"),
    ("ocs_base", "rfd_android"),
    ("ocs_solid", "ocs_geom"),
}

# Same-layer crates a crate's tests may use, as dev-dependencies that make
# no cycle: the renderer's tests save and reopen drawings through the file
# code, which never uses the renderer.
TEST_MAY_USE = {("ocs_render", "ocs_io")}

# The layer of each workspace crate. The root package is layer 6 and may
# depend on every crate.
CRATE_LAYERS = {**{name: layer for name, layer, _ in CRATES}, **OTHER_CRATES}

# The target of a use of an item defined in src/lib.rs.
CRATE_ROOT = "crate root"

# ---- Reading Rust source -------------------------------------------------


def blank(text: str) -> str:
    """Remove comments and string contents, keeping every newline.

    Line numbers stay the same, so findings can point at the right line, and
    braces inside strings or comments cannot unbalance the test-block scan.
    """
    out, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    if text[i] == "\n":
                        out.append("\n")
                    i += 1
        elif c == '"' or (c in "rb" and re.match(r'(?:br|r|b)#*"', text[i:i + 8])
                          and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))):
            m = re.match(r'(b?r)(#*)"', text[i:i + 8])
            if m:  # raw string: ends at the quote followed by the same hashes
                end = '"' + m.group(2)
                j = text.find(end, i + len(m.group(0)))
                j = n if j < 0 else j + len(end)
            else:  # ordinary or byte string, with escapes
                j = i + (2 if c == "b" else 1)
                while j < n and text[j] != '"':
                    j += 2 if text[j] == "\\" else 1
                j += 1
            out.append('""' + "\n" * text.count("\n", i, j))
            i = j
        elif c == "'":
            m = re.match(r"'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)|[^\\'])'", text[i:i + 12])
            if m:  # a char literal; otherwise a lifetime or label
                out.append("' '")
                i += len(m.group(0))
            else:
                out.append(c)
                i += 1
        else:
            out.append(c)
            i += 1
    return "".join(out)


TEST_ATTR = re.compile(r"#\[cfg\(((?:[^()\]]|\((?:[^()]|\([^()]*\))*\))*)\)\]\s*(?:#\[[^\]]*\]\s*)*"
                       r"(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*([{;])")


def test_only(cfg: str) -> bool:
    """Whether a cfg predicate holds only in test builds: `test`, or `all(...)`
    with `test` among its arguments, e.g. `all(test, not(target_arch = "wasm32"))`."""
    cfg = cfg.strip()
    if cfg == "test":
        return True
    m = re.fullmatch(r"all\((.*)\)", cfg, re.S)
    if not m:
        return False
    args, depth, cur = [], 0, ""
    for ch in m.group(1):
        if ch == "," and depth == 0:
            args.append(cur)
            cur = ""
            continue
        depth += (ch == "(") - (ch == ")")
        cur += ch
    return any(a.strip() == "test" for a in args + [cur])


def drop_test_blocks(code: str):
    """Blank inline #[cfg(test)] mod blocks; return the code and the names of
    out-of-line test modules (`#[cfg(test)] mod name;`)."""
    out, i, external = [], 0, []
    for m in TEST_ATTR.finditer(code):
        if not test_only(m.group(1)):
            continue
        if m.start() < i:
            continue
        if m.group(3) == ";":
            external.append(m.group(2))
            continue
        out.append(code[i:m.start()])
        depth, j = 1, m.end()
        while j < len(code) and depth:
            depth += (code[j] == "{") - (code[j] == "}")
            j += 1
        out.append("\n" * code.count("\n", m.start(), j))
        i = j
    out.append(code[i:])
    return "".join(out), external


def split_top(group: str):
    """Split the inside of a `{...}` use group at its top-level commas."""
    parts, depth, cur = [], 0, []
    for ch in group:
        if ch == "," and depth == 0:
            parts.append("".join(cur).strip())
            cur = []
            continue
        depth += (ch == "{") - (ch == "}")
        cur.append(ch)
    parts.append("".join(cur).strip())
    return [p for p in parts if p]


def braced(code: str, start: int) -> str:
    """The text inside the braces that open at code[start]."""
    depth, j = 1, start + 1
    while j < len(code) and depth:
        depth += (code[j] == "{") - (code[j] == "}")
        j += 1
    return code[start + 1:j - 1]


def first_items(rest: str):
    """The first path segment(s) after a module name: `Message` for
    `::Message::Open`, both names for `::{Message, settings}`, and None for a
    bare module reference."""
    rest = rest.strip()
    if not rest.startswith("::"):
        return None
    rest = rest[2:].lstrip()
    if rest.startswith("{"):
        return [re.split(r"\W", p, maxsplit=1)[0] for p in split_top(braced(rest, 0))]
    m = re.match(r"[A-Za-z_]\w*", rest)
    return [m.group(0)] if m else None


REF = re.compile(r"\bcrate\s*::\s*([a-z_][a-z0-9_]*)\b")
USE_GROUP = re.compile(r"\buse\s+crate\s*::\s*\{")


def references(code: str):
    """Yield (module, items, line) for each reference to a crate module."""
    for m in REF.finditer(code):
        line = code.count("\n", 0, m.start()) + 1
        yield m.group(1), first_items(code[m.end():m.end() + 2000]), line
    for m in USE_GROUP.finditer(code):
        start = m.end() - 1
        line = code.count("\n", 0, m.start()) + 1
        for part in split_top(braced(code, start)):
            head = re.match(r"([a-z_][a-z0-9_]*)\b(.*)", part, re.S)
            if head:
                yield head.group(1), first_items(head.group(2)), line


def upward(src: str, dst: str, layers=None) -> bool:
    """Whether module `src` using module `dst` points up `layers` (LAYERS
    when not given)."""
    if (src, dst) in SAME_LAYER_UPWARD:
        return True
    layers = LAYERS if layers is None else layers
    a, b = layers.get(src), layers.get(dst)
    return a is not None and b is not None and b > a


def allowed(src: str, dst: str, items) -> bool:
    ok = ALLOWED.get((src, dst))
    return bool(ok and items and all(i in ok for i in items))


# ---- Measuring a checkout -------------------------------------------------


def top_module(rel: Path):
    """The crate module a file belongs to; None for the crate roots and for
    separate binaries under src/bin/."""
    if len(rel.parts) == 1:
        return None if rel.stem in ("main", "lib") else rel.stem
    return None if rel.parts[0] == "bin" else rel.parts[0]


def named_as_test(rel: Path) -> bool:
    n = rel.name
    return (n.endswith("_tests.rs") or n in ("tests.rs", "test_support.rs")
            or any(x == "tests" or x.endswith("_tests") for x in rel.parts[:-1]))


def child_paths(rel: Path, name: str):
    """Where `mod name;` declared in `rel` lives."""
    base = rel.parent if rel.name in ("mod.rs", "lib.rs", "main.rs") else rel.with_suffix("")
    return [base / f"{name}.rs", base / name / "mod.rs"]


def read_tree(root: Path, base: str = "src"):
    """Read every .rs file under the folder `base` of the checkout. Return the
    sorted paths relative to it, the blanked text of each, the same text with
    its test blocks blanked too, and the files that are test code because a
    `#[cfg(test)] mod name;` declares them or a module below one."""
    src = root / base
    files = sorted(p.relative_to(src) for p in src.rglob("*.rs"))
    full, codes, test_files = {}, {}, set()
    for rel in files:
        full[rel] = blank((src / rel).read_text(encoding="utf-8", errors="replace"))
        code, external = drop_test_blocks(full[rel])
        codes[rel] = code
        for name in external:
            test_files.update(child_paths(rel, name))
    # Files below a test module (its own `mod x;` children) are test code too.
    # Compared as strings: Path.parents is slow over a thousand files.
    prefixes = tuple((t.parent if t.name == "mod.rs" else t.with_suffix("")).as_posix() + "/" for t in test_files)
    if prefixes:
        test_files.update(rel for rel in files if rel.as_posix().startswith(prefixes))
    return files, full, codes, test_files


def module_trees(root: Path):
    """(folder, layer, modules) for each folder the module check reads: src/,
    where every module needs a layer in LAYERS, and the src/ of each planned
    crate that exists, where a module takes its LAYERS layer only when the
    crate lists it, and the crate's layer otherwise (ocs_session's `display`
    is not ocs_model's)."""
    yield "src", None, []
    for name, layer, mods in CRATES:
        if (root / "crates" / name / "src").is_dir():
            yield f"crates/{name}/src", layer, mods


def measure(root: Path):
    """Return {pair: {file: first_line}} and the modules and crates with no
    layer. The pairs are module pairs and crate pairs (crate_edges)."""
    edges = defaultdict(dict)
    unlayered = set()
    for base, crate_layer, crate_mods in module_trees(root):
        files, _, codes, test_files = read_tree(root, base)
        layers = LAYERS
        if crate_layer is not None:
            layers = {**LAYERS, **{m: LAYERS.get(m, crate_layer) if m in crate_mods else crate_layer
                                   for m in map(top_module, files) if m is not None}}
        for rel in files:
            mod = top_module(rel)
            if mod is None:
                continue
            if mod not in layers:
                unlayered.add(mod)
            if named_as_test(rel) or rel in test_files:
                continue
            for dst, items, line in references(codes[rel]):
                if dst == mod or not upward(mod, dst, layers) or allowed(mod, dst, items):
                    continue
                pair = f"{mod} -> {dst}"
                key = f"{base}/{rel.as_posix()}"
                edges[pair][key] = min(line, edges[pair].get(key, line))
    crates, no_layer = crate_edges(root)
    edges.update(crates)
    return dict(edges), sorted(unlayered | set(no_layer))


# ---- Crate dependencies ------------------------------------------------------


def workspace(root: Path):
    """The workspace crates, from `cargo metadata`: the root package's name
    (None if there is none) and, for each crate, (name, Cargo.toml relative
    to the checkout, [(dependency, kind, key)]). Only the dependencies on
    other workspace crates are listed; kind is "dev" for a dev-dependency and
    None otherwise, and key is the dependency's name in Cargo.toml. A
    checkout with no Cargo.toml has no crates."""
    if not (root / "Cargo.toml").is_file():
        return None, []
    try:
        run = subprocess.run(["cargo", "metadata", "--no-deps", "--offline", "--format-version", "1"],
                             cwd=root, capture_output=True, encoding="utf-8", check=True)
    except FileNotFoundError:
        sys.exit("arch_check: cargo is not on PATH; the crate check reads the dependencies with it.")
    except subprocess.CalledProcessError as e:
        sys.exit(f"arch_check: `cargo metadata` failed in {root}:\n{e.stderr}")
    meta = json.loads(run.stdout)
    members = set(meta["workspace_members"])
    packages = [p for p in meta["packages"] if p["id"] in members]
    names = {p["name"] for p in packages}
    top = root.resolve()
    root_package, crates = None, []
    for p in packages:
        manifest = Path(p["manifest_path"]).resolve().relative_to(top).as_posix()
        if manifest == "Cargo.toml":
            root_package = p["name"]
        deps = [(d["name"], d["kind"] if d["kind"] == "dev" else None, d.get("rename") or d["name"])
                for d in p["dependencies"] if d["name"] in names]
        crates.append((p["name"], manifest, deps))
    return root_package, sorted(crates)


DEP_TABLE = re.compile(r"(?:target\..+\.)?(dev-|build-)?dependencies(?:\.(.+))?")


def dependency_line(text: str, key: str, dev: bool) -> int:
    """The line where Cargo.toml text names the dependency `key`: in a
    [dev-dependencies] table if dev, else in a [dependencies] or
    [build-dependencies] one, target tables included. 1 if not found."""
    entry = re.compile(rf'\s*"?{re.escape(key)}"?\s*[=.]')
    in_table = False
    for n, line in enumerate(text.splitlines(), 1):
        header = re.match(r"\s*\[([^\[\]]+)\]", line)
        if header:
            m = DEP_TABLE.fullmatch(re.sub(r"\s+", "", header.group(1)))
            in_table = bool(m) and (m.group(1) == "dev-") == dev
            if in_table and m.group(2) and m.group(2).strip('"') == key:
                return n  # [dependencies.key]
        elif in_table and entry.match(line):
            return n
    return 1


def crate_edges(root: Path):
    """Return {pair: {Cargo.toml: first_line}} for each dependency of a
    workspace crate that its layer does not allow, and the crates with no
    layer. The root package is not checked: it may depend on every crate."""
    root_package, crates = workspace(root)
    edges, unlayered = defaultdict(dict), []
    for name, manifest, deps in crates:
        if name == root_package:
            continue
        if name not in CRATE_LAYERS:
            unlayered.append(name)
            continue
        text = None
        for dst, kind, key in deps:
            # A dependency on a crate with no layer is not judged here; that
            # crate is listed as having no layer.
            if dst == name or dst not in CRATE_LAYERS or may_use(name, dst):
                continue
            if kind == "dev" and (name, dst) in TEST_MAY_USE:
                continue
            if text is None:
                text = (root / manifest).read_text(encoding="utf-8", errors="replace")
            line = dependency_line(text, key, kind == "dev")
            pair = f"{name} -> {dst}"
            edges[pair][manifest] = min(line, edges[pair].get(manifest, line))
    return dict(edges), unlayered


# ---- Crate readiness -------------------------------------------------------

ROOT_MOD = re.compile(r"\bmod\s+([A-Za-z_]\w*)")
ROOT_USE = re.compile(r"\buse\s+([^;]*);")
EXPORTED_MACRO = re.compile(r"#\[macro_export\]\s*(?:#\[[^\]]*\]\s*)*macro_rules!\s*([A-Za-z_]\w*)\s*\{")
# `$crate::x` in a macro means the crate that defines the macro; a plain
# `crate::x` means the crate of each caller.
CALLER_PATH = re.compile(r"(?<!\$)\bcrate\s*::\s*([A-Za-z_]\w*)")
CRATE_PATH = re.compile(r"\bcrate\s*::\s*(\{|[A-Za-z_]\w*)")
SUPER_PATH = re.compile(r"(?<![\w$])super(?:\s*::\s*super)*\s*::\s*(\{|\*|[A-Za-z_]\w*)")
INLINE_MOD = re.compile(r"\bmod\s+\w+\s*\{")


def depth_zero(code: str):
    """For each position in code: True where it is outside every brace pair."""
    out, depth = [], 0
    for ch in code:
        if ch == "}":
            depth -= 1
        out.append(depth == 0)
        if ch == "{":
            depth += 1
    return out


def root_names(lib: str, files, full):
    """What a `crate::name` path can name. `lib` is the blanked src/lib.rs.
    Return {"modules": set, "reexports": {name: top module, or None for
    another crate}, "macros": {name: defining module}, "caller_paths": {macro:
    the names its plain `crate::` paths use}}."""
    top = depth_zero(lib)
    modules = set(LAYERS) | {m for m in map(top_module, files) if m is not None}
    reexports = {}
    for m in ROOT_MOD.finditer(lib):
        if top[m.start()]:
            modules.add(m.group(1))
    for m in ROOT_USE.finditer(lib):
        if not top[m.start()]:
            continue
        path = re.sub(r"\s+", "", m.group(1))
        path = re.sub(r"^(?:crate|self)::", "", path)
        first = re.match(r"\w*", path).group(0)
        # The names it brings in: the last segment or the `as` name of each leaf.
        leaves = re.split(r"[{},]", m.group(1))
        for leaf in leaves:
            leaf = leaf.strip()
            name = re.split(r"\s+as\s+", leaf)[-1].split("::")[-1].strip() if leaf else ""
            if name and name not in ("self", "*"):
                reexports[name] = first if first in modules else None
    macros, caller_paths = {}, {}
    for rel in files:
        mod = top_module(rel)
        if mod is None:
            continue
        for m in EXPORTED_MACRO.finditer(full[rel]):
            macros[m.group(1)] = mod
            found = {p.group(1) for p in CALLER_PATH.finditer(braced(full[rel], m.end() - 1))}
            if found:
                caller_paths[m.group(1)] = found
    return {"modules": modules, "reexports": reexports, "macros": macros, "caller_paths": caller_paths}


def resolve(name: str, names):
    """The top module that `crate::name` reaches, CRATE_ROOT for an item of
    src/lib.rs, or None for another crate re-exported there."""
    if name in names["modules"]:
        return name
    if name in names["macros"]:
        return names["macros"][name]
    if name in names["reexports"]:
        return names["reexports"][name]
    return CRATE_ROOT


def module_depth(rel: Path) -> int:
    """How many modules down a file is: 1 for src/io.rs and src/io/mod.rs."""
    return len(rel.parts) - (rel.name == "mod.rs")


def root_paths(code: str, depth: int):
    """Yield (name, line) for each path that starts at the crate root: a
    `crate::` path, and a `super::` path that climbs out of the top-level
    module. `depth` is module_depth of the file; `mod x { }` blocks add one.
    A group gives each of its names; a glob of the crate root gives `*`."""
    def heads(m):
        line = code.count("\n", 0, m.start()) + 1
        if m.group(1) == "{":
            for part in split_top(braced(code, m.end() - 1)):
                head = re.match(r"[A-Za-z_]\w*", part)
                if head and head.group(0) != "self":
                    yield head.group(0), line
        else:
            yield m.group(1), line

    for m in CRATE_PATH.finditer(code):
        yield from heads(m)
    blocks = None
    for m in SUPER_PATH.finditer(code):
        if blocks is None:
            blocks = [(b.end() - 1, b.end() + len(braced(code, b.end() - 1))) for b in INLINE_MOD.finditer(code)]
        nested = sum(1 for start, end in blocks if start < m.start() < end)
        if m.group(0).count("super") >= depth + nested:
            yield from heads(m)


def uses(code: str, depth: int, names):
    """The set of (top module or CRATE_ROOT, line) that a file uses through
    the crate root, with the paths of the exported macros it calls."""
    out = set()
    for name, line in root_paths(code, depth):
        if name == "*":
            out.add((CRATE_ROOT, line))
        elif (target := resolve(name, names)) is not None:
            out.add((target, line))
    for mac, paths in names["caller_paths"].items():
        for m in re.finditer(rf"(?<![\w$]){mac}\s*!", code):
            if re.search(r"macro_rules!\s*$", code[max(0, m.start() - 40):m.start()]):
                continue  # the definition, not a call
            line = code.count("\n", 0, m.start()) + 1
            out.update((t, line) for p in paths if (t := resolve(p, names)) is not None)
    return out


def may_use(src: str, dst) -> bool:
    """Whether crate `src` may use crate `dst` (None: no planned crate)."""
    if src == dst:
        return True
    return dst is not None and (CRATE_LAYERS[dst] < CRATE_LAYERS[src] or (src, dst) in MAY_USE)


def readiness(root: Path):
    """For each planned crate: what its production code and its test code use
    that the crate may not. Return {"crates": [{"crate", "layer", "modules",
    "uses": {pair: {file: first_line}}, "test_uses": {...}}], "unplaced":
    the modules of layers 0-5 in no planned crate}."""
    files, full, codes, test_files = read_tree(root)
    lib = root / "src" / "lib.rs"
    lib_code = full.get(Path("lib.rs"), "") if lib.exists() else ""
    names = root_names(lib_code, files, full)
    home = {mod: name for name, _, mods in CRATES for mod in mods}
    found = {name: {"uses": defaultdict(dict), "test_uses": defaultdict(dict)} for name, _, _ in CRATES}
    for rel in files:
        mod = top_module(rel)
        if mod not in home:
            continue
        crate, depth = home[mod], module_depth(rel)
        test_file = named_as_test(rel) or rel in test_files
        prod = set() if test_file else uses(codes[rel], depth, names)
        for kind, hits in (("uses", prod), ("test_uses", uses(full[rel], depth, names) - prod)):
            for target, line in hits:
                if target == mod or (target != CRATE_ROOT and may_use(crate, home.get(target))):
                    continue
                if kind == "test_uses" and (crate, home.get(target)) in TEST_MAY_USE:
                    continue
                files_of = found[crate][kind][f"{mod} -> {target}"]
                key = f"src/{rel.as_posix()}"
                files_of[key] = min(line, files_of.get(key, line))
    crates = [{"crate": name, "layer": layer, "modules": list(mods),
               **{kind: {pair: dict(sorted(fs.items())) for pair, fs in sorted(found[name][kind].items())}
                  for kind in ("uses", "test_uses")}}
              for name, layer, mods in CRATES]
    unplaced = sorted(m for m, lay in LAYERS.items() if lay <= 5 and m not in home)
    return {"crates": crates, "unplaced": unplaced}


def blocked_files(found) -> int:
    """The number of files behind a crate's `uses` or `test_uses`."""
    return len({f for fs in found.values() for f in fs})


# ---- Output ----------------------------------------------------------------


def layer_note(pair: str) -> str:
    a, b = pair.split(" -> ")
    la, lb = LAYERS.get(a, CRATE_LAYERS.get(a)), LAYERS.get(b, CRATE_LAYERS.get(b))
    if la is None or lb is None:  # a crate module LAYERS does not name
        return f"`{a}` uses `{b}`, which is in a higher layer"
    return f"`{a}` (layer {la}) uses `{b}` (layer {lb})"


def totals(edges):
    return len(edges), sum(len(f) for f in edges.values())


def counted(pairs: int, files: int) -> str:
    return (f"{pairs} module pair{'' if pairs == 1 else 's'}, "
            f"{files} file{'' if files == 1 else 's'}")


def report(markdown: bool) -> int:
    edges, unlayered = measure(Path.cwd())
    pairs, files = totals(edges)
    rows = sorted(edges.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    if markdown:
        print(f"### Upward dependencies: {counted(pairs, files)}\n")
        print("| Pair | Files |\n| --- | ---: |")
        for pair, fs in rows:
            print(f"| `{pair}` | {len(fs)} |")
    else:
        print(f"Upward dependencies: {counted(pairs, files)}")
        for pair, fs in rows:
            print(f"  {pair:34s}{len(fs):>5}")
    if unlayered:
        print(f"\nModules or crates with no layer (add them to LAYERS, or a crate to CRATES or OTHER_CRATES): {', '.join(unlayered)}")
    return 0


def diff(base_dir: str, markdown: bool) -> int:
    base, _ = measure(Path(base_dir))
    head, unlayered = measure(Path.cwd())
    added = sorted((pair, f, line) for pair, fs in head.items()
                   for f, line in fs.items() if f not in base.get(pair, {}))
    removed = sorted((pair, f) for pair, fs in base.items()
                     for f in fs if f not in head.get(pair, {}))
    new_pairs = sorted(set(head) - set(base))
    gone_pairs = sorted(set(base) - set(head))
    (bp, bf), (hp, hf) = totals(base), totals(head)

    if markdown:
        print("### Upward dependencies\n")
        print(f"Base: {counted(bp, bf)}. This pull request: {counted(hp, hf)}.\n")
        if not added and not removed:
            print("No change.")
        if added:
            print("**Added**\n")
            for pair, f, line in added:
                new = " (new pair)" if pair in new_pairs else ""
                print(f"- `{pair}`{new}: `{f}:{line}`")
            print()
        if removed:
            print("**Removed**\n")
            for pair, f in removed:
                gone = " (pair now gone)" if pair in gone_pairs else ""
                print(f"- `{pair}`{gone}: `{f}`")
            print()
        print("A change that adds an upward dependency fails this check. "
              "See `docs/architecture/RULES.md`.")
    else:
        print(f"Upward dependencies: base {counted(bp, bf)}; this tree {counted(hp, hf)}")
        for pair, f, line in added:
            print(f"  added    {pair:30s} {f}:{line}")
        for pair, f in removed:
            print(f"  removed  {pair:30s} {f}")
        if os.environ.get("GITHUB_ACTIONS") == "true":
            for pair, f, line in added:
                print(f"::warning file={f},line={line},title=Upward dependency::"
                      f"{layer_note(pair).replace('`', '')}. See docs/architecture/RULES.md.")
    if unlayered:
        print(f"\nModules or crates with no layer (add them to LAYERS, or a crate to CRATES or OTHER_CRATES): {', '.join(unlayered)}")
    return 1 if added or unlayered else 0


def readiness_report(markdown: bool) -> int:
    result = readiness(Path.cwd())

    def status(found, mods):
        n = blocked_files(found)
        return "no modules yet" if not mods else "ready" if not n else f"{n} file{'' if n == 1 else 's'}"

    if markdown:
        print("### Crate readiness\n")
        print("What the modules of each crate planned in `docs/architecture/TARGET.md` use that is "
              "neither in the crate nor in a crate below it.\n")
        print("| Crate | Modules | Production code | Test code |\n| --- | --- | --- | --- |")
        for c in result["crates"]:
            mods = ", ".join(f"`{m}`" for m in c["modules"]) or "—"
            print(f"| `{c['crate']}` | {mods} | {status(c['uses'], c['modules'])} | {status(c['test_uses'], c['modules'])} |")
        for c in result["crates"]:
            for kind, label in (("uses", "production code"), ("test_uses", "test code")):
                if c[kind]:
                    print(f"\n**`{c['crate']}`, {label}**\n")
                    for pair, fs in sorted(c[kind].items(), key=lambda kv: (-len(kv[1]), kv[0])):
                        f, line = next(iter(fs.items()))
                        print(f"- `{pair}`: {len(fs)} file{'' if len(fs) == 1 else 's'}, first `{f}:{line}`")
    else:
        print("Crate readiness (docs/architecture/TARGET.md): uses that are neither in the crate nor below it")
        for c in result["crates"]:
            print(f"  {c['crate']:14s}production: {status(c['uses'], c['modules']):16s}tests: {status(c['test_uses'], c['modules'])}")
            for kind, label in (("uses", ""), ("test_uses", " (tests)")):
                for pair, fs in sorted(c[kind].items(), key=lambda kv: (-len(kv[1]), kv[0])):
                    print(f"      {pair + label:40s}{len(fs):>5}")
    if result["unplaced"]:
        print(f"\nModules in no planned crate (see CRATES): {', '.join(result['unplaced'])}")
    return 0


def main(argv) -> int:
    args = [a for a in argv if a != "--markdown"]
    markdown = "--markdown" in argv
    if args[:1] == ["report"] or not args:
        return report(markdown)
    if args[:1] == ["readiness"] and len(args) == 1:
        return readiness_report(markdown)
    if args[:1] == ["diff"] and len(args) == 2:
        return diff(args[1], markdown)
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
