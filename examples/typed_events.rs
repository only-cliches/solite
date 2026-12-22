//! Run with `cargo run --example typed_events --features jsx-compiler`.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use solite::{Event, InstanceConfig, gpu::GpuContext, workflow::SourceProject};
use tokio::sync::mpsc::error::TryRecvError;
use ts_rs::{Config, TS};

#[derive(Debug, Deserialize, PartialEq, TS)]
#[serde(tag = "name", content = "payload", rename_all = "camelCase")]
enum UiEvent {
    Pause,
    SetVolume { percent: u8 },
}

impl solite::FromUiEvent for UiEvent {}

#[derive(Serialize, TS)]
#[serde(tag = "name", content = "payload", rename_all = "camelCase")]
enum HostEvent {
    ShowVolume { percent: u8 },
}

impl solite::ToUiEvent for HostEvent {}

fn next_event(
    receiver: &mut tokio::sync::mpsc::UnboundedReceiver<Event>,
) -> Result<UiEvent, Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match receiver.try_recv() {
            Ok(event) => return Ok(event.decode()?),
            Err(TryRecvError::Empty) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/typed_events");
    if let Some(mode) = std::env::args().nth(1) {
        let config = Config::default();
        for (file, declaration) in [
            ("UiEvent.ts", UiEvent::export_to_string(&config)?),
            ("HostEvent.ts", HostEvent::export_to_string(&config)?),
        ] {
            let path = source.join("generated").join(file);
            match mode.as_str() {
                "--export" => {
                    std::fs::create_dir_all(source.join("generated"))?;
                    std::fs::write(path, declaration)?;
                }
                "--check" => {
                    if std::fs::read_to_string(&path).ok().as_deref() != Some(declaration.as_str())
                    {
                        return Err(
                            format!("{} needs regeneration with --export", path.display()).into(),
                        );
                    }
                }
                _ => return Err("expected --export or --check".into()),
            }
        }
        return Ok(());
    }

    let gpu = pollster::block_on(GpuContext::headless())?;
    let (mut ui, mut events) = SourceProject::new(source)
        .mount_live(InstanceConfig::new(gpu.device, gpu.queue, 240, 80))?;

    assert_eq!(next_event(&mut events)?, UiEvent::Pause);
    ui.dispatch_host_event(&HostEvent::ShowVolume { percent: 75 })?;
    assert_eq!(next_event(&mut events)?, UiEvent::SetVolume { percent: 75 });
    println!("Typed events crossed the bridge in both directions.");
    Ok(())
}
