//! 1 Hz system telemetry with a 60-point ring buffer kept on the Rust side so
//! the WebView only ever renders history it was handed (docs/03 §4).
//!
//! Sampling only runs when a visible widget actually consumes it: an idle shell
//! must not burn CPU just because the capability exists.

use std::time::Duration;

use serde::Serialize;
use sysinfo::System;
use tauri::{AppHandle, Emitter};

const SERIES_LEN: usize = 60;
/// Memory moves slowly; refreshing it every tick is pure waste.
const MEMORY_EVERY_N_TICKS: u32 = 5;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Telemetry {
    pub ts: i64,
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_percent: f32,
    pub cpu_series: Vec<f32>,
    pub mem_series: Vec<f32>,
}

pub fn start(app: AppHandle, enabled: bool) {
    if !enabled {
        tracing::info!("telemetry sampler idle: no visible sysmon widget");
        return;
    }

    let spawned = std::thread::Builder::new()
        .name("glance-telemetry".into())
        .spawn(move || run(app));
    if let Err(err) = spawned {
        tracing::error!("telemetry thread failed to start: {err}");
    }
}

fn run(app: AppHandle) {
    let mut system = match System::new() {
        Ok(system) => system,
        Err(err) => {
            tracing::error!("sysinfo init failed: {err:?}");
            return;
        }
    };

    // The first CPU sample has no baseline to compare against.
    system.refresh_cpu_usage();
    system.refresh_memory();
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);

    let mut cpu_series: Vec<f32> = Vec::with_capacity(SERIES_LEN);
    let mut mem_series: Vec<f32> = Vec::with_capacity(SERIES_LEN);
    let mut tick: u32 = 0;

    loop {
        system.refresh_cpu_usage();
        if tick % MEMORY_EVERY_N_TICKS == 0 {
            system.refresh_memory();
        }
        tick = tick.wrapping_add(1);

        let cpu = system.global_cpu_usage();
        let cores: Vec<f32> = system.cpus().iter().map(|core| core.usage()).collect();
        let mem_used = system.used_memory();
        let mem_total = system.total_memory();
        let mem_percent = if mem_total > 0 {
            (mem_used as f64 / mem_total as f64 * 100.0) as f32
        } else {
            0.0
        };

        push(&mut cpu_series, cpu);
        push(&mut mem_series, mem_percent);

        let payload = Telemetry {
            ts: chrono::Local::now().timestamp_millis(),
            cpu,
            cores,
            mem_used,
            mem_total,
            mem_percent,
            cpu_series: cpu_series.clone(),
            mem_series: mem_series.clone(),
        };

        if let Err(err) = app.emit(crate::ipc::events::TELEMETRY, &payload) {
            tracing::warn!("telemetry emit failed, stopping sampler: {err}");
            return;
        }

        std::thread::sleep(Duration::from_secs(1));
    }
}

fn push(series: &mut Vec<f32>, value: f32) {
    series.push(value);
    if series.len() > SERIES_LEN {
        series.remove(0);
    }
}
