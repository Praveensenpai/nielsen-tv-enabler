# CODEBASE.md: nielsen-tv-enabler Semantic Digest

> **Notice**: AI-optimized semantic index. Do not write narrative prose. Keep token density high.

## 1. System Topology & Data Flow
```text
Entrypoint ──> CLI/Parser ──> Domain Logic ──> Infra/IO
```

## 2. Global Constraints & Architecture Patterns
- **Primary Language**: Rust 2021 edition
- **Architectural Paradigm**: Role-based (domain/, infra/, api/cli/, tui/)
- **Hard Constraints**: <400 lines/file, <60 lines/fn, zero production unwrap(), 0 warnings.
- **Target Distribution**: Linux x86_64 standalone binary

## 3. Module & Interface Skeleton

### `src/app/daemon.rs` (Role: general, Lines: 273)
- **Responsibility**: Core general logic in src/app/daemon.rs
- **Imports**: use super :: resolve :: resolve_tv_ip_throttled , use crate :: config :: Config , use crate :: domain :: sync :: DailySyncTracker , use crate :: domain :: vpn :: { self , VpnCycleTracker , VpnPulseOptions } , use crate :: domain :: { prompt , service , sync } , use crate :: infra :: adb :: { AdbClient , DeviceStatus } , use anyhow :: Result , use log :: { info , warn } , use std :: path :: Path , use std :: thread , use std :: time :: { Duration , Instant } 
- **Public Functions & Signatures**:
  ```rust
  fn run_daemon (adb : & AdbClient , mut cfg : Config , config_path : & Path) -> Result < () >
  fn resolve_tv_ip (adb : & AdbClient , cfg : & mut Config , config_path : & Path) -> Result < String >
  ```

### `src/app/resolve.rs` (Role: general, Lines: 199)
- **Responsibility**: Core general logic in src/app/resolve.rs
- **Imports**: use crate :: config :: Config , use crate :: infra :: adb :: AdbClient , use crate :: infra :: scanner :: Scanner , use anyhow :: { Result , bail } , use log :: info , use std :: path :: Path , use std :: time :: { Duration , Instant } 

### `src/app.rs` (Role: general, Lines: 290)
- **Responsibility**: Core general logic in src/app.rs
- **Imports**: pub use daemon :: run_daemon , use crate :: cli :: Args , use crate :: config :: Config , use crate :: domain :: { prompt , service , sync , vpn } , use crate :: infra :: adb :: { AdbClient , DeviceStatus } , use crate :: infra :: scanner :: Scanner , use crate :: infra :: systemd :: SystemdManager , use anyhow :: { Result , bail } , use log :: info , use std :: path :: Path 
- **Public Functions & Signatures**:
  ```rust
  fn run (args : & Args) -> Result < () >
  fn resolve_target_device (adb : & AdbClient , cfg : & mut Config , config_path : & Path ,) -> Result < (String , String) >
  ```

### `src/cli.rs` (Role: cli, Lines: 101)
- **Responsibility**: Core cli logic in src/cli.rs
- **Imports**: use clap :: Parser , use std :: path :: PathBuf 
- **Types & Enums**:
  ```rust
  pub struct RunFlags
  pub struct ActionFlags
  pub struct ServiceFlags
  pub struct Args
  ```

### `src/config.rs` (Role: general, Lines: 202)
- **Responsibility**: Core general logic in src/config.rs
- **Imports**: use anyhow :: { Context , Result } , use log :: { debug , info } , use serde :: { Deserialize , Serialize } , use std :: fs , use std :: path :: { Path , PathBuf } 
- **Types & Enums**:
  ```rust
  pub struct Config
  ```
- **Public Functions & Signatures**:
  ```rust
  fn tailscale_pkg (& self) -> Option < & str >
  fn load_or_create (custom_path : Option < & Path >) -> Result < (Self , PathBuf) >
  fn save (& self , path : & Path) -> Result < () >
  ```

### `src/domain/detect.rs` (Role: domain, Lines: 90)
- **Responsibility**: Core domain logic in src/domain/detect.rs
- **Imports**: use crate :: domain :: DeviceCommander , use anyhow :: Result , use log :: info , use regex :: Regex 
- **Public Functions & Signatures**:
  ```rust
  fn detect_nielsen_service (device : & impl DeviceCommander , device_target : & str ,) -> Result < Option < String > >
  ```

### `src/domain/device.rs` (Role: domain, Lines: 12)
- **Responsibility**: Core domain logic in src/domain/device.rs
- **Imports**: use anyhow :: Result 

