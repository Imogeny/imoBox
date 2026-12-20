#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    use crate::PlatformError;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn is_elevated() -> bool {
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut ret_len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elevation as *mut _ as *mut _,
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            );
            CloseHandle(token);
            ok != 0 && elevation.TokenIsElevated != 0
        }
    }

    /// Relaunches the current executable with Administrator privileges (UAC prompt).
    pub fn relaunch_as_admin(args: &str) -> Result<(), PlatformError> {
        let exe = std::env::current_exe()
            .map_err(|e| PlatformError::Elevation(e.to_string()))?;
        let verb = to_wide("runas");
        let file = to_wide(&exe.to_string_lossy());
        let params = to_wide(args);

        let res = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                if args.is_empty() { null() } else { params.as_ptr() },
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (res as isize) <= 32 {
            return Err(PlatformError::Elevation(format!(
                "ShellExecuteW(runas) cancelled or failed (code={})",
                res as isize
            )));
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::Command;

    use crate::PlatformError;

    pub fn is_elevated() -> bool {
        Command::new("/usr/bin/id")
            .arg("-u")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim() == "0")
            .unwrap_or(false)
    }

    /// Relaunches the current executable with macOS Administrator privileges (native Touch ID / password dialog)
    /// so `sing-box` can allocate a `utun` interface without disabling SIP.
    pub fn relaunch_as_admin(args: &str) -> Result<(), PlatformError> {
        let exe = std::env::current_exe()
            .map_err(|e| PlatformError::Elevation(e.to_string()))?;
        let exe_escaped = exe
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let cmd_str = if args.trim().is_empty() {
            format!("\\\"{exe_escaped}\\\" >/dev/null 2>&1 &")
        } else {
            let args_escaped = args.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\\\"{exe_escaped}\\\" {args_escaped} >/dev/null 2>&1 &")
        };
        let script = format!("do shell script \"{cmd_str}\" with administrator privileges");
        let out = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| PlatformError::Elevation(format!("osascript failed: {e}")))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(PlatformError::Elevation(format!(
                "管理员授权已取消或失败: {}",
                stderr.trim()
            )));
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use crate::PlatformError;

    pub fn is_elevated() -> bool {
        false
    }

    pub fn relaunch_as_admin(_args: &str) -> Result<(), PlatformError> {
        Err(PlatformError::UnsupportedPlatform)
    }
}

pub use imp::{is_elevated, relaunch_as_admin};
