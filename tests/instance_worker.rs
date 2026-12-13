use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use serde_json::json;
use solite::{Insets, Instance, InstanceConfig, MouseEvent, ViewportColorScheme, gpu::GpuContext};

const TIMEOUT: Duration = Duration::from_secs(5);

fn mount(
    source: &str,
) -> (
    Instance,
    tokio::sync::mpsc::UnboundedReceiver<solite::Event>,
) {
    let gpu = pollster::block_on(GpuContext::headless()).expect("headless GPU");
    Instance::new(InstanceConfig::new(gpu.device, gpu.queue, 64, 64), source).unwrap()
}

fn next_event(events: &mut tokio::sync::mpsc::UnboundedReceiver<solite::Event>) -> solite::Event {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match events.try_recv() {
            Ok(event) => return event,
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("worker did not emit an event: {error}"),
        }
    }
}

#[test]
fn worker_continues_promise_jobs_after_a_single_event() {
    let (mut instance, mut events) = mount(
        r#"
        export default function App() {
            addEventListener("start", () => {
                let chain = Promise.resolve();
                for (let i = 0; i < 2048; i++) chain = chain.then(() => {});
                chain.then(() => sendEvent("done", "{}"));
            });
            return __sol_createElement("div");
        }
        "#,
    );
    instance.dispatch_runtime_event("start", json!(null));
    assert_eq!(next_event(&mut events).name, "done");
}

#[test]
fn synchronous_input_observes_an_earlier_tick() {
    let (mut instance, mut events) = mount(
        r#"
        export default function App() {
            addEventListener("inspect", () => {
                sendEvent("state", JSON.stringify(globalThis.state.value));
            });
            return __sol_createElement("div");
        }
        "#,
    );
    instance.pause_painting();
    instance.state().set("value", json!(42));
    instance.tick();
    instance.dispatch_runtime_event("inspect", json!(null));
    instance.resume_painting();
    assert_eq!(next_event(&mut events).payload, json!(42));
}

#[test]
fn synchronous_pointer_moves_report_paused_and_deliver_in_order() {
    let (mut instance, mut events) = mount(
        r#"
        export default function App() {
            const node = __sol_createElement("div");
            __sol_setProperty(node, "style", "display:block; width:64px; height:64px");
            __sol_setProperty(node, "onMouseMove", event => {
                sendEvent("move", JSON.stringify(event.x));
            });
            return node;
        }
        "#,
    );
    let (notify, painted) = mpsc::channel();
    instance.set_redraw_callback(move || {
        let _ = notify.send(());
    });
    instance.pause_painting();
    assert_eq!(
        instance.dispatch_mouse(2., 16., MouseEvent::Move { x: 2., y: 16. }),
        Err(solite::InputError::Paused)
    );
    instance.resume_painting();
    for x in 1..=20 {
        let x = x as f32;
        instance
            .dispatch_mouse(x, 16.0, MouseEvent::Move { x, y: 16.0 })
            .unwrap();
        assert_eq!(events.try_recv().unwrap().payload.as_f64(), Some(x.into()));
    }
    assert_eq!(instance.take_send_event_error(), None);
    painted.recv_timeout(TIMEOUT).expect("asynchronous paint");
}

