import { createEventBridge, createSignal } from "solite-runtime";
import { Bar } from "./Bar";

type DriveControl = "left" | "right" | "brake" | "throttle";
type UiEvent =
  | { name: "maxSpeed"; payload: number }
  | { name: "driveControl"; payload: [DriveControl, boolean] };

const events = createEventBridge<UiEvent>();

type TelemetryKey =
  | "speedMph"
  | "headingDeg"
  | "steering"
  | "throttle"
  | "brake"
  | "x"
  | "y"
  | "fps"
  | "frameMs"
  | "maxSpeed";

declare global {
  interface Window {
    state: Record<string, unknown>;
  }

  var state: Record<string, unknown>;
}

const telemetryKeys: Record<TelemetryKey, TelemetryKey> = {
  speedMph: "speedMph",
  headingDeg: "headingDeg",
  steering: "steering",
  throttle: "throttle",
  brake: "brake",
  x: "x",
  y: "y",
  fps: "fps",
  frameMs: "frameMs",
  maxSpeed: "maxSpeed",
};

function numberValue(name: TelemetryKey, fallbackValue = 0): number {
  const value = Number(globalThis.state[telemetryKeys[name]]);
  return Number.isFinite(value) ? value : fallbackValue;
}

const COMPASS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

// Max-speed slider bounds, in mph. These mirror the clamp in the Rust HUD.
const MIN_MPH = 20;
const MAX_MPH = 50;

function valueFromLocalY(localY: number, height: number): number {
  let fraction = 1 - localY / Math.max(height, 1);
  fraction = Math.max(0, Math.min(1, fraction));
  return Math.round(MIN_MPH + fraction * (MAX_MPH - MIN_MPH));
}

function applyMaxSpeed(value: number): void {
  globalThis.state.maxSpeed = value;
  // Push the new cap back to the Rust simulation.
  events.emit({ name: "maxSpeed", payload: value });
}

function DrivePad(props: {
  control: DriveControl;
  label: string;
  text: string;
}) {
  const pointers = new Set<number>();
  const [pressed, setPressed] = createSignal(false);

  const publish = () => {
    const active = pointers.size > 0;
    if (active === pressed()) return;
    setPressed(active);
    events.emit({ name: "driveControl", payload: [props.control, active] });
  };

  const press = (event: SolitePointerEvent) => {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    event.consume();
    event.currentTarget.setPointerCapture(event.pointerId);
    pointers.add(event.pointerId);
    publish();
  };

  const release = (event: SolitePointerEvent) => {
    event.consume();
    pointers.delete(event.pointerId);
    publish();
  };

  return (
    <button
      type="button"
      tabIndex={-1}
      class={`drive-pad ${props.control}${pressed() ? " pressed" : ""}`}
      aria-label={props.label}
      onPointerDown={press}
      onPointerUp={release}
      onPointerCancel={release}
    >
      {props.text}
    </button>
  );
}

