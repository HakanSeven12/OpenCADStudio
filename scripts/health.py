#!/usr/bin/env python3
"""Measure the code health of a checkout and report what a change does to it.

The measures, their goals and the reasons for them are in
docs/architecture/health-goals.json; docs/architecture/HEALTH.md explains how
to read the results.

  python3 scripts/health.py measure [--cargo] [--coverage] [--out FILE]
      Measure this checkout and write JSON (to stdout, or FILE). The source
      measures, the crate readiness (scripts/arch_check.py) and how often
      each long function changed in the last 28 days take seconds. --cargo adds clippy, rustfmt, compiler warnings,
      the test count, dependencies and RustSec advisories (minutes);
      --coverage adds line coverage of the core layers with cargo-llvm-cov
      (production lines only; as long as the tests) and how often each file
      changed in the last 28 days.

  python3 scripts/health.py diff BASE_DIR [--markdown] [--untested FILE]
      Compare this checkout with another one (for CI, the pull request's base
      commit) on the source measures: what got better, what got worse, and
      where. Never fails; in GitHub Actions it also writes warnings on the
      lines that made a measure worse. FILE is the list of untested files the
      Code Health wiki page publishes; edited files on it get a note.

  python3 scripts/health.py lint CLIPPY_JSON FMT_LIST CHANGED_FILES [--markdown] [--check]
      Report the clippy warnings (from `cargo clippy --message-format=json`)
      and the files rustfmt would change (from `cargo fmt -- --check -l`) that
      are in the files a pull request touches (one path per line). With
      --check, exit 1 if any touched file has warnings or rustfmt diffs.

  python3 scripts/health.py credits FROM TO [--repo DIR]
      Replay each first-parent commit in FROM..TO with the source measures
      and list, per pull request, the measures it improved. JSON to stdout.

Test code is skipped the same way as in scripts/arch_check.py, whose source
reader and layer rules this script uses.
"""
import functools
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import arch_check  # noqa: E402

# Everything read from one file is a pure function of its text, and one
# measurement reads every file several times (layering, module graph, items,
# sizes); a replay of consecutive commits reads mostly unchanged files. Caching
# by text makes both fast. The cache is bounded (about two trees of files), so
# a replay of hundreds of commits does not keep every old file in memory.
# arch_check.measure looks the names up in its module at call time, so it uses
# the cached versions too.
CACHE_FILES = 2048


def cached(fn):
    return functools.lru_cache(maxsize=CACHE_FILES)(fn)


arch_check.blank = cached(arch_check.blank)
_drop = cached(arch_check.drop_test_blocks)
arch_check.drop_test_blocks = lambda code: (lambda r: (r[0], list(r[1])))(_drop(code))
_references = cached(lambda code, _read=arch_check.references: tuple(_read(code)))
arch_check.references = lambda code: _references(code)

LONG_FUNCTION = 150       # lines, signature to closing brace
LARGE_FILE = 3000         # lines
PANIC = re.compile(r"\.unwrap\(\)|\.expect\(|\bpanic!\s*\(")
UNSAFE = re.compile(r"\bunsafe\s*(\{|fn\b|impl\b)")
# Direct file reads (HEALTH.md#direct-file-reads), matched by their last path
# segments: `std::fs::read(` and `fs::read(` both count, a `use`d bare `read(`
# does not. The count cannot see the thread, so it is watched, not enforced.
FILE_READ = re.compile(r"\b(?:fs\s*::\s*read(?:_to_string)?|File\s*::\s*open|image\s*::\s*open"
                       r"|ImageReader\s*::\s*open|Mmap\s*::\s*map)\s*\(")
# File lookups (HEALTH.md#file-lookups): each call that makes the system look
# at a path and that FILE_READ does not count. A method counts only with empty
# brackets, so `map.exists(key)` does not. A file type is already read.
FILE_LOOKUP = re.compile(r"(?<!file_type\(\))\.(?:is_file|is_dir|is_symlink|exists|try_exists|metadata|symlink_metadata|canonicalize"
                         r"|read_dir)\(\s*\)"
                         r"|\b(?:fs\s*::\s*(?:metadata|symlink_metadata|canonicalize|read_dir|exists|copy)"
                         r"|image\s*::\s*image_dimensions)\s*\(")
SERVER_CHECK = re.compile(r"\bservers\s*::\s*allow")
FN = re.compile(r"\bfn\s+([A-Za-z_]\w*)")
GENERATED = re.compile(r"^\s*//[!/]?\s*(?:@generated\b|Generated\b)", re.M)
TEST_FN = re.compile(r"#\[test\]")
TEST_ROOTS = ("src", "tests", "crates")   # where test functions are counted
GOALS = Path(__file__).resolve().parent.parent / "docs" / "architecture" / "health-goals.json"
# Top modules for file import and export: a panic here is a crash on a bad
# file. Matched by module, not by path, so the count follows the module into
# its crate (src/io/ moved to crates/ocs_io/src/io/).
FILE_LOAD = {"io"}
# Process-wide state (TARGET.md, step 3): a static item whose type can change
# after start, and each thread_local! block.
STATIC_ITEM = re.compile(r"^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?static[ \t]+(mut[ \t]+)?([A-Za-z_]\w*)[ \t]*:([^=;]*)", re.M)
MUTABLE_TYPE = re.compile(r"\b(?:Atomic\w+|Mutex|RwLock|OnceLock|OnceCell|Cell|RefCell|UnsafeCell|Condvar)\b")
THREAD_LOCAL = re.compile(r"\bthread_local!\s*[{(]")
# A match arm on a string (HEALTH.md#string-arms): a line of blanked code
# that starts with a string pattern, or `|` and one, before `=>`, `|` or
# `if`. Strings are `""` after blanking. Counted in the command dispatch
# (STRING_ARMS_IN), where each verb should move to a registration.
STRING_ARM = re.compile(r'^[ \t]*(?:\|[ \t]*)?""(?:[ \t]*\|[ \t]*"")*[ \t]*(?:=>|\||if\b)', re.M)
STRING_ARMS_IN = "src/app/commands/"

# Source measures: fast, per pull request, credited to the pull request.
SOURCE_MEASURES = [
    "upward_pairs", "upward_files", "mutual_pairs", "large_files", "long_functions",
    "message_variants", "panic_sites", "panic_sites_file_load", "unsafe_undocumented",
    "process_statics", "thread_local_blocks", "direct_file_reads", "file_lookups", "string_arms",
    "test_functions",
]
# Measures where a higher number is better; every other measure should fall.
UP_MEASURES = {"test_functions", "tests", "coverage_core", "coverage_all"}


# ---- Reading a checkout ------------------------------------------------------

