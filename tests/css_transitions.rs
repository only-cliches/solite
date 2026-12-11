use std::time::{Duration, Instant};

use serde_json::json;
use solite::{Instance, InstanceConfig, gpu::GpuContext};

// Read the published texture directly: Instance::read_pixels() forces a render
// and would hide a worker that failed to schedule animation frames itself.
fn published_pixel(gpu: &GpuContext, instance: &Instance) -> [u8; 4] {
    let texture = instance.texture();
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("transition regression readback"),
        size: 256,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x: 80, y: 16, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(1),
            },
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.unwrap());
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    buffer.slice(..).get_mapped_range().unwrap()[..4]
        .try_into()
        .unwrap()
}

#[test]
fn worker_finishes_width_transitions_after_a_single_state_update() {
    let gpu = pollster::block_on(GpuContext::headless()).expect("headless GPU");
    let mut config = InstanceConfig::new(gpu.device.clone(), gpu.queue.clone(), 128, 32)
        .with_initial_state(json!({"width": "0%"}));
    config.stylesheets = vec![
        ".meter { position:absolute; left:0; top:0; height:32px; background:#00ff00; transition:width 80ms linear; }".into(),
    ];
    let (mut instance, _) = Instance::new(
        config,
        r#"
        import { createEffect } from "solite-runtime";
        export default function App() {
            const meter = __sol_createElement("div");
            __sol_setProperty(meter, "className", "meter");
            createEffect(() => globalThis.state.width, width => {
                __sol_setProperty(meter, "style:width", width);
            });
            return meter;
        }
    "#,
    )
    .unwrap();
    assert_eq!(published_pixel(&gpu, &instance)[3], 0);
    for (width, visible) in [("100%", true), ("0%", false)] {
        instance.state().set("width", json!(width));
        instance.tick();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let pixel = published_pixel(&gpu, &instance);
            if (pixel[1] > 200 && pixel[3] > 200) == visible {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "width transition to {width} stalled: {pixel:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
