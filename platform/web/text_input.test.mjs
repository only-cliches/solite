import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";
const source = await readFile(
  new URL("./text_input.js", import.meta.url),
  "utf8",
);
const awaitImport = await import(
  `data:text/javascript;base64,${Buffer.from(source).toString("base64")}`
);
const { keyboardOcclusion } = awaitImport;

test("keyboard overlap is local to the surface", () => {
  assert.deepEqual(
    keyboardOcclusion(
      { left: 10, top: 20, right: 210, bottom: 420 },
      { left: 0, top: 0, right: 400, bottom: 300 },
    ),
    { x: 0, y: 280, width: 200, height: 120 },
  );
  assert.equal(
    keyboardOcclusion(
      { left: 10, top: 20, right: 210, bottom: 200 },
      { left: 0, top: 0, right: 400, bottom: 300 },
    ),
    null,
  );
  assert.equal(
    keyboardOcclusion(
      { left: 500, top: 20, right: 600, bottom: 420 },
      { left: 0, top: 0, right: 400, bottom: 300 },
    ),
    null,
  );
  assert.deepEqual(
    keyboardOcclusion(
      { left: 10, top: 320, right: 210, bottom: 420 },
      { left: 0, top: 0, right: 400, bottom: 300 },
    ),
    { x: 0, y: 0, width: 200, height: 100 },
  );
});

test("browser edits preserve the focus session and detach listeners", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
    }
    setAttribute() {}
    setSelectionRange(start, end, direction) {
      this.selectionStart = start;
      this.selectionEnd = end;
      this.selectionDirection = direction;
    }
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    focus() {
      this.focused = true;
    }
    blur() {
      this.focused = false;
    }
    remove() {
      this.removed = true;
    }
    fire(name, event = {}) {
      this.handlers.get(name)?.(event);
    }
  }
  const field = new Element();
  globalThis.document = {
    createElement: (tag) => (tag === "textarea" ? field : new Element()),
    body: { append() {} },
  };
  const events = [];
  const canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 10,
    top: 20,
    width: 200,
    height: 100,
  });
  const { attachTextInput } = awaitImport;
  const adapter = attachTextInput(canvas, (event) => events.push(event));
  let prevented = false;
  canvas.fire("pointerdown", {
    pointerType: "mouse",
    preventDefault() {
      prevented = true;
    },
  });
  assert.equal(prevented, false);
  canvas.fire("pointerdown", {
    pointerType: "touch",
    preventDefault() {
      prevented = true;
    },
  });
  assert.equal(prevented, true);
  adapter.update({
    session: 4,
    activation: 1,
    purpose: "text",
    width: 200,
    height: 100,
    caret: { x: 8, y: 9 },
  });
  assert.equal(field.focused, true);
  field.fire("beforeinput", {
    inputType: "insertText",
    data: "😀",
    preventDefault() {},
  });
  field.fire("compositionstart");
  field.fire("compositionupdate", { data: "に" });
  field.fire("compositionend", { data: "日本" });
  assert.deepEqual(events, [
    { session: 4, kind: "commit", text: "😀" },
    { session: 4, kind: "preedit", text: "に" },
    { session: 4, kind: "commit", text: "日本" },
  ]);
  field.fire("compositionstart");
  field.fire("compositionend", { data: "" });
  assert.deepEqual(events.at(-1), { session: 4, kind: "cancel" });
  adapter.update(null);
  assert.equal(field.focused, false);
  adapter.dispose();
  assert.equal(field.removed, true);
  assert.equal(field.handlers.size, 0);
  assert.equal(canvas.handlers.size, 0);
  delete globalThis.document;
});

