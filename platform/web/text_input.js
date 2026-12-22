// Browser text input for a Solite surface. The host delivers edits with the
// captured focus session and calls update synchronously after pointer input.
export function attachTextInput(canvas, send) {
  const textInput = document.createElement("textarea");
  const passwordInput = document.createElement("input");
  passwordInput.type = "password";
  for (const field of [textInput, passwordInput]) {
    field.setAttribute("aria-label", "Text input");
    field.autocapitalize = "off";
    field.spellcheck = false;
    Object.assign(field.style, {
      position: "fixed",
      width: "1px",
      height: "1px",
      opacity: "0.01",
      padding: "0",
      border: "0",
      zIndex: "-1",
    });
    document.body.append(field);
  }
  let input = textInput;
  let session = null,
    activation = null,
    composing = false,
    compositionSession = null;
  const listeners = [];
  function on(target, name, handler) {
    target.addEventListener(name, handler);
    listeners.push(() => target.removeEventListener(name, handler));
  }
  function emit(event) {
    if (session !== null) send({ session, ...event });
  }
  if (typeof navigator !== "undefined" && navigator.virtualKeyboard) {
    on(navigator.virtualKeyboard, "geometrychange", () =>
      send({ kind: "geometry" }),
    );
  }
  if (typeof window !== "undefined" && window.visualViewport) {
    on(window.visualViewport, "resize", () => send({ kind: "geometry" }));
    on(window.visualViewport, "scroll", () => send({ kind: "geometry" }));
  }
  // Prevent the browser's default tap action from immediately blurring the
  // focused editor after Solite handles the same pointer event.
  on(canvas, "pointerdown", (event) => {
    if (event.pointerType === "touch") event.preventDefault();
  });
  for (const field of [textInput, passwordInput]) {
    let before = "";
    let compositionValue = "";
    let compositionHasInput = false;
    let compositionRangeSent = false;
    on(field, "select", () => {
      if (
        field !== input ||
        composing ||
        session === null ||
        field === passwordInput
      )
        return;
      const bytes = (text) => new TextEncoder().encode(text).length;
      const start = bytes(field.value.slice(0, field.selectionStart));
      const end = bytes(field.value.slice(0, field.selectionEnd));
      const backward = field.selectionDirection === "backward";
      emit({
        kind: "selection",
        anchor: backward ? end : start,
        focus: backward ? start : end,
      });
    });
    on(field, "compositionstart", () => {
      if (field === input) {
        composing = true;
        compositionSession = session;
        compositionValue = field === passwordInput ? "" : field.value;
        compositionHasInput = false;
        compositionRangeSent = false;
      }
    });
    on(field, "compositionupdate", (event) => {
      if (field === input && composing && compositionSession === session)
        emit({ kind: "preedit", text: event.data || "" });
    });
    on(field, "compositionend", (event) => {
      if (field !== input || !composing || compositionSession !== session)
        return;
      composing = false;
      compositionSession = null;
      if (
        !compositionHasInput &&
        compositionValue &&
        event.data === compositionValue &&
        field.value === compositionValue
      ) {
        emit({ kind: "cancel" });
      } else if (event.data) emit({ kind: "commit", text: event.data });
      else emit({ kind: "cancel" });
      compositionValue = "";
      field.value = "";
      before = "";
    });
    on(field, "beforeinput", (event) => {
      if (field !== input) return;
      before = field.value;
      if (composing || event.isComposing) {
        compositionHasInput = true;
        if (!compositionRangeSent && field !== passwordInput) {
          const bytes = (text) => new TextEncoder().encode(text).length;
          emit({
            kind: "selection",
            anchor: bytes(field.value.slice(0, field.selectionStart)),
            focus: bytes(field.value.slice(0, field.selectionEnd)),
          });
          compositionRangeSent = true;
        }
        return;
      }
      if (event.cancelable === false) {
        if (
          field === passwordInput &&
          event.inputType === "deleteContentBackward"
        )
          emit({ kind: "backspace" });
        if (
          field === passwordInput &&
          event.inputType === "deleteContentForward"
        )
          emit({ kind: "delete" });
        return;
      }
      switch (event.inputType) {
        case "insertText":
        case "insertFromPaste":
          if (event.data != null) {
            event.preventDefault();
            emit({ kind: "commit", text: event.data });
          }
          break;
        case "deleteContentBackward":
          event.preventDefault();
          emit({ kind: "backspace" });
          break;
        case "deleteContentForward":
          event.preventDefault();
          emit({ kind: "delete" });
          break;
        case "insertLineBreak":
        case "insertParagraph":
          event.preventDefault();
          emit({ kind: "submit" });
          break;
      }
    });
    on(field, "input", (event) => {
      if (
        field !== input ||
        composing ||
        event.isComposing ||
        event.inputType === "insertFromComposition" ||
        field.value === before
      )
        return;
      if (field === passwordInput) {
        emit({ kind: "commit", text: field.value });
        field.value = "";
        before = "";
        return;
      }
      let start = 0;
      while (
        start < before.length &&
        start < field.value.length &&
        before[start] === field.value[start]
      )
        start++;
      if (start > 0 && /[\uDC00-\uDFFF]/.test(before[start])) start--;
      let end = before.length,
        nextEnd = field.value.length;
      while (
        end > start &&
        nextEnd > start &&
        before[end - 1] === field.value[nextEnd - 1]
      ) {
        end--;
        nextEnd--;
      }
      if (end < before.length && /[\uDC00-\uDFFF]/.test(before[end])) {
        end++;
        nextEnd++;
      }
      const bytes = (text) => new TextEncoder().encode(text).length;
      emit({
        kind: "replace",
        start: bytes(before.slice(0, start)),
        end: bytes(before.slice(0, end)),
        text: field.value.slice(start, nextEnd),
      });
    });
  }
  function update(state) {
    if (!state) {
      session = activation = null;
      composing = false;
      input.blur();
      input.value = "";
      return;
    }
    const next = state.purpose === "password" ? passwordInput : textInput;
    const switchedField = next !== input;
    if (switchedField) {
      input.blur();
      input.value = "";
      input = next;
    }
    const changed = session !== state.session;
    const shouldFocus =
      changed || switchedField || activation !== state.activation;
    session = state.session;
    activation = state.activation;
    if (changed) {
      input.value = "";
      composing = false;
    }
    input.inputMode =
      state.inputMode ||
      (state.purpose === "number"
        ? "decimal"
        : state.purpose === "email"
          ? "email"
          : state.purpose === "url"
            ? "url"
            : state.purpose === "tel"
              ? "tel"
              : "text");
    input.enterKeyHint =
      state.enterKeyHint || (state.multiline ? "enter" : "done");
    if (!composing && state.purpose !== "password") {
      const value = state.text || "";
      if (input.value !== value) input.value = value;
      const utf16 = (offset) => {
        let bytes = 0,
          index = 0;
        for (const char of value) {
          if (bytes >= offset) break;
          bytes += new TextEncoder().encode(char).length;
          index += char.length;
        }
        return index;
      };
      const anchor = utf16(state.anchor || 0),
        focus = utf16(state.focus || 0);
      if (
        input.selectionStart !== Math.min(anchor, focus) ||
        input.selectionEnd !== Math.max(anchor, focus) ||
        (anchor !== focus &&
          input.selectionDirection !==
            (anchor > focus ? "backward" : "forward"))
      ) {
        input.setSelectionRange(
          Math.min(anchor, focus),
          Math.max(anchor, focus),
          anchor > focus ? "backward" : "forward",
        );
      }
    }
    const rect = canvas.getBoundingClientRect();
    input.style.left = `${rect.left + (state.caret.x * rect.width) / state.width}px`;
    input.style.top = `${rect.top + (state.caret.y * rect.height) / state.height}px`;
    if (shouldFocus) input.focus({ preventScroll: true });
  }
  function geometry() {
    if (session === null) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const keyboard = navigator.virtualKeyboard?.boundingRect;
    if (keyboard && keyboard.width > 0 && keyboard.height > 0) {
      const left = Math.max(rect.left, keyboard.left);
      const top = Math.max(rect.top, keyboard.top);
      const right = Math.min(rect.right, keyboard.right);
      const bottom = Math.min(rect.bottom, keyboard.bottom);
      if (right <= left || bottom <= top) return null;
      return {
        x: (left - rect.left) / rect.width,
        y: (top - rect.top) / rect.height,
        width: (right - left) / rect.width,
        height: (bottom - top) / rect.height,
      };
    }
    const viewport = window.visualViewport;
    if (!viewport || viewport.scale !== 1) return null;
    const visible = {
      left: viewport.offsetLeft,
      top: viewport.offsetTop,
      right: viewport.offsetLeft + viewport.width,
      bottom: viewport.offsetTop + viewport.height,
    };
    const overlap = keyboardOcclusion(rect, visible);
    return (
      overlap && {
        x: overlap.x / rect.width,
        y: overlap.y / rect.height,
        width: overlap.width / rect.width,
        height: overlap.height / rect.height,
      }
    );
  }
  return {
    update,
    geometry,
    dispose() {
      session = null;
      textInput.value = "";
      passwordInput.value = "";
      for (const remove of listeners) remove();
      listeners.length = 0;
      textInput.remove();
      passwordInput.remove();
    },
  };
}

// Both rectangles use CSS pixels in the same browser viewport coordinates.
export function keyboardOcclusion(surface, visible) {
  const left = Math.max(surface.left, visible.left);
  const right = Math.min(surface.right, visible.right);
  const bottom = Math.min(surface.bottom, visible.bottom);
  if (right <= left || bottom >= surface.bottom) return null;
  const top = Math.max(bottom, surface.top);
  return {
    x: left - surface.left,
    y: top - surface.top,
    width: right - left,
    height: surface.bottom - top,
  };
}
