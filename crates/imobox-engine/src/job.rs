//! OS process job management so spawned proxy cores are always terminated
//! if imoBox exits unexpectedly or is killed.

#[cfg(windows)]
mod imp {
    use std::mem::size_of;
    use std::ptr::null_mut;

    use tracing::warn;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    pub struct ProcessJob {
        handle: HANDLE,
    }

    // HANDLE is thread-safe for AssignProcessToJobObject / CloseHandle.
    unsafe impl Send for ProcessJob {}
    unsafe impl Sync for ProcessJob {}

    impl ProcessJob {
        pub fn new() -> Option<Self> {
            unsafe {
                let handle = CreateJobObjectW(null_mut(), null_mut());
                if handle.is_null() {
                    warn!("CreateJobObjectW failed");
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const _,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    warn!("SetInformationJobObject failed");
                    CloseHandle(handle);
                    return None;
                }
                Some(Self { handle })
            }
        }

        pub fn assign_pid(&self, pid: u32) {
            unsafe {
                let proc_handle = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                if proc_handle.is_null() {
                    warn!("OpenProcess failed for pid {pid}");
                    return;
                }
                let ok = AssignProcessToJobObject(self.handle, proc_handle);
                if ok == 0 {
                    warn!("AssignProcessToJobObject failed for pid {pid}");
                }
                CloseHandle(proc_handle);
            }
        }
    }

    impl Drop for ProcessJob {
        fn drop(&mut self) {
            unsafe {
                if !self.handle.is_null() {
                    CloseHandle(self.handle);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct ProcessJob;

    impl ProcessJob {
        pub fn new() -> Option<Self> {
            Some(Self)
        }

        pub fn assign_pid(&self, _pid: u32) {}
    }
}

pub use imp::ProcessJob;
