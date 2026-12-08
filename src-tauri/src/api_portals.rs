//! Own job portals (spec §3.2, plan 8.2): list, test (SSRF guard + robots,
//! through the polite portal client), add only what was tested, toggle,
//! delete. The list is saved as the `custom_sources` setting.

use crate::api_settings::save_patch;
use crate::commands::CmdError;
use crate::runner::{Sink, clients};
use crate::state::AppState;
use jf_core::config::{Config, CustomSource, Region};
use jf_core::overrides::Overrides;
use jf_net::clock::{Clock, SystemClock};
use jf_net::ssrf::SystemResolver;
use jf_platform::constants::CONFIG_FILE;
use jf_sources::portal::{PortalDraft, add_portal, test_keyword, test_portal};
use serde::Serialize;
use std::path::Path;
use std::sync::{Arc, PoisonError};
use tauri::State;

/// One portal for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PortalView {
    /// Id.
    pub id: String,
    /// Name.
    pub name: String,
    /// Search URL (`{kw}` marks the search word).
    pub url: String,
    /// Link pattern, if set.
    pub pattern: Option<String>,
    /// `lt` or `eu`.
    pub region: String,
    /// Takes part in scans.
    pub enabled: bool,
}

impl From<&CustomSource> for PortalView {
    fn from(s: &CustomSource) -> Self {
        Self {
            id: s.id.clone(),
            name: s.name.clone(),
            url: s.url.clone(),
            pattern: s.pattern.clone(),
            region: if s.region == Region::Eu { "eu" } else { "lt" }.to_string(),
            enabled: s.enabled,
        }
    }
}

/// A portal test result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct PortalTestView {
    /// The tested URL.
    pub url: String,
    /// Jobs found.
    pub found: usize,
    /// `html` or `feed`.
    pub kind: String,
    /// Detected or given link pattern.
    pub pattern: Option<String>,
    /// Up to a few (title, url) samples.
    pub samples: Vec<(String, String)>,
}

/// The current config.
fn config(data_dir: &Path) -> Result<Config, CmdError> {
    Overrides::load(&data_dir.join(CONFIG_FILE))
        .and_then(|o| o.config())
        .map_err(|e| CmdError::new("CONFIG_ERROR", e))
}

/// Save the portal list; returns it as views.
fn save(data_dir: &Path, list: &[CustomSource]) -> Result<Vec<PortalView>, CmdError> {
    let value = serde_json::to_value(list).map_err(|e| CmdError::new("CONFIG_ERROR", e))?;
    save_patch(
        &data_dir.join(CONFIG_FILE),
        &serde_json::json!({ "custom_sources": value }),
    )?;
    Ok(list.iter().map(PortalView::from).collect())
}

/// The list with portal `id` switched on or off.
pub fn toggled(list: &[CustomSource], id: &str, enabled: bool) -> Result<Vec<CustomSource>, CmdError> {
    let mut out = list.to_vec();
    let p = out
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| CmdError::new("NO_SUCH_PORTAL", id))?;
    p.enabled = enabled;
    Ok(out)
}

/// The list without portal `id`.
pub fn deleted(list: &[CustomSource], id: &str) -> Result<Vec<CustomSource>, CmdError> {
    if !list.iter().any(|p| p.id == id) {
        return Err(CmdError::new("NO_SUCH_PORTAL", id));
    }
    Ok(list.iter().filter(|p| p.id != id).cloned().collect())
}

/// The portals.
#[tauri::command]
pub fn portals_list(state: State<'_, AppState>) -> Result<Vec<PortalView>, CmdError> {
    Ok(config(&state.data_dir)?
        .custom_sources
        .iter()
        .map(PortalView::from)
        .collect())
}

/// Test a portal URL (refused while scanning, so a test never doubles the
/// requests to a host). Remembers the URL so it can be added.
#[tauri::command]
pub async fn portal_test(
    state: State<'_, AppState>,
    url: String,
    pattern: Option<String>,
) -> Result<PortalTestView, CmdError> {
    if state.is_scanning() {
        return Err(CmdError::new("SCAN_RUNNING", "a scan is running"));
    }
    let cfg = config(&state.data_dir)?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let quiet: Sink = Arc::new(|_| {});
    let c = clients(&cfg, &state.data_dir, clock, &quiet)?;
    let pattern = pattern.filter(|p| !p.trim().is_empty());
    let report = test_portal(
        &c.portal_client,
        &c.portal_robots,
        &SystemResolver,
        &url,
        pattern.as_deref(),
        test_keyword(&cfg.keywords),
    )
    .await
    .map_err(|e| CmdError::new(e.code(), e))?;
    *state.tested_portal.lock().unwrap_or_else(PoisonError::into_inner) = Some(url.trim().to_string());
    Ok(PortalTestView {
        url: report.url,
        found: report.found,
        kind: serde_json::to_value(report.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
        pattern: report.pattern,
        samples: report.samples.into_iter().map(|s| (s.title, s.url)).collect(),
    })
}

/// Add the tested portal.
#[tauri::command]
pub fn portal_add(
    state: State<'_, AppState>,
    name: String,
    url: String,
    pattern: Option<String>,
    region: String,
) -> Result<Vec<PortalView>, CmdError> {
    let cfg = config(&state.data_dir)?;
    let region = if region == "eu" { Region::Eu } else { Region::Lt };
    let draft = PortalDraft {
        name,
        url,
        pattern: pattern.unwrap_or_default(),
        region,
    };
    let tested = state
        .tested_portal
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let portal = add_portal(&cfg.custom_sources, &draft, tested.as_deref()).map_err(|e| CmdError::new(e.code(), e))?;
    let mut list = cfg.custom_sources;
    list.push(portal);
    let out = save(&state.data_dir, &list)?;
    *state.tested_portal.lock().unwrap_or_else(PoisonError::into_inner) = None;
    Ok(out)
}

/// Switch a portal on or off.
#[tauri::command]
pub fn portal_toggle(state: State<'_, AppState>, id: String, enabled: bool) -> Result<Vec<PortalView>, CmdError> {
    let cfg = config(&state.data_dir)?;
    save(&state.data_dir, &toggled(&cfg.custom_sources, &id, enabled)?)
}

/// Delete a portal.
#[tauri::command]
pub fn portal_delete(state: State<'_, AppState>, id: String) -> Result<Vec<PortalView>, CmdError> {
    let cfg = config(&state.data_dir)?;
    save(&state.data_dir, &deleted(&cfg.custom_sources, &id)?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A portal.
    fn p(id: &str) -> CustomSource {
        CustomSource {
            id: id.into(),
            name: id.into(),
            url: format!("https://{id}.lt/jobs?q={{kw}}"),
            pattern: None,
            region: Region::Lt,
            enabled: true,
        }
    }

    #[test]
    fn toggle_delete_save() {
        let dir = tempfile::tempdir().unwrap();
        let list = vec![p("a"), p("b")];
        let off = toggled(&list, "b", false).unwrap();
        assert!(!off[1].enabled && off[0].enabled);
        assert_eq!(toggled(&list, "x", false).unwrap_err().code, "NO_SUCH_PORTAL");
        assert_eq!(deleted(&list, "a").unwrap(), [p("b")]);
        assert_eq!(deleted(&list, "x").unwrap_err().code, "NO_SUCH_PORTAL");
        let views = save(dir.path(), &off).unwrap();
        assert_eq!(views[1].region, "lt");
        assert_eq!(config(dir.path()).unwrap().custom_sources, off);
    }
}
