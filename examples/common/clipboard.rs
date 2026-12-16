use std::sync::{Arc, Mutex};

use blitz_traits::shell::{ClipboardError, ShellProvider};
use solite::Instance;
use winit::{event::WindowEvent, window::Window};

struct SystemClipboard(Mutex<arboard::Clipboard>);

impl ShellProvider for SystemClipboard {
    fn get_clipboard_text(&self) -> Result<String, ClipboardError> {
        self.0
            .lock()
            .map_err(|_| ClipboardError)?
            .get_text()
            .map_err(|_| ClipboardError)
    }

    fn set_clipboard_text(&self, text: String) -> Result<(), ClipboardError> {
        self.0
            .lock()
            .map_err(|_| ClipboardError)?
            .set_text(text)
            .map_err(|_| ClipboardError)
    }
}

pub fn install(instance: &mut Instance) {
    // Keep the clipboard alive while the demo runs so it can own selections on Linux.
    match arboard::Clipboard::new() {
        Ok(clipboard) => {
            instance.set_shell_provider(Arc::new(SystemClipboard(Mutex::new(clipboard))))
        }
        Err(error) => eprintln!("Could not open the system clipboard: {error}"),
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    instance.set_host_text_context_menu(true);
}

pub fn show_context_menu<'a>(
    window: &Window,
    event: &WindowEvent,
    targets: impl IntoIterator<Item = ([f32; 2], &'a mut Instance)>,
) -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        use winit::event::{ElementState, MouseButton};

        if !matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Right,
                ..
            }
        ) {
            return false;
        }
        for (origin, instance) in targets {
            if let Ok(Some(request)) = instance.take_text_context_menu() {
                if let Some(action) = choose_native_action(window, origin, &request) {
                    let _ = instance.activate_text_context_menu(request, action);
                }
                return true;
            }
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = (window, event, targets);
    false
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn choose_native_action(
    window: &Window,
    origin: [f32; 2],
    request: &solite::TextContextMenu,
) -> Option<solite::TextEditAction> {
    use muda::{ContextMenu, Menu, MenuEvent, MenuItem};
    use solite::TextEditAction;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let menu = Menu::new();
    let mut items = Vec::new();
    for &(action, enabled) in request.items() {
        let label = match action {
            TextEditAction::Cut => "Cut",
            TextEditAction::Copy => "Copy",
            TextEditAction::Paste => "Paste",
            TextEditAction::SelectAll => "Select All",
        };
        let item = MenuItem::new(label, enabled, None);
        menu.append(&item).ok()?;
        items.push((item, action));
    }
    let scale = window.scale_factor();
    let position = muda::dpi::PhysicalPosition::new(
        f64::from(origin[0] + request.position[0]) * scale,
        f64::from(origin[1] + request.position[1]) * scale,
    );
    let handle = window.window_handle().ok()?;
    // Winit owns the view/window for the duration of menu tracking, on the UI thread.
    match handle.as_raw() {
        #[cfg(target_os = "macos")]
        RawWindowHandle::AppKit(view) => unsafe {
            // Muda flips Y before passing it to AppKit. With winit's
            // top-left view origin, compensate to retain the click position.
            let position = muda::dpi::PhysicalPosition::new(
                position.x,
                f64::from(window.inner_size().height) - position.y,
            );
            menu.show_context_menu_for_nsview(view.ns_view.as_ptr(), Some(position.into()));
        },
        #[cfg(target_os = "windows")]
        RawWindowHandle::Win32(view) => unsafe {
            menu.show_context_menu_for_hwnd(view.hwnd.get(), Some(position.into()));
        },
        _ => return None,
    }

    MenuEvent::receiver().try_iter().find_map(|event| {
        items
            .iter()
            .find_map(|(item, action)| (item.id() == event.id()).then_some(*action))
    })
}