### `src/domain/prompt.rs` (Role: domain, Lines: 329)
- **Responsibility**: Core domain logic in src/domain/prompt.rs
- **Imports**: use crate :: domain :: DeviceCommander , use anyhow :: Result , use log :: { debug , info } , use regex :: Regex , use std :: time :: { Duration , SystemTime , UNIX_EPOCH } 
- **Public Functions & Signatures**:
  ```rust
  fn handle_who_is_watching (device : & impl DeviceCommander , device_target : & str) -> Result < bool >
  fn humanized_reaction_delay () -> Duration
  ```

### `src/domain/service/tests.rs` (Role: domain, Lines: 190)
- **Responsibility**: Core domain logic in src/domain/service/tests.rs
- **Imports**: use super :: * , use std :: collections :: HashMap , use std :: sync :: { Mutex , RwLock } 

### `src/domain/service.rs` (Role: domain, Lines: 304)
- **Responsibility**: Core domain logic in src/domain/service.rs
- **Imports**: use crate :: domain :: DeviceCommander , pub use crate :: domain :: detect :: detect_nielsen_service , use anyhow :: Result , use log :: { debug , info , warn } , use std :: sync :: atomic :: { AtomicU64 , Ordering } , use std :: time :: { Duration , SystemTime , UNIX_EPOCH } 
- **Public Functions & Signatures**:
  ```rust
  fn get_enabled_services (device : & impl DeviceCommander , device_target : & str ,) -> Result < Vec < String > >
  fn is_global_accessibility_enabled (device : & impl DeviceCommander , device_target : & str ,) -> Result < bool >
  fn is_nielsen_match (service : & str , nielsen_component : & str) -> bool
  fn is_service_bound (device : & impl DeviceCommander , device_target : & str , nielsen_component : & str ,) -> bool
  fn parse_is_service_bound (dumpsys : & str , nielsen_component : & str) -> bool
  fn parse_is_service_binding (dumpsys : & str , nielsen_component : & str) -> bool
  fn ensure_accessibility_enabled (device : & impl DeviceCommander , device_target : & str , nielsen_component : & str ,) -> Result < bool >
  ```

### `src/domain/sync.rs` (Role: domain, Lines: 185)
- **Responsibility**: Core domain logic in src/domain/sync.rs
- **Imports**: use crate :: domain :: DeviceCommander , use anyhow :: Result , use log :: { debug , info } , use std :: time :: { Duration , Instant } 
- **Types & Enums**:
  ```rust
  pub struct DailySyncTracker
  ```
- **Public Functions & Signatures**:
  ```rust
  fn trigger_background_sync (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < () >
  fn find_nielsen_job_id (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Option < u32 >
  fn parse_job_id_from_dump (dump : & str , package_name : & str) -> Option < u32 >
  fn new (post_enable_delay_secs : u64 , jitter_mins : u32) -> Self
  fn is_sync_due (& self) -> bool
  fn mark_synced (& mut self)
  fn post_enable_delay (& self) -> Duration
  fn daily_interval (& self) -> Duration
  ```

### `src/domain/vpn/detect.rs` (Role: domain, Lines: 154)
- **Responsibility**: Core domain logic in src/domain/vpn/detect.rs
- **Imports**: use crate :: domain :: DeviceCommander , use anyhow :: Result 
- **Public Functions & Signatures**:
  ```rust
  fn is_vpn_tunnel_active (device : & impl DeviceCommander , device_target : & str) -> Result < bool >
  fn parse_proc_net_dev_has_tun (proc_net_dev : & str) -> bool
  fn active_vpn_package (device : & impl DeviceCommander , device_target : & str ,) -> Result < Option < String > >
  fn parse_active_vpn_package (dumpsys_vpn : & str) -> Option < String >
  fn is_always_on_vpn_configured (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < bool >
  fn is_vpn_active (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < bool >
  fn is_package_installed (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> bool
  fn is_notification_listener_live (device : & impl DeviceCommander , device_target : & str , component : & str ,) -> bool
  fn parse_is_listener_live (dumpsys_notification : & str , component : & str) -> bool
  ```