def source_roots(root: Path):
    """The folders that hold the root package's code, relative to the
    checkout: src/ and each crate of TARGET.md (arch_check.CRATES) that
    exists under crates/. Code that moves into one of these crates is still
    measured; the other workspace crates are not."""
    roots = [Path("src")]
    for name, _, _ in arch_check.CRATES:
        if (root / "crates" / name / "src").is_dir():
            roots.append(Path("crates") / name / "src")
    return roots


def coverage_roots(root: Path):
    """source_roots plus the src/ of each other workspace crate under crates/
    (arch_check.OTHER_CRATES). Coverage reads all of them: a goal that leaves
    out the geometry kernels and the plugin API reads higher than the code
    is. The source measures keep source_roots, so their trends do not jump."""
    roots = source_roots(root)
    for name in sorted(arch_check.OTHER_CRATES):
        if (root / "crates" / name / "src").is_dir():
            roots.append(Path("crates") / name / "src")
    return roots


def production_files(root: Path, roots=None):
    """(path, top module, raw text, code) for each production .rs file in
    roots (source_roots by default); path is relative to the checkout. code
    has comments, strings and #[cfg(test)] blocks blanked, keeping lines."""
    out = []
    for base in source_roots(root) if roots is None else roots:
        out += [(base / rel, mod, raw, code) for rel, mod, raw, code in _production_files(root / base)]
    return out


def _production_files(src: Path):
    """production_files for one source folder; rel is relative to it."""
    files = sorted(p.relative_to(src) for p in src.rglob("*.rs"))
    raw, codes, test_files = {}, {}, set()
    for rel in files:
        raw[rel] = (src / rel).read_text(encoding="utf-8", errors="replace")
        code, external = arch_check.drop_test_blocks(arch_check.blank(raw[rel]))
        codes[rel] = code
        for name in external:
            test_files.update(arch_check.child_paths(rel, name))
    # Same rule as arch_check.measure (files below a test module are test
    # code), compared as strings: Path.parents is slow over a thousand files.
    prefixes = tuple((t.parent if t.name == "mod.rs" else t.with_suffix("")).as_posix() + "/" for t in test_files)
    out = []
    for rel in files:
        if arch_check.named_as_test(rel) or rel in test_files or (prefixes and rel.as_posix().startswith(prefixes)):
            continue
        out.append((rel, arch_check.top_module(rel), raw[rel], codes[rel]))
    return out


def line_of(code: str, pos: int) -> int:
    return code.count("\n", 0, pos) + 1


def functions(code: str):
    """(name, first line, line count) for each fn with a body."""
    return _functions(code)


@cached
def _functions(code: str):
    return tuple(_scan_functions(code))


def _scan_functions(code: str):
    for m in FN.finditer(code):
        j = m.end()
        depth = 0
        while j < len(code):
            c = code[j]
            if code.startswith("->", j):
                j += 2          # the arrow's `>` closes nothing
                continue
            if c in "(<[":
                depth += 1
            elif c in ")>]":
                depth -= 1
            elif depth <= 0 and c == ";":
                break           # a declaration without a body
            elif depth <= 0 and c == "{":
                body = arch_check.braced(code, j)
                start = line_of(code, m.start())
                yield m.group(1), start, code.count("\n", m.start(), j + len(body) + 2) + 1
                break
            j += 1


def generated(raw: str) -> bool:
    """A file whose opening comment says it is generated (`//! Generated ...`
    or the `@generated` marker), within its first five lines. Its size is a
    property of the generator, so the size measures skip it."""
    return bool(GENERATED.search("\n".join(raw.split("\n", 5)[:5])))


def unsafe_documented(raw_lines, line: int, block: bool) -> bool:
    """Whether the comments directly above an unsafe item (or its own line)
    say why it is sound: `SAFETY:` for a block (clippy's
    undocumented_unsafe_blocks), `SAFETY:` or a `# Safety` doc section for an
    unsafe fn or impl (clippy's missing_safety_doc). Attributes between the
    comment and the item are allowed."""
    if "SAFETY:" in raw_lines[line - 1]:
        return True
    pattern = r"SAFETY:" if block else r"SAFETY:|#\s*Safety"
    j = line - 2
    while j >= 0 and re.match(r"\s*(//|#\[|\*|/\*)", raw_lines[j]):
        if re.search(pattern, raw_lines[j]):
            return True
        j -= 1
    return False


def count_test_functions(root: Path):
    """{file: number of #[test] functions} over src/, tests/ and the workspace
    crates; comments and strings are ignored."""
    out = {}
    for top in TEST_ROOTS:
        base = root / top
        if not base.is_dir():
            continue
        for p in sorted(base.rglob("*.rs")):
            if "target" in p.relative_to(root).parts:
                continue
            n = len(TEST_FN.findall(arch_check.blank(p.read_text(encoding="utf-8", errors="replace"))))
            if n:
                out[p.relative_to(root).as_posix()] = n
    return out


MESSAGE_ENUM = re.compile(r"^pub enum Message\b[^{]*\{", re.M)


def message_variants(root: Path, files=None):
    """The top-level variants of the app's `pub enum Message`, looked for in
    every production file of source_roots, so the count follows the enum when
    it moves (src/app/mod.rs to crates/ocs_ui/src/ui/message.rs). None when
    no file, or more than one file, declares it: two such enums give no
    single count."""
    found = [code for _, _, _, code in (production_files(root) if files is None else files)
             if MESSAGE_ENUM.search(code)]
    if len(found) != 1:
        return None
    m = MESSAGE_ENUM.search(found[0])
    return len(re.findall(r"^    [A-Z][A-Za-z0-9]*\b", arch_check.braced(found[0], m.end() - 1), re.M))


def module_graph(root: Path, files=None):
    """All references between top-level modules in production code:
    {(src, dst): files}."""
    graph = defaultdict(set)
    for rel, mod, _, code in files if files is not None else production_files(root):
        if mod is None:
            continue
        for dst, _, _ in arch_check.references(code):
            if dst != mod and dst in arch_check.LAYERS:
                graph[(mod, dst)].add(rel.as_posix())
    return graph


@cached
def line_findings(code: str, raw: str):
    """One file's panic sites and undocumented unsafe, each as (line, text)."""
    raw_lines = raw.split("\n")
    panics, unsafe_undoc = [], []
    for m in PANIC.finditer(code):
        line = line_of(code, m.start())
        panics.append((line, raw_lines[line - 1].strip()[:160]))
    for m in UNSAFE.finditer(code):
        line = line_of(code, m.start())
        if not unsafe_documented(raw_lines, line, block=m.group(1) == "{"):
            unsafe_undoc.append((line, raw_lines[line - 1].strip()[:160]))
    return tuple(panics), tuple(unsafe_undoc)


