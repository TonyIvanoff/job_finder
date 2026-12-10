//! Settings commands (spec §8, plan 8.2): read the UI-editable settings,
//! save a whitelisted patch (validated before writing), preview query text,
//! switch the interface language.

use crate::commands::CmdError;
use crate::state::AppState;
use jf_core::overrides::Overrides;
use jf_core::query::parse_queries as parse_query_text;
use jf_core::settings::{SETTINGS_KEYS, check_whitelist, validate_config};
use jf_platform::constants::CONFIG_FILE;
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::Path;
use tauri::State;

/// The UI-editable settings: whitelisted path → effective value.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct Settings {
    /// Path (e.g. `salary.min`) → value.
    #[ts(type = "Record<string, unknown>")]
    pub values: Map<String, Value>,
}

/// A dotted path in a JSON value.
fn walk<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |cur, seg| cur.get(seg))
}

/// The whitelisted values of merged settings.
pub fn settings_values(merged: &Value) -> Map<String, Value> {
    SETTINGS_KEYS
        .iter()
        .filter_map(|k| walk(merged, k).map(|v| ((*k).to_string(), v.clone())))
        .collect()
}

/// A patch as dotted leaf paths: nested objects are walked, anything else
/// (arrays, scalars, empty objects) is a leaf.
pub fn flatten(patch: &Value) -> Vec<(String, Value)> {
    /// Recursive half.
    fn go(prefix: &str, v: &Value, out: &mut Vec<(String, Value)>) {
        match v {
            Value::Object(m) if !m.is_empty() => {
                for (k, child) in m {
                    let path = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    go(&path, child, out);
                }
            }
            leaf => out.push((prefix.to_string(), leaf.clone())),
        }
    }
    let mut out = Vec::new();
    if matches!(patch, Value::Object(_)) {
        go("", patch, &mut out);
    }
    out
}

/// Apply a whitelisted patch to `config.json`: whitelist → set each leaf →
/// typed config → value rules; saved only if all pass. Returns the new values.
pub fn save_patch(config: &Path, patch: &Value) -> Result<Map<String, Value>, CmdError> {
    if !patch.is_object() {
        return Err(CmdError::new("BAD_PATCH", "patch must be an object"));
    }
    check_whitelist(patch).map_err(|e| CmdError::new(e.code(), e))?;
    let mut o = Overrides::load(config).map_err(|e| CmdError::new("CONFIG_ERROR", e))?;
    for (path, value) in flatten(patch) {
        o.set(&path, value).map_err(|e| CmdError::new("BAD_PATCH", e))?;
    }
    let cfg = o.config().map_err(|e| CmdError::new("INVALID_VALUE", e))?;
    validate_config(&cfg).map_err(|e| CmdError::new(e.code(), e))?;
    o.save(config).map_err(|e| CmdError::new("CONFIG_ERROR", e))?;
    Ok(settings_values(
        &o.merged().map_err(|e| CmdError::new("CONFIG_ERROR", e))?,
    ))
}

/// Read the editable settings.
pub fn load_values(config: &Path) -> Result<Map<String, Value>, CmdError> {
    let o = Overrides::load(config).map_err(|e| CmdError::new("CONFIG_ERROR", e))?;
    Ok(settings_values(
        &o.merged().map_err(|e| CmdError::new("CONFIG_ERROR", e))?,
    ))
}

/// The editable settings.
#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<Settings, CmdError> {
    Ok(Settings {
        values: load_values(&state.data_dir.join(CONFIG_FILE))?,
    })
}

/// Save a patch of editable settings. A running scan keeps the settings it
/// started with.
#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, patch: Value) -> Result<Settings, CmdError> {
    Ok(Settings {
        values: save_patch(&state.data_dir.join(CONFIG_FILE), &patch)?,
    })
}

/// The query/skill text preview (spec §8.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct QueryPreview {
    /// Items kept.
    pub items: Vec<String>,
    /// Items found before the cap.
    pub total: usize,
    /// Warning codes (`UNCLOSED_QUOTE`, `OVER_MAX`).
    pub warnings: Vec<String>,
}

/// Parse query or skill text the way saving will (spec §8.1; D14: Rust only).
#[tauri::command]
pub fn parse_queries(text: String, max: usize) -> QueryPreview {
    let p = parse_query_text(&text, max.min(1000));
    QueryPreview {
        items: p.items,
        total: p.total,
        warnings: p.warnings.iter().map(|w| w.code().to_string()).collect(),
    }
}

/// Switch the interface language; the menus are rebuilt in it.
#[tauri::command]
pub fn set_ui_lang(app: tauri::AppHandle, lang: String) -> Result<(), CmdError> {
    crate::actions::switch_lang(&app, &lang)
}

/// Save the interface scale (0.85–1.25; the page scales itself). Out of
/// range → `OUT_OF_RANGE`, nothing saved.
#[tauri::command]
pub fn set_ui_scale(state: State<'_, AppState>, scale: f64) -> Result<(), CmdError> {
    save_patch(
        &state.data_dir.join(CONFIG_FILE),
        &serde_json::json!({ "ui_scale": scale }),
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use serde_json::json;

    #[test]
    fn flatten_paths() {
        let f = flatten(&json!({"salary": {"min": 3000, "include_unknown": false}, "keywords": ["pm"], "x": {}}));
        assert_eq!(
            f,
            [
                ("keywords".to_string(), json!(["pm"])),
                ("salary.include_unknown".to_string(), json!(false)),
                ("salary.min".to_string(), json!(3000)),
                ("x".to_string(), json!({})),
            ]
        );
        assert!(flatten(&json!(3)).is_empty());
    }

    /// The scale is saved in range only; a refused value leaves config.json alone.
    #[test]
    fn ui_scale_saved_in_range_only() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.json");
        let v = save_patch(&config, &json!({"ui_scale": 1.25})).unwrap();
        assert_eq!(v["ui_scale"], json!(1.25));
        let before = std::fs::read_to_string(&config).unwrap();
        assert_eq!(
            save_patch(&config, &json!({"ui_scale": 1.3})).unwrap_err().code,
            "OUT_OF_RANGE"
        );
        assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
    }

    #[test]
    fn save_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.json");
        let v = load_values(&config).unwrap();
        assert_eq!(v.len(), SETTINGS_KEYS.len());
        assert_eq!(v["ui_lang"], "en");
        let v = save_patch(
            &config,
            &json!({"salary": {"min": 3000}, "keywords": ["pm"], "ui_lang": "lt"}),
        )
        .unwrap();
        assert_eq!(
            (v["salary.min"].clone(), v["ui_lang"].clone()),
            (json!(3000), json!("lt"))
        );
        let before = std::fs::read_to_string(&config).unwrap();
        // Not whitelisted, invalid type, rule violation, not an object: nothing saved.
        for (patch, code) in [
            (json!({"rate": {"interval_seconds": 1}}), "NOT_WHITELISTED"),
            (json!({"min_score": "high"}), "INVALID_VALUE"),
            (json!({"regions": []}), "NO_REGIONS"),
            (json!([1]), "BAD_PATCH"),
        ] {
            assert_eq!(save_patch(&config, &patch).unwrap_err().code, code, "{patch}");
        }
        assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
    }

    #[test]
    fn query_preview() {
        let p = parse_queries("\"project manager\", pm, PM, \"open".into(), 2);
        assert_eq!(p.items, ["project manager", "pm"]);
        assert!(p.warnings.contains(&"UNCLOSED_QUOTE".to_string()) && p.warnings.contains(&"OVER_MAX".to_string()));
    }
}
