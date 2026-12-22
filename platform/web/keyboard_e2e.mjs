// Run against the drive demo in a Chromium instance with remote debugging enabled.
import assert from "node:assert/strict";

const endpoint = process.env.SOLITE_CDP || "http://127.0.0.1:9224";
const pages = await (await fetch(`${endpoint}/json`)).json();
const page = pages.find(
  (page) => page.type === "page" && page.url.includes("8000"),
);
assert.ok(page, "Open the Solite drive demo before running this test");
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  socket.onopen = resolve;
  socket.onerror = reject;
});
let next = 0;
const pending = new Map();
socket.onmessage = (event) => {
  const result = JSON.parse(event.data);
  if (!result.id) return;
  const promise = pending.get(result.id);
  pending.delete(result.id);
  if (result.error) promise.reject(new Error(result.error.message));
  else promise.resolve(result.result);
};
function call(method, params = {}) {
  return new Promise((resolve, reject) => {
    const id = ++next;
    pending.set(id, { resolve, reject });
    socket.send(JSON.stringify({ id, method, params }));
  });
}
async function evaluate(expression) {
  const result = await call("Runtime.evaluate", {
    expression,
    returnByValue: true,
  });
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.text);
  return result.result.value;
}
async function waitFor(expression) {
  for (let attempt = 0; attempt < 100; attempt++) {
    if (await evaluate(expression)) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`Timed out waiting for ${expression}`);
}
try {
  await call("Emulation.setTouchEmulationEnabled", {
    enabled: true,
    maxTouchPoints: 5,
  });
  await call("Page.reload", { ignoreCache: true });
  await waitFor('!!document.querySelector("canvas")');
  await new Promise((resolve) => setTimeout(resolve, 1500));
  await call("Input.dispatchTouchEvent", {
    type: "touchStart",
    touchPoints: [{ x: 100, y: 99, id: 1 }],
  });
  await call("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await waitFor('document.activeElement.tagName === "TEXTAREA"');
  await call("Input.insertText", { text: "test" });
  await waitFor('document.activeElement.value === "test"');
  await evaluate(
    `document.activeElement.setSelectionRange(1, 3); document.activeElement.dispatchEvent(new Event('select'))`,
  );
  await new Promise((resolve) => setTimeout(resolve, 100));
  await call("Input.imeSetComposition", {
    text: "に",
    selectionStart: 1,
    selectionEnd: 1,
  });
  await call("Input.imeSetComposition", {
    text: "",
    selectionStart: 0,
    selectionEnd: 0,
  });
  await waitFor(
    'document.activeElement.value === "test" && document.activeElement.selectionStart === 1 && document.activeElement.selectionEnd === 3',
  );
  await call("Input.insertText", { text: "😀" });
  await waitFor('document.activeElement.value === "t😀t"');
  assert.equal(await evaluate("document.activeElement.value"), "t😀t");
  console.log(
    "Solite touch focus, edits, selection and composition cancellation passed",
  );
} finally {
  socket.close();
}
