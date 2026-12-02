#!/usr/bin/env python3
"""Stamp SHA-256 CSP hashes for Trunk's generated inline scripts in app/index.html.

Run directly on a built HTML file:
    python3 scripts/stamp-web-csp.py dist/app/index.html

The web app shell (web-app.html) ships with a strict <meta http-equiv="Content-Security-Policy">
whose script-src omits 'unsafe-inline'. Trunk injects an inline <script type="module">
bootstrapper (and, in debug/serve mode, an autoreload inline script) when bundling.
This helper computes the exact CSP3 SHA-256 hash of every executable inline <script>
element, stamps them into script-src, and fails if any external remote <script src=...>
reference is present.
"""

import base64
import hashlib
from html import unescape
from html.parser import HTMLParser
from pathlib import Path
import re
import sys

NON_EXECUTABLE_SCRIPT_TYPES = frozenset({
    "application/ld+json",
    "application/json",
    "text/plain",
    "text/template",
    "text/html",
})

EXTERNAL_SRC_RE = re.compile(r"^(?:https?:)?//", re.IGNORECASE)
META_TAG_RE = re.compile(r"<meta\b[^>]*>", re.IGNORECASE | re.DOTALL)
HTTP_EQUIV_CSP_RE = re.compile(
    r'\bhttp-equiv\s*=\s*(?:"Content-Security-Policy"|\'Content-Security-Policy\'|Content-Security-Policy\b)',
    re.IGNORECASE,
)
CONTENT_ATTR_RE = re.compile(
    r'(\bcontent\s*=\s*)(["\'])(.*?)\2',
    re.IGNORECASE | re.DOTALL,
)


class _ScriptInspector(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=False)
        self.inline_scripts = []
        self.external_scripts = []
        self._in_script = False
        self._capture_inline = False
        self._buf = []

    def handle_starttag(self, tag, attrs):
        if tag.lower() != "script":
            return
        attr_map = {k.lower(): (v or "") for k, v in attrs}
        src = attr_map.get("src", "").strip()
        script_type = attr_map.get("type", "").strip().lower().split(";", 1)[0].strip()
        self._in_script = True
        self._buf = []
        if src:
            if EXTERNAL_SRC_RE.match(src):
                self.external_scripts.append(src)
            self._capture_inline = False
        else:
            self._capture_inline = script_type not in NON_EXECUTABLE_SCRIPT_TYPES

    def handle_data(self, data):
        if self._in_script and self._capture_inline:
            self._buf.append(data)

    def handle_endtag(self, tag):
        if tag.lower() == "script" and self._in_script:
            if self._capture_inline:
                self.inline_scripts.append("".join(self._buf))
            self._in_script = False
            self._capture_inline = False
            self._buf = []


def script_sha256(body: str) -> str:
    # HTML5 normalizes CRLF/CR to LF before tokenization; CSP3 hashes the resulting UTF-8 text.
    normalized = body.replace("\r\n", "\n").replace("\r", "\n").encode("utf-8")
    digest = base64.b64encode(hashlib.sha256(normalized).digest()).decode("ascii")
    return f"'sha256-{digest}'"


def stamp_html(html: str, *, require_csp: bool = True) -> tuple[str, list[str]]:
    inspector = _ScriptInspector()
    inspector.feed(html)
    inspector.close()

    if inspector.external_scripts:
        raise ValueError(
            f"Refusing external script(s) in web app HTML: {inspector.external_scripts}"
        )

    hashes = list(dict.fromkeys(script_sha256(body) for body in inspector.inline_scripts))

    meta_match = None
    for candidate in META_TAG_RE.finditer(html):
        if HTTP_EQUIV_CSP_RE.search(candidate.group(0)):
            meta_match = candidate
            break
    if not meta_match:
        if require_csp:
            raise ValueError('Missing <meta http-equiv="Content-Security-Policy"> tag')
        return html, hashes

    meta_tag = meta_match.group(0)
    content_match = CONTENT_ATTR_RE.search(meta_tag)
    if not content_match:
        raise ValueError("Content-Security-Policy meta tag is missing content attribute")

    prefix, quote, raw_policy = (
        content_match.group(1),
        content_match.group(2),
        content_match.group(3),
    )
    policy = unescape(raw_policy)
    directives = [part.strip() for part in policy.split(";") if part.strip()]

    updated_directives = []
    found_script_src = False
    for directive in directives:
        tokens = directive.split()
        if tokens and tokens[0].lower() == "script-src":
            found_script_src = True
            base_tokens = [
                tok for tok in tokens[1:]
                if not re.fullmatch(r"'sha(?:256|384|512)-[A-Za-z0-9+/=]+'", tok)
            ]
            if "'unsafe-inline'" in base_tokens:
                raise ValueError("script-src must not allow 'unsafe-inline'")
            updated_directives.append(" ".join([tokens[0], *base_tokens, *hashes]))
        else:
            updated_directives.append(directive)

    if not found_script_src:
        raise ValueError("Content-Security-Policy meta tag is missing script-src")

    new_policy = "; ".join(updated_directives)
    escaped_policy = (
        new_policy.replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
    )
    if quote == '"':
        escaped_policy = escaped_policy.replace('"', "&quot;")
    else:
        escaped_policy = escaped_policy.replace("'", "&#x27;")
    new_meta_tag = (
        meta_tag[:content_match.start()]
        + f"{prefix}{quote}{escaped_policy}{quote}"
        + meta_tag[content_match.end():]
    )
    stamped = html[:meta_match.start()] + new_meta_tag + html[meta_match.end():]
    return stamped, hashes


def stamp_file(path: Path, *, require_csp: bool = True) -> list[str]:
    html = path.read_text(encoding="utf-8")
    stamped, hashes = stamp_html(html, require_csp=require_csp)
    if stamped != html:
        path.write_text(stamped, encoding="utf-8")
    return hashes


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: stamp-web-csp.py <path-to-index.html>", file=sys.stderr)
        return 2
    target = Path(argv[1])
    hashes = stamp_file(target, require_csp=True)
    print(f"Stamped {len(hashes)} inline script hash(es) into {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
