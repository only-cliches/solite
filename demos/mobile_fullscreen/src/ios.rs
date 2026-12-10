use winit::event_loop::EventLoop;

#[unsafe(no_mangle)]
pub extern "C" fn start_solite_mobile_fullscreen_demo() {
    let event_loop = EventLoop::new().expect("ios event loop");
    crate::mobile_winit::run(event_loop);
}