@cached
def read_findings(code: str, raw: str):
    """One file's direct file reads (FILE_READ), each as (line, text)."""
    raw_lines = raw.split("\n")
    lines = (line_of(code, m.start()) for m in FILE_READ.finditer(code))
    return tuple((line, raw_lines[line - 1].strip()[:160]) for line in lines)


@cached
def lookup_findings(code: str, raw: str):
    """One file's file lookups (FILE_LOOKUP), each as (line, text). A function
    that calls the server check (SERVER_CHECK) is left out."""
    found = [line_of(code, m.start()) for m in FILE_LOOKUP.finditer(code)]
    if not found:
        return ()
    raw_lines, code_lines = raw.split("\n"), code.split("\n")
    checked = set()
    for _, start, n in functions(code):
        if SERVER_CHECK.search("\n".join(code_lines[start - 1:start - 1 + n])):
            checked.update(range(start, start + n))
    return tuple((line, raw_lines[line - 1].strip()[:160]) for line in found if line not in checked)


def group_end(code: str, start: int) -> int:
    """The index after the bracket that closes the one at code[start]
    (`{` or `(`), counting only that kind of bracket."""
    open_, close = code[start], "}" if code[start] == "{" else ")"
    depth, j = 1, start + 1
    while j < len(code) and depth:
        depth += (code[j] == open_) - (code[j] == close)
        j += 1
    return j


@cached
def arm_findings(code: str, raw: str):
    """One file's string match arms (STRING_ARM), each as (line, text)."""
    raw_lines = raw.split("\n")
    lines = (line_of(code, m.start()) for m in STRING_ARM.finditer(code))
    return tuple((line, raw_lines[line - 1].strip()[:160]) for line in lines)


@cached
def state_findings(code: str, raw: str):
    """One file's process-wide state: the mutable statics as (line, name,
    text) and the thread_local! blocks as (line, text). A static inside a
    thread_local! block belongs to the block and is not counted again."""
    raw_lines = raw.split("\n")
    blocks, spans = [], []
    for m in THREAD_LOCAL.finditer(code):
        line = line_of(code, m.start())
        blocks.append((line, raw_lines[line - 1].strip()[:160]))
        spans.append((m.end() - 1, group_end(code, m.end() - 1)))
    statics = []
    for m in STATIC_ITEM.finditer(code):
        if any(a <= m.start() < b for a, b in spans):
            continue
        if m.group(1) or MUTABLE_TYPE.search(m.group(3)):
            line = line_of(code, m.start())
            statics.append((line, m.group(2), raw_lines[line - 1].strip()[:160]))
    return tuple(statics), tuple(blocks)


def measure_source(root: Path):
    """The source measures, with the findings behind each."""
    edges, unlayered = arch_check.measure(root)
    prod = production_files(root)
    graph = module_graph(root, prod)
    mutual = sorted({tuple(sorted(p)) for p in graph if (p[1], p[0]) in graph})

    large, long_fns, panics, unsafe_undoc, skipped = {}, [], [], [], []
    statics, thread_locals, state = [], [], defaultdict(lambda: {"statics": 0, "thread_local_blocks": 0})
    reads, lookups = [], []
    arms = []
    for p in sorted(p for base in source_roots(root) for p in (root / base).rglob("*.rs")):
        text = p.read_text(encoding="utf-8", errors="replace")
        key = p.relative_to(root).as_posix()
        if generated(text):
            skipped.append(key)
            continue
        n = len(text.splitlines())
        if n > LARGE_FILE:
            large[key] = n
    file_load = []
    for rel, mod, raw, code in prod:
        key = rel.as_posix()
        if key not in skipped:
            for name, start, n in functions(code):
                if n > LONG_FUNCTION:
                    long_fns.append({"file": key, "line": start, "name": name, "lines": n})
        file_panics, file_unsafe = line_findings(code, raw)
        found = [{"file": key, "line": line, "text": text} for line, text in file_panics]
        panics += found
        if mod in FILE_LOAD:
            file_load += found
        unsafe_undoc += [{"file": key, "line": line, "text": text} for line, text in file_unsafe]
        reads += [{"file": key, "line": line, "text": text} for line, text in read_findings(code, raw)]
        lookups += [{"file": key, "line": line, "text": text} for line, text in lookup_findings(code, raw)]
        if key.startswith(STRING_ARMS_IN):
            arms += [{"file": key, "line": line, "text": text} for line, text in arm_findings(code, raw)]
        file_statics, file_blocks = state_findings(code, raw)
        owner = mod or key
        statics += [{"file": key, "line": line, "name": name, "text": text, "module": owner}
                    for line, name, text in file_statics]
        thread_locals += [{"file": key, "line": line, "text": text, "module": owner} for line, text in file_blocks]
        if file_statics or file_blocks:
            state[owner]["statics"] += len(file_statics)
            state[owner]["thread_local_blocks"] += len(file_blocks)

    test_fns = count_test_functions(root)
    values = {
        "upward_pairs": len(edges),
        "upward_files": sum(len(f) for f in edges.values()),
        "mutual_pairs": len(mutual),
        "large_files": len(large),
        "long_functions": len(long_fns),
        "message_variants": message_variants(root, prod),
        "panic_sites": len(panics),
        "panic_sites_file_load": len(file_load),
        "unsafe_undocumented": len(unsafe_undoc),
        "process_statics": len(statics),
        "thread_local_blocks": len(thread_locals),
        "direct_file_reads": len(reads),
        "file_lookups": len(lookups),
        "string_arms": len(arms),
        "test_functions": sum(test_fns.values()),
    }
    details = {
        "upward": {pair: dict(sorted(fs.items())) for pair, fs in sorted(edges.items())},
        "upward_items": upward_items(root, prod),
        "unlayered": unlayered,
        "generated_files": skipped,
        "mutual_pairs": [list(p) for p in mutual],
        "large_files": dict(sorted(large.items(), key=lambda kv: -kv[1])),
        "long_functions": sorted(long_fns, key=lambda f: -f["lines"]),
        "panic_sites": panics,
        "panic_sites_file_load": file_load,
        "unsafe_undocumented": unsafe_undoc,
        "process_statics": statics,
        "thread_local_blocks": thread_locals,
        # {top module: {"statics": n, "thread_local_blocks": n}}, most first.
        "process_state": dict(sorted(state.items(), key=lambda kv: (-sum(kv[1].values()), kv[0]))),
        "direct_file_reads": reads,
        "file_lookups": lookups,
        "string_arms": arms,
        "test_functions": test_fns,
    }
    return values, details