#[test]
fn viewport_changes_publish_and_keep_the_texture_until_the_size_changes() {
    let (mut instance, _) = mount(r#"export default () => __sol_createElement("div");"#);
    let initial = instance.texture();

    let (notify, painted) = mpsc::channel();
    instance.set_redraw_callback(move || {
        let _ = notify.send(());
    });

    let insets = Insets::new(3.0, 0.0, 5.0, 0.0);
    instance.set_viewport_environment(
        instance
            .viewport_environment()
            .with_safe_area(insets)
            .with_keyboard_inset(10.0)
            .with_color_scheme(ViewportColorScheme::Dark),
    );
    painted.recv_timeout(TIMEOUT).unwrap();
    assert!(Arc::ptr_eq(&initial, &instance.texture()));

    instance.resize_with_scale_factor(32, 40, 2.0);
    painted.recv_timeout(TIMEOUT).unwrap();
    let texture = instance.texture();
    assert_eq!((texture.width(), texture.height()), (64, 80));
    let viewport = instance.viewport_environment();
    assert_eq!(viewport.safe_area, insets);
    assert_eq!(viewport.keyboard_inset, 10.0);
    assert_eq!(viewport.color_scheme, ViewportColorScheme::Dark);
}

#[test]
fn dropping_a_paused_instance_closes_its_event_channel() {
    let (mut instance, mut events) = mount(r#"export default () => __sol_createElement("div");"#);
    std::thread::spawn(move || {
        instance.pause_painting();
        instance.pause_painting();
        drop(instance);
    });
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match events.try_recv() {
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => break,
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            result => panic!("paused worker did not shut down: {result:?}"),
        }
    }
}

#[test]
fn pending_http_request_does_not_block_events_and_wakes_on_completion() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/missing", listener.local_addr().unwrap());
    let (request_seen, requested) = mpsc::channel();
    let (respond, response_allowed) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        assert_ne!(stream.read(&mut request).unwrap(), 0);
        request_seen.send(()).unwrap();
        response_allowed.recv_timeout(TIMEOUT).unwrap();
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
    });

    let (mut instance, mut events) = mount(
        r#"
        export default function App() {
            const img = __sol_createElement("img");
            __sol_setProperty(img, "onError", () => sendEvent("image-error", "{}"));
            addEventListener("load-image", event => __sol_setProperty(img, "src", event.detail));
            addEventListener("ping", () => sendEvent("pong", "{}"));
            return img;
        }
        "#,
    );
    instance.dispatch_runtime_event("load-image", json!(url));
    requested.recv_timeout(TIMEOUT).unwrap();
    instance.dispatch_runtime_event("ping", json!(null));
    assert_eq!(next_event(&mut events).name, "pong");
    respond.send(()).unwrap();
    assert_eq!(next_event(&mut events).name, "image-error");
}

#[test]
fn input_observes_pending_state_before_paint_and_reports_consumption() {
    let (mut ui, mut events) = mount(
        r#"
      export default function App() {
        const node = __sol_createElement('div');
        __sol_setProperty(node,'style','display:block;width:64px;height:64px');
        __sol_setProperty(node,'onPointerDown', e => {
          e.consume();
          sendEvent('seen', JSON.stringify(globalThis.state.pending));
        });
        return node;
      }
    "#,
    );
    ui.state().set("pending", json!(42));
    let down = MouseEvent::Down {
        x: 10.,
        y: 10.,
        button: solite::MouseButton::Left,
    };
    let result = ui.dispatch_mouse(10., 10., down).unwrap();
    assert!(result.consumed);
    assert_eq!(events.try_recv().unwrap().payload, json!(42));
}

#[test]
#[ignore = "reports timing on the host GPU"]
fn measure_synchronous_input_latency() {
    let (mut instance, _) = mount(
        r#"
        export default function App() {
            const node = __sol_createElement("div");
            __sol_setProperty(node, "style", "display:block;width:64px;height:64px");
            return node;
        }"#,
    );
    let mut samples = Vec::new();
    for i in 0..210 {
        let x = (i % 64) as f32;
        let start = Instant::now();
        let result = instance
            .dispatch_mouse(x, 16., MouseEvent::Move { x, y: 16. })
            .unwrap();
        let elapsed = start.elapsed();
        assert!(!result.consumed);
        if i >= 10 {
            samples.push(elapsed);
        }
    }
    samples.sort_unstable();
    eprintln!(
        "200 pointer moves over a static 64×64 surface, median {:?}, p95 {:?}",
        samples[99], samples[189]
    );
}

#[test]
fn synchronous_requests_from_redraw_callbacks_do_not_deadlock() {
    let (instance, _) = mount(
        r#"
        export default function App() {
            const node = __sol_createElement("div");
            __sol_setProperty(node, "style", "display:block;width:64px;height:64px");
            return node;
        }"#,
    );
    let instance = Arc::new(instance);
    let weak = Arc::downgrade(&instance);
    let (tx, rx) = mpsc::channel();
    instance.set_redraw_callback(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = tx.send(ui.hit_test(10., 10.));
        }
    });
    instance.state().set("changed", json!(true));
    instance.hit_test(10., 10.).unwrap();
    assert_eq!(
        rx.recv_timeout(TIMEOUT).unwrap(),
        Err(solite::InputError::Reentrant)
    );
}
