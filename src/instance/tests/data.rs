use super::*;
use crate::NavigationAction;

fn roles(ui: &Instance, role: &str) -> Vec<usize> {
    let mut ids = vec![];
    ui.doc.borrow().visit(|id, n| {
        if n.attr(LocalName::from("role")) == Some(role) {
            ids.push(id)
        }
    });
    ids
}
fn attribute(ui: &Instance, id: usize, key: &str) -> Option<String> {
    ui.doc
        .borrow()
        .get_node(id)
        .unwrap()
        .attr(LocalName::from(key))
        .map(str::to_owned)
}
fn focus_node(ui: &mut Instance, id: usize) {
    ui.js
        .eval_test_code(&format!("__sol_requestFocus({id},true)"));
    assert_eq!(ui.focused_element().unwrap().unwrap().node_id(), id);
}
fn settle_data(ui: &mut Instance) {
    for _ in 0..3 {
        ui.tick();
        ui.resolve_layout();
    }
}

#[test]
fn tree_lazy_expansion_selection_and_keyboard_traversal() {
    let (mut ui, _) = make_instance_with(
        r#"
        import {TreeView} from "solite-runtime";
        export default function App() {
            return TreeView({
                items:[{id:0}],getKey:n=>n.id,hasChildren:n=>n.id===0,label:n=>'file'+n.id,
                loadChildren:async node=>{state.loads=(state.loads||0)+1;return Array.from({length:10000},(_,i)=>({id:i+1}))},
                onSelectionChange: keys=>state.chosen=keys, rowHeight:20, style:{height:"100px",width:"100px"}
            });
        }
    "#,
        &[],
    );
    settle_data(&mut ui);
    let root = roles(&ui, "treeitem")[0];
    assert_eq!(
        attribute(&ui, root, "aria-expanded").as_deref(),
        Some("false")
    );
    focus_node(&mut ui, root);
    ui.dispatch_navigation(NavigationAction::Right).unwrap();
    settle_data(&mut ui);
    assert_eq!(ui.state().get("loads"), Some(json!(1)));
    let rows = roles(&ui, "treeitem");
    assert!((3..24).contains(&rows.len()), "{}", rows.len());
    assert_eq!(
        attribute(&ui, rows[0], "aria-expanded").as_deref(),
        Some("true")
    );
    assert_eq!(attribute(&ui, rows[1], "aria-level").as_deref(), Some("2"));
    ui.dispatch_key_down(type_key("ArrowDown")).unwrap();
    settle_data(&mut ui);
    ui.dispatch_key_down(type_key("Enter")).unwrap();
    settle_data(&mut ui);
    assert_eq!(ui.state().get("chosen"), Some(json!([1])));
    ui.dispatch_key_down(type_key("ArrowLeft")).unwrap();
    settle_data(&mut ui);
    ui.dispatch_key_down(type_key("ArrowLeft")).unwrap();
    settle_data(&mut ui);
    assert_eq!(roles(&ui, "treeitem").len(), 1);
    ui.dispatch_key_down(type_key("ArrowRight")).unwrap();
    settle_data(&mut ui);
    assert_eq!(ui.state().get("loads"), Some(json!(1)));
    let rows = roles(&ui, "treeitem");
    assert_eq!(
        attribute(&ui, rows[1], "aria-selected").as_deref(),
        Some("true")
    );
    #[cfg(feature = "a11y")]
    {
        let tree = ui.accessibility_tree();
        let row = &tree
            .nodes
            .iter()
            .find(|(id, _)| id.0 == rows[1] as u64)
            .unwrap()
            .1;
        assert_eq!(row.role(), accesskit::Role::TreeItem);
        assert_eq!(row.level(), Some(2));
        assert_eq!(row.is_selected(), Some(true));
    }
}

