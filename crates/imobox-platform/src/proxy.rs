#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Networking::WinInet::{
        InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_DWORD, REG_SZ,
    };

    use crate::PlatformError;

    const INTERNET_SETTINGS_SUBKEY: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn set_reg_dword(hkey: HKEY, name: &str, value: u32) -> Result<(), PlatformError> {
        let wname = to_wide(name);
        let bytes = value.to_le_bytes();
        let status = unsafe {
            RegSetValueExW(
                hkey,
                wname.as_ptr(),
                0,
                REG_DWORD,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        };
        if status != 0 {
            return Err(PlatformError::SystemProxy(format!(
                "RegSetValueExW({name}) failed with code {status}"
            )));
        }
        Ok(())
    }

    fn set_reg_sz(hkey: HKEY, name: &str, value: &str) -> Result<(), PlatformError> {
        let wname = to_wide(name);
        let wval = to_wide(value);
        let byte_len = (wval.len() * std::mem::size_of::<u16>()) as u32;
        let status = unsafe {
            RegSetValueExW(
                hkey,
                wname.as_ptr(),
                0,
                REG_SZ,
                wval.as_ptr() as *const u8,
                byte_len,
            )
        };
        if status != 0 {
            return Err(PlatformError::SystemProxy(format!(
                "RegSetValueExW({name}) failed with code {status}"
            )));
        }
        Ok(())
    }

    fn notify_wininet() {
        unsafe {
            InternetSetOptionW(null_mut(), INTERNET_OPTION_SETTINGS_CHANGED, null(), 0);
            InternetSetOptionW(null_mut(), INTERNET_OPTION_REFRESH, null(), 0);
        }
    }

    pub fn enable_system_proxy(host: &str, port: u16, bypass: &str) -> Result<(), PlatformError> {
        let subkey = to_wide(INTERNET_SETTINGS_SUBKEY);
        let mut hkey: HKEY = null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if status != 0 {
            return Err(PlatformError::SystemProxy(format!(
                "RegOpenKeyExW failed with code {status}"
            )));
        }

        let server = format!("{host}:{port}");
        let res = (|| {
            set_reg_dword(hkey, "ProxyEnable", 1)?;
            set_reg_sz(hkey, "ProxyServer", &server)?;
            set_reg_sz(hkey, "ProxyOverride", bypass)?;
            Ok(())
        })();

        unsafe {
            RegCloseKey(hkey);
        }
        if res.is_ok() {
            notify_wininet();
        }
        res
    }

    pub fn disable_system_proxy() -> Result<(), PlatformError> {
        let subkey = to_wide(INTERNET_SETTINGS_SUBKEY);
        let mut hkey: HKEY = null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if status != 0 {
            return Err(PlatformError::SystemProxy(format!(
                "RegOpenKeyExW failed with code {status}"
            )));
        }

        let res = set_reg_dword(hkey, "ProxyEnable", 0);
        unsafe {
            RegCloseKey(hkey);
        }
        if res.is_ok() {
            notify_wininet();
        }
        res
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::Command;

    use crate::PlatformError;

    const NETWORKSETUP: &str = "/usr/sbin/networksetup";

    fn list_active_services() -> Result<Vec<String>, PlatformError> {
        let out = Command::new(NETWORKSETUP)
            .arg("-listallnetworkservices")
            .output()
            .map_err(|e| PlatformError::SystemProxy(format!("networksetup failed: {e}")))?;
        if !out.status.success() {
            return Err(PlatformError::SystemProxy(format!(
                "networksetup -listallnetworkservices exited {}",
                out.status
            )));
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let services: Vec<String> = stdout
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('*'))
            .map(str::to_string)
            .collect();
        Ok(services)
    }

    fn run_ns(args: &[&str]) {
        let _ = Command::new(NETWORKSETUP).args(args).output();
    }

    pub fn enable_system_proxy(host: &str, port: u16, _bypass: &str) -> Result<(), PlatformError> {
        let services = list_active_services()?;
        if services.is_empty() {
            return Err(PlatformError::SystemProxy(
                "未找到可用的 macOS 网络服务".to_string(),
            ));
        }
        let port_str = port.to_string();
        for svc in &services {
            run_ns(&["-setwebproxy", svc, host, &port_str]);
            run_ns(&["-setsecurewebproxy", svc, host, &port_str]);
            run_ns(&["-setsocksfirewallproxy", svc, host, &port_str]);
            run_ns(&["-setwebproxystate", svc, "on"]);
            run_ns(&["-setsecurewebproxystate", svc, "on"]);
            run_ns(&["-setsocksfirewallproxystate", svc, "on"]);
            run_ns(&[
                "-setproxybypassdomains",
                svc,
                "localhost",
                "127.0.0.1",
                "10.0.0.0/8",
                "172.16.0.0/12",
                "192.168.0.0/16",
                "*.local",
                "169.254/16",
            ]);
        }
        Ok(())
    }

    pub fn disable_system_proxy() -> Result<(), PlatformError> {
        let services = list_active_services()?;
        for svc in &services {
            run_ns(&["-setwebproxystate", svc, "off"]);
            run_ns(&["-setsecurewebproxystate", svc, "off"]);
            run_ns(&["-setsocksfirewallproxystate", svc, "off"]);
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use crate::PlatformError;

    pub fn enable_system_proxy(_host: &str, _port: u16, _bypass: &str) -> Result<(), PlatformError> {
        Err(PlatformError::UnsupportedPlatform)
    }

    pub fn disable_system_proxy() -> Result<(), PlatformError> {
        Ok(())
    }
}

pub use imp::{disable_system_proxy, enable_system_proxy};
