use super::*;
use crate::events::{PointerButtons, PointerKind, PointerPhase};
use serde_json::json;
use tokio::sync::mpsc;

#[test]
fn pointer_dispatch_propagates_and_reports_cancellation_consumption() {
    let doc = Rc::new(RefCell::new(BaseDocument::new(
        blitz_dom::DocumentConfig::default(),
    )));
    let base = Rc::new(RefCell::new(url::Url::parse("file:///test/").unwrap()));
    let js = JsContext::new(Rc::clone(&doc), base).expect("JS context");
    let state = StateHandle::new(json!({}));
    let (tx, _) = mpsc::unbounded_channel();
    let root = doc.borrow().root_node().id;
    js.mount(
        r#"
      export default function App() {
      globalThis.__calls = [];
      const parent = __sol_createElement('div');
      const child = __sol_createElement('button');
      __sol_setProperty(parent, 'onPointerDownCapture', e => __calls.push('capture'));
      __sol_setProperty(parent, 'onPointerDown', e => __calls.push('bubble'));
      __sol_setProperty(child, 'onPointerDown', e => {
        __calls.push('target'); globalThis.__localX = e.localX;
        e.preventDefault(); e.stopPropagation(); e.consume();
      });
      __sol_insertNode(parent, child, null);
      globalThis.__child = child;
      return parent;
      }
    "#,
        root,
        &state,
        None,
        tx,
    )
    .expect("mount bridge");

    let JsNodeId(child) = js.context.with(|ctx| ctx.eval("__child.__solId")).unwrap();
    let result = js.dispatch_pointer_event(
        child,
        "pointerdown",
        PointerEvent {
            id: 7,
            kind: PointerKind::Touch,
            phase: PointerPhase::Down,
            x: 8.0,
            y: 9.0,
            button: None,
            buttons: PointerButtons(1),
            pressure: Some(0.5),
        },
        None,
    );
    assert!(result.result.needs_paint);
    assert!(result.consumed);
    assert!(result.default_prevented);
    let (calls, local_x): (Vec<String>, f32) = js
        .context
        .with(|ctx| (ctx.eval("__calls").unwrap(), ctx.eval("__localX").unwrap()));
    assert_eq!(calls, ["capture", "target"]);
    assert!(local_x.is_finite());
}
