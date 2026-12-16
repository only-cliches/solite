use super::*;
use crate::{Clipboard, TextInputEvent::*, TextInputPurpose};
use blitz_traits::shell::{ClipboardError, ShellProvider};
use std::sync::Mutex;

fn field(tag: &str, props: &str) -> (Instance, usize) {
    let (mut ui, _) = make_instance_with(
        &format!(
            r#"
        export default function App() {{
            const el = __sol_createElement("{tag}");
            const props = {{autofocus:true, style:"display:block;box-sizing:border-box;width:90px;height:38px;font-size:14px;padding:2px;",
                onInput: e => state.last = e.value, onSubmit: () => state.submitted = true, {props}}};
            for (const [name, value] of Object.entries(props)) __sol_setProperty(el,name,value);
            return el;
        }}"#
        ),
        &[],
    );
    let id = ui.focused_element().unwrap().unwrap().node_id();
    (ui, id)
}

#[test]
fn composition_is_transient_and_replaces_selected_graphemes_once() {
    let (mut ui, id) = field("textarea", "defaultValue:'a👩🏽‍🚀b', rows:3");
    let end = "a👩🏽‍🚀".len();
    ui.dispatch_text_input(SetSelection {
        anchor: 1,
        focus: end,
    })
    .unwrap();
    for _ in 0..2 {
        let r = ui
            .dispatch_text_input(Preedit {
                text: "に".into(),
                cursor: Some((3, 3)),
            })
            .unwrap();
        assert!(r.consumed && r.needs_paint);
        let s = ui.text_input_state().unwrap().unwrap();
        assert!(s.composing);
        assert_eq!((s.anchor, s.focus), (1, end));
        assert_eq!(s.surrounding_text, "a👩🏽‍🚀b");
        assert_eq!(s.purpose, TextInputPurpose::Multiline);
        assert!(s.caret.height > 0.);
        assert!(
            ui.doc
                .borrow()
                .get_node(id)
                .unwrap()
                .element_data()
                .unwrap()
                .text_input_data()
                .unwrap()
                .editor
                .raw_compose()
                .is_some()
        );
        ui.dispatch_text_input(Cancel).unwrap();
        assert!(!ui.text_input_state().unwrap().unwrap().composing);
    }
    ui.dispatch_text_input(Commit("日本".into())).unwrap();
    assert_eq!(ui.input_value(id).unwrap(), "a日本b");
    assert_eq!(ui.state().get("last"), Some(json!("a日本b")));
    ui.dispatch_text_input(DeleteSurrounding {
        before: 1,
        after: 1,
    })
    .unwrap();
    assert_eq!(ui.input_value(id).unwrap(), "a日");
    ui.dispatch_key_down(ctrl_key("z")).unwrap();
    ui.dispatch_key_down(type_key("Enter")).unwrap();
    assert_eq!(ui.input_value(id).unwrap(), "a日本\nb");
}

#[derive(Default)]
struct MemoryClipboard(Mutex<String>);
impl Clipboard for MemoryClipboard {
    fn read_text(&self) -> Option<String> {
        Some(self.0.lock().unwrap().clone())
    }
    fn write_text(&self, text: &str) {
        *self.0.lock().unwrap() = text.to_owned();
    }
}

impl ShellProvider for MemoryClipboard {
    fn get_clipboard_text(&self) -> Result<String, ClipboardError> {
        self.read_text().ok_or(ClipboardError)
    }

    fn set_clipboard_text(&self, text: String) -> Result<(), ClipboardError> {
        self.write_text(&text);
        Ok(())
    }
}

fn right_click(ui: &mut Instance, x: f32, y: f32) -> crate::InputResult {
    let button = MouseButton::Right;
    ui.dispatch_mouse(x, y, MouseEvent::Down { x, y, button })
        .unwrap();
    ui.dispatch_mouse(x, y, MouseEvent::Up { x, y, button })
        .unwrap()
}

