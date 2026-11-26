//! Chained schema migrations (docs/03 §6).
//!
//! Each step is a pure function so they are trivially testable, and the chain is
//! driven by `schemaVersion` alone - never by field sniffing.

use super::schema::{AppConfig, SCHEMA_VERSION};

/// Brings `cfg` up to `SCHEMA_VERSION`. Returns `true` when anything changed,
/// so the caller can persist immediately.
pub fn migrate(cfg: &mut AppConfig) -> bool {
    let mut changed = false;

    while cfg.schema_version < SCHEMA_VERSION {
        match cfg.schema_version {
            1 => {
                // v1 shipped `locked: true` before locking was implemented, so the
                // field was meaningless. Unlocking lets the user arrange widgets
                // after the upgrade instead of wondering why nothing drags.
                for widget in cfg.widgets.iter_mut() {
                    widget.locked = false;
                }
                cfg.schema_version = 2;
                changed = true;
            }
            2 => {
                // v3 added the dock. The field is serde-defaulted, so an older
                // config simply gains the seeded pinned list.
                cfg.schema_version = 3;
                changed = true;
            }
            other => {
                tracing::warn!(from = other, "unknown schema version, stopping migration");
                cfg.schema_version = SCHEMA_VERSION;
                changed = true;
            }
        }
    }

    changed
}
