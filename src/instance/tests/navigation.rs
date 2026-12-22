use super::*;
use crate::NavigationAction::*;

#[test]
fn direction_overrides_wrapping_focus_visibility_and_scrolling() {
    let (mut ui, _) = make_instance_with(
        r#"
        export default function App() {
          const panel = __sol_createElement("div");
          __sol_setProperty(panel,"navGroup","menu");
          __sol_setProperty(panel,"navWrap",true);
          __sol_setProperty(panel,"style","display:block;height:62px;width:96px;overflow-y:auto");
          for (const id of ["first", "second", "last"]) {
            const button = __sol_createElement("button");
            __sol_setProperty(button,"id",id);
            __sol_setProperty(button,"style","display:block;height:44px;width:68px");
            if(id === "first") {
              __sol_setProperty(button,"autofocus",true);
              __sol_setProperty(button,"navDown","last");
            }
            __sol_insertNode(panel,button,null);
          }
          return panel;
        }"#,
        &[],
    );
    let first = ui.focused_element().unwrap().unwrap();
    assert!(ui.dispatch_navigation(Down).unwrap().consumed);
    let last = ui.focused_element().unwrap().unwrap();
    assert_ne!(last, first);
    let panel = ui
        .doc
        .borrow()
        .get_node(last.node_id())
        .unwrap()
        .parent
        .unwrap();
    assert!(ui.doc.borrow().get_node(panel).unwrap().scroll_offset().y > 0.);
    assert!(
        ui.doc
            .borrow()
            .get_node(last.node_id())
            .unwrap()
            .element_state()
            .contains(style_dom::ElementState::FOCUSRING)
    );
    ui.dispatch_navigation(Down).unwrap();
    assert_eq!(ui.focused_element().unwrap(), Some(first));
    ui.dispatch_navigation(Next).unwrap();
    let second = ui.focused_element().unwrap().unwrap();
    assert_ne!(second, first);
    assert_ne!(second, last);
    ui.dispatch_navigation(Down).unwrap();
    assert_eq!(ui.focused_element().unwrap(), Some(last));
    assert!(ui.focus_by_id("first").unwrap().consumed);
    click_at(&mut ui, 12., 12.);
    assert!(
        !ui.doc
            .borrow()
            .get_node(first.node_id())
            .unwrap()
            .element_state()
            .contains(style_dom::ElementState::FOCUSRING)
    );
    ui.blur().unwrap();
    assert_eq!(ui.focused_element().unwrap(), None);
    click_at(&mut ui, 12., 12.);
    assert_eq!(ui.focused_element().unwrap(), Some(first));
    assert!(
        !ui.doc
            .borrow()
            .get_node(first.node_id())
            .unwrap()
            .element_state()
            .contains(style_dom::ElementState::FOCUSRING)
    );
    assert!(ui.focus(second).unwrap().consumed);
    assert_eq!(ui.focused_element().unwrap(), Some(second));
}

#[test]
fn nested_modal_cancel_restores_opener_and_traps_tab() {
    let (mut ui, _) = make_instance_with(
        r#"
        export default function App() {
          const root = __sol_createElement("div");
          function add(parent, id) {
            const button = __sol_createElement("button");
            __sol_setProperty(button,"id",id);
            __sol_setProperty(button,"onClick",() => {
              const dialog = __sol_createElement("div");
              __sol_setProperty(dialog, "modal", true);
              __sol_setProperty(dialog, "autofocus", true);
              __sol_setProperty(dialog, "onCancel", () => __sol_removeNode(parent,dialog));
              add(dialog,id+"-child");
              __sol_insertNode(parent,dialog,null);
            });
            __sol_insertNode(parent,button,null);
          }
          add(root,"open");
          return root;
        }"#,
        &[],
    );
    ui.dispatch_navigation(Next).unwrap();
    let opener = ui.focused_element().unwrap().unwrap();
    ui.dispatch_navigation(Submit).unwrap();
    let dialog = ui.focused_element().unwrap().unwrap();
    assert_ne!(dialog, opener);
    assert!(!ui.focus(opener).unwrap().consumed);
    ui.dispatch_key_down(type_key("Tab")).unwrap();
    assert_eq!(ui.focused_element().unwrap(), Some(dialog));
    ui.dispatch_navigation(Submit).unwrap();
    assert_ne!(ui.focused_element().unwrap(), Some(dialog));
    assert!(ui.dispatch_navigation(Cancel).unwrap().consumed);
    assert_eq!(ui.focused_element().unwrap(), Some(dialog));
    ui.dispatch_navigation(Cancel).unwrap();
    assert_eq!(ui.focused_element().unwrap(), Some(opener));
}

#[test]
fn controller_adjusts_controls_before_moving_focus() {
    let (mut ui, _) = make_instance_with(
        r#"
        export default function App() {
            const root = __sol_createElement("div");
            for (const type of ["range","checkbox"]) {
                const input = __sol_createElement("input");
                __sol_setProperty(input, "type", type);
                __sol_setProperty(input, "style", "display:block;width:60px;height:28px");
                __sol_setProperty(input, "value", "40");
                __sol_setProperty(input, "onInput", e => { state[type] = type === "range" ? e.value : e.checked; });
                __sol_insertNode(root,input,null);
            }
            return root;
        }"#,
        &[],
    );
    ui.dispatch_navigation(Next).unwrap();
    let slider = ui.focused_element().unwrap();
    ui.dispatch_navigation(Right).unwrap();
    assert_eq!(ui.state().get("range"), Some(json!("41")));
    assert_eq!(ui.focused_element().unwrap(), slider);
    ui.dispatch_navigation(Down).unwrap();
    ui.dispatch_navigation(Submit).unwrap();
    assert_eq!(ui.state().get("checkbox"), Some(json!(true)));
}
