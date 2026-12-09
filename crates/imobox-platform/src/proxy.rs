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

#[cfg(not(windows))]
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
