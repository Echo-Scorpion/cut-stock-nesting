/* Shared WebAssembly binding for the offline app and Node. One synchronous call at a time. */
(function install(root) {
  "use strict";
  function decodeCutstockBundle(text) {
    if (typeof Uint8Array.fromBase64 === "function") return Uint8Array.fromBase64(text);
    const binary = atob(text);
    const bytes = new Uint8Array(binary.length);
    for (let i=0; i<bytes.length; i++) bytes[i]=binary.charCodeAt(i);
    return bytes;
  }
  function loadCutstock(bytes) {
    const module = bytes instanceof WebAssembly.Module ? bytes : new WebAssembly.Module(bytes);
    const api = new WebAssembly.Instance(module, {}).exports;
    const encoder = new TextEncoder(), decoder = new TextDecoder("utf-8", {fatal: true});
    function run(text, operation) {
      const data = encoder.encode(text);
      if (data.byteLength > 1048576) throw new Error("Job exceeds the 1 MiB preview limit.");
      const first = api.reserve_input(data.byteLength);
      if (!first) throw new Error("Input buffer unavailable.");
      new Uint8Array(api.memory.buffer, first, data.byteLength).set(data);
      const ptr = operation();
      return decoder.decode(new Uint8Array(api.memory.buffer, ptr, api.result_len()));
    }
    const planText = text => run(text, api.solve_job);
    const reviewText = text => run(text, api.review_job);
    const validateText = text => JSON.parse(run(text, api.validate_review));
    const review = input => JSON.parse(reviewText(JSON.stringify(input)));
    function plan(job) {
      return JSON.parse(planText(JSON.stringify(job)));
    }
    return Object.freeze({plan, planText, review, reviewText, validateText});
  }
  if (typeof module !== "undefined" && module.exports) module.exports = {loadCutstock};
  else {
    root.loadCutstock = loadCutstock;
    root.decodeCutstockBundle = decodeCutstockBundle;
  }
})(globalThis);
