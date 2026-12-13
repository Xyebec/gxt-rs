use std::{
    io::IsTerminal,
    sync::atomic::{AtomicBool, Ordering},
};

pub static QUIET: AtomicBool = AtomicBool::new(false);
pub static COLOR_STDOUT: AtomicBool = AtomicBool::new(false);
pub static COLOR_STDERR: AtomicBool = AtomicBool::new(false);

pub fn setup_terminal() {
    let vt_enabled = init_console();
    let no_color = std::env::var_os("NO_COLOR").is_some();

    COLOR_STDOUT.store(
        vt_enabled && !no_color && std::io::stdout().is_terminal(),
        Ordering::Relaxed,
    );
    COLOR_STDERR.store(
        vt_enabled && !no_color && std::io::stderr().is_terminal(),
        Ordering::Relaxed,
    );
}

#[cfg(windows)]
fn init_console() -> bool {
    use std::os::windows::io::AsRawHandle;

    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    const CP_UTF8: u32 = 65001;

    unsafe extern "system" {
        fn GetConsoleMode(hConsoleHandle: *mut std::ffi::c_void, lpMode: *mut u32) -> i32;
        fn SetConsoleMode(hConsoleHandle: *mut std::ffi::c_void, dwMode: u32) -> i32;
        fn SetConsoleOutputCP(wCodePageID: u32) -> i32;
    }

    unsafe {
        SetConsoleOutputCP(CP_UTF8);

        let mut ok = true;
        for handle in [
            std::io::stdout().as_raw_handle(),
            std::io::stderr().as_raw_handle(),
        ] {
            let mut mode = 0;
            if GetConsoleMode(handle, &mut mode) != 0 {
                if SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) == 0 {
                    ok = false;
                }
            } else {
                ok = false;
            }
        }
        ok
    }
}

#[cfg(not(windows))]
fn init_console() -> bool {
    true
}

#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {
        if !crate::log::QUIET.load(::std::sync::atomic::Ordering::Relaxed) {
            if crate::log::COLOR_STDOUT.load(::std::sync::atomic::Ordering::Relaxed) {
                println!("  \x1b[36m>\x1b[0m {}", format_args!($($arg)*));
            } else {
                println!("  > {}", format_args!($($arg)*));
            }
        }
    };
}

#[macro_export]
macro_rules! success {
    ($($arg:tt)*) => {
        if !crate::log::QUIET.load(::std::sync::atomic::Ordering::Relaxed) {
            if crate::log::COLOR_STDOUT.load(::std::sync::atomic::Ordering::Relaxed) {
                println!("\x1b[1;32m[OK]\x1b[0m \x1b[1m{}\x1b[0m", format_args!($($arg)*));
            } else {
                println!("[OK] {}", format_args!($($arg)*));
            }
        }
    };
}

#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => {
        if !crate::log::QUIET.load(::std::sync::atomic::Ordering::Relaxed) {
            if crate::log::COLOR_STDERR.load(::std::sync::atomic::Ordering::Relaxed) {
                eprintln!("  \x1b[1;33m[WARN]\x1b[0m \x1b[33m{}\x1b[0m", format_args!($($arg)*));
            } else {
                eprintln!("[WARN] {}", format_args!($($arg)*));
            }
        }
    };
}

#[macro_export]
macro_rules! error_msg {
    ($($arg:tt)*) => {
        if crate::log::COLOR_STDERR.load(::std::sync::atomic::Ordering::Relaxed) {
            eprintln!("\x1b[1;31m[ERROR]\x1b[0m {}", format_args!($($arg)*));
        } else {
            eprintln!("[ERROR] {}", format_args!($($arg)*));
        }
    };
}
