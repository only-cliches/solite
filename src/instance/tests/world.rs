use super::*;
use crate::world::{Quad, Ray, Vec3, WorldInputHost, WorldRouter, WorldSurface};
use crate::{InputError, InputResult, PointerEvent, PointerId, PointerPhase};

struct Panels(Vec<Instance>);
impl WorldInputHost for Panels {
    fn dispatch_pointer(
        &mut self,
        instance: u64,
        event: PointerEvent,
    ) -> Result<InputResult, InputError> {
        self.0[instance as usize].dispatch_pointer(event)
    }
    fn has_pointer_capture(&mut self, instance: u64, pointer: PointerId) -> bool {
        self.0[instance as usize].has_pointer_capture(pointer)
    }
}

fn panels() -> (WorldRouter, Panels) {
    let (device, queue) = test_device();
    let mut router = WorldRouter::new();
    let mut panels = Panels(vec![]);
    for i in 0..3 {
        let quad = Quad::xy(Vec3::new(i as f32 * 2., 0., 0.), 1.5, 1.);
        router.add_surface(WorldSurface::new(i, i, quad, 320., 180.));
        let (mut ui, _) = Instance::new(
            InstanceConfig::new(device.clone(), queue.clone(), 320, 180),
            r#"
            import {createElement} from "solite-runtime";
            export default function Panel() {
                return createElement("button",{
                    style:"display:block;width:100%;height:180px;font-size:28px;",
                    onPointerDown:e=>e.setPointerCapture(),
                    onPointerMove:e=>state.x=e.localX,
                    onPointerCancel:()=>state.cancelled=true,
                    onPointerLeave:()=>state.left=true,
                    onClick:()=>state.clicked=true
                },()=>String(state.x||0));
            }
            "#,
        );
        ui.render();
        panels.0.push(ui);
    }
    (router, panels)
}

fn send(router: &mut WorldRouter, panels: &mut Panels, x: f32, phase: PointerPhase) -> InputResult {
    let ray = Ray::new(Vec3::new(x, 0., 2.), Vec3::new(0., 0., -1.)).unwrap();
    let mut event = PointerEvent::mouse(
        0.,
        0.,
        MouseEvent::Down {
            x: 0.,
            y: 0.,
            button: MouseButton::Left,
        },
    );
    event.phase = phase;
    router.dispatch_ray(panels, ray, event).unwrap()
}

#[test]
fn world_surfaces_capture_across_meshes_and_cancel_on_removal() {
    let (mut router, mut panels) = panels();
    send(&mut router, &mut panels, 4., PointerPhase::Move);
    send(&mut router, &mut panels, 8., PointerPhase::Move);
    assert_eq!(panels.0[2].state().get("left"), Some(json!(true)));
    assert!(send(&mut router, &mut panels, 0., PointerPhase::Down).consumed);
    assert!(send(&mut router, &mut panels, 2., PointerPhase::Move).consumed);
    assert!(panels.0[0].state().get("x").unwrap().as_f64().unwrap() > 320.);
    assert_eq!(panels.0[1].state().get("x"), None);
    router.remove_surface(&mut panels, 0).unwrap();
    assert_eq!(panels.0[0].state().get("cancelled"), Some(json!(true)));
    assert!(send(&mut router, &mut panels, 4., PointerPhase::Down).consumed);
    send(&mut router, &mut panels, 4., PointerPhase::Up);
    assert_eq!(panels.0[2].state().get("clicked"), Some(json!(true)));
    assert_eq!(panels.0[1].state().get("clicked"), None);
}

#[test]
#[ignore = "timing on a GPU-capable machine"]
fn measure_three_world_surfaces() {
    let (mut router, mut panels) = panels();
    let mut samples = vec![];
    for n in 0..25 {
        let start = web_time::Instant::now();
        for i in 0..3 {
            send(
                &mut router,
                &mut panels,
                i as f32 * 2. + (n as f32 * 0.01),
                PointerPhase::Move,
            );
            panels.0[i].render();
        }
        if n >= 5 {
            samples.push(start.elapsed().as_micros());
        }
    }
    samples.sort_unstable();
    eprintln!(
        "3 x 320x180 world panels, 20 samples, median {} µs, p95 {} µs",
        samples[10], samples[18]
    );
}
