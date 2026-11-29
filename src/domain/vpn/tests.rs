use super::permissions::reset_listener_backoff;
use super::*;
use std::collections::HashMap;
use std::sync::{Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
struct FakeDevice {
    responses: RwLock<HashMap<String, String>>,
    executed: RwLock<Vec<String>>,
}

impl FakeDevice {
    fn set(&self, cmd: &str, resp: &str) {
        self.responses
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(cmd.to_string(), resp.to_string());
    }

    fn ran(&self, pattern: &str) -> bool {
        self.executed
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|c| c.contains(pattern))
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

static LISTENER_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn test_extract_vpn_ok_button_by_resource_id() {
    let xml = r#"<node class="android.widget.FrameLayout" package="com.android.vpndialogs">
        <node text="Connection request" resource-id="android:id/alertTitle" bounds="[100,100][500,200]" />
        <node text="Cancel" resource-id="android:id/button2" bounds="[200,600][350,700]" />
        <node text="OK" resource-id="android:id/button1" bounds="[400,600][550,700]" />
    </node>"#;
    assert_eq!(extract_vpn_ok_button(xml), Some((475, 650)));
}

#[test]
fn test_extract_vpn_ok_button_by_text() {
    let xml = r#"<node class="android.widget.FrameLayout" package="com.android.vpndialogs">
        <node text="Allow" bounds="[300,500][500,600]" />
    </node>"#;
    assert_eq!(extract_vpn_ok_button(xml), Some((400, 550)));
}

#[test]
fn test_extract_vpn_ok_button_missing() {
    let xml =
        r#"<node text="Cancel" resource-id="android:id/button2" bounds="[100,100][200,200]" />"#;
    assert_eq!(extract_vpn_ok_button(xml), None);
}

#[test]
fn test_is_vpn_tunnel_active_via_proc_net_dev() -> Result<()> {
    let fake = FakeDevice::default();
    fake.set(
        "cat /proc/net/dev",
        "  lo: 10 1 0\n  wlan0: 500 5 0\n  tun0: 4884 3 0\n",
    );
    assert!(is_vpn_tunnel_active(&fake, "target")?);

    fake.set("cat /proc/net/dev", "  lo: 10 1 0\n  wlan0: 500 5 0\n");
    fake.set("dumpsys vpn_management", "  Active vpn type: -1\n");
    assert!(!is_vpn_tunnel_active(&fake, "target")?);
    Ok(())
}

#[test]
fn test_parse_active_vpn_package_distinguishes_type() {
    let down = "VPNs:\n  0: com.nlsn.confluencetv\n    Active package name: com.nlsn.confluencetv\n    Active vpn type: -1\n";
    assert_eq!(parse_active_vpn_package(down), None);

    let up = "VPNs:\n  0: com.tailscale.ipn\n    Active package name: com.tailscale.ipn\n    Active vpn type: 1\n";
    assert_eq!(
        parse_active_vpn_package(up).as_deref(),
        Some("com.tailscale.ipn")
    );
}

#[test]
fn test_ensure_vpn_enabled_requires_live_vpn() -> Result<()> {
    let fake = FakeDevice::default();
    fake.set(
        "dumpsys vpn_management",
        "  Active package name: com.nlsn.confluencetv\n  Active vpn type: 1\n",
    );
    assert!(!ensure_vpn_enabled(
        &fake,
        "target",
        "com.nlsn.confluencetv"
    )?);

    let down_fake = FakeDevice::default();
    down_fake.set(
        "dumpsys vpn_management",
        "  Active package name: com.nlsn.confluencetv\n  Active vpn type: -1\n",
    );
    down_fake.set("dumpsys notification", "");
    assert!(ensure_vpn_enabled(
        &down_fake,
        "target",
        "com.nlsn.confluencetv"
    )?);
    assert!(down_fake.ran("AUTO_START allow"));
    assert!(down_fake.ran("am start-foreground-service -n com.nlsn.confluencetv/.ConService"));
    assert!(!down_fake.ran("always_on_vpn_app"));
    Ok(())
}

#[test]
fn test_notification_listener_preserves_existing_and_rebinds() -> Result<()> {
    let _guard = LISTENER_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    reset_listener_backoff();

    let fake = FakeDevice::default();
    fake.set(
        "settings get secure enabled_notification_listeners",
        "com.example/.OtherListener",
    );
    fake.set("dumpsys notification", "Live notification listeners (0):\n");

    assert!(ensure_notification_listener_active(
        &fake,
        "target",
        "com.nlsn.confluencetv"
    )?);
    assert!(
        fake.ran("com.example/.OtherListener:com.nlsn.confluencetv/nielsen.confluence.nlsdk.Clsdk")
    );
    assert!(fake.ran(
        "cmd notification disallow_listener com.nlsn.confluencetv/nielsen.confluence.nlsdk.Clsdk"
    ));
    assert!(fake.ran(
        "cmd notification allow_listener com.nlsn.confluencetv/nielsen.confluence.nlsdk.Clsdk"
    ));
    Ok(())
}

#[test]
fn test_parse_is_listener_live() {
    let dump = "\
    Live notification listeners (2):
      ComponentInfo{com.android.systemui/.Notif} (user -1): SYSTEM
      ComponentInfo{com.nlsn.confluencetv/nielsen.confluence.nlsdk.Clsdk} (user 0): Proxy
    Snoozed notification listeners (0):";
    assert!(parse_is_listener_live(
        dump,
        "com.nlsn.confluencetv/nielsen.confluence.nlsdk.Clsdk"
    ));
    assert!(!parse_is_listener_live(dump, "com.other/.Listener"));
}

#[test]
fn test_vpn_cycle_tracker_12h_gap_persisted() {
    let temp_dir = std::env::temp_dir().join(format!("nielsen_vpn_test_{}", std::process::id()));
    let state_file = temp_dir.join("vpn_last_sync");
    let _ = std::fs::remove_dir_all(&temp_dir);

    let mut tracker = VpnCycleTracker::with_state_path(12, 45, state_file.clone());
    assert!(tracker.is_due_at(1_700_000_000));
    tracker.mark_completed();

    let reloaded = VpnCycleTracker::with_state_path(12, 45, state_file);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    assert!(!reloaded.is_due_at(now + 3600));
    assert!(reloaded.is_due_at(now + 12 * 3600 + 1));

    let _ = std::fs::remove_dir_all(&temp_dir);
}