### `src/domain/vpn/permissions.rs` (Role: domain, Lines: 286)
- **Responsibility**: Core domain logic in src/domain/vpn/permissions.rs
- **Imports**: use super :: detect :: is_notification_listener_live , use crate :: domain :: DeviceCommander , use anyhow :: Result , use log :: { debug , info } , use std :: sync :: atomic :: { AtomicU64 , Ordering } , use std :: time :: { SystemTime , UNIX_EPOCH } 
- **Public Functions & Signatures**:
  ```rust
  fn ensure_appops_allowed (device : & impl DeviceCommander , device_target : & str , package_name : & str , ops : & [& str] ,) -> bool
  fn appop_is_allowed (appops_output : & str , op : & str) -> bool
  fn ensure_deviceidle_whitelisted (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> bool
  fn ensure_notification_listener_active (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < bool >
  fn parse_colon_list (raw : & str) -> Vec < String >
  fn ensure_nielsen_background_health (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < bool >
  fn grant_all_background_permissions (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < () >
  fn grant_vpn_appops (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < () >
  fn suppress_nielsen_vpn_takeover (device : & impl DeviceCommander , device_target : & str , package_name : & str ,)
  ```

### `src/domain/vpn/scheduler.rs` (Role: domain, Lines: 117)
- **Responsibility**: Core domain logic in src/domain/vpn/scheduler.rs
- **Imports**: use log :: warn , use std :: fs , use std :: path :: { Path , PathBuf } , use std :: time :: { Duration , SystemTime , UNIX_EPOCH } 
- **Types & Enums**:
  ```rust
  pub struct VpnCycleTracker
  ```
- **Public Functions & Signatures**:
  ```rust
  fn new (interval_hours : u64 , active_window_secs : u64) -> Self
  fn with_state_path (interval_hours : u64 , active_window_secs : u64 , state_path : PathBuf ,) -> Self
  const fn active_window (& self) -> Duration
  fn is_due (& self) -> bool
  fn is_due_at (& self , now_secs : u64) -> bool
  fn mark_attempt (& mut self)
  fn mark_completed (& mut self)
  ```

### `src/domain/vpn/tailscale.rs` (Role: domain, Lines: 277)
- **Responsibility**: Core domain logic in src/domain/vpn/tailscale.rs
- **Imports**: use super :: detect :: { active_vpn_package , is_package_installed , is_vpn_tunnel_active , parse_active_vpn_package , } , use super :: handle_vpn_dialog , use super :: permissions :: { ensure_appops_allowed , ensure_deviceidle_whitelisted , ensure_nielsen_background_health , grant_all_background_permissions , suppress_nielsen_vpn_takeover , } , use crate :: domain :: { DeviceCommander , service , sync } , use anyhow :: Result , use log :: { debug , info , warn } , use std :: thread , use std :: time :: Duration 
- **Types & Enums**:
  ```rust
  pub struct VpnPulseOptions
  ```
- **Public Functions & Signatures**:
  ```rust
  fn clear_always_on_vpn_setting (device : & impl DeviceCommander , device_target : & str)
  fn ensure_tailscale_connected (device : & impl DeviceCommander , device_target : & str , nielsen_package : & str , tailscale_package : Option < & str > ,) -> Result < bool >
  fn run_nielsen_vpn_pulse (device : & impl DeviceCommander , device_target : & str , opts : & VpnPulseOptions < '_ > ,) -> Result < bool >
  ```

### `src/domain/vpn/tests.rs` (Role: domain, Lines: 192)
- **Responsibility**: Core domain logic in src/domain/vpn/tests.rs
- **Imports**: use super :: permissions :: reset_listener_backoff , use super :: * , use std :: collections :: HashMap , use std :: sync :: { Mutex , RwLock } , use std :: time :: { SystemTime , UNIX_EPOCH } 

### `src/domain/vpn.rs` (Role: domain, Lines: 122)
- **Responsibility**: Core domain logic in src/domain/vpn.rs
- **Imports**: pub use detect :: { active_vpn_package , is_always_on_vpn_configured , is_notification_listener_live , is_package_installed , is_vpn_active , is_vpn_tunnel_active , parse_active_vpn_package , parse_is_listener_live , parse_proc_net_dev_has_tun , } , pub use permissions :: { NIELSEN_LISTENER_CLASS , ensure_nielsen_background_health , ensure_notification_listener_active , grant_all_background_permissions , grant_vpn_appops , suppress_nielsen_vpn_takeover , } , pub use scheduler :: VpnCycleTracker , pub use tailscale :: { VpnPulseOptions , ensure_tailscale_connected , run_nielsen_vpn_pulse } , use crate :: domain :: DeviceCommander , use anyhow :: Result , use log :: { debug , info } , use regex :: Regex , use std :: time :: Duration 
- **Public Functions & Signatures**:
  ```rust
  fn ensure_vpn_enabled (device : & impl DeviceCommander , device_target : & str , package_name : & str ,) -> Result < bool >
  fn handle_vpn_dialog (device : & impl DeviceCommander , device_target : & str) -> Result < bool >
  fn extract_vpn_ok_button (ui_dump : & str) -> Option < (u32 , u32) >
  ```

