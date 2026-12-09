//! Memory working-set trimming helper for ultra-low idle RAM when hidden in tray.

#[cfg(windows)]
pub fn trim_working_set() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        // Passing (usize::MAX, usize::MAX) instructs Windows to trim unused pages
        // from this process's working set without imposing a hard cap.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}