#[test]
fn shell_clipboard_handles_shortcuts_and_context_menu() {
    let clipboard = Arc::new(MemoryClipboard::default());
    let (mut ui, id) = field("textarea", "defaultValue:'copy me'");
    ui.resize(220, 160);
    ui.set_shell_provider(clipboard.clone());
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    ui.dispatch_key_down(ctrl_key("c")).unwrap();
    assert_eq!(clipboard.read_text().as_deref(), Some("copy me"));

    clipboard.write_text("previous clipboard");
    let menu_pixel = (130 + 110 * 220) * 4;
    let before = ui.read_pixels()[menu_pixel..menu_pixel + 4].to_vec();
    let opened = right_click(&mut ui, 12., 18.);
    assert!(opened.consumed && opened.needs_paint);
    assert_ne!(ui.read_pixels()[menu_pixel..menu_pixel + 4], before);
    assert_eq!(ui.hit_test(130., 110.).unwrap().unwrap().node_id(), id);
    assert_eq!(
        ui.js.inputs.borrow()[&id].selected_text().as_deref(),
        Some("copy me")
    );

    click_at(&mut ui, 24., 63.); // Copy
    assert_eq!(clipboard.read_text().as_deref(), Some("copy me"));
    assert!(ui.editor_menu.is_none());
    assert_eq!(ui.state().get("last"), None);

    clipboard.write_text("pasted\ntext");
    right_click(&mut ui, 12., 18.);
    click_at(&mut ui, 24., 93.); // Paste
    assert_eq!(ui.input_value(id).as_deref(), Some("pasted\ntext"));
    assert_eq!(ui.state().get("last"), Some(json!("pasted\ntext")));
    ui.dispatch_key_down(ctrl_key("z")).unwrap();
    assert_eq!(ui.input_value(id).as_deref(), Some("copy me"));

    right_click(&mut ui, 12., 18.);
    ui.dispatch_key_down(type_key("ArrowDown")).unwrap();
    ui.dispatch_key_down(type_key("Enter")).unwrap(); // Cut
    assert_eq!(clipboard.read_text().as_deref(), Some("copy me"));
    assert_eq!(ui.input_value(id).as_deref(), Some(""));
}

#[test]
fn clipboard_menu_respects_passwords_and_contextmenu_cancellation() {
    let clipboard = Arc::new(MemoryClipboard::default());
    clipboard.write_text("existing clipboard");
    let (mut ui, id) = field("input", "type:'password', defaultValue:'secret'");
    ui.resize(220, 160);
    ui.set_clipboard(Some(clipboard.clone()));
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    right_click(&mut ui, 12., 18.);
    click_at(&mut ui, 24., 33.); // Disabled Cut
    click_at(&mut ui, 24., 63.); // Disabled Copy
    assert_eq!(clipboard.read_text().as_deref(), Some("existing clipboard"));
    assert_eq!(ui.input_value(id).as_deref(), Some("secret"));
    ui.dispatch_key_down(type_key("Escape")).unwrap();
    assert!(ui.editor_menu.is_none());

    ui.js.eval_test_code(&format!(
        "__sol_setProperty({id}, 'onContextMenu', event => {{ state.prevented = true; event.preventDefault(); }})"
    ));
    right_click(&mut ui, 12., 18.);
    assert_eq!(ui.state().get("prevented"), Some(json!(true)));
    assert!(ui.editor_menu.is_none());
}

#[test]
fn cut_keeps_text_when_the_shell_clipboard_is_unavailable() {
    let (mut ui, id) = field("input", "defaultValue:'keep me'");
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    ui.dispatch_key_down(ctrl_key("x")).unwrap();
    assert_eq!(ui.input_value(id).as_deref(), Some("keep me"));
}

#[test]
fn host_context_menu_targets_the_original_focused_editor() {
    use crate::TextEditAction;

    let clipboard = Arc::new(MemoryClipboard::default());
    clipboard.write_text("from system menu");
    let (mut ui, id) = field("input", "defaultValue:'replace me'");
    ui.set_clipboard(Some(clipboard));
    ui.set_host_text_context_menu(true);
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    assert!(right_click(&mut ui, 12., 18.).consumed);
    assert!(ui.editor_menu.is_none());
    let menu = ui.take_text_context_menu().unwrap().unwrap();
    assert_eq!(menu.position, [12., 18.]);
    assert!(menu.items().contains(&(TextEditAction::Paste, true)));
    ui.activate_text_context_menu(menu, TextEditAction::Paste)
        .unwrap();
    assert_eq!(ui.input_value(id).as_deref(), Some("from system menu"));

    right_click(&mut ui, 12., 18.);
    let menu = ui.take_text_context_menu().unwrap().unwrap();
    ui.blur().unwrap();
    assert!(
        !ui.activate_text_context_menu(menu, TextEditAction::Paste)
            .unwrap()
            .consumed
    );
    assert_eq!(ui.input_value(id).as_deref(), Some("from system menu"));
}

