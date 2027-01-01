//! Tiny native Windows console child for the ConPTY test.
//! Built locally by rustc from this audited source, never distributed.
//! No shell, .NET, profile, external process, credentials or network access.
#![cfg_attr(target_os = "windows", windows_subsystem = "console")]

use std::{
    ffi::c_void,
    io,
    mem::MaybeUninit,
    ptr, thread,
    time::{Duration, Instant},
};

type Handle = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
struct Coord {
    x: i16,
    y: i16,
}
#[repr(C)]
struct SmallRect {
    left: i16,
    top: i16,
    right: i16,
    bottom: i16,
}
#[repr(C)]
struct ScreenBufferInfo {
    size: Coord,
    cursor_position: Coord,
    attributes: u16,
    window: SmallRect,
    maximum_window_size: Coord,
}

// Windows SDK console declarations. BOOL = i32, DWORD = u32, WCHAR = u16;
// the structures above have the native CONSOLE_SCREEN_BUFFER_INFO C layout.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(kind: u32) -> Handle;
    fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
    fn SetConsoleMode(handle: Handle, mode: u32) -> i32;
    fn GetConsoleScreenBufferInfo(handle: Handle, buffer: *mut ScreenBufferInfo) -> i32;
    fn ReadConsoleW(
        handle: Handle,
        buffer: *mut c_void,
        count: u32,
        read: *mut u32,
        control: *const c_void,
    ) -> i32;
    fn WriteConsoleW(
        handle: Handle,
        buffer: *const u16,
        count: u32,
        written: *mut u32,
        reserved: *const c_void,
    ) -> i32;
}
fn check(result: i32, operation: &str) {
    assert_ne!(result, 0, "{operation}: {}", io::Error::last_os_error());
}

fn write_console(handle: Handle, text: &str) {
    let data: Vec<u16> = text.encode_utf16().collect();
    let mut offset = 0usize;
    while offset < data.len() {
        let mut written = 0u32;
        // SAFETY: remaining UTF-16 slice and written count live through the
        // synchronous Win32 call; the reserved pointer must be NULL.
        check(
            unsafe {
                WriteConsoleW(
                    handle,
                    data[offset..].as_ptr(),
                    (data.len() - offset) as u32,
                    &mut written,
                    ptr::null(),
                )
            },
            "WriteConsoleW",
        );
        assert!(
            written > 0 && written as usize <= data.len() - offset,
            "invalid console write count"
        );
        offset += written as usize;
    }
}
fn read_console_line(handle: Handle) -> String {
    let mut data = [0u16; 256];
    let mut read = 0u32;
    // SAFETY: buffer provides exactly count WCHARs and read is writable.
    // No custom CONSOLE_READCONSOLE_CONTROL structure is requested.
    check(
        unsafe {
            ReadConsoleW(
                handle,
                data.as_mut_ptr().cast(),
                data.len() as u32,
                &mut read,
                ptr::null(),
            )
        },
        "ReadConsoleW",
    );
    assert!(read as usize <= data.len(), "invalid console read count");
    String::from_utf16(&data[..read as usize])
        .expect("invalid console UTF-16")
        .trim_end_matches(['\r', '\n'])
        .to_owned()
}
fn console_size(handle: Handle) -> (i32, i32) {
    let mut info = MaybeUninit::<ScreenBufferInfo>::zeroed();
    // SAFETY: info is the repr(C) SDK structure; initialized on success.
    check(
        unsafe { GetConsoleScreenBufferInfo(handle, info.as_mut_ptr()) },
        "GetConsoleScreenBufferInfo",
    );
    let info = unsafe { info.assume_init() };
    (
        i32::from(info.window.bottom) - i32::from(info.window.top) + 1,
        i32::from(info.window.right) - i32::from(info.window.left) + 1,
    )
}

fn main() {
    let input = unsafe { GetStdHandle((-10i32) as u32) };
    let output = unsafe { GetStdHandle((-11i32) as u32) };
    let mut mode = 0u32;
    // GetConsoleMode fails if these are redirected pipes instead of console
    // handles. Require genuine line-mode Win32 input and VT console output.
    check(
        unsafe { GetConsoleMode(input, &mut mode) },
        "GetConsoleMode(input)",
    );
    // ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT;
    // disable ENABLE_VIRTUAL_TERMINAL_INPUT for direct Unicode line reads.
    check(
        unsafe { SetConsoleMode(input, (mode | 1 | 2 | 4) & !0x200) },
        "SetConsoleMode(input)",
    );
    check(
        unsafe { GetConsoleMode(output, &mut mode) },
        "GetConsoleMode(output)",
    );
    // ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING.
    check(
        unsafe { SetConsoleMode(output, mode | 1 | 4) },
        "SetConsoleMode(output)",
    );
    write_console(output, "\x1b[0mSTUDIO_PTY_READY\r\n");
    assert_eq!(
        read_console_line(input),
        "probe中文",
        "Unicode input did not round-trip"
    );
    write_console(output, "STUDIO_PTY_INPUT_OK\r\n");
    let deadline = Instant::now() + Duration::from_secs(8);
    let size = loop {
        let size = console_size(output);
        if size == (12, 70) || Instant::now() >= deadline {
            break size;
        }
        thread::sleep(Duration::from_millis(25));
    };
    write_console(
        output,
        &format!("STUDIO_PTY_SIZE={}x{}\r\n", size.0, size.1),
    );
    assert_eq!(size, (12, 70), "ConPTY size did not reach child");
    write_console(output, "\x1b[31m中文\x1b[0m\r\n");
    write_console(output, "STUDIO_PTY_COLOR_READY\r\n");
    assert_eq!(read_console_line(input), "quit");
    write_console(output, "STUDIO_PTY_EXIT_OK\r\n");
}
