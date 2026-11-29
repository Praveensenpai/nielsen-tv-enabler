use super::*;
use std::collections::HashMap;
use std::sync::{Mutex, RwLock};

struct FakeDevice {
    responses: RwLock<HashMap<String, String>>,
    executed: RwLock<Vec<String>>,
}

impl FakeDevice {
    fn new() -> Self {
        Self {
            responses: RwLock::new(HashMap::new()),
            executed: RwLock::new(Vec::new()),
        }
    }

    fn set_response(&self, cmd: &str, resp: &str) {
        let mut map = self
            .responses
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.insert(cmd.to_string(), resp.to_string());
    }

    fn ran_cmds(&self) -> Vec<String> {
        self.executed
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl DeviceCommander for FakeDevice {
    fn run_shell(&self, _target: &str, command: &str) -> Result<String> {
        self.executed
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(command.to_string());
        let map = self
            .responses
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(map.get(command).cloned().unwrap_or_default())
    }
}

const COMP: &str = "com.nlsn.confluencetv/nielsen.imi.acsdk.services.NxtLogService";
const TALKBACK: &str = "com.google.android.marvin.talkback/.TalkBackService";

/// Serializes tests that mutate the process-wide re-bind backoff timestamp.
static REBIND_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn test_get_enabled_services_empty() -> Result<()> {
    let fake = FakeDevice::new();
    fake.set_response("settings get secure enabled_accessibility_services", "null");
    let services = get_enabled_services(&fake, "target")?;
    assert_eq!(services, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_get_enabled_services_parsed() -> Result<()> {
    let fake = FakeDevice::new();
    fake.set_response(
        "settings get secure enabled_accessibility_services",
        "com.google/TalkBack:com.nlsn.tv/.AccService",
    );
    let services = get_enabled_services(&fake, "target")?;
    assert_eq!(services.len(), 2);
    assert_eq!(services[0], "com.google/TalkBack");
    assert_eq!(services[1], "com.nlsn.tv/.AccService");
    Ok(())
}

#[test]
fn test_global_accessibility_enabled() -> Result<()> {
    let fake = FakeDevice::new();
    fake.set_response("settings get secure accessibility_enabled", "1\n");
    assert!(is_global_accessibility_enabled(&fake, "target")?);

    fake.set_response("settings get secure accessibility_enabled", "0\n");
    assert!(!is_global_accessibility_enabled(&fake, "target")?);
    Ok(())
}

#[test]
fn test_parse_is_service_bound_empty() {
    let dump = "User state[\n     Bound services:{}\n     Enabled services:{{com.nlsn/svc}}\n]";
    assert!(!parse_is_service_bound(dump, "com.nlsn/svc"));
}

#[test]
fn test_parse_is_service_bound_confluence() {
    let dump = "User state[\n     Bound services:{Service[label=ConfluenceTV, feedbackType[FEEDBACK_GENERIC]]}\n]";
    assert!(parse_is_service_bound(dump, COMP));
}

#[test]
fn test_parse_is_service_bound_exact_component() {
    let dump = "User state[\n     Bound services:{com.nlsn.confluencetv/nielsen.imi.acsdk.services.NxtLogService}\n]";
    assert!(parse_is_service_bound(dump, COMP));
}

#[test]
fn test_parse_is_service_bound_other_service() {
    let dump = "User state[\n     Bound services:{Service[label=TalkBack]}\n]";
    assert!(!parse_is_service_bound(dump, COMP));
}

#[test]
fn test_is_nielsen_match() {
    assert!(is_nielsen_match(COMP, COMP));
    assert!(is_nielsen_match(
        "com.nlsn.confluencetv/nlsn.service",
        "com.nielsen.app/service"
    ));
    assert!(!is_nielsen_match(TALKBACK, COMP));
}

#[test]
fn test_ensure_accessibility_rebinds_and_preserves_other_services() -> Result<()> {
    let _guard = REBIND_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    reset_rebind_backoff();
    let fake = FakeDevice::new();
    fake.set_response(
        "settings get secure enabled_accessibility_services",
        &format!("{TALKBACK}:{COMP}"),
    );
    fake.set_response("settings get secure accessibility_enabled", "1\n");
    fake.set_response("dumpsys accessibility", "Bound services:{}\n");
    assert!(ensure_accessibility_enabled(&fake, "target", COMP)?);

    let cmds = fake.ran_cmds();
    assert!(cmds.iter().any(|c| c.contains(&format!("\"{TALKBACK}\""))));
    assert!(
        cmds.iter()
            .any(|c| c.contains(&format!("\"{TALKBACK}:{COMP}\"")))
    );
    Ok(())
}

#[test]
fn test_ensure_accessibility_respects_rebind_backoff() -> Result<()> {
    let _guard = REBIND_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    reset_rebind_backoff();
    let fake = FakeDevice::new();
    fake.set_response("settings get secure enabled_accessibility_services", COMP);
    fake.set_response("settings get secure accessibility_enabled", "1\n");
    fake.set_response("dumpsys accessibility", "Bound services:{}\n");
    assert!(ensure_accessibility_enabled(&fake, "target", COMP)?);
    assert!(!ensure_accessibility_enabled(&fake, "target", COMP)?);
    Ok(())
}

#[test]
fn test_parse_is_service_binding() {
    let dump = "Bound services:{}\n     Binding services:{{com.nlsn.confluencetv/nielsen.imi.acsdk.services.NxtLogService}}";
    assert!(parse_is_service_binding(dump, COMP));
    assert!(!parse_is_service_bound(dump, COMP));
}

#[test]
fn test_ensure_accessibility_waits_when_binding() -> Result<()> {
    let fake = FakeDevice::new();
    fake.set_response("settings get secure enabled_accessibility_services", COMP);
    fake.set_response("settings get secure accessibility_enabled", "1\n");
    let dump = "Bound services:{}\n Binding services:{{com.nlsn.confluencetv/nielsen.imi.acsdk.services.NxtLogService}}";
    fake.set_response("dumpsys accessibility", dump);
    assert!(!ensure_accessibility_enabled(&fake, "target", COMP)?);
    Ok(())
}

#[test]
fn test_ensure_accessibility_skips_when_bound() -> Result<()> {
    let fake = FakeDevice::new();
    fake.set_response("settings get secure enabled_accessibility_services", COMP);
    fake.set_response("settings get secure accessibility_enabled", "1\n");
    fake.set_response(
        "dumpsys accessibility",
        "Bound services:{Service[label=ConfluenceTV]}",
    );
    assert!(!ensure_accessibility_enabled(&fake, "target", COMP)?);
    Ok(())
}