#[test]
fn clipboard_limits_undo_submission_and_redaction() {
    let clip = Arc::new(MemoryClipboard::default());
    let (mut ui, id) = field("input", "type:'search', maxLength:3");
    ui.set_clipboard(Some(clip.clone()));
    for key in ["a", "b", "c", "d"] {
        ui.dispatch_key_down(type_key(key)).unwrap();
    }
    assert_eq!(ui.input_value(id).unwrap(), "abc");
    ui.dispatch_key_down(ctrl_key("z")).unwrap();
    assert_eq!(ui.input_value(id).unwrap(), "");
    ui.dispatch_key_down(ctrl_shift_key("z")).unwrap();
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    ui.dispatch_key_down(ctrl_key("x")).unwrap();
    assert_eq!(clip.read_text().unwrap(), "abc");
    assert_eq!(ui.input_value(id).unwrap(), "");
    clip.write_text("e\u{301}\n🚀🛸Z");
    ui.dispatch_key_down(ctrl_key("v")).unwrap();
    assert_eq!(ui.input_value(id).unwrap(), "e\u{301}🚀🛸");
    ui.dispatch_key_down(type_key("Enter")).unwrap();
    assert_eq!(ui.state().get("submitted"), Some(json!(true)));
    assert_eq!(
        ui.text_input_state().unwrap().unwrap().purpose,
        TextInputPurpose::Search
    );
    ui.js
        .eval_test_code(&format!("__sol_setProperty({id}, 'type', 'password')"));
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    ui.dispatch_key_down(ctrl_key("x")).unwrap();
    ui.dispatch_key_down(ctrl_key("c")).unwrap();
    let state = ui.text_input_state().unwrap().unwrap();
    assert_eq!(state.purpose, TextInputPurpose::Password);
    assert_eq!(
        (state.surrounding_text.as_str(), state.anchor, state.focus),
        ("", 0, 0)
    );
    assert_eq!(clip.read_text().unwrap(), "e\u{301}\n🚀🛸Z");
    assert_eq!(ui.input_value(id).unwrap(), "e\u{301}🚀🛸");
}

#[test]
fn multiline_wrap_scroll_and_visual_movement() {
    let (mut ui, id) = field("textarea", "");
    ui.dispatch_text_input(Commit(
        "one two three four five six seven eight nine ten".into(),
    ))
    .unwrap();
    let end = ui.text_input_state().unwrap().unwrap();
    assert!(ui.doc.borrow().get_node(id).unwrap().scroll_offset.y > 0.);
    ui.dispatch_key_down(type_key("Home")).unwrap();
    let home = ui.text_input_state().unwrap().unwrap();
    assert!(home.focus > 0 && home.focus < end.focus);
    ui.dispatch_key_down(type_key("PageUp")).unwrap();
    assert!(ui.text_input_state().unwrap().unwrap().focus < home.focus);
    ui.dispatch_key_down(type_key("PageDown")).unwrap();
    ui.render();
}

#[test]
fn long_single_line_reveals_caret_and_pointer_selects_word_then_line() {
    let (mut ui, id) = field("input", "value:'hello world with more words'");
    let end = ui.text_input_state().unwrap().unwrap();
    assert!(ui.doc.borrow().get_node(id).unwrap().scroll_offset.x > 0.);
    assert!(end.caret.x < 91.);
    ui.dispatch_key_down(type_key("Home")).unwrap();
    let start = ui.text_input_state().unwrap().unwrap();
    assert!(start.caret.x < 10.);
    for _ in 0..2 {
        click_at(&mut ui, 12., 18.);
    }
    assert_eq!(
        ui.js.inputs.borrow()[&id].selected_text().as_deref(),
        Some("hello")
    );
    click_at(&mut ui, 12., 18.);
    assert_eq!(
        ui.js.inputs.borrow()[&id].selected_text(),
        ui.input_value(id)
    );
}

