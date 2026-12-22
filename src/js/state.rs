use rquickjs::{Ctx, Function, IntoJs, Result as JsResult};

use crate::state::StateHandle;

/// Install the Rust state mirror and seed the JS store.
///
/// - `__sol_state_set(path, value_json)` – called by the JS store when the user
///   mutates state directly in JS; mirrors the value into Rust without re-queuing.
pub(crate) fn install<'js>(ctx: Ctx<'js>, state: &StateHandle) -> JsResult<()> {
    let globals = ctx.globals();

    let state_mirror = state.clone();
    globals.set(
        "__sol_state_set",
        Function::new(
            ctx.clone(),
            move |path: String, value_json: String| -> JsResult<()> {
                let v: serde_json::Value =
                    serde_json::from_str(&value_json).unwrap_or(serde_json::Value::Null);
                state_mirror.mirror_js_write(&path, v);
                Ok(())
            },
        ),
    )?;

    // Initialise the JS store with the current Rust snapshot.
    let snapshot = serde_json::to_string(&state.snapshot()).unwrap_or_else(|_| "{}".into());
    let init_code = format!(
        r#"
        if (typeof __sol_state !== 'undefined' && typeof __sol_state.__init === 'function') {{
            __sol_state.__init({snapshot});
        }}
        "#,
    );
    // Best-effort: if the state object isn't available yet (M1), this is a no-op.
    let _: rquickjs::Value = ctx
        .eval(init_code)
        .unwrap_or(rquickjs::Value::new_null(ctx.clone()));

    Ok(())
}

/// Keep strings (including JSON-looking strings) distinct from structured data.
pub(crate) fn js_value<'js>(
    ctx: &Ctx<'js>,
    value: &serde_json::Value,
) -> JsResult<rquickjs::Value<'js>> {
    use serde_json::Value;
    match value {
        Value::Null => Ok(rquickjs::Value::new_null(ctx.clone())),
        Value::Bool(b) => b.into_js(ctx),
        Value::Number(n) => match n.as_f64() {
            Some(number) => number.into_js(ctx),
            None => ctx.json_parse(n.to_string()),
        },
        Value::String(s) => s.as_str().into_js(ctx),
        Value::Array(_) | Value::Object(_) => ctx.json_parse(value.to_string()),
    }
}