#[test]
fn grid_sort_resize_filter_and_selection_use_stable_keys() {
    let (mut ui, _) = make_instance_with(
        r#"
        import {DataGrid,createSignal,flush} from "solite-runtime";
        export default function App() {
            const [query,filter]=createSignal("");
            globalThis.filter=q=>{filter(q);flush()};
            return DataGrid({
                rows:Array.from({length:10000},(_,index)=>({id:10000-index})),rowKey:r=>r.id,
                columns:[{title:"Rank",key:"id",sortable:true,width:80},{title:"Name",key:"name",render:r=>"Racer "+r.id}],
                onSelectionChange:keys=>state.chosen=keys, onSortChange:s=>state.sort=s,
                onColumnResize:(key,w)=>state.width=w,
                filterText:query,filterable:false,filterRow:(r,q)=>String(r.id)===q,
                style:{width:"100px",height:"100px"},rowHeight:20,headerHeight:20
            });
        }
    "#,
        &[],
    );
    settle_data(&mut ui);
    assert!((2..20).contains(&roles(&ui, "row").len()));
    let header = roles(&ui, "columnheader")[0];
    focus_node(&mut ui, header);
    ui.dispatch_key_down(type_key("Enter")).unwrap();
    settle_data(&mut ui);
    assert_eq!(
        ui.state().get("sort"),
        Some(json!({"key":"id","direction":"asc"}))
    );
    let separator = roles(&ui, "separator")[0];
    focus_node(&mut ui, separator);
    ui.dispatch_key_down(type_key("ArrowRight")).unwrap();
    settle_data(&mut ui);
    assert_eq!(ui.state().get("width"), Some(json!(88)));
    ui.js.eval_test_code("filter('73')");
    settle_data(&mut ui);
    let rows = roles(&ui, "row");
    assert_eq!(rows.len(), 2);
    focus_node(&mut ui, rows[1]);
    ui.dispatch_key_down(type_key("Enter")).unwrap();
    settle_data(&mut ui);
    assert_eq!(ui.state().get("chosen"), Some(json!([73])));
    ui.js.eval_test_code("filter('')");
    settle_data(&mut ui);
    let selected = roles(&ui, "row")
        .into_iter()
        .find(|&id| attribute(&ui, id, "aria-selected").as_deref() == Some("true"))
        .unwrap();
    assert_eq!(
        attribute(&ui, selected, "aria-rowindex").as_deref(),
        Some("74")
    );
    #[cfg(feature = "a11y")]
    {
        let tree = ui.accessibility_tree();
        let grid = &tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Grid)
            .unwrap()
            .1;
        assert_eq!(grid.row_count(), Some(10001));
        let row = &tree
            .nodes
            .iter()
            .find(|(id, _)| id.0 == selected as u64)
            .unwrap()
            .1;
        assert_eq!(row.row_index(), Some(73));
        assert_eq!(row.is_selected(), Some(true));
    }
}

#[test]
fn grid_pointer_multiselection_leaves_editable_cells_in_control() {
    let (mut ui, _) = make_instance_with(
        r#"
        import {DataGrid,createElement} from "solite-runtime";
        export default function App(){
            return DataGrid({
                rows:[{id:7},{id:8}], rowKey:r=>r.id, multiple:true, filterable:false,
                columns:[{key:"id",title:"ID",width:48},{key:"edit",title:"Edit",width:50,interactive:true,
                    render:r=>createElement("input",{style:"width:26px;height:16px",value:String(r.id),onInput:e=>state.text=e.value})}],
                style:{width:"100px",height:"100px"},headerHeight:20,rowHeight:32,
                onSelectionChange:keys=>state.chosen=keys
            })
        }
    "#,
        &[],
    );
    settle_data(&mut ui);
    click_at(&mut ui, 20., 36.);
    click_at(&mut ui, 20., 68.);
    settle_data(&mut ui);
    assert_eq!(ui.state().get("chosen"), Some(json!([7, 8])));
    let mut fields = vec![];
    ui.doc.borrow().visit(|id, n| {
        if n.element_data()
            .is_some_and(|e| e.name.local.as_ref() == "input")
        {
            fields.push(id)
        }
    });
    let id = fields[0];
    let rect = ui.doc.borrow().get_client_bounding_rect(id).unwrap();
    let (x, y) = (
        (rect.x + rect.width / 2.) as f32,
        (rect.y + rect.height / 2.) as f32,
    );
    click_at(&mut ui, x, y);
    assert_eq!(
        ui.focused_node_id,
        Some(id),
        "input at {x} {y}, expected {:?}",
        id
    );
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    ui.dispatch_key_down(type_key("x")).unwrap();
    ui.dispatch_key_down(type_key("Enter")).unwrap();
    settle_data(&mut ui);
    assert_eq!(ui.state().get("text"), Some(json!("x")));
    assert_eq!(ui.state().get("chosen"), Some(json!([7, 8])));
}
