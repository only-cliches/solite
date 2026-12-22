use super::*;

fn evaluate(ui: &Instance, source: &str) -> Value {
    let mut output = Value::Null;
    ui.js.context_with(|ctx| {
        let json = ctx
            .eval::<String, _>(format!("JSON.stringify({source})"))
            .unwrap_or_else(|e| panic!("{source}: {e} {:?}", ctx.catch()));
        output = serde_json::from_str(&json).unwrap();
    });
    output
}

fn counts(ui: &Instance) -> (usize, usize, i64) {
    let mut mounted = 0;
    ui.doc.borrow().visit(|_, _| mounted += 1);
    (mounted, ui.js.handlers.borrow().len(), ui.js.heap_bytes())
}

fn collection(component: &str, size: usize, options: &str) -> Instance {
    let source = format!(
        r#"
        import {{ {component}, createElement, createSignal, flush }} from "solite-runtime";
        export default function App() {{
            const [items,update] = createSignal(Array.from({{length:{size}}},(_,i)=>i));
            globalThis.change = update;
            globalThis.flush = flush;
            globalThis.view = {component}({{
                items, key: n=>n, overscan:1, style:{{width:"100px",height:"100px"}},
                onVirtualHandle: handle=>globalThis.api = handle,
                children:n=>createElement("div", {{style:"height:20px;", onClick:()=>state.selected=n}}, String(n)),
                {options}
            }});
            return view;
        }}
    "#
    );
    let (mut ui, _) = make_instance_with(&source, &[]);
    ui.resolve_layout();
    ui
}

#[test]
fn measured_handles_observe_scroll_and_keep_viewport_origin() {
    let (mut ui, _) = make_instance_with(
        r#"
        import { createElement } from "solite-runtime";
        export default function App(){
            globalThis.box=createElement('div',{style:'display:block;width:80px;height:65px;overflow:scroll'},
                createElement('div',{style:'width:300px;height:420px'}));
            globalThis.updates=0;
            globalThis.unsubscribe=box.observeLayout(()=>updates++);
            return box;
        }
    "#,
        &[],
    );
    ui.resolve_layout();
    assert_eq!(
        evaluate(
            &ui,
            "[box.clientWidth,box.clientHeight,box.scrollWidth,box.scrollHeight]"
        ),
        json!([80, 65, 300, 420])
    );
    let origin = evaluate(&ui, "box.getBoundingClientRect()");
    evaluate(&ui, "(box.scrollTo(17,34),true)");
    ui.resolve_layout();
    assert_eq!(evaluate(&ui, "box.getBoundingClientRect()"), origin);
    assert_eq!(
        evaluate(&ui, "[box.scrollLeft,box.scrollTop,updates]"),
        json!([17, 34, 2])
    );
    evaluate(&ui, "(unsubscribe(),box.scrollTo(0,0),true)");
    ui.resolve_layout();
    assert_eq!(evaluate(&ui, "updates"), json!(2));
}

#[test]
fn virtual_list_100k_bounded_and_navigates_across_windows() {
    let mut ui = collection("VirtualList", 100_000, "itemHeight:20");
    let start = counts(&ui);
    eprintln!("100k list mounted, handlers, JS bytes {start:?}");
    assert!((12..50).contains(&start.0), "{start:?}");
    assert_eq!(evaluate(&ui, "view.scrollHeight"), json!(2_000_000));
    for index in [40, 99990, 500, 85000, 2040, 70_000, 60_000, 99999] {
        evaluate(
            &ui,
            &format!("(api.scrollToKey({index},'start'),flush(),true)"),
        );
        ui.resolve_layout();
        assert_eq!(
            evaluate(&ui, &format!("!!api.getItemNode({index})")),
            json!(true)
        );
        let (nodes, handlers, _) = counts(&ui);
        assert!(nodes < 50 && handlers < 150, "{nodes} {handlers}");
    }
    eprintln!("list after jumps {:?}", counts(&ui));
    assert_eq!(evaluate(&ui, "view.scrollTop"), json!(1_999_900));
    evaluate(&ui, "(api.focusIndex(99994),flush(),true)");
    ui.resolve_layout();
    let id = evaluate(&ui, "api.getItemNode(99994).__solId");
    assert_eq!(json!(ui.focused_node_id.map(NodeId::as_u64)), id);
    assert!(
        ui.dispatch_navigation(crate::NavigationAction::Up)
            .unwrap()
            .consumed
    );
    ui.resolve_layout();
    assert_eq!(
        json!(ui.focused_node_id.map(NodeId::as_u64)),
        evaluate(&ui, "api.getItemNode(99993).__solId")
    );
    assert!(ui.dispatch_key_down(type_key("ArrowUp")).unwrap().consumed);
    ui.resolve_layout();
    assert_eq!(
        json!(ui.focused_node_id.map(NodeId::as_u64)),
        evaluate(&ui, "api.getItemNode(99992).__solId")
    );
    evaluate(&ui, "(api.scrollToIndex(0),flush(),true)");
    ui.resolve_layout();
    assert_eq!(evaluate(&ui, "!!api.getItemNode(99992)"), json!(true));
    ui.blur().unwrap();
    ui.resolve_layout();
    assert_eq!(evaluate(&ui, "!!api.getItemNode(99992)"), json!(false));
}

