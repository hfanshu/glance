//! Typed mirror of the Rust IPC contract (docs/03 §5). Hand-written on purpose:
//! the surface is small and codegen would cost more than it saves.

import { invoke } from "@tauri-apps/api/core";

export type WidgetKind = "clock" | "calendar" | "sysmon" | "weather" | "notes";
export type WidgetSize = "sm" | "md" | "lg";
export type ShellMode = "lock" | "edit";

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface WidgetConfig {
  id: string;
  kind: WidgetKind;
  monitor: string | null;
  anchor: "top-left" | "top-right" | "bottom-left" | "bottom-right" | "center";
  rect: Rect;
  size: WidgetSize;
  opacity: number;
  visible: boolean;
  locked: boolean;
  options: Record<string, unknown> | null;
}

export interface GeneralConfig {
  autostart: boolean;
  hideInFullscreen: boolean;
  gridSize: number;
  language: string;
  reducedMotion: string;
  debugOnTop: boolean;
}

export interface ThemeConfig {
  mode: string;
  material: string;
  accent: string;
  cornerRadius: number;
}

export interface AppConfig {
  schemaVersion: number;
  general: GeneralConfig;
  theme: ThemeConfig;
  widgets: WidgetConfig[];
}

export interface MonitorInfo {
  device: string;
  fingerprint: string;
  left: number;
  top: number;
  right: number;
  bottom: number;
  workLeft: number;
  workTop: number;
  workRight: number;
  workBottom: number;
  scale: number;
  primary: boolean;
}

export interface AppliedMaterial {
  requested: string;
  actual: string;
  tint: [number, number, number, number];
  note: string;
}

export interface ThemeInfo {
  mode: "light" | "dark";
  dark: boolean;
  accent: string;
}

export interface Bootstrap {
  config: AppConfig;
  monitors: MonitorInfo[];
  material: AppliedMaterial;
  theme: ThemeInfo;
  mode: ShellMode;
  version: string;
  debugOnTop: boolean;
  configPath: string;
}

export interface Telemetry {
  ts: number;
  cpu: number;
  cores: number[];
  memUsed: number;
  memTotal: number;
  memPercent: number;
  cpuSeries: number[];
  memSeries: number[];
}

export interface WallpaperSample {
  dataUrl: string;
  tookMs: number;
  width: number;
  height: number;
  source: string;
  /** 0..1 perceived luminance of the tinted crop; drives the text tone flip. */
  luminance: number;
}

export const EVENTS = {
  telemetry: "telemetry",
  weather: "weather",
  theme: "theme",
  shellState: "shell-state",
  configChanged: "config-changed",
  wallpaperRefresh: "wallpaper-refresh",
} as const;

export function getBootstrap(): Promise<Bootstrap> {
  return invoke<Bootstrap>("get_bootstrap");
}

export function setMode(mode: ShellMode): Promise<string> {
  return invoke<string>("set_mode", { mode });
}

export function updateWidget(id: string, patch: Record<string, unknown>): Promise<WidgetConfig> {
  return invoke<WidgetConfig>("update_widget", { id, patch });
}

export function setMaterial(material: string): Promise<unknown> {
  return invoke("set_material", { material });
}

export function diagnose(): Promise<unknown> {
  return invoke("diagnose");
}

/** Blurred crop of the wallpaper behind this window (see `platform/win/wallpaper.rs`). */
export function getWallpaper(): Promise<WallpaperSample> {
  return invoke<WallpaperSample>("get_wallpaper");
}

export function quit(): Promise<void> {
  return invoke("quit");
}
