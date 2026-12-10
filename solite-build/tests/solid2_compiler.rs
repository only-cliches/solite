use std::path::Path;

use solite_build::compile_component_source;

#[test]
fn solid2_universal_output_uses_the_solite_runtime() {
    let output = compile_component_source(
        Path::new("app.tsx"),
        r#"import { createSignal } from "solite-runtime";
function App() {
  const [count, setCount] = createSignal(0);
  return <button onClick={() => setCount(count() + 1)}>{count()}</button>;
}
export default App;"#,
    )
    .unwrap();
    assert!(output.contains("from \"solite-runtime\""));
    assert!(output.contains("_$createElement(\"button\""));
    assert!(output.contains("_$insert(_el$, count)"));
}

#[test]
fn solid2_universal_output_compiles_for_lists_and_typescript() {
    let output = compile_component_source(
        Path::new("app.tsx"),
        r#"type Item = { id: number };
function App(props: { items: Item[] }) {
  return <ul><For each={props.items}>{item => <li>{item.id}</li>}</For></ul>;
}"#,
    )
    .unwrap();
    assert!(output.contains("_$For"));
    assert!(output.contains("from \"solite-runtime\""));
    assert!(!output.contains("type Item"));
    assert!(!output.contains("<For"));
}

#[test]
fn solid2_control_flow_components_use_solid2_memos() {
    let output = compile_component_source(
        Path::new("app.tsx"),
        "const view = <Show when={ready()}><span>ready</span></Show>;",
    )
    .unwrap();
    assert!(output.contains("_$memo"), "{output}");
    assert!(output.contains("from \"solite-runtime\""));
}