test("selection offsets are converted between UTF-8 bytes and UTF-16", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
    }
    setAttribute() {}
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    setSelectionRange(start, end, direction) {
      this.selectionStart = start;
      this.selectionEnd = end;
      this.selectionDirection = direction;
    }
    focus() {}
    blur() {}
    remove() {}
  }
  const field = new Element();
  globalThis.document = {
    createElement: (tag) => (tag === "textarea" ? field : new Element()),
    body: { append() {} },
  };
  const canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 100,
    height: 100,
  });
  const events = [];
  const adapter = awaitImport.attachTextInput(canvas, (event) =>
    events.push(event),
  );
  adapter.update({
    session: 1,
    activation: 1,
    purpose: "text",
    width: 100,
    height: 100,
    caret: { x: 0, y: 0 },
    text: "a😀b",
    anchor: 5,
    focus: 1,
  });
  assert.equal(field.selectionStart, 1);
  assert.equal(field.selectionEnd, 3);
  assert.equal(field.selectionDirection, "backward");
  field.selectionStart = field.selectionEnd = 3;
  field.selectionDirection = "none";
  let selections = 0;
  const setSelectionRange = field.setSelectionRange.bind(field);
  field.setSelectionRange = (...args) => {
    selections++;
    setSelectionRange(...args);
  };
  adapter.update({
    session: 1,
    activation: 1,
    purpose: "text",
    width: 100,
    height: 100,
    caret: { x: 0, y: 0 },
    text: "a😀b",
    anchor: 5,
    focus: 5,
  });
  assert.equal(selections, 0);
  field.setSelectionRange(1, 3, "backward");
  field.handlers.get("select")();
  assert.deepEqual(events, [
    { session: 1, kind: "selection", anchor: 5, focus: 1 },
  ]);
  adapter.dispose();
  delete globalThis.document;
});

test("password handoff ignores the old responder and permits reopening", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
      this.focuses = 0;
    }
    setAttribute() {}
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    setSelectionRange() {}
    focus() {
      this.focuses++;
    }
    blur() {}
    remove() {}
    fire(name, event = {}) {
      this.handlers.get(name)?.(event);
    }
  }
  const text = new Element(),
    password = new Element(),
    canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 100,
    height: 100,
  });
  globalThis.document = {
    createElement: (tag) => (tag === "textarea" ? text : password),
    body: { append() {} },
  };
  const events = [];
  const adapter = awaitImport.attachTextInput(canvas, (value) =>
    events.push(value),
  );
  const state = {
    session: 1,
    activation: 1,
    purpose: "text",
    width: 100,
    height: 100,
    caret: { x: 0, y: 0 },
  };
  adapter.update(state);
  text.fire("compositionstart");
  adapter.update({ ...state, session: 3, activation: 2 });
  text.fire("compositionend", { data: "late" });
  assert.deepEqual(events, []);
  adapter.update({ ...state, purpose: "password" });
  assert.equal(password.focuses, 1);
  adapter.update({ ...state, session: 2, purpose: "password" });
  assert.equal(password.type, "password");
  text.fire("compositionstart");
  text.fire("compositionupdate", { data: "stale" });
  text.fire("compositionend", { data: "stale" });
  text.fire("beforeinput", {
    inputType: "insertText",
    data: "stale",
    preventDefault() {},
  });
  password.fire("beforeinput", {
    inputType: "insertText",
    data: "secret",
    preventDefault() {},
  });
  assert.deepEqual(events, [{ session: 2, kind: "commit", text: "secret" }]);
  assert.equal(password.value, "");
  password.fire("beforeinput", {
    inputType: "deleteContentBackward",
    cancelable: false,
  });
  assert.deepEqual(events.at(-1), { session: 2, kind: "backspace" });
  adapter.update({ ...state, session: 2, activation: 2, purpose: "password" });
  assert.equal(password.focuses, 3);
  adapter.dispose();
  delete globalThis.document;
});

