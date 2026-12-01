use std::fs;
use std::path::Path;

use crate::model::Assembly;

/// Saves an `Assembly` to JSON (`.json`) or RON (`.ron`), selected by file extension.
pub fn save_assembly(assembly: &Assembly, path: &Path) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("json")
        .to_ascii_lowercase();

    let text = match ext.as_str() {
        "ron" => ron::ser::to_string_pretty(assembly, ron::ser::PrettyConfig::default())
            .map_err(|e| format!("Failed to serialize RON: {e}"))?,
        _ => serde_json::to_string_pretty(assembly)
            .map_err(|e| format!("Failed to serialize JSON: {e}"))?,
    };

    fs::write(path, text).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

/// Loads an `Assembly` from JSON or RON.
pub fn load_assembly(path: &Path) -> Result<Assembly, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("json")
        .to_ascii_lowercase();

    match ext.as_str() {
        "ron" => ron::from_str(&text).map_err(|e| format!("Failed to parse RON: {e}")),
        _ => serde_json::from_str(&text).map_err(|e| format!("Failed to parse JSON: {e}")),
    }
}