function App() {
  const web = globalThis.state.web === true;
  const screenClass = () => {
    if (!web) return "screen";
    const narrow = Number(globalThis.state.viewportWidth) <= 550;
    const short = Number(globalThis.state.viewportHeight) <= 520;
    return `screen web${narrow || short ? " compact" : ""}${narrow ? " narrow" : ""}${short ? " short" : ""}`;
  };
  const speed = () => numberValue("speedMph");
  const heading = () => numberValue("headingDeg");
  const steering = () => numberValue("steering");
  const throttle = () => numberValue("throttle");
  const brake = () => numberValue("brake");
  const x = () => numberValue("x");
  const y = () => numberValue("y");
  const fps = () => numberValue("fps");
  const frameMs = () => numberValue("frameMs");
  const mode = () => String(globalThis.state.mode || "live");
  const maxSpeed = () => numberValue("maxSpeed", MAX_MPH);

  const gear = () => {
    const s = speed();
    if (s < -0.5) return "R";
    if (s < 1.0) return "N";
    return "D";
  };
  const compass = () => COMPASS[Math.round(heading() / 45) % 8];
  const speedFill = () => ({
    width: Math.min(100, (Math.abs(speed()) / Math.max(maxSpeed(), 1)) * 100) + "%",
  });

  const sliderFrac = () => (maxSpeed() - MIN_MPH) / (MAX_MPH - MIN_MPH);
  const sliderFill = () => {
    const p = sliderFrac() * 100;
    return {
      background:
        "linear-gradient(to top," +
        " #1f9e7a 0%, #8af7c8 " + p + "%," +
        " rgba(4, 14, 16, 0.92) " + p + "%, rgba(4, 14, 16, 0.92) 100%)",
    };
  };
  const handleStyle = () => ({ top: `${(1 - sliderFrac()) * 100}%` });
  const startDrag = (event: SolitePointerEvent) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    const bounds = event.currentTarget.getBoundingClientRect();
    applyMaxSpeed(valueFromLocalY(event.localY, bounds.height));
  };
  const moveDrag = (event: SolitePointerEvent) => {
    if (!event.isCaptured || event.buttons === 0) return;
    const bounds = event.currentTarget.getBoundingClientRect();
    applyMaxSpeed(valueFromLocalY(event.localY, bounds.height));
  };

  return (
    <div class={screenClass()}>
      <section class="telemetry-card">
        <div class="card-head">
          <div class="eyebrow">Solite HUD</div>
          <div class="pill">{mode}</div>
        </div>
        <h1>Grid Runner</h1>
        <input aria-label="Driver name" placeholder="Driver name" style="width:150px;height:36px;background:#fff;color:#111;" />

        <div class="speed-cluster">
          <div class="readout speed">
            <span>{() => Math.abs(speed()).toFixed(0)}</span>
            <small>mph</small>
          </div>
          <div class="gear-badge">{gear}</div>
        </div>
        <div class="speed-gauge">
          <div class="speed-gauge-fill" style={speedFill()}></div>
        </div>

        <div class="metric-grid">
          <div class="metric">
            <label>Heading</label>
            <strong>{() => heading().toFixed(0)}° {compass}</strong>
          </div>
          <div class="metric">
            <label>Position</label>
            <strong>{() => x().toFixed(1)}, {() => y().toFixed(1)}</strong>
          </div>
        </div>

        <Bar label="Steer" value={steering} side={() => (steering() < 0 ? "left" : "right")} />
        <Bar label="Gas" value={throttle} side={() => "right"} />
        <Bar label="Brake" value={brake} side={() => "left"} />
      </section>

      <section class="speed-card">
        <div class="speed-card-title">Max</div>
        <div class="speed-card-value">{() => maxSpeed().toFixed(0)}</div>
        <div class="speed-card-unit">mph</div>
        <div class="slider-track" style={sliderFill()}>
          <div class="slider-handle" style={handleStyle()}></div>
        </div>
        <div
          class="slider-hit"
          onPointerDown={startDrag}
          onPointerMove={(event: SolitePointerEvent) => moveDrag(event)}
        ></div>
      </section>

      {web ? (
        <div class="drive-pads">
          <div class="pad-group">
            <DrivePad control="left" label="Steer left" text="<" />
            <DrivePad control="right" label="Steer right" text=">" />
          </div>
          <div class="pad-group">
            <DrivePad control="brake" label="Brake or reverse" text="Brake" />
            <DrivePad control="throttle" label="Accelerate" text="Go" />
          </div>
        </div>
      ) : (
        <section class="status-card">
          <div class="controls-title">Controls</div>
          <div class="controls-grid">
            <kbd>↑</kbd><span>throttle</span>
            <kbd>↓</kbd><span>brake / reverse</span>
            <kbd>←</kbd><span>steer left</span>
            <kbd>→</kbd><span>steer right</span>
          </div>
        </section>
      )}

      <section class="fps-card">
        <div class="fps-row">
          <div class="fps-metric">
            <div class="fps-label">FPS</div>
            <div class="fps-value">{() => fps().toFixed(0)}</div>
          </div>
          <div class="fps-metric">
            <div class="fps-label">MS</div>
            <div class="fps-value">{() => frameMs().toFixed(1)}</div>
          </div>
        </div>
      </section>

    </div>
  );
}

export default App;