test("browser replacement input reports UTF-8 range", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
    }
    setAttribute() {}
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    setSelectionRange(start, end, direction) {
      Object.assign(this, {
        selectionStart: start,
        selectionEnd: end,
        selectionDirection: direction,
      });
    }
    focus() {}
    blur() {}
    remove() {}
  }
  const field = new Element();
  globalThis.document = {
    createElement: (tag) => (tag === "textarea" ? field : new Element()),
    body: { append() {} },
  };
  const canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 100,
    height: 100,
  });
  const events = [];
  const adapter = awaitImport.attachTextInput(canvas, (event) =>
    events.push(event),
  );
  adapter.update({
    session: 7,
    activation: 1,
    purpose: "text",
    width: 100,
    height: 100,
    caret: { x: 0, y: 0 },
    text: "a😀b",
    anchor: 5,
    focus: 5,
  });
  field.handlers.get("beforeinput")({ inputType: "insertReplacementText" });
  field.value = "a🙂b";
  field.handlers.get("input")({ inputType: "insertReplacementText" });
  assert.deepEqual(events, [
    { session: 7, kind: "replace", start: 1, end: 5, text: "🙂" },
  ]);
  adapter.dispose();
  delete globalThis.document;
});

test("viewport samples are surface-local and ignore pinch zoom", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
    }
    setAttribute() {}
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    setSelectionRange() {}
    focus() {}
    blur() {}
    remove() {}
  }
  const canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 10,
    top: 20,
    right: 210,
    bottom: 420,
    width: 200,
    height: 400,
  });
  globalThis.document = {
    createElement: () => new Element(),
    body: { append() {} },
  };
  globalThis.window = {
    visualViewport: Object.assign(new Element(), {
      offsetLeft: 0,
      offsetTop: 0,
      width: 400,
      height: 300,
      scale: 1,
    }),
  };
  const events = [];
  const adapter = awaitImport.attachTextInput(canvas, (event) =>
    events.push(event),
  );
  window.visualViewport.handlers.get("resize")();
  window.visualViewport.handlers.get("scroll")();
  assert.deepEqual(events, [{ kind: "geometry" }, { kind: "geometry" }]);
  assert.equal(adapter.geometry(), null);
  adapter.update({
    session: 1,
    activation: 1,
    purpose: "password",
    width: 200,
    height: 400,
    caret: { x: 0, y: 0 },
  });
  assert.deepEqual(adapter.geometry(), { x: 0, y: 0.7, width: 1, height: 0.3 });
  window.visualViewport.scale = 2;
  assert.equal(adapter.geometry(), null);
  adapter.update(null);
  window.visualViewport.scale = 1;
  assert.equal(adapter.geometry(), null);
  adapter.dispose();
  assert.equal(window.visualViewport.handlers.size, 0);
  delete globalThis.document;
  delete globalThis.window;
});

test("browser fallback reports deletion and insertion at UTF-8 offsets", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
    }
    setAttribute() {}
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    setSelectionRange(start, end, direction) {
      Object.assign(this, {
        selectionStart: start,
        selectionEnd: end,
        selectionDirection: direction,
      });
    }
    focus() {}
    blur() {}
    remove() {}
  }
  const field = new Element();
  globalThis.document = {
    createElement: (tag) => (tag === "textarea" ? field : new Element()),
    body: { append() {} },
  };
  const canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 100,
    height: 100,
  });
  const events = [];
  const adapter = awaitImport.attachTextInput(canvas, (event) =>
    events.push(event),
  );
  const state = {
    session: 9,
    activation: 1,
    purpose: "text",
    width: 100,
    height: 100,
    caret: { x: 0, y: 0 },
    text: "a😀b",
    anchor: 5,
    focus: 5,
  };
  adapter.update(state);
  field.handlers.get("beforeinput")({ inputType: "deleteByCut" });
  field.value = "ab";
  field.handlers.get("input")({ inputType: "deleteByCut" });
  assert.deepEqual(events.pop(), {
    session: 9,
    kind: "replace",
    start: 1,
    end: 5,
    text: "",
  });
  adapter.update({ ...state, text: "ab", anchor: 1, focus: 1 });
  field.handlers.get("beforeinput")({
    inputType: "insertText",
    data: "🐈",
    cancelable: false,
    preventDefault() {
      throw Error("must not cancel");
    },
  });
  field.value = "a🐈b";
  field.handlers.get("input")({ inputType: "insertText" });
  assert.deepEqual(events.pop(), {
    session: 9,
    kind: "replace",
    start: 1,
    end: 1,
    text: "🐈",
  });
  adapter.dispose();
  delete globalThis.document;
});

