use solite::web_keyboard::WebKeyboard;
use solite::{Instance, InstanceConfig, TouchEvent, TouchPhase};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct TestHost {
    instance: Instance,
    keyboard: WebKeyboard,
}

#[wasm_bindgen]
impl TestHost {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: web_sys::Element) -> Self {
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let config = InstanceConfig::new(Arc::new(device), Arc::new(queue), 300, 500);
        let source = r#"export default function App() {
            let el=__sol_createElement('input');
            __sol_setProperty(el,'style','position:absolute;left:20px;top:30px;width:240px;height:50px;font-size:20px;');
            __sol_setProperty(el,'onInput',e => state.value=e.value);
            return el;
        }"#;
        let (mut instance, _) = Instance::new(config, source).unwrap();
        instance.tick();
        let keyboard = WebKeyboard::new(&canvas);
        Self { instance, keyboard }
    }
    pub fn pointer(&mut self, x: f32, y: f32, down: bool) {
        let phase = if down {
            TouchPhase::Started
        } else {
            TouchPhase::Ended
        };
        self.instance
            .dispatch_touch(TouchEvent { id: 1, phase, x, y })
            .unwrap();
        self.keyboard.sync(&mut self.instance).unwrap();
    }
    pub fn focused(&mut self) -> bool {
        self.instance.text_input_state().unwrap().is_some()
    }
    pub fn poll(&mut self) -> String {
        self.keyboard.sync(&mut self.instance).unwrap();
        self.instance.tick();
        self.instance
            .text_input_state()
            .unwrap()
            .map(|s| s.surrounding_text)
            .unwrap_or_default()
    }
}