#[test]
fn inventory_grid_10k_uses_viewport_width() {
    let mut ui = collection("VirtualGrid", 10_000, "cellWidth:25,cellHeight:20");
    let start = counts(&ui);
    eprintln!("10k grid mounted, handlers, JS bytes {start:?}");
    assert!((24..120).contains(&start.0), "{start:?}");
    assert_eq!(evaluate(&ui, "view.scrollHeight"), json!(50_000));
    evaluate(&ui, "(api.scrollToIndex(9999),flush(),true)");
    ui.resolve_layout();
    assert_eq!(evaluate(&ui, "!!api.getItemNode(9999)"), json!(true));
    let after = counts(&ui);
    eprintln!("grid after jump {after:?}");
    assert!(after.0 < 120 && after.1 < 500);
}

#[test]
fn measured_list_retains_logical_anchor_after_insert() {
    let mut ui = collection("VirtualList", 100, "estimatedItemHeight:20");
    evaluate(&ui, "(api.scrollToIndex(40,'start'),flush(),true)");
    ui.resolve_layout();
    let before = evaluate(&ui, "api.getItemNode(40).getBoundingClientRect().y");
    evaluate(&ui, "(change(previous=>[-1,...previous]),flush(),true)");
    ui.resolve_layout();
    assert_eq!(
        evaluate(&ui, "api.getItemNode(41).getBoundingClientRect().y"),
        before
    );
    assert_eq!(evaluate(&ui, "view.scrollTop"), json!(820));
}

#[test]
fn virtual_row_retains_capture_until_release() {
    let mut ui = collection(
        "VirtualList",
        100,
        "itemHeight:20,itemProps:n=>({onPointerDown:e=>e.setPointerCapture(),onPointerUp:e=>state.up=n})",
    );
    let handle = ui.hit_test(10., 10.).unwrap().unwrap();
    ui.dispatch_mouse(
        10.,
        10.,
        MouseEvent::Down {
            x: 10.,
            y: 10.,
            button: MouseButton::Left,
        },
    )
    .unwrap();
    assert!(ui.has_pointer_capture(crate::PointerEvent::MOUSE_ID));
    ui.resolve_layout();
    evaluate(&ui, "(api.scrollToIndex(80),flush(),true)");
    ui.resolve_layout();
    assert!(ui.is_element_valid(handle));
    assert!(ui.has_pointer_capture(crate::PointerEvent::MOUSE_ID));
    ui.dispatch_mouse(
        10.,
        10.,
        MouseEvent::Up {
            x: 10.,
            y: 10.,
            button: MouseButton::Left,
        },
    )
    .unwrap();
    ui.resolve_layout();
    assert_eq!(ui.state().get("up"), Some(json!(0)));
    assert!(!ui.has_pointer_capture(crate::PointerEvent::MOUSE_ID));
    ui.blur().unwrap();
    ui.resolve_layout();
    assert!(
        !ui.is_element_valid(handle),
        "{}",
        evaluate(
            &ui,
            "[view.scrollTop,api.getRenderedRange(),!!api.getItemNode(0)]"
        )
    );
}

#[test]
fn virtual_row_measurement_updates_prefix_and_preserves_scroll() {
    let mut ui = collection(
        "VirtualList",
        100,
        "estimatedItemHeight:20,children:n=>createElement('div',{style:'height:20px'})",
    );
    evaluate(&ui, "(api.scrollToIndex(40,'start'),flush(),true)");
    ui.resolve_layout();
    let before = evaluate(&ui, "api.getItemNode(40).getBoundingClientRect().y");
    evaluate(
        &ui,
        "(__sol_setProperty(__sol_getFirstChild(api.getItemNode(39)),'style','height:44px'),true)",
    );
    ui.resolve_layout();
    assert_eq!(
        evaluate(&ui, "api.getItemNode(40).getBoundingClientRect().y"),
        before
    );
    assert_eq!(
        evaluate(&ui, "api.getItemNode(39).getBoundingClientRect().height"),
        json!(44)
    );
    assert_eq!(evaluate(&ui, "view.scrollTop"), json!(824));
}

#[cfg(feature = "jsx-compiler")]
#[test]
fn collection_tsx_renders_the_function_child() {
    let compiled=crate::compile_component_source(std::path::Path::new("collection.tsx"),r#"
        import { VirtualList } from "solite-runtime";
        export default function App() {
            const players=Array.from({length:50},(_,id)=>({id}));
            return <VirtualList items={players} itemHeight={20} key={p=>p.id} style="width:100px;height:100px">
              {p=><button style="width:90px;height:20px" onClick={()=>state.selected=p.id}>{p.id}</button>}
            </VirtualList>;
        }
    "#).unwrap();
    let (mut ui, _) = make_instance_with(&compiled, &[]);
    ui.resolve_layout();
    click_at(&mut ui, 10., 10.);
    assert_eq!(ui.state().get("selected"), Some(json!(0)), "{compiled}");
}