test("floating virtual keyboard geometry is clipped to the canvas", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
    }
    setAttribute() {}
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    setSelectionRange() {}
    focus() {}
    blur() {}
    remove() {}
  }
  const canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 20,
    top: 30,
    right: 220,
    bottom: 430,
    width: 200,
    height: 400,
  });
  const keyboard = Object.assign(new Element(), {
    boundingRect: {
      left: 100,
      top: 200,
      right: 260,
      bottom: 300,
      width: 160,
      height: 100,
    },
  });
  const oldNavigator = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: { virtualKeyboard: keyboard },
  });
  globalThis.document = {
    createElement: () => new Element(),
    body: { append() {} },
  };
  globalThis.window = {};
  const events = [];
  const adapter = awaitImport.attachTextInput(canvas, (event) =>
    events.push(event),
  );
  adapter.update({
    session: 1,
    activation: 1,
    purpose: "password",
    width: 200,
    height: 400,
    caret: { x: 0, y: 0 },
  });
  assert.deepEqual(adapter.geometry(), {
    x: 0.4,
    y: 0.425,
    width: 0.6,
    height: 0.25,
  });
  keyboard.handlers.get("geometrychange")();
  assert.deepEqual(events, [{ kind: "geometry" }]);
  adapter.dispose();
  assert.equal(keyboard.handlers.size, 0);
  if (oldNavigator)
    Object.defineProperty(globalThis, "navigator", oldNavigator);
  else delete globalThis.navigator;
  delete globalThis.document;
  delete globalThis.window;
});

test("Gboard reconversion uses the browser composition range", () => {
  class Element {
    constructor() {
      this.style = {};
      this.value = "";
      this.handlers = new Map();
    }
    setAttribute() {}
    addEventListener(name, fn) {
      this.handlers.set(name, fn);
    }
    removeEventListener(name) {
      this.handlers.delete(name);
    }
    setSelectionRange(start, end, direction) {
      Object.assign(this, {
        selectionStart: start,
        selectionEnd: end,
        selectionDirection: direction,
      });
    }
    focus() {}
    blur() {}
    remove() {}
    fire(name, event = {}) {
      this.handlers.get(name)?.(event);
    }
  }
  const field = new Element();
  globalThis.document = {
    createElement: (tag) => (tag === "textarea" ? field : new Element()),
    body: { append() {} },
  };
  const canvas = new Element();
  canvas.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 100,
    height: 100,
  });
  const events = [];
  const adapter = awaitImport.attachTextInput(canvas, (event) =>
    events.push(event),
  );
  adapter.update({
    session: 4,
    activation: 1,
    purpose: "text",
    width: 100,
    height: 100,
    caret: { x: 0, y: 0 },
    text: "hi 😀",
    anchor: 7,
    focus: 7,
  });
  field.fire("compositionstart");
  field.fire("compositionupdate", { data: "hi 😀" });
  field.fire("compositionend", { data: "hi 😀" });
  assert.deepEqual(events, [
    { session: 4, kind: "preedit", text: "hi 😀" },
    { session: 4, kind: "cancel" },
  ]);
  events.length = 0;
  adapter.update({
    session: 4,
    activation: 1,
    purpose: "text",
    width: 100,
    height: 100,
    caret: { x: 0, y: 0 },
    text: "hi 😀",
    anchor: 7,
    focus: 7,
  });
  field.fire("compositionstart");
  field.setSelectionRange(3, 5, "forward");
  field.fire("beforeinput", {
    inputType: "insertCompositionText",
    isComposing: true,
  });
  field.fire("compositionupdate", { data: "🐈" });
  field.fire("compositionend", { data: "🐈" });
  assert.deepEqual(events, [
    { session: 4, kind: "selection", anchor: 3, focus: 7 },
    { session: 4, kind: "preedit", text: "🐈" },
    { session: 4, kind: "commit", text: "🐈" },
  ]);
  adapter.dispose();
  delete globalThis.document;
});
