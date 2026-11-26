//! Logging setup: console in dev, daily-rotated file in `%LOCALAPPDATA%\Glance\logs`.

use std::sync::OnceLock;

use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Registry};

/// Keeps the non-blocking file writer alive for the whole process lifetime.
static FILE_GUARD: OnceLock<tracing_appender::non_blocking::WorkerGuard> = OnceLock::new();

pub fn init() {
    let filter = std::env::var("GLANCE_LOG").unwrap_or_else(|_| {
        if cfg!(debug_assertions) {
            "glance_lib=debug,info".to_string()
        } else {
            "glance_lib=info,warn".to_string()
        }
    });
    let env_filter = EnvFilter::try_new(&filter).unwrap_or_else(|_| EnvFilter::new("info"));

    let console_layer = tracing_subscriber::fmt::layer()
        .with_target(false)
        .with_ansi(cfg!(debug_assertions));

    // A failed log directory must never prevent the app from starting.
    let file_layer = match open_log_file() {
        Some(writer) => Some(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_ansi(false)
                .with_writer(writer),
        ),
        None => None,
    };

    match file_layer {
        Some(layer) => {
            let _ = Registry::default()
                .with(env_filter)
                .with(console_layer)
                .with(layer)
                .try_init();
        }
        None => {
            let _ = Registry::default()
                .with(env_filter)
                .with(console_layer)
                .try_init();
        }
    }
}

fn open_log_file() -> Option<tracing_appender::non_blocking::NonBlocking> {
    let dir = crate::platform::log_dir()?;
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }

    let appender = tracing_appender::rolling::daily(&dir, "glance.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let _ = FILE_GUARD.set(guard);
    Some(writer)
}
