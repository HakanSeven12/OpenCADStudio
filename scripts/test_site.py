"""Run with python3 scripts/test_site.py (Python and Node standard libraries)."""

from datetime import datetime, timezone
from html.parser import HTMLParser
import importlib.util
import json
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.parse import urlsplit
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]


class Page(HTMLParser):
    def __init__(self, html):
        super().__init__()
        self.tags = []
        self.ids = set()
        self.feed(html)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        self.tags.append((tag, attrs))
        if 'id' in attrs:
            assert attrs['id'] not in self.ids, attrs['id']
            self.ids.add(attrs['id'])


def assert_strict_csp(page, *, allow_inline_hashes=False):
    csp_metas = [
        attrs['content']
        for tag, attrs in page.tags
        if tag == 'meta' and attrs.get('http-equiv', '').lower() == 'content-security-policy'
    ]
    assert len(csp_metas) == 1, csp_metas
    directives = {
        part.split()[0].lower(): part.split()[1:]
        for part in csp_metas[0].split(';')
        if part.strip()
    }
    script_src = directives.get('script-src', [])
    assert "'self'" in script_src, script_src
    assert "'unsafe-inline'" not in script_src, script_src
    assert "'unsafe-eval'" not in script_src, script_src
    assert not any(tok.startswith(('http:', 'https:', '//')) for tok in script_src), script_src
    if allow_inline_hashes:
        assert any(tok.startswith("'sha256-") for tok in script_src), script_src
    for tag, attrs in page.tags:
        if tag == 'script':
            src = attrs.get('src', '')
            assert not re.match(r'^(?:https?:)?//', src, re.IGNORECASE), src


csp_spec = importlib.util.spec_from_file_location('stamp_web_csp', ROOT / 'scripts/stamp-web-csp.py')
stamp_web_csp = importlib.util.module_from_spec(csp_spec)
csp_spec.loader.exec_module(stamp_web_csp)

