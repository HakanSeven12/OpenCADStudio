// Run with node scripts/test_analytics.cjs [path/to/analytics.js].
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const sourcePath = process.argv[2] || path.resolve(__dirname, '..', 'site', 'analytics.js');
const source = fs.readFileSync(sourcePath, 'utf8');

function makeElement(tag) {
  const el = {
    tagName: tag.toUpperCase(),
    id: '',
    type: '',
    className: '',
    textContent: '',
    hidden: false,
    attrs: {},
    children: [],
    listeners: {},
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getAttribute(k) { return this.attrs[k]; },
    appendChild(child) { this.children.push(child); return child; },
    addEventListener(type, fn) {
      (this.listeners[type] = this.listeners[type] || []).push(fn);
    },
    click() {
      for (const fn of this.listeners.click || []) fn();
    },
  };
  return el;
}

function createHarness(options = {}) {
  const localMap = new Map(Object.entries(options.localStorage || {}));
  const sessionMap = new Map(Object.entries(options.sessionStorage || {}));
  const storageBlocked = options.storageBlocked === true;
  const beacons = [];
  const fetches = [];
  const cookieWrites = [];
  const windowListeners = {};
  const elementsById = new Map();
  let reloaded = false;

  const body = makeElement('body');
  const origAppend = body.appendChild.bind(body);
  function registerTree(node) {
    if (node.id) elementsById.set(node.id, node);
    for (const child of node.children || []) registerTree(child);
  }
  body.appendChild = (child) => {
    registerTree(child);
    return origAppend(child);
  };

  let cookieJar = options.cookie || '';
  const document = {
    readyState: options.readyState || 'complete',
    referrer: options.referrer || '',
    body,
    get cookie() { return cookieJar; },
    set cookie(val) { cookieWrites.push(val); },
    createElement(tag) {
      if (String(tag).toLowerCase() === 'script') {
        throw new Error('Third-party or dynamic <script> creation is forbidden');
      }
      if (String(tag).toLowerCase() === 'style') {
        throw new Error('Dynamic inline <style> creation is forbidden under style-src self');
      }
      return makeElement(tag);
    },
    addEventListener(type, fn) {
      if (type === 'DOMContentLoaded') fn();
    },
  };

  const makeStore = (map) => ({
    getItem(k) {
      if (storageBlocked) throw new Error('Storage disabled');
      return map.has(k) ? map.get(k) : null;
    },
    setItem(k, v) {
      if (storageBlocked) throw new Error('Storage disabled');
      map.set(k, String(v));
    },
    removeItem(k) {
      if (storageBlocked) throw new Error('Storage disabled');
      map.delete(k);
    },
  });

  const loc = {
    protocol: options.protocol ?? 'https:',
    hostname: options.hostname ?? 'www.opencadstudio.com',
    port: options.port ?? '',
    pathname: options.pathname ?? '/app/',
    search: options.search ?? '?file=https://secret.example/private.dwg',
    hash: options.hash ?? '#top',
    get origin() { return `${this.protocol}//${this.hostname}${this.port ? ':' + this.port : ''}`; },
    reload() { reloaded = true; },
  };

  const history = {
    pushState(_state, _title, nextPath) {
      if (typeof nextPath === 'string') loc.pathname = nextPath;
    },
    replaceState(_state, _title, nextPath) {
      if (typeof nextPath === 'string') loc.pathname = nextPath;
    },
  };

  const timers = [];
  const win = {
    URL,
    URLSearchParams,
    Uint32Array,
    crypto: {
      getRandomValues(arr) { arr[0] = 424242; return arr; },
    },
    performance: { now: () => 123.4 },
    location: loc,
    document,
    history,
    localStorage: makeStore(localMap),
    sessionStorage: makeStore(sessionMap),
    navigator: {
      language: options.language || 'en-US',
      sendBeacon: options.sendBeacon === false
        ? undefined
        : (url) => {
            if (options.sendBeaconReturnsFalse) return false;
            beacons.push(url);
            return true;
          },
    },
    fetch: (url, init) => {
      fetches.push({ url, init });
      return Promise.resolve({ ok: true });
    },
    setTimeout(fn) { timers.push(fn); return timers.length; },
    addEventListener(type, fn) {
      (windowListeners[type] = windowListeners[type] || []).push(fn);
    },
  };
  win.window = win;
  win.self = win;
  win.top = options.inIframe ? {} : win;

  vm.runInNewContext(source, win);

  return {
    win,
    body,
    elementsById,
    localMap,
    sessionMap,
    beacons,
    fetches,
    cookieWrites,
    reloaded: () => reloaded,
    flushTimers() {
      while (timers.length) timers.shift()();
    },
    emitWindow(type, event) {
      for (const fn of windowListeners[type] || []) fn(event);
    },
  };
}

// 1. Non-production hostnames, non-HTTPS, custom ports, and iframes do nothing.
for (const opts of [
  { hostname: 'localhost' },
  { protocol: 'http:' },
  { port: '8080' },
  { inIframe: true },
]) {
  const h = createHarness(opts);
  assert.equal(h.body.children.length, 0);
  assert.equal(h.beacons.length, 0);
  assert.equal(h.win.OpenAECStatistics, undefined);
}

