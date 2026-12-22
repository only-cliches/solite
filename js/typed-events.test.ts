import { createEventBridge } from "solite-runtime";
import type { HostEvent } from "../examples/typed_events/generated/HostEvent";
import type { UiEvent } from "../examples/typed_events/generated/UiEvent";

const events = createEventBridge<UiEvent, HostEvent>();
events.emit({ name: "pause" });
events.emit({ name: "setVolume", payload: { percent: 75 } });
const unsubscribe: () => void = events.on("showVolume", ({ percent }) => {
  const value: number = percent;
  void value;
});
unsubscribe();

// @ts-expect-error Host events cannot be emitted by the UI.
events.emit({ name: "showVolume", payload: { percent: 75 } });
// @ts-expect-error The event must be declared in Rust.
events.emit({ name: "unregistered" });
// @ts-expect-error This variant requires a payload.
events.emit({ name: "setVolume" });
// @ts-expect-error A volume is numeric.
events.emit({ name: "setVolume", payload: { percent: "75" } });
// @ts-expect-error The pause variant has no payload.
events.emit({ name: "pause", payload: { percent: 75 } });
// @ts-expect-error UI events cannot be subscribed to from the UI.
events.on("setVolume", () => {});
// @ts-expect-error The listener must accept the declared payload.
events.on("showVolume", (payload: string) => payload);

const units = createEventBridge<never, { name: "reset" }>();
units.on("reset", payload => {
  const value: null = payload;
  void value;
});

const unconfigured = createEventBridge();
// @ts-expect-error TypeScript apps must supply the event contract.
unconfigured.emit({ name: "pause" });
