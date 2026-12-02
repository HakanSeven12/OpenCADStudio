/* Voluntary visitor statistics: Basic Consent Mode, zero third-party scripts.
 *
 * Self-hosted single-origin replacement for open-aec.com/shared/analytics.js.
 * Preserves the exact OpenAEC opt-in banner, localStorage consent key,
 * OpenAECStatistics.open() API, and cleaned page_view payload for GA4
 * (G-R1BC55C597), while sending hits directly via navigator.sendBeacon /
 * no-cors fetch to https://www.google-analytics.com/g/collect so no remote
 * JavaScript ever executes inside the CAD origin.
 */
(function (global) {
    'use strict';

    var CONFIG = {
        hostname: 'www.opencadstudio.com',
        measurementId: 'G-R1BC55C597',
        siteName: 'Open CAD Studio',
        publicPaths: true,
        endpoint: 'https://www.google-analytics.com/g/collect'
    };

    var CONSENT_KEY = 'openaec_statistics_consent_v1';
    var CID_KEY = 'openaec_statistics_cid_v1';
    var SID_KEY = 'openaec_statistics_sid_v1';
    var SCT_KEY = 'openaec_statistics_sct_v1';

    if (
        global.OpenAECStatistics ||
        global.top !== global.self ||
        global.location.protocol !== 'https:' ||
        global.location.hostname !== CONFIG.hostname ||
        global.location.port ||
        !/^G-[A-Z0-9]+$/.test(CONFIG.measurementId)
    ) {
        return;
    }

    var choice = readStorage(global.localStorage, CONSENT_KEY);
    var lastPage = null;
    var scheduled = false;
    var hitCount = 0;
    var pageId = randomUint32();
    // First hit for a new client / session carries GA4's first_visit and
    // session_start flags, which new-user and session reports are built from.
    var firstVisit = false;
    var sessionStart = false;
    var panel = null;
    var settingsButton = null;

    function readStorage(store, key) {
        try {
            return store ? store.getItem(key) : null;
        } catch (_) {
            return null;
        }
    }

    function writeStorage(store, key, value) {
        try {
            if (store) store.setItem(key, value);
        } catch (_) {
            /* Choice still applies for the current page. */
        }
    }

    function removeStorage(store, key) {
        try {
            if (store) store.removeItem(key);
        } catch (_) {
            /* Ignore unavailable storage. */
        }
    }

    function randomUint32() {
        try {
            if (global.crypto && typeof global.crypto.getRandomValues === 'function') {
                var buf = new Uint32Array(1);
                global.crypto.getRandomValues(buf);
                return (buf[0] >>> 0) || 1;
            }
        } catch (_) {
            /* Fall back to Math.random when Web Crypto is unavailable. */
        }
        return Math.floor(Math.random() * 0x7fffffff) + 1;
    }

    function getOrCreateClientId() {
        var existing = readStorage(global.localStorage, CID_KEY);
        if (existing && /^\d+\.\d+$/.test(existing)) return existing;
        var cid = String(randomUint32()) + '.' + String(Math.floor(Date.now() / 1000));
        writeStorage(global.localStorage, CID_KEY, cid);
        firstVisit = true;
        return cid;
    }

    function getOrCreateSessionId() {
        var existing = readStorage(global.sessionStorage, SID_KEY);
        if (existing && /^\d+$/.test(existing)) return existing;
        var sid = String(Math.floor(Date.now() / 1000));
        writeStorage(global.sessionStorage, SID_KEY, sid);
        var count = (parseInt(readStorage(global.localStorage, SCT_KEY), 10) || 0) + 1;
        writeStorage(global.localStorage, SCT_KEY, String(count));
        sessionStart = true;
        return sid;
    }

    function safeLocation() {
        return global.location.origin + (CONFIG.publicPaths ? global.location.pathname : '/');
    }

    function safeReferrer() {
        try {
            return global.document && global.document.referrer
                ? new URL(global.document.referrer).origin + '/'
                : '';
        } catch (_) {
            return '';
        }
    }

    function buildCollectUrl(page) {
        hitCount += 1;
        var params = new URLSearchParams();
        params.set('v', '2');
        params.set('tid', CONFIG.measurementId);
        params.set('cid', getOrCreateClientId());
        params.set('sid', getOrCreateSessionId());
        params.set('sct', readStorage(global.localStorage, SCT_KEY) || '1');
        if (firstVisit) params.set('_fv', '1');
        if (sessionStart) {
            params.set('_ss', '1');
            params.set('_nsi', '1');
        }
        firstVisit = false;
        sessionStart = false;
        params.set('seg', '1');
        params.set('_p', String(pageId));
        params.set('_s', String(hitCount));
        params.set('en', 'page_view');
        params.set('dl', page);
        params.set('dt', CONFIG.siteName);
        var ref = safeReferrer();
        if (ref) params.set('dr', ref);
        var lang = global.navigator && global.navigator.language
            ? String(global.navigator.language).toLowerCase()
            : '';
        if (lang) params.set('ul', lang);
        // Basic Consent Mode: ad_storage=denied (0), analytics_storage=granted (1).
        params.set('gcs', 'G101');
        params.set('npa', '1');
        if (global.performance && typeof global.performance.now === 'function') {
            params.set('tfd', String(Math.max(0, Math.round(global.performance.now()))));
        }
        return CONFIG.endpoint + '?' + params.toString();
    }

    function dispatchBeacon(url) {
        try {
            if (global.navigator && typeof global.navigator.sendBeacon === 'function') {
                if (global.navigator.sendBeacon(url)) return;
            }
        } catch (_) {
            /* Fall through to fetch fallback. */
        }
        try {
            if (typeof global.fetch === 'function') {
                var result = global.fetch(url, {
                    method: 'POST',
                    mode: 'no-cors',
                    credentials: 'omit',
                    keepalive: true,
                    referrerPolicy: 'no-referrer'
                });
                if (result && typeof result.catch === 'function') {
                    result.catch(function () {});
                }
            }
        } catch (_) {
            /* Telemetry must never disrupt the application. */
        }
    }

    function pageView() {
        if (choice !== 'granted') return;
        var page = safeLocation();
        if (lastPage === page) return;
        lastPage = page;
        dispatchBeacon(buildCollectUrl(page));
    }

    function schedulePageView() {
        if (scheduled) return;
        scheduled = true;
        global.setTimeout(function () {
            scheduled = false;
            pageView();
        }, 0);
    }

    function clearCookies() {
        if (!global.document || typeof global.document.cookie !== 'string') return;
        var hostParts = CONFIG.hostname.split('.');
        var apex = hostParts.length > 2 ? hostParts.slice(1).join('.') : CONFIG.hostname;
        var domains = ['', '; domain=' + CONFIG.hostname, '; domain=.' + CONFIG.hostname];
        if (apex !== CONFIG.hostname) domains.push('; domain=.' + apex);
        global.document.cookie.split(';').forEach(function (entry) {
            var name = entry.split('=')[0].trim();
            if (name !== '_ga' && name.indexOf('_ga_') !== 0) return;
            domains.forEach(function (domain) {
                global.document.cookie = name + '=; Max-Age=0; path=/' + domain + '; SameSite=Lax; Secure';
            });
        });
    }

    function choose(value, persist) {
        choice = value;
        if (persist !== false) {
            writeStorage(global.localStorage, CONSENT_KEY, value);
        }
        if (panel) panel.hidden = true;
        if (settingsButton) settingsButton.setAttribute('aria-expanded', 'false');
        if (value === 'granted') {
            pageView();
        } else {
            lastPage = null;
            removeStorage(global.localStorage, CID_KEY);
            removeStorage(global.localStorage, SCT_KEY);
            removeStorage(global.sessionStorage, SID_KEY);
            clearCookies();
        }
    }

    function buildBanner() {
        var doc = global.document;
        var section = doc.createElement('section');
        section.id = 'analytics-consent';
        section.setAttribute('aria-labelledby', 'analytics-title');

        var heading = doc.createElement('h2');
        heading.id = 'analytics-title';
        heading.textContent = 'Visitor statistics';

        var body = doc.createElement('p');
        body.textContent =
            'With your permission, we send page-view counts to Google Analytics. ' +
            'This stores a random visitor ID in your browser and sends technical visit ' +
            'data to Google; no third-party scripts are loaded. We do not send search ' +
            'terms, form content, or document names. You can change your choice using Statistics.';

        var actions = doc.createElement('div');
        actions.className = 'analytics-actions';

        var acceptBtn = doc.createElement('button');
        acceptBtn.type = 'button';
        acceptBtn.id = 'analytics-accept';
        acceptBtn.textContent = 'Allow';
        acceptBtn.addEventListener('click', function () { choose('granted'); });

        var denyBtn = doc.createElement('button');
        denyBtn.type = 'button';
        denyBtn.id = 'analytics-deny';
        denyBtn.textContent = 'Decline';
        denyBtn.addEventListener('click', function () { choose('denied'); });

        actions.appendChild(acceptBtn);
        actions.appendChild(denyBtn);
        section.appendChild(heading);
        section.appendChild(body);
        section.appendChild(actions);
        section.hidden = choice === 'granted' || choice === 'denied';
        return section;
    }

    function init() {
        var doc = global.document;
        if (!doc || !doc.body) return;
        panel = buildBanner();
        settingsButton = doc.createElement('button');
        settingsButton.id = 'analytics-settings';
        settingsButton.type = 'button';
        settingsButton.textContent = 'Statistics';
        settingsButton.setAttribute('aria-controls', panel.id);
        settingsButton.setAttribute('aria-expanded', String(!panel.hidden));
        settingsButton.addEventListener('click', function () {
            panel.hidden = !panel.hidden;
            settingsButton.setAttribute('aria-expanded', String(!panel.hidden));
        });
        doc.body.appendChild(panel);
        doc.body.appendChild(settingsButton);
        if (choice === 'granted') pageView();
    }

    global.OpenAECStatistics = {
        open: function () {
            if (panel) {
                panel.hidden = false;
                if (settingsButton) settingsButton.setAttribute('aria-expanded', 'true');
            }
        }
    };

    if (global.history) {
        ['pushState', 'replaceState'].forEach(function (method) {
            var original = global.history[method];
            if (typeof original !== 'function') return;
            global.history[method] = function () {
                var result = original.apply(this, arguments);
                schedulePageView();
                return result;
            };
        });
    }
    if (typeof global.addEventListener === 'function') {
        global.addEventListener('hashchange', schedulePageView);
        global.addEventListener('popstate', schedulePageView);
        global.addEventListener('storage', function (event) {
            if (panel && event && event.key === CONSENT_KEY && event.newValue !== choice) {
                choose(event.newValue === 'granted' ? 'granted' : 'denied', false);
            }
        });
    }

    if (global.document && global.document.readyState === 'loading') {
        global.document.addEventListener('DOMContentLoaded', init, { once: true });
    } else {
        init();
    }
})(window);
