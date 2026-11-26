pub mod window;

/// Window label for a widget id, e.g. `clock-1` -> `widget-clock-1`.
pub fn label_for(id: &str) -> String {
    format!("widget-{id}")
}

pub fn id_from_label(label: &str) -> &str {
    label.strip_prefix("widget-").unwrap_or(label)
}