### `src/domain.rs` (Role: domain, Lines: 11)
- **Responsibility**: Core domain logic in src/domain.rs
- **Imports**: pub use detect :: detect_nielsen_service , pub use device :: DeviceCommander 

### `src/infra/adb.rs` (Role: infra, Lines: 222)
- **Responsibility**: Core infra logic in src/infra/adb.rs
- **Imports**: use crate :: domain :: DeviceCommander , use anyhow :: { Context , Result , bail } , use log :: { debug , warn } , use std :: io :: Read , use std :: path :: { Path , PathBuf } , use std :: process :: { Command , Stdio } , use std :: thread , use std :: time :: { Duration , Instant } 
- **Types & Enums**:
  ```rust
  pub enum DeviceStatus
  pub struct DeviceInfo
  pub struct AdbClient
  ```
- **Public Functions & Signatures**:
  ```rust
  fn new (custom_path : Option < & str >) -> Result < Self >
  fn run_adb (& self , args : & [& str]) -> Result < String >
  fn connect (& self , ip : & str , port : u16) -> Result < bool >
  fn check_device_status (& self , device_target : & str) -> DeviceStatus
  fn list_attached_devices (& self) -> Result < Vec < DeviceInfo > >
  ```

### `src/infra/scanner.rs` (Role: infra, Lines: 396)
- **Responsibility**: Core infra logic in src/infra/scanner.rs
- **Imports**: use anyhow :: Result , use log :: info , use std :: net :: { IpAddr , Ipv4Addr , SocketAddr , TcpStream } , use std :: process :: Command , use std :: sync :: atomic :: { AtomicBool , AtomicUsize , Ordering } , use std :: sync :: mpsc , use std :: thread , use std :: time :: Duration 
- **Types & Enums**:
  ```rust
  pub struct Scanner
  ```
- **Public Functions & Signatures**:
  ```rust
  fn probe_tcp_port (ip : & str , port : u16 , timeout : Duration) -> bool
  fn detect_local_subnet_base () -> Option < (String , Ipv4Addr) >
  fn scan_nearby_for_adb (port : u16 , subnet_override : Option < & str > , prev_ip : Option < & str > ,) -> Option < String >
  fn scan_first_adb (port : u16 , subnet_override : Option < & str > , prev_ip : Option < & str > ,) -> Option < String >
  fn scan_subnet_for_adb (port : u16 , subnet_override : Option < & str > , quick_check_ip : Option < & str > ,) -> Result < Vec < String > >
  fn ordered_host_octets (center : Option < u8 >) -> Vec < u8 >
  ```

### `src/infra/systemd.rs` (Role: infra, Lines: 161)
- **Responsibility**: Core infra logic in src/infra/systemd.rs
- **Imports**: use anyhow :: { Context , Result , bail } , use log :: info , use std :: fs , use std :: path :: { Path , PathBuf } , use std :: process :: Command 
- **Types & Enums**:
  ```rust
  pub struct SystemdManager
  ```
- **Public Functions & Signatures**:
  ```rust
  fn get_service_file_path () -> Result < PathBuf >
  fn install () -> Result < () >
  fn uninstall () -> Result < () >
  fn status () -> Result < () >
  ```

### `src/infra.rs` (Role: infra, Lines: 5)
- **Responsibility**: Core infra logic in src/infra.rs

### `src/lib.rs` (Role: general, Lines: 7)
- **Responsibility**: Core general logic in src/lib.rs

### `src/main.rs` (Role: general, Lines: 38)
- **Responsibility**: Core general logic in src/main.rs
- **Imports**: use clap :: Parser , use nielsen_tv_enabler :: app , use nielsen_tv_enabler :: cli :: Args 

## 4. Execution Lifecycle Trace
1. **Startup**: Entrypoint parses CLI flags & dispatches command.
2. **Execution**: Core domain logic processes inputs and evaluates rules.
3. **Persistence / I/O**: Domain logic calls infra for disk/terminal I/O.
4. **Exit**: Graceful termination with standard exit codes.

## 5. Build, Test & Lint Gates (Not Runtime Verification)
```bash
cargo build --release --target x86_64-unknown-linux-gnu
cargo test --all-targets
cargo clippy --all-targets -- -D warnings && cargo fmt --check
# Gates only; verify changed behavior by running the app/binary/UI.
```