def item_paths(rest: str, depth=0):
    """Every path named after a module reference: `::overlay::X` gives
    ["overlay::X"]; `::{A, b::C}` gives ["A", "b::C"]; a bare module or
    `self` gives [""]."""
    rest = rest.lstrip()
    if not rest.startswith("::") or depth > 6:
        return [""]
    rest = rest[2:].lstrip()
    if rest.startswith("{"):
        out = []
        for part in arch_check.split_top(arch_check.braced(rest, 0)):
            m = re.match(r"([A-Za-z_]\w*)(.*)", part, re.S)
            if m and m.group(1) != "self":
                out += [m.group(1) + ("::" + p if p else "") for p in item_paths(m.group(2), depth + 1)]
            elif m:
                out.append("")
        return out or [""]
    m = re.match(r"[A-Za-z_]\w*", rest)
    if not m:
        return [""]
    return [m.group(0) + ("::" + p if p else "") for p in item_paths(rest[m.end():], depth + 1)]


def references_with_paths(code: str):
    """arch_check.references plus the full item paths of each reference."""
    return _references_with_paths(code)


@cached
def _references_with_paths(code: str):
    return tuple(_scan_references_with_paths(code))


def _scan_references_with_paths(code: str):
    for m in arch_check.REF.finditer(code):
        tail = code[m.end():m.end() + 2000]
        yield m.group(1), arch_check.first_items(tail), item_paths(tail), line_of(code, m.start())
    for m in arch_check.USE_GROUP.finditer(code):
        line = line_of(code, m.start())
        for part in arch_check.split_top(arch_check.braced(code, m.end() - 1)):
            head = re.match(r"([a-z_][a-z0-9_]*)\b(.*)", part, re.S)
            if head:
                yield head.group(1), arch_check.first_items(head.group(2)), item_paths(head.group(2)), line


def upward_items(root: Path, files=None):
    """For each upward pair: {file: [first items named]}; the input for the
    'pick up a cleanup' list (a pair used by one file for one item is a small
    move)."""
    out = defaultdict(dict)
    for rel, mod, _, code in files if files is not None else production_files(root):
        if mod is None:
            continue
        for dst, items, paths, line in references_with_paths(code):
            if dst == mod or not arch_check.upward(mod, dst) or arch_check.allowed(mod, dst, items):
                continue
            entry = out[f"{mod} -> {dst}"].setdefault(rel.as_posix(), {"line": line, "items": []})
            entry["line"] = min(entry["line"], line)
            for i in paths:
                i = i or "(module)"
                # `Type::method` and `Enum::Variant` name the item `Type`.
                parts = i.split("::")
                cut = next((k + 1 for k, seg in enumerate(parts) if seg[:1].isupper() or seg.isupper()), len(parts))
                i = "::".join(parts[:cut])
                if i not in entry["items"]:
                    entry["items"].append(i)
    return {k: dict(sorted(v.items())) for k, v in sorted(out.items())}


# ---- Cargo measures ------------------------------------------------------------

def run(cmd, cwd, **kw):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, **kw)


def parse_clippy(lines):
    """Clippy and compiler warnings from `--message-format=json` output,
    deduplicated (a file built for several targets reports twice)."""
    seen, clippy, rustc = set(), [], []
    for line in lines:
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        if msg.get("reason") != "compiler-message":
            continue
        m = msg["message"]
        if m.get("level") != "warning" or not m.get("spans"):
            continue
        span = next((s for s in m["spans"] if s.get("is_primary")), m["spans"][0])
        code = (m.get("code") or {}).get("code") or ""
        fixable = any(s.get("suggestion_applicability") == "MachineApplicable"
                      for c in [m] + m.get("children", []) for s in c.get("spans", []))
        key = (span["file_name"], span["line_start"], code, m["message"])
        if key in seen:
            continue
        seen.add(key)
        item = {"file": span["file_name"], "line": span["line_start"], "code": code,
                "message": m["message"], "fixable": fixable}
        (clippy if code.startswith("clippy::") else rustc).append(item)
    return clippy, rustc


def measure_cargo(root: Path, coverage: bool):
    values, details = {}, {}
    out = run(["cargo", "clippy", "--workspace", "--all-targets", "--locked", "--message-format=json"], root)
    clippy, rustc = parse_clippy(out.stdout.splitlines())
    values["clippy_warnings"], values["compiler_warnings"] = len(clippy), len(rustc)
    details["clippy_by_lint"] = Counter(w["code"] for w in clippy).most_common()
    details["clippy_fixable_by_lint"] = Counter(w["code"] for w in clippy if w["fixable"]).most_common()
    details["clippy_fixable"] = sum(w["fixable"] for w in clippy)

    fmt = run(["cargo", "fmt", "--all", "--", "--check", "-l"], root)
    files = sorted({l.strip() for l in fmt.stdout.splitlines() if l.strip().endswith(".rs")})
    values["rustfmt_files"] = len(files)
    details["rustfmt_files"] = [os.path.relpath(f, root) if os.path.isabs(f) else f for f in files]

    tests = run(["cargo", "test", "--workspace", "--locked", "--", "--list", "--format", "terse"], root)
    values["tests"] = sum(1 for l in tests.stdout.splitlines() if l.endswith(": test"))

    meta = run(["cargo", "metadata", "--format-version", "1", "--locked"], root)
    if meta.returncode == 0:
        m = json.loads(meta.stdout)
        members = set(m["workspace_members"])
        direct = {d["name"] for p in m["packages"] if p["id"] in members for d in p["dependencies"]}
        local = {p["name"] for p in m["packages"] if p["id"] in members}
        values["dependencies_direct"] = len(direct - local)
        values["dependencies_total"] = len(m["packages"]) - len(members)

    audit = run(["cargo", "audit", "--json"], root)
    try:
        a = json.loads(audit.stdout)
        values["advisories"] = a["vulnerabilities"]["count"] + sum(len(v) for v in a.get("warnings", {}).values())
        details["advisories"] = [v["advisory"]["id"] for v in a["vulnerabilities"]["list"]]
    except (ValueError, KeyError):
        details["advisories_error"] = "cargo-audit not available"

    if coverage:
        with tempfile.TemporaryDirectory() as tmp:
            lcov = Path(tmp) / "coverage.lcov"
            # --ignore-run-fail: one failing (or flaky) test must not cost the
            # whole week's measurement.
            cov = run(["cargo", "llvm-cov", "--workspace", "--locked", "--ignore-run-fail",
                       "--lcov", "--output-path", str(lcov)], root)
            if lcov.exists():
                v, d = coverage_from_lcov(root, lcov.read_text(), coverage_config())
                values.update(v)
                details.update(d)
            else:
                details["coverage_error"] = (cov.stderr.strip()[-300:] or "cargo-llvm-cov not available")
        details["churn_28d"] = churn(root)
    return values, details


def coverage_config():
    """Scope of the coverage goal from health-goals.json: layers and
    excluded path prefixes."""
    try:
        cfg = json.loads(GOALS.read_text()).get("coverage", {})
    except (OSError, ValueError):
        cfg = {}
    return {"layers": set(cfg.get("layers", [0, 1, 2, 3, 4])),
            "exclude": [e["path"] for e in cfg.get("exclude", [])]}


