// Serve a Trunk build including its worker, then run with Playwright installed:
// node docs/automation/web_ifc_preview.cjs http://127.0.0.1:8080/app/ [--xref]
const assert = require('node:assert/strict');
const path = require('node:path');
const { chromium } = require('playwright');

(async () => {
    const browser = await chromium.launch({ headless: true, channel: process.env.CHANNEL });
    try {
        const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
        const errors = [];
        const workers = [];
        page.on('pageerror', e => errors.push(String(e)));
        page.on('worker', worker => {
            if (worker.url().includes('ocs-ifc-worker.js')) workers.push(worker.url());
        });
        await page.addInitScript(() => localStorage.setItem('opencadstudio.automation', '1'));
        await page.goto(process.argv[2], { waitUntil: 'commit' });
        await page.waitForFunction(() => window.wasmBindings?.ocs_control_submit, undefined, { timeout: 150000 });
        const raw = request => page.evaluate(async request => {
            const api = window.wasmBindings;
            const ticket = api.ocs_control_submit(JSON.stringify(request));
            for (let i = 0; i < 600; i++) {
                const reply = api.ocs_control_take(ticket);
                if (reply) return JSON.parse(reply);
                await new Promise(resolve => setTimeout(resolve, 50));
            }
            throw Error('Timed out waiting for ' + request.op);
        }, request);
        const state = () => raw({ op: 'state' });
        let serial = 0;
        async function act(request) {
            const { document_id, revision } = await state();
            const request_id = 'ifc-smoke-' + ++serial;
            let response = await raw({ ...request, document_id, revision, request_id });
            for (let i = 0; i < 600 && ['accepted', 'running'].includes(response.status); i++) {
                await page.waitForTimeout(50);
                response = await raw({ op: 'operation', request_id });
            }
            assert(response.ok && !['accepted', 'running'].includes(response.status), JSON.stringify(response));
        }
        async function waitFor(status) {
            for (let i = 0; i < 600; i++) {
                const { ifc_plan: dialog } = await state();
                assert(!dialog?.error && !dialog?.preview?.error, JSON.stringify(dialog));
                if (!dialog && status === 'closed') return;
                if (dialog?.preview?.status === status) return dialog.preview;
                await page.waitForTimeout(100);
            }
            throw Error('IFC preview never reached ' + status);
        }

        if ((await state()).modal) await act({ op: 'action', name: 'close_modal' });
        await act({ op: 'new' });
        const picker = page.waitForEvent('filechooser');
        const started = act({ op: 'start', cmd: 'IFC2PLAN' });
        await (await picker).setFiles(path.resolve(__dirname, '../../tests/fixtures/ifc-xref/two-walls.ifc'));
        await started;
        await waitFor('full');
        const output = process.argv.includes('--xref') ? 'xref' : 'lines';
        const set = args => act({ op: 'action', name: 'ifc_plan', ...args });
        await set({ height: 1.8, dragging: true });
        await set({ height: 1.1, depth: 1.3, dragging: true, placement: 'origin', output });
        const sketch = await waitFor('sketch');
        assert.deepEqual(sketch.cut_and_depth, [1.1, 1.3]);
        await act({ op: 'action', name: 'dialog_ok' });
        assert((await state()).ifc_plan, 'A sketch cannot be inserted');
        await set({ dragging: false });
        const full = await waitFor('full');
        assert.deepEqual(full.cut_and_depth, sketch.cut_and_depth);
        assert(full.lines > 0);
        await act({ op: 'action', name: 'dialog_ok' });
        await waitFor('closed');
        if (output === 'xref') {
            const app = 'OPENAEC_IFC_XREF';
            const refs = await raw({ op: 'query', type: 'INSERT', xdata_app: app, limit: 2 });
            assert.equal(refs.count, 1);
            const data = await raw({ op: 'xdata_get', handles: [refs.entities[0].handle], app });
            assert.equal(data.items[0].xdata[app][5], 'bim-drawing.downward-plan/4');
        } else {
            const lines = await raw({ op: 'query', type: 'LINE', limit: 500 });
            assert.equal(lines.count, full.lines);
        }
        assert.equal(workers.length, 1);
        assert.deepEqual(errors, []);
        console.log('IFC preview and insertion passed', output, full.lines);
    } finally {
        await browser.close();
    }
})().catch(error => { console.error(error); process.exitCode = 1; });
