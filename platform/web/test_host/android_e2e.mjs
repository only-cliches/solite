// Run after opening this test host in Chrome and forwarding its DevTools port.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";

const serial = process.argv[2];
const endpoint = process.argv[3];
assert.ok(serial && endpoint, "Usage: node android_e2e.mjs <adb serial> <DevTools URL>");
const adb = (...args) => execFileSync("adb", ["-s", serial, ...args], { encoding: "utf8" });
// shortcut: coordinates assume the tested 1080×2400 emulator and Chrome landscape layout; derive screen offsets for other devices.
assert.match(adb("shell", "wm", "size"), /1080x2400/, "Test coordinates require a 1080x2400 emulator");
assert.match(adb("shell", "dumpsys", "window"), /mDisplayRotation=ROTATION_90/, "Rotate the emulator to landscape first");
const pages = await (await fetch(`${endpoint}/json`)).json();
const page = pages.find((p) => p.type === "page" && p.url.includes("8002/?test=negative"));
assert.ok(page, "Open the null-renderer test page in Chrome first");
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
let id = 0;
const pending = new Map();
socket.onmessage = ({ data }) => {
  const reply = JSON.parse(data);
  if (!reply.id) return;
  const { resolve, reject } = pending.get(reply.id);
  pending.delete(reply.id);
  reply.error ? reject(new Error(reply.error.message)) : resolve(reply.result);
};
function evaluate(expression) {
  return new Promise((resolve, reject) => {
    const request = ++id;
    pending.set(request, { resolve: (result) => result.exceptionDetails ? reject(new Error(result.exceptionDetails.text)) : resolve(result.result.value), reject });
    socket.send(JSON.stringify({ id: request, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
  });
}
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function waitFor(check, description) {
  for (let i = 0; i < 40; i++) { if (await check()) return; await pause(100); }
  throw new Error(`Timed out waiting for ${description}`);
}
function keyboardShown() { return /mInputShown=true/.test(adb("shell", "dumpsys", "input_method")); }
async function tap(x, y) {
  assert.match(adb("shell", "dumpsys", "activity", "activities"), /topResumedActivity=.*com\.android\.chrome/, "Chrome is not in the foreground");
  await evaluate('document.querySelector("#status").textContent = "waiting for pointer"');
  adb("shell", "input", "tap", String(x), String(y));
  await waitFor(async () => (await evaluate('document.querySelector("#status").textContent')).startsWith("Pointer pointerup"), `pointer at ${x},${y}`);
}
try {
  await waitFor(async () => (await evaluate('document.querySelector("#value").textContent')).startsWith("Value:"), "Solite initialization");
  if (keyboardShown()) adb("shell", "input", "keyevent", "KEYCODE_BACK");
  await waitFor(() => !keyboardShown(), "keyboard dismissal");
  for (const [x, y] of [[140, 350], [450, 407], [140, 407], [250, 520], [450, 620], [250, 740], [450, 880]]) {
    await tap(x, y);
    await pause(300);
    assert.equal(keyboardShown(), false, `Outside tap ${x},${y} opened the keyboard`);
    assert.equal(await evaluate('document.activeElement.tagName'), "BODY", "Outside tap focused the browser editor");
  }
  await tap(250, 407);
  await waitFor(() => keyboardShown(), "keyboard after input tap");
  await waitFor(async () => (await evaluate('document.querySelector("#value").textContent')).includes("Focus: true DOM: TEXTAREA"), "Solite input focus");
  adb("shell", "input", "text", "hi");
  await waitFor(async () => (await evaluate('document.querySelector("#value").textContent')).startsWith("Value: hi Focus: true"), "text in Solite");
  adb("shell", "input", "keyevent", "KEYCODE_BACK");
  await waitFor(() => !keyboardShown(), "keyboard dismissal after typing");
  await tap(250, 520);
  await pause(300);
  assert.equal(keyboardShown(), false, "Outside tap reopened the keyboard");
  console.log(`${serial}: seven outside taps, input focus, text entry and dismissal passed`);
} finally { socket.close(); }