with tempfile.TemporaryDirectory() as directory:
    output = Path(directory)
    (output / 'app').mkdir()
    sample_module = '\nimport init, * as bindings from "/app/OpenCADStudio-deadbeef.js";\nwindow.wasmBindings = bindings;\n'
    (output / 'app/index.html').write_text(
        '<html><head>'
        '<meta content="default-src \'self\'; script-src \'self\' \'wasm-unsafe-eval\'; object-src \'none\'" http-equiv="Content-Security-Policy" />'
        '<link rel="icon" href="/old.svg" integrity="old" />'
        f'<script type="module">{sample_module}</script>'
        '</head><body>App</body></html>',
        encoding='utf-8',
    )
    subprocess.run(['sh', 'scripts/assemble-site.sh', str(output)], cwd=ROOT, check=True)
    catalogs = {p.stem: json.loads(p.read_text()) for p in (ROOT / 'site/locales').glob('*.json')}
    supported = set(re.findall(r'#\[serde\(rename = "([a-z]{2}-[A-Z]{2})"\)\]', (ROOT / 'crates/ocs_base/src/i18n.rs').read_text()))
    assert catalogs.keys() == supported
    spec = importlib.util.spec_from_file_location('charts', ROOT / 'scripts/generate-star-history.py')
    charts = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(charts)
    date = datetime(2026, 1, 1, tzinfo=timezone.utc)
    for locale, messages in catalogs.items():
        for chart in ('stars', 'downloads'):
            svg = charts.render_svg('HakanSeven12/OpenCADStudio', [date], [('v1', date, 10)], 'dark', chart, messages)
            tree = ET.fromstring(svg)
            assert tree.find('{http://www.w3.org/2000/svg}title').text == messages['stars' if chart == 'stars' else 'downloads']
            (output / ('' if locale == 'en-US' else locale) / f'{chart[:-1]}-history-dark.svg').write_text(svg)
        html = (output / locale / 'index.html').read_text()
        assert '{{' not in html and '{count}' not in html, locale
        page = Page(html)
        assert_strict_csp(page)
        assert ('html', {'lang': locale, 'dir': 'rtl' if locale == 'ar-SA' else 'ltr'}) in page.tags
        links = [attrs for tag, attrs in page.tags if tag == 'link']
        assert {link['href'] for link in links if link.get('rel') == 'icon'} == {'/favicon.ico', '/favicon.png', '/favicon.svg'}
        assert {link['hreflang'] for link in links if link.get('rel') == 'alternate'} == supported | {'x-default'}
        expected_path = '/' if locale == 'en-US' else f'/{locale}/'
        assert next(link['href'] for link in links if link.get('rel') == 'canonical') == f'https://www.opencadstudio.com{expected_path}'
        choices = [attrs for tag, attrs in page.tags if tag == 'a' and 'hreflang' in attrs]
        assert {choice['hreflang'] for choice in choices} == supported
        assert [choice['hreflang'] for choice in choices if choice.get('aria-current') == 'page'] == [locale]
        schema = json.loads(re.search(r'<script type="application/ld\+json">(.*?)</script>', html).group(1))
        assert schema['inLanguage'] == locale and schema['description'] == messages['description']
        for tag, attrs in page.tags:
            if tag == 'img':
                assert 'alt' in attrs and 'width' in attrs and 'height' in attrs
            for attr in ('src', 'href'):
                target = attrs.get(attr, '')
                if target.startswith('#'):
                    assert target[1:] in page.ids, target
                elif target.startswith('/'):
                    path = output / urlsplit(target).path.lstrip('/')
                    assert path.exists(), (locale, target)
        manifest = json.loads((output / locale / 'site.webmanifest').read_text())
        assert manifest['lang'] == locale and manifest['start_url'] == expected_path
        for icon in manifest['icons']:
            assert (output / icon['src'].lstrip('/')).exists()
        # The download page: its own canonical and language links, and every
        # local link it uses exists.
        download = (output / locale / 'download/index.html').read_text()
        assert '{{' not in download, locale
        page = Page(download)
        assert_strict_csp(page)
        links = [attrs for tag, attrs in page.tags if tag == 'link']
        assert next(link['href'] for link in links if link.get('rel') == 'canonical') == f'https://www.opencadstudio.com{expected_path}download/'
        assert {link['href'] for link in links if link.get('rel') == 'alternate'} == {
            f'https://www.opencadstudio.com{"/" if lang == "en-US" else f"/{lang}/"}download/' for lang in supported
        } | {'https://www.opencadstudio.com/download/'}
        choices = [attrs for tag, attrs in page.tags if tag == 'a' and 'hreflang' in attrs]
        assert {choice['href'] for choice in choices} == {
            f'{"/" if lang == "en-US" else f"/{lang}/"}download/' for lang in supported
        }
        assert sum(1 for tag, attrs in page.tags if 'data-suffix' in attrs) == 10
        for tag, attrs in page.tags:
            target = attrs.get('href', '') or attrs.get('src', '')
            if target.startswith('/'):
                assert (output / urlsplit(target).path.lstrip('/')).exists(), (locale, target)
        if locale != 'en-US':
            for key, value in messages.items():
                if len(catalogs['en-US'][key]) > 40:
                    assert value != catalogs['en-US'][key], (locale, key)
    app = (output / 'app/index.html').read_text(encoding='utf-8')
    assert 'old.svg' not in app and 'integrity="old"' not in app and '>App<' in app
    app_page = Page(app)
    assert_strict_csp(app_page, allow_inline_hashes=True)
    expected_hash = stamp_web_csp.script_sha256(sample_module)
    assert expected_hash in app
    # Re-stamping is idempotent and rejects external remote scripts or 'unsafe-inline'.
    restamped, restamped_hashes = stamp_web_csp.stamp_html(app, require_csp=True)
    assert restamped == app and restamped_hashes == [expected_hash]
    try:
        stamp_web_csp.stamp_html('<script src="https://evil.example/x.js"></script>', require_csp=False)
        raise AssertionError('Expected external script rejection')
    except ValueError:
        pass
    icon = next(attrs['href'] for tag, attrs in app_page.tags if attrs.get('type') == 'image/svg+xml')
    assert icon == '/favicon.svg'
    assert (output / icon.lstrip('/')).read_bytes() == (ROOT / 'site/favicon.svg').read_bytes()
    assert (output / 'analytics.js').read_bytes() == (ROOT / 'site/analytics.js').read_bytes()
    sitemap = ET.parse(output / 'sitemap.xml')
    locations = {url[0].text for url in sitemap.getroot()}
    assert len(locations) == 2 * len(supported)
    assert 'https://www.opencadstudio.com/download/' in locations
    assert (output / 'download/index.html').read_bytes() == (output / 'en-US/download/index.html').read_bytes()
    assert 'https://www.opencadstudio.com/' in locations
    assert 'https://www.opencadstudio.com/en-US/' not in locations
    assert (output / 'index.html').read_bytes() == (output / 'en-US/index.html').read_bytes()
    homepage_schemas = [json.loads(value) for value in re.findall(r'<script type="application/ld\+json">(.*?)</script>', (output / 'index.html').read_text())]
    website = next(schema for schema in homepage_schemas if schema['@type'] == 'WebSite')
    assert website['url'] == 'https://www.opencadstudio.com/' and 'OpenCADStudio' in website['alternateName']
    subprocess.run(['node', 'scripts/test_site.cjs', str(output / 'site.js')], cwd=ROOT, check=True)
    subprocess.run(['node', 'scripts/test_analytics.cjs', str(output / 'analytics.js')], cwd=ROOT, check=True)
    subprocess.run(['node', 'scripts/test_web_locales.cjs'], cwd=ROOT, check=True)
print(f'All {len(supported)} translations, metadata, local links, charts, manifests, CSP, analytics and icons passed')
