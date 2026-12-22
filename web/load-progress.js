// How much of the app's wasm has arrived, on the splash screen. Trunk calls
// this (data-initializer in web-app.html) with the bytes read so far and the
// file's full size, both uncompressed.
export default function loadProgress() {
  const bar = document.querySelector("#loading progress");
  const label = document.querySelector("#loading .percent");
  return {
    onStart: () => {},
    onProgress: ({ current, total }) => {
      if (!total || !bar || !label) return;
      const percent = Math.min(100, Math.floor((current / total) * 100));
      bar.value = percent;
      label.textContent = `${percent}%`;
    },
    onComplete: () => {},
    onSuccess: () => {},
    onFailure: () => {},
  };
}
