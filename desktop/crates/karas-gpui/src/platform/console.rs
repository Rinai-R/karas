//! Lets the window's program answer in the terminal it was started from.

/// On Windows a program with a window has no console. `karas-cli` is there for agents and scripts,
/// but someone may well type the name of this one.
#[cfg(windows)]
pub fn use_console_of_caller() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: it takes no memory. It fails if there is none, and then nobody reads the answer.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(not(windows))]
pub fn use_console_of_caller() {}