#[cfg(feature = "a11y")]
#[test]
fn accessible_runs_expose_selection_and_accept_replacements() {
    use accesskit::{Action, ActionData, ActionRequest, NodeId, Role, TreeId};
    let (mut ui, id) = field("textarea", "value:'a🚀b'");
    let tree = ui.accessibility_tree();
    let node = tree
        .nodes
        .iter()
        .find(|(key, _)| key.0 == id as u64)
        .unwrap();
    assert_eq!(node.1.role(), Role::MultilineTextInput);
    let mut selection = node.1.text_selection().unwrap().clone();
    let run = tree
        .nodes
        .iter()
        .find(|(key, _)| *key == selection.focus.node)
        .unwrap();
    assert_eq!(run.1.character_lengths(), &[1, 4, 1]);
    selection.anchor.character_index = 1;
    selection.focus.character_index = 2;
    for (action, data) in [
        (
            Action::SetTextSelection,
            ActionData::SetTextSelection(selection),
        ),
        (Action::ReplaceSelectedText, ActionData::Value("車".into())),
    ] {
        assert!(
            ui.perform_accessibility_action(&ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: NodeId(id as u64),
                data: Some(data)
            })
            .needs_paint
        );
    }
    assert_eq!(ui.input_value(id).unwrap(), "a車b");
    assert_eq!(ui.state().get("last"), Some(json!("a車b")));
}

#[test]
fn keyboard_inset_reveals_the_focused_field() {
    let (mut ui, _) = field(
        "input",
        "style:'display:block;margin-top:65px;height:24px;width:80px'",
    );
    ui.set_viewport_environment(ui.viewport_environment().with_keyboard_inset(45.));
    let caret = ui.text_input_state().unwrap().unwrap().caret;
    assert!(caret.y >= 0. && caret.y + caret.height <= 55., "{caret:?}");
    ui.set_viewport_environment(ui.viewport_environment().with_keyboard_inset(0.));
    assert_eq!(ui.doc.borrow().viewport_scroll().y, 0.);
}

#[test]
#[ignore = "local timing on a GPU-capable machine"]
fn measure_editor_layout_and_paint() {
    let (mut ui, _) = field("textarea", "value:'hello world'");
    ui.render();
    let mut layout = Vec::new();
    let mut paint = Vec::new();
    for n in 0..55 {
        ui.dispatch_key_down(type_key(if n % 2 == 0 { "x" } else { "Backspace" }))
            .unwrap();
        let start = web_time::Instant::now();
        ui.resolve_layout();
        let split = web_time::Instant::now();
        ui.paint_resolved_layout();
        let end = web_time::Instant::now();
        if n >= 5 {
            layout.push(split.duration_since(start).as_micros());
            paint.push(end.duration_since(split).as_micros());
        }
    }
    for (name, mut samples) in [("layout", layout), ("paint", paint)] {
        samples.sort_unstable();
        eprintln!("{name}: median {} µs, p95 {} µs", samples[25], samples[47]);
    }
}

#[test]
fn dragging_touch_handles_adjusts_the_selection() {
    use crate::{TouchEvent, TouchPhase::*};
    let (mut ui, id) = field("input", "value:'hello world'");
    let touch = |phase, x, y| TouchEvent {
        id: 41,
        phase,
        x,
        y,
    };
    for event in [
        touch(Started, 4., 17.),
        touch(Moved, 42., 17.),
        touch(Ended, 42., 17.),
    ] {
        assert!(ui.dispatch_touch(event).unwrap().consumed);
    }
    let before = ui.text_input_state().unwrap().unwrap();
    assert!(before.anchor < before.focus);
    let geometry = ui.collect_input_selections();
    let end = geometry.last().unwrap();
    let (x, y) = (end.x + end.width, end.y + end.height + 2.);
    for event in [
        touch(Started, x, y),
        touch(Moved, 76., 17.),
        touch(Ended, 76., 17.),
    ] {
        ui.dispatch_touch(event).unwrap();
    }
    let after = ui.text_input_state().unwrap().unwrap();
    assert_eq!(before.anchor, after.anchor);
    assert!(before.focus < after.focus);
    assert_eq!(ui.input_value(id).unwrap(), "hello world");
}

#[test]
fn readonly_fields_allow_selection_without_requesting_the_keyboard() {
    let (mut ui, id) = field("textarea", "readOnly:true, value:'fixed'");
    assert!(ui.text_input_state().unwrap().is_none());
    ui.dispatch_key_down(ctrl_key("a")).unwrap();
    ui.dispatch_key_down(type_key("Backspace")).unwrap();
    assert!(
        !ui.dispatch_text_input(Commit("removed".into()))
            .unwrap()
            .consumed
    );
    assert_eq!(
        ui.js.inputs.borrow()[&id].selected_text().as_deref(),
        Some("fixed")
    );
}
