import { create } from "zustand";

import type { ShellMode, Telemetry } from "./ipc";

interface ShellStore {
  telemetry: Telemetry | null;
  mode: ShellMode;
  setTelemetry: (telemetry: Telemetry) => void;
  setMode: (mode: ShellMode) => void;
}

/// One store per window; widgets subscribe with selectors so a CPU tick only
/// re-renders the widget that cares about it (docs/03 §4).
export const useShellStore = create<ShellStore>((set) => ({
  telemetry: null,
  mode: "lock",
  setTelemetry: (telemetry) => set({ telemetry }),
  setMode: (mode) => set({ mode }),
}));
