// Each instance owns one prepared IFC and a lazy sketch index.
// Keep regular document workers separate so closing a dialog only stops its IFC.
import init, { ifc_preview } from "./worker_pkg/ocs_web_worker.js?v=ifc1";

const ready = init({module_or_path: new URL("./worker_pkg/ocs_web_worker_bg.wasm?v=ifc1", import.meta.url)});
self.onmessage = async ({ data: { id, request, source } }) => {
  try {
    await ready;
    const result = ifc_preview(request, source);
    // wasm-bindgen copies returned Vec<u8> out of the WASM heap.
    self.postMessage({ id, result }, [result.buffer]);
  } catch (error) {
    self.postMessage({ id, error: String(error) });
  }
};
