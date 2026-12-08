//! Guards on the shipped security settings (CLAUDE.md "Security", D58): the page's permissions and the CSP.

/// The page capability, as shipped.
const CAPABILITY: &str = include_str!("../capabilities/default.json");
/// The Tauri config, as shipped.
const CONF: &str = include_str!("../tauri.conf.json");

#[test]
fn page_gets_only_listen_and_the_file_picker() {
    let cap: serde_json::Value = serde_json::from_str(CAPABILITY).unwrap_or_default();
    assert_eq!(cap["windows"], serde_json::json!(["main"]));
    assert_eq!(
        cap["permissions"],
        serde_json::json!([
            "core:event:allow-listen",
            "core:event:allow-unlisten",
            "dialog:allow-open"
        ]),
        "widening the page's permissions needs a plan decision"
    );
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let files = std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0);
    assert_eq!(files, 1, "one capability file only");
}

#[test]
fn csp_is_strict_and_no_global_tauri() {
    let conf: serde_json::Value = serde_json::from_str(CONF).unwrap_or_default();
    let csp = conf["app"]["security"]["csp"].as_str().unwrap_or_default();
    for part in [
        "default-src 'self'",
        "script-src 'self'",
        "connect-src ipc: http://ipc.localhost",
    ] {
        assert!(csp.contains(part), "CSP lacks {part}");
    }
    for bad in ["unsafe-eval", "http:", "https:", "*"] {
        let rest = csp.replace("http://ipc.localhost", "");
        assert!(!rest.contains(bad), "CSP allows {bad}");
    }
    assert_eq!(conf["app"]["withGlobalTauri"], serde_json::json!(false));
    let windows = conf["app"]["windows"].as_array().map(Vec::len).unwrap_or(0);
    assert_eq!(windows, 1, "main window only");
}
