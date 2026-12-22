import { createEventBridge, createSignal, onCleanup } from "solite-runtime";
import type { HostEvent } from "./generated/HostEvent";
import type { UiEvent } from "./generated/UiEvent";

const events = createEventBridge<UiEvent, HostEvent>();

export default function App() {
  const [volume, setVolume] = createSignal(0);
  onCleanup(events.on("showVolume", ({ percent }) => {
    setVolume(percent);
    events.emit({ name: "setVolume", payload: { percent } });
  }));
  events.emit({ name: "pause" });
  return <p>{() => `Volume: ${volume()}`}</p>;
}
