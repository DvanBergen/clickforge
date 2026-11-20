pub mod system_tray;

pub use system_tray::{
    SystemTrayHandle, TrayEventCallback, build_status_tray_icon, spawn_system_tray,
    spawn_system_tray_with_callback,
};
