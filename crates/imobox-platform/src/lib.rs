pub mod elevation;
pub mod hotkey;
pub mod memory;
pub mod proxy;
pub mod tray;

use thiserror::Error;

pub use elevation::{is_elevated, relaunch_as_admin};
pub use hotkey::{parse_hotkey, HotkeyAction, HotkeyController};
pub use memory::trim_working_set;
pub use proxy::{disable_system_proxy, enable_system_proxy};
pub use tray::{TrayAction, TrayController, TrayVisualState};

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("system proxy error: {0}")]
    SystemProxy(String),

    #[error("elevation error: {0}")]
    Elevation(String),

    #[error("this operation is not yet implemented on this OS")]
    UnsupportedPlatform,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hotkeys_and_generates_tray_icons() {
        assert!(parse_hotkey("Ctrl+Alt+T").is_ok());
        assert!(parse_hotkey("Ctrl+Shift+F12").is_ok());
        assert!(parse_hotkey("InvalidKeyXYZ").is_err());

        for state in [
            TrayVisualState::Idle,
            TrayVisualState::SystemProxy,
            TrayVisualState::TunActive,
        ] {
            assert!(tray::generate_status_icon(state).is_ok());
        }
    }
}