def excluded(key: str, patterns) -> bool:
    """An exclusion is a folder (ends with "/") or one exact file, so a new
    file with a similar name is never excluded by accident."""
    return any(key.startswith(p) if p.endswith("/") else key == p for p in patterns)


def parse_lcov(text: str):
    """{source path: {line: hit count}} from lcov DA records."""
    cov, cur = {}, None
    for line in text.splitlines():
        if line.startswith("SF:"):
            cur = cov.setdefault(line[3:].strip(), {})
        elif line.startswith("DA:") and cur is not None:
            n, c = line[3:].split(",")[:2]
            cur[int(n)] = max(cur.get(int(n), 0), int(c))
        elif line == "end_of_record":
            cur = None
    return cov


def coverage_layer(rel: Path, mod):
    """The layer a production file counts towards in the coverage figure. A
    file of a planned crate (arch_check.CRATES) takes the layer of its module
    when the crate lists that module, and the crate's layer otherwise: a crate
    such as ocs_session has modules no src/ module was ever called, and a
    name it shares with a module of another crate (ocs_session's `display`)
    must not borrow that crate's layer. A file of another workspace crate
    (arch_check.OTHER_CRATES) takes that crate's layer."""
    if rel.parts[:1] == ("crates",) and len(rel.parts) > 1:
        for name, layer, mods in arch_check.CRATES:
            if name == rel.parts[1]:
                return arch_check.LAYERS.get(mod, layer) if mod in mods else layer
        return arch_check.OTHER_CRATES.get(rel.parts[1])
    return arch_check.LAYERS.get(mod) if mod else None


def coverage_from_lcov(root: Path, text: str, cfg):
    """Line coverage of production code: test files, lines inside inline
    test modules, generated files and excluded paths are left out. Returns
    the core-layer and whole-crate percentages, one percentage per core
    layer, and per-file counts for the core layers."""
    cov = {}
    for path, lines in parse_lcov(text).items():
        p = Path(path)
        try:
            rel = (p if p.is_absolute() else root / p).resolve().relative_to(root.resolve())
        except ValueError:
            continue                      # outside the checkout
        cov[rel] = lines
    files, all_lines, all_hit = {}, 0, 0
    for rel, mod, raw, code in production_files(root, coverage_roots(root)):
        if rel not in cov or generated(raw):
            continue
        kept = code.split("\n")
        test_lines = {i + 1 for i, (a, b) in enumerate(zip(arch_check.blank(raw).split("\n"), kept)) if a != b}
        da = {n: c for n, c in cov[rel].items() if n not in test_lines}
        n, hit = len(da), sum(1 for c in da.values() if c)
        all_lines, all_hit = all_lines + n, all_hit + hit
        key = rel.as_posix()
        layer = coverage_layer(rel, mod)
        if layer in cfg["layers"] and not excluded(key, cfg["exclude"]) and n:
            files[key] = {"layer": layer, "lines": n, "covered": hit,
                          "uncovered_lines": sorted(k for k, c in da.items() if not c)}

    def pct(hit, n):
        return round(100.0 * hit / n, 1) if n else None

    core_n = sum(f["lines"] for f in files.values())
    core_hit = sum(f["covered"] for f in files.values())
    values = {"coverage_core": pct(core_hit, core_n), "coverage_all": pct(all_hit, all_lines)}
    for layer in sorted(cfg["layers"]):
        fs = [f for f in files.values() if f["layer"] == layer]
        values[f"coverage_layer_{layer}"] = pct(sum(f["covered"] for f in fs), sum(f["lines"] for f in fs))
    details = {"coverage_files": dict(sorted(files.items())),
               "untested_files": sorted(k for k, f in files.items() if not f["covered"])}
    return values, details


def since(root: Path, days: int):
    """The time `days` days before HEAD's commit, for `git log --since`, or
    None when the checkout has no commit."""
    # The commit time in seconds: `%cI` gives `Z` for a UTC commit (the
    # release bot's), which `fromisoformat` rejects before Python 3.11.
    head = run(["git", "log", "-1", "--format=%ct", "HEAD"], root).stdout.strip()
    if not head:
        return None
    from datetime import datetime, timedelta, timezone
    return (datetime.fromtimestamp(int(head), timezone.utc) - timedelta(days=days)).isoformat()


def churn(root: Path, days: int = 28):
    """{source file (coverage_roots): landings on main's first-parent line}
    in the `days` days before HEAD's commit date (a merged pull request counts
    once). It weights the coverage files, so it reads the same roots."""
    since_time = since(root, days)
    if since_time is None:
        return {}
    log = run(["git", "log", "--first-parent", "--diff-merges=first-parent", "--no-renames", f"--since={since_time}",
               "--numstat", "--format=@%H", "HEAD", "--", *(b.as_posix() for b in coverage_roots(root))], root).stdout
    out = Counter()
    for line in log.splitlines():
        parts = line.split("\t")
        if len(parts) == 3 and parts[2].endswith(".rs"):
            out[parts[2]] += 1
    return dict(out)