// 2. First visit (no consent yet): shows banner, sends ZERO beacons, writes ZERO IDs.
{
  const h = createHarness({ referrer: 'https://github.com/HakanSeven12/OpenCADStudio/pull/3804' });
  const panel = h.elementsById.get('analytics-consent');
  const btn = h.elementsById.get('analytics-settings');
  assert.ok(panel && btn);
  assert.equal(panel.hidden, false);
  assert.equal(h.beacons.length, 0);
  assert.equal(h.fetches.length, 0);
  assert.equal(h.localMap.has('openaec_statistics_cid_v1'), false);

  // User accepts: sends cleaned GA4 v2 page_view beacon with no query string or referrer path.
  h.elementsById.get('analytics-accept').click();
  assert.equal(panel.hidden, true);
  assert.equal(h.localMap.get('openaec_statistics_consent_v1'), 'granted');
  assert.equal(h.beacons.length, 1);

  const hit = new URL(h.beacons[0]);
  assert.equal(hit.origin + hit.pathname, 'https://www.google-analytics.com/g/collect');
  assert.equal(hit.searchParams.get('v'), '2');
  assert.equal(hit.searchParams.get('tid'), 'G-R1BC55C597');
  assert.equal(hit.searchParams.get('en'), 'page_view');
  assert.equal(hit.searchParams.get('dl'), 'https://www.opencadstudio.com/app/');
  assert.equal(hit.searchParams.get('dt'), 'Open CAD Studio');
  assert.equal(hit.searchParams.get('dr'), 'https://github.com/');
  assert.equal(hit.searchParams.get('gcs'), 'G101');
  assert.equal(hit.searchParams.get('npa'), '1');
  assert.ok(/^\d+\.\d+$/.test(hit.searchParams.get('cid')));
  assert.ok(!h.beacons[0].includes('secret.example'), 'Query params must never leak');
  assert.ok(!h.beacons[0].includes('pull/3804'), 'Referrer path must never leak');

  // Same path navigation is deduplicated; new path sends a second hit.
  h.win.history.pushState({}, '', '/app/');
  h.flushTimers();
  assert.equal(h.beacons.length, 1);

  h.win.history.pushState({}, '', '/download/');
  h.flushTimers();
  assert.equal(h.beacons.length, 2);
  assert.equal(new URL(h.beacons[1]).searchParams.get('dl'), 'https://www.opencadstudio.com/download/');
}

// 3. Declining clears CID/SID and legacy _ga cookies without reloading the CAD session.
{
  const h = createHarness({
    localStorage: { openaec_statistics_consent_v1: 'granted', openaec_statistics_cid_v1: '123.456' },
    sessionStorage: { openaec_statistics_sid_v1: '456' },
    cookie: '_ga=GA1.1.123.456; _ga_R1BC55C597=GS1.1.789; unrelated=1',
  });
  assert.equal(h.beacons.length, 1);
  h.win.OpenAECStatistics.open();
  assert.equal(h.elementsById.get('analytics-consent').hidden, false);
  h.elementsById.get('analytics-deny').click();
  assert.equal(h.localMap.get('openaec_statistics_consent_v1'), 'denied');
  assert.equal(h.localMap.has('openaec_statistics_cid_v1'), false);
  assert.equal(h.sessionMap.has('openaec_statistics_sid_v1'), false);
  assert.equal(h.reloaded(), false, 'Declining must not reload an active CAD session');
  assert.ok(h.cookieWrites.some((c) => c.startsWith('_ga=; Max-Age=0')));
  assert.ok(h.cookieWrites.some((c) => c.startsWith('_ga_R1BC55C597=; Max-Age=0')));
  assert.ok(!h.cookieWrites.some((c) => c.startsWith('unrelated=')));

  h.win.history.pushState({}, '', '/tr-TR/');
  h.flushTimers();
  assert.equal(h.beacons.length, 1, 'No hits after decline');
}

// 4. Fetch fallback when sendBeacon is absent or returns false.
{
  const h = createHarness({
    localStorage: { openaec_statistics_consent_v1: 'granted' },
    sendBeaconReturnsFalse: true,
  });
  assert.equal(h.beacons.length, 0);
  assert.equal(h.fetches.length, 1);
  assert.equal(h.fetches[0].init.mode, 'no-cors');
  assert.equal(h.fetches[0].init.credentials, 'omit');
  assert.equal(h.fetches[0].init.keepalive, true);
  assert.equal(h.fetches[0].init.referrerPolicy, 'no-referrer');
}

// 5. Blocked storage does not crash; cross-tab storage event syncs decline.
{
  const blocked = createHarness({ storageBlocked: true });
  assert.equal(blocked.elementsById.get('analytics-consent').hidden, false);
  blocked.elementsById.get('analytics-accept').click();
  assert.equal(blocked.beacons.length, 1);

  const synced = createHarness({ localStorage: { openaec_statistics_consent_v1: 'granted' } });
  assert.equal(synced.beacons.length, 1);
  synced.emitWindow('storage', { key: 'openaec_statistics_consent_v1', newValue: 'denied' });
  synced.win.history.pushState({}, '', '/de-DE/');
  synced.flushTimers();
  assert.equal(synced.beacons.length, 1);
}

console.log('Self-hosted GA4 beacon analytics consent, privacy, and fallback tests passed');