# A hunk header of `git log -U0`: `@@ -old,count +new,count @@`. A count of 0
# means the lines were added (or removed) after the line named.
HUNK = re.compile(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def hunk_touches(hunk, first, last):
    """Whether a hunk changes a line in first..last (its new side's numbers)
    or removes a line between two of them."""
    _, _, new, count = hunk
    return new <= last and new + count - 1 >= first if count else first <= new < last


def line_before(line, hunks, last):
    """Where a line of a landing's version of a file was before the landing,
    from the landing's hunks in file order. A line the landing changed goes
    to the first (last=False) or the last (last=True) line the hunk replaced;
    when the hunk only added lines, the result is past the range (a range
    whose last line comes before its first did not exist yet)."""
    shift = 0
    for old, old_count, new, count in hunks:
        if count and new <= line <= new + count - 1:
            if old_count:
                return old + old_count - 1 if last else old
            return old if last else old + 1
        if (new + count - 1 if count else new) >= line:
            break
        shift += old_count - count
    return line + shift


def function_landings(root: Path, long_fns, days: int = 28):
    """{(file, line): landings} for each long function (measure_source's
    details, read as HEAD has the files): the landings on main's
    first-parent line in the `days` days before HEAD's commit that changed a
    line inside it. Its lines are followed back from HEAD one landing at a
    time, as `git blame -L` does, so a rename of the function is followed and
    no old version of a file is read; a rename of the file is not. It counts
    once per landing; a change inside a nested function counts for the outer
    one too."""
    files = sorted({f["file"] for f in long_fns})
    since_time = since(root, days) if files else None
    if since_time is None:
        return {}
    # Fixed prefixes and unquoted paths, whatever the user's git config says.
    log = run(["git", "-c", "core.quotePath=false", "log", "--first-parent", "--diff-merges=first-parent",
               "--no-renames", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "-U0",
               f"--since={since_time}", "--format=@%H", "HEAD", "--", *files], root).stdout
    # [{file: [(old, old count, new, new count)]}], newest landing first.
    landings, path = [], None
    for line in log.splitlines():
        if line.startswith("@") and not line.startswith("@@"):
            landings.append(defaultdict(list))
        elif line.startswith("+++ "):
            path = line[6:] if line.startswith("+++ b/") else None
        elif (m := HUNK.match(line)) and landings and path:
            landings[-1][path].append(tuple(int(m.group(i)) if m.group(i) else 1 for i in range(1, 5)))
    ranges = defaultdict(dict)       # {file: {(file, line): [first, last]}}, as each landing left the file
    for f in long_fns:
        ranges[f["file"]][(f["file"], f["line"])] = [f["line"], f["line"] + f["lines"] - 1]
    out = {key: 0 for r in ranges.values() for key in r}
    for landing in landings:
        for path, hunks in landing.items():
            tracked = ranges.get(path, {})
            for key, (first, last) in list(tracked.items()):
                if any(hunk_touches(h, first, last) for h in hunks):
                    out[key] += 1
                first, last = line_before(first, hunks, False), line_before(last, hunks, True)
                if last < first:
                    del tracked[key]          # the function came in with this landing
                else:
                    tracked[key] = [first, last]
    return out


def measure(root: Path, cargo=False, coverage=False, crates=False, landings=False):
    """crates adds what blocks each planned crate (arch_check.readiness), and
    landings adds to each long function how often it changed in the last 28
    days (function_landings), for the wiki page; pull requests do not need
    them."""
    values, details = measure_source(root)
    if crates:
        details["crate_readiness"] = arch_check.readiness(root)
    if landings:
        found = function_landings(root, details["long_functions"])
        for f in details["long_functions"]:
            f["landings_28d"] = found.get((f["file"], f["line"]))
    if cargo:
        v, d = measure_cargo(root, coverage)
        values.update(v)
        details.update(d)
    commit = run(["git", "rev-parse", "HEAD"], root).stdout.strip() or None
    return {"commit": commit, "values": values, "details": details}


# ---- Comparing two checkouts -----------------------------------------------------

LABELS = {
    "upward_pairs": "upward module pairs", "upward_files": "upward dependencies (files)",
    "mutual_pairs": "modules that use each other", "large_files": "files over 3,000 lines",
    "long_functions": "functions over 150 lines", "message_variants": "top-level Message variants",
    "panic_sites": "unwrap/expect/panic! in production code",
    "panic_sites_file_load": "unwrap/expect/panic! in file import and export (io module)",
    "unsafe_undocumented": "unsafe without a SAFETY comment",
    "process_statics": "process-wide mutable statics", "thread_local_blocks": "thread_local! blocks",
    "direct_file_reads": "direct file reads (fs::read, File::open, ...)",
    "file_lookups": "file lookups with no server check (is_file, exists, ...)",
    "string_arms": "string match arms in src/app/commands",
    "test_functions": "test functions (#[test])",
}


def new_lines(base, head, key=lambda x: (x["file"], x["text"])):
    """Findings in head whose (file, text) occurs more often than in base:
    robust to lines moving."""
    left = Counter(key(x) for x in base)
    out = []
    for x in head:
        k = key(x)
        if left[k]:
            left[k] -= 1
        else:
            out.append(x)
    return out


def grown_long_functions(base, head):
    """Functions over the limit in base and in head that are longer in head:
    (head's entry, lines in base). Matched by file and name, in line order;
    a name that is long a different number of times on the two sides is
    left out, because its pairs are not certain."""
    sides = defaultdict(lambda: ([], []))
    for side, fns in ((0, base), (1, head)):
        for f in fns:
            sides[(f["file"], f["name"])][side].append(f)
    out = []
    for b, h in sides.values():
        if len(b) == len(h):
            out += [(y, x["lines"]) for x, y in zip(sorted(b, key=lambda f: f["line"]), sorted(h, key=lambda f: f["line"]))
                    if y["lines"] > x["lines"]]
    return sorted(out, key=lambda t: (t[1] - t[0]["lines"], t[0]["file"], t[0]["line"]))


def compare(base, head):
    """What changed: measure deltas plus the findings behind the worse ones."""
    deltas = {k: (base["values"][k], head["values"][k]) for k in SOURCE_MEASURES
              if None not in (base["values"][k], head["values"][k]) and base["values"][k] != head["values"][k]}
    bd, hd = base["details"], head["details"]
    added = {
        "upward": sorted((p, f, l) for p, fs in hd["upward"].items() for f, l in fs.items()
                         if f not in bd["upward"].get(p, {})),
        "panic_sites": new_lines(bd["panic_sites"], hd["panic_sites"]),
        "unsafe_undocumented": new_lines(bd["unsafe_undocumented"], hd["unsafe_undocumented"]),
        "process_statics": new_lines(bd["process_statics"], hd["process_statics"], key=lambda x: (x["file"], x["name"])),
        "thread_local_blocks": new_lines(bd["thread_local_blocks"], hd["thread_local_blocks"]),
        "direct_file_reads": new_lines(bd["direct_file_reads"], hd["direct_file_reads"]),
        "file_lookups": new_lines(bd["file_lookups"], hd["file_lookups"]),
        "string_arms": new_lines(bd["string_arms"], hd["string_arms"]),
        # Only functions that crossed the limit: one that was already long and
        # grew is the existing debt, not this change's.
        "long_functions": new_lines(bd["long_functions"], hd["long_functions"],
                                    key=lambda f: (f["file"], f["name"])),
        "large_files": [f for f in hd["large_files"] if f not in bd["large_files"]],
        "mutual_pairs": [p for p in hd["mutual_pairs"] if p not in bd["mutual_pairs"]],
    }
    added["grown_long_functions"] = grown_long_functions(bd["long_functions"], hd["long_functions"])
    bt, ht = bd.get("test_functions", {}), hd.get("test_functions", {})
    added["fewer_tests"] = sorted((f, bt[f], ht.get(f, 0)) for f in bt if ht.get(f, 0) < bt[f])
    removed_upward = sorted((p, f) for p, fs in bd["upward"].items() for f in fs if f not in hd["upward"].get(p, {}))
    return deltas, added, removed_upward


def better(k, a, b):
    return b > a if k in UP_MEASURES else b < a


def edited_files(base_root: Path, head_root: Path):
    """Source files (source_roots) that differ between the two checkouts
    (added or changed)."""
    out = []
    for p in sorted(p for base in source_roots(head_root) for p in (head_root / base).rglob("*.rs")):
        rel = p.relative_to(head_root)
        other = base_root / rel
        if not other.exists() or other.read_bytes() != p.read_bytes():
            out.append(rel.as_posix())
    return out


def diff(base_dir: str, markdown: bool, untested_file=None) -> int:
    base, head = measure(Path(base_dir)), measure(Path.cwd())
    untested = []
    if untested_file:
        try:
            listed = set(json.loads(Path(untested_file).read_text()))
        except (OSError, ValueError):
            listed = set()
        untested = [f for f in edited_files(Path(base_dir), Path.cwd()) if f in listed]
    deltas, added, removed_upward = compare(base, head)
    good = [(k, a, b) for k, (a, b) in deltas.items() if better(k, a, b)]
    bad = [(k, a, b) for k, (a, b) in deltas.items() if not better(k, a, b)]
    if markdown:
        print("### Code health\n")
        if not deltas:
            print("No change to the source measures.\n")
        if good:
            print("**Thank you: this pull request improves**\n")
            for k, a, b in good:
                print(f"- {LABELS[k]}: {a:,} → {b:,}")
            print()
        if bad:
            print("**Made worse** (each is listed below with where it is)\n")
            for k, a, b in bad:
                print(f"- {LABELS[k]}: {a:,} → {b:,}")
            print()
        sections = [
            ("Upward dependencies removed", [f"`{f}` ({p})" for p, f in removed_upward]),
            ("New upward dependencies", [f"`{f}:{l}` ({p})" for p, f, l in added["upward"]]),
            ("New unwrap/expect/panic!", [f"`{x['file']}:{x['line']}`" for x in added["panic_sites"]]),
            ("New unsafe without a SAFETY comment", [f"`{x['file']}:{x['line']}`" for x in added["unsafe_undocumented"]]),
            ("New process-wide mutable statics", [f"`{x['file']}:{x['line']}` `{x['name']}`" for x in added["process_statics"]]),
            ("New thread_local! blocks", [f"`{x['file']}:{x['line']}`" for x in added["thread_local_blocks"]]),
            ("New direct file reads", [f"`{x['file']}:{x['line']}`" for x in added["direct_file_reads"]]),
            ("New file lookups with no server check", [f"`{x['file']}:{x['line']}`" for x in added["file_lookups"]]),
            ("New string match arms in src/app/commands", [f"`{x['file']}:{x['line']}`" for x in added["string_arms"]]),
            ("Functions now over 150 lines", [f"`{x['file']}:{x['line']}` `{x['name']}` ({x['lines']} lines)" for x in added["long_functions"]]),
            ("Files now over 3,000 lines", [f"`{f}` ({head['details']['large_files'][f]:,} lines)" for f in added["large_files"]]),
            ("Modules that now use each other", [f"`{a}` and `{b}`" for a, b in added["mutual_pairs"]]),
            ("Files with fewer test functions", [f"`{f}`: {a} → {b}" for f, a, b in added["fewer_tests"]]
             if deltas.get("test_functions", (0, 0))[1] < deltas.get("test_functions", (0, 0))[0] else []),
        ]
        for title, items in sections:
            if items:
                print(f"<details><summary>{title} ({len(items)})</summary>\n")
                for i in items:
                    print(f"- {i}")
                print("\n</details>\n")
        grown = added["grown_long_functions"]
        if grown:
            # Neutral, not under "Made worse": the function was long before
            # this change. The line shows where long functions keep growing.
            print(f"<details><summary>Long functions that grew ({len(grown)}), "
                  "not counted against this pull request</summary>\n")
            for x, before in grown:
                print(f"- grows `{x['name']}` (`{x['file']}:{x['line']}`) by {x['lines'] - before:,} "
                      f"line{'s' if x['lines'] - before != 1 else ''}, to {x['lines']:,}")
            print("\nNew behaviour in a function of its own, called from here, keeps them from growing.\n\n</details>\n")
        if untested:
            print("**No tests yet** in these files you edited, as of the last release. A test here counts "
                  "toward the coverage goal on the Code Health wiki page:\n")
            for f in untested:
                print(f"- `{f}`")
            print()
        print("This report never blocks merging. Goals and reasons: "
              "`docs/architecture/health-goals.json`; how to read it: `docs/architecture/HEALTH.md`.")
    else:
        for k, (a, b) in deltas.items():
            print(f"  {'better' if better(k, a, b) else 'worse ':6s} {LABELS[k]:45s} {a:>6} -> {b}")
        if os.environ.get("GITHUB_ACTIONS") == "true":
            notes = ([(f, l, "Upward dependency", f"{p}; see docs/architecture/RULES.md") for p, f, l in added["upward"]]
                     + [(x["file"], x["line"], "New panic site", "unwrap/expect/panic! in production code; prefer returning an error")
                        for x in added["panic_sites"]]
                     + [(x["file"], x["line"], "Undocumented unsafe", "add a // SAFETY: comment explaining why this is sound")
                        for x in added["unsafe_undocumented"]]
                     + [(x["file"], x["line"], "Direct file read",
                         "on the UI thread this stops the window and a panic closes the app; "
                         "read user files on a worker (background_task)")
                        for x in added["direct_file_reads"]]
                     + [(x["file"], x["line"], "File lookup with no server check",
                         "when the path comes from a drawing or another file, call servers::allowed first: "
                         "a lookup on a server sends the user's sign-in to it")
                        for x in added["file_lookups"]]
                     + [(x["file"], x["line"], "Long function", f"{x['name']} is {x['lines']} lines (guide: {LONG_FUNCTION})")
                        for x in added["long_functions"]])
            for f, l, title, msg in notes:
                print(f"::warning file={f},line={l},title={title}::{msg}")
    return 0


def lint(clippy_json: str, fmt_list: str, changed: str, markdown: bool, check: bool = False) -> int:
    touched = {l.strip() for l in Path(changed).read_text().splitlines() if l.strip()}
    clippy, rustc = parse_clippy(Path(clippy_json).read_text().splitlines())
    mine = [w for w in clippy + rustc if w["file"] in touched]
    fmt = sorted({l.strip() for l in Path(fmt_list).read_text().splitlines() if l.strip()})
    fmt_mine = [f for f in fmt if any(f.endswith("/" + t) or f == t for t in touched)]
    if markdown:
        print("### Warnings in the files this pull request touches\n")
        if not mine and not fmt_mine:
            print("None. Thank you for leaving these files clean.\n")
        if mine:
            fix = sum(w["fixable"] for w in mine)
            print(f"{len(mine)} warning(s) in {len({w['file'] for w in mine})} file(s); {fix} can be fixed "
                  f"automatically with `cargo clippy --fix`. Fixing a few while you are in the file helps.\n")
            print("| Lint | Count |\n| --- | ---: |")
            for code, n in Counter(w["code"] or "rustc" for w in mine).most_common():
                print(f"| `{code}` | {n} |")
            print()
        if fmt_mine:
            print(f"rustfmt would change {len(fmt_mine)} touched file(s): run `cargo fmt` on them.\n")
    else:
        for w in mine:
            print(f"  {w['file']}:{w['line']} {w['code'] or 'rustc'} {w['message']}")
        if check:
            for f in fmt_mine:
                print(f"  rustfmt: {f}")
    if check and (mine or fmt_mine):
        if markdown:
            for w in mine:
                print(f"  {w['file']}:{w['line']} {w['code'] or 'rustc'} {w['message']}", file=sys.stderr)
            for f in fmt_mine:
                print(f"  rustfmt: {f}", file=sys.stderr)
        return 1
    return 0


# ---- Credits -----------------------------------------------------------------

def pr_author(number: int):
    """The pull request author's login from the GitHub API, when the `gh`
    tool and a token are available (as in CI); otherwise None."""
    repo = os.environ.get("GITHUB_REPOSITORY")
    if not repo or not os.environ.get("GH_TOKEN"):
        return None
    try:
        r = run(["gh", "api", f"repos/{repo}/pulls/{number}", "--jq", ".user.login"], ".", timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return r.stdout.strip() or None if r.returncode == 0 else None


MERGE_SUBJECT = re.compile(r"^Merge (?:pull request #(\d+)\b|#(\d+)\b|branch '?pr-?(\d+)\b)", re.I)


def merged_pr_number(subject: str):
    """The pull request a merge commit merges, from GitHub's merge subjects
    ("Merge pull request #12 from ...", "Merge #12: ...", "Merge branch
    'pr12'"). Any other number in a subject may be an issue, so it is not
    taken."""
    m = MERGE_SUBJECT.search(subject)
    return int(next(g for g in m.groups() if g)) if m else None


def pr_for_commit(sha: str):
    """The merged pull request a direct commit (for example a squash merge)
    came from, from the GitHub API when the `gh` tool and a token are
    available (as in CI); otherwise None, and the commit is listed as a
    direct commit."""
    repo = os.environ.get("GITHUB_REPOSITORY")
    if not repo or not os.environ.get("GH_TOKEN"):
        return None
    try:
        r = run(["gh", "api", f"repos/{repo}/commits/{sha}/pulls",
                 "--jq", "[.[] | select(.merged_at != null) | .number][0] // empty"], ".", timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return int(r.stdout.strip()) if r.returncode == 0 and r.stdout.strip().isdigit() else None


def commit_author(sha: str):
    """The GitHub login of a commit's author, under the same conditions as
    pr_author. Works for direct commits, and in a fork, where the pull
    request numbers of the parent repository do not exist."""
    repo = os.environ.get("GITHUB_REPOSITORY")
    if not repo or not os.environ.get("GH_TOKEN"):
        return None
    try:
        r = run(["gh", "api", f"repos/{repo}/commits/{sha}", "--jq", ".author.login // empty"], ".", timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return r.stdout.strip() or None if r.returncode == 0 else None


def credits(rev_from: str, rev_to: str, repo: Path):
    """Per first-parent commit in FROM..TO, the source measures it improved."""
    revs = run(["git", "rev-list", "--first-parent", "--reverse", f"{rev_from}..{rev_to}"], repo).stdout.split()
    out, prev = [], None
    with tempfile.TemporaryDirectory() as tmp:
        def at(rev):
            dest = Path(tmp) / rev
            dest.mkdir()
            present = set(run(["git", "ls-tree", "--name-only", rev], repo).stdout.split())
            paths = [t for t in TEST_ROOTS if t in present]
            archive = subprocess.run(["git", "-C", str(repo), "archive", "--format=tar", rev, *paths],
                                     check=True, capture_output=True).stdout
            with tarfile.open(fileobj=io.BytesIO(archive)) as t:
                t.extractall(dest, filter="data")
            try:
                return measure_source(dest)[0]
            finally:
                shutil.rmtree(dest)       # hundreds of trees would fill the disk
        prev = at(run(["git", "rev-parse", rev_from], repo).stdout.strip())
        for rev in revs:
            touched = run(["git", "diff", "--name-only", f"{rev}^1", rev, "--", *TEST_ROOTS], repo).stdout.split()
            if not touched:
                continue
            cur = at(rev)
            improved = {k: [prev[k], cur[k]] for k in SOURCE_MEASURES
                        if prev[k] is not None and cur[k] is not None and prev[k] != cur[k]
                        and better(k, prev[k], cur[k])}
            if improved:
                subj = run(["git", "log", "-1", "--format=%s%x00%an", rev], repo).stdout.strip().split("\0")
                # A merge's own author is whoever merged; the pull request's
                # author is on its second parent.
                pr_side = run(["git", "log", "-1", "--format=%an%x00%H", f"{rev}^2"], repo)
                authored = rev
                merge = pr_side.returncode == 0 and bool(pr_side.stdout.strip())
                if merge:
                    subj[1], authored = pr_side.stdout.strip().split("\0")
                number = merged_pr_number(subj[0]) if merge else pr_for_commit(rev)
                login = re.search(r"^Merge pull request #\d+ from ([A-Za-z0-9-]+)/", subj[0]) if merge else None
                login = (login.group(1) if login else None) or commit_author(authored) \
                    or (pr_author(number) if number else None)
                out.append({"commit": rev, "subject": subj[0], "pr": number,
                            "login": login, "author": subj[1], "improved": improved})
            prev = cur
    return out


# ---- Command line --------------------------------------------------------------

def main(argv) -> int:
    flags, args, options, i = set(), [], {}, 0
    while i < len(argv):
        a = argv[i]
        if a in ("--out", "--repo", "--untested") and i + 1 < len(argv):
            options[a] = argv[i + 1]
            i += 2
            continue
        (flags.add if a.startswith("--") else args.append)(a)
        i += 1
    if args[:1] == ["measure"]:
        out_file = options.get("--out")
        data = measure(Path.cwd(), cargo="--cargo" in flags, coverage="--coverage" in flags, crates=True,
                       landings=True)
        text = json.dumps(data, indent=1) + "\n"
        if out_file:
            Path(out_file).write_text(text)
        else:
            sys.stdout.write(text)
        return 0
    if args[:1] == ["diff"] and len(args) == 2:
        return diff(args[1], "--markdown" in flags, options.get("--untested"))
    if args[:1] == ["lint"] and len(args) == 4:
        return lint(args[1], args[2], args[3], "--markdown" in flags, "--check" in flags)
    if args[:1] == ["credits"] and len(args) == 3:
        repo = Path(options.get("--repo", "."))
        json.dump(credits(args[1], args[2], repo), sys.stdout, indent=1)
        print()
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
