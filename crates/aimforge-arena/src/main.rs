//! AIMFORGE Arena — Phase-1 acceptance target.
//!
//! A borderless fullscreen Win32 window that draws humanoid targets with GDI
//! and exposes the memory contract the AIMFORGE engine reads: `AFELIST1`
//! (entity list), `AFLOCAL1` (local player) and `AFVIEW01` (view-only camera
//! matrix). The camera is driven by the mouse (relative, recentred every
//! frame) and the targets are drawn with the same 60° projection the engine
//! uses, so an overlay computed from memory lines up with the screen.
//!
//! Usage:
//!   aimforge-arena.exe [--auto-exit-ms N] [--capture PATH.bmp]
//!
//! `--auto-exit-ms N` closes the window after N milliseconds (automated
//! tests); `--capture PATH.bmp` writes the last rendered frame as a BMP
//! before exiting. stdout carries exactly one line once the window exists:
//! `[aimforge-arena] ready`. ESC closes the window.

mod memory;
mod render;
mod scene;
mod winapi;

use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

use crate::render::Renderer;
use crate::scene::World;
use crate::winapi as w;

const CLASS_NAME: &str = "AimForgeArena";
const WINDOW_TITLE: &str = "AIMFORGE Arena";
const READY_LINE: &str = "[aimforge-arena] ready";
/// Fallback when the primary monitor reports a degenerate size.
const FALLBACK_SIZE: (i32, i32) = (1280, 720);
/// Cap on cursor travel applied in one frame (guards focus glitches).
const MAX_DELTA_PER_FRAME: i32 = 600;
const FRAME_NANOS: u64 = 1_000_000_000 / 60;
const USAGE: &str = "usage: aimforge-arena [--auto-exit-ms N] [--capture PATH.bmp]";

/// Set to false by ESC, WM_CLOSE or WM_DESTROY.
static RUNNING: AtomicBool = AtomicBool::new(true);
/// Requests one frame where the cursor delta is discarded (focus regained or
/// click on the client area).
static RECENTER: AtomicBool = AtomicBool::new(false);
/// Primary monitor size in pixels, readable from the window procedure.
static SCREEN_WIDTH: AtomicI32 = AtomicI32::new(0);
static SCREEN_HEIGHT: AtomicI32 = AtomicI32::new(0);

#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    auto_exit_ms: Option<u64>,
    capture_bmp: Option<String>,
    help: bool,
}

fn parse_args_from(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut index = 0usize;
    let parse_ms = |value: &str| -> Result<u64, String> {
        value
            .parse::<u64>()
            .map_err(|_| format!("invalid --auto-exit-ms value '{value}' (expected milliseconds)"))
    };
    while index < args.len() {
        let arg = args[index].as_str();
        if arg == "--auto-exit-ms" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| "--auto-exit-ms needs a value in milliseconds".to_string())?;
            parsed.auto_exit_ms = Some(parse_ms(value)?);
            index += 2;
        } else if let Some(value) = arg.strip_prefix("--auto-exit-ms=") {
            parsed.auto_exit_ms = Some(parse_ms(value)?);
            index += 1;
        } else if arg == "--capture" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| "--capture needs a BMP path".to_string())?;
            parsed.capture_bmp = Some(value.clone());
            index += 2;
        } else if let Some(value) = arg.strip_prefix("--capture=") {
            parsed.capture_bmp = Some(value.to_string());
            index += 1;
        } else if arg == "--help" || arg == "-h" {
            parsed.help = true;
            index += 1;
        } else if arg.starts_with("--") {
            return Err(format!("unknown option '{arg}'\n{USAGE}"));
        } else {
            // Ignore stray positional arguments (some launchers append an id).
            index += 1;
        }
    }
    Ok(parsed)
}

fn parse_args() -> Result<Args, String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    parse_args_from(&raw)
}

/// Puts the cursor back at the centre of the primary monitor.
fn recenter_cursor() {
    let width = SCREEN_WIDTH.load(Ordering::Relaxed);
    let height = SCREEN_HEIGHT.load(Ordering::Relaxed);
    if width > 0 && height > 0 {
        // SAFETY: plain Win32 call with screen coordinates.
        unsafe {
            w::SetCursorPos(width / 2, height / 2);
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: w::Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        w::WM_CLOSE => {
            // SAFETY: `hwnd` is the window this procedure belongs to.
            unsafe {
                w::DestroyWindow(hwnd);
            }
            0
        }
        w::WM_DESTROY => {
            RUNNING.store(false, Ordering::SeqCst);
            // SAFETY: posts WM_QUIT to the message queue of this thread.
            unsafe {
                w::PostQuitMessage(0);
            }
            0
        }
        w::WM_PAINT => {
            // The frame is presented by BitBlt in the main loop, not in
            // WM_PAINT; validate the region so the queue does not spin.
            // SAFETY: `hwnd` is valid; a null RECT validates the whole client.
            unsafe {
                w::ValidateRect(hwnd, std::ptr::null());
            }
            0
        }
        w::WM_ERASEBKGND => 1,
        w::WM_SETCURSOR => {
            // Hide the pointer over the arena: the camera is mouse-driven and
            // the cursor is recentred every frame. Engine SendInput deltas
            // still move the cursor position (GetCursorPos keeps working).
            // SAFETY: null HCURSOR hides the cursor; returning 1 says handled.
            unsafe {
                w::SetCursor(std::ptr::null_mut());
            }
            1
        }
        w::WM_KEYDOWN => {
            if wparam == w::VK_ESCAPE {
                RUNNING.store(false, Ordering::SeqCst);
            }
            0
        }
        w::WM_LBUTTONDOWN => {
            // Clicking the client area re-asserts focus and recentres the
            // cursor; the next frame discards the jump.
            // SAFETY: `hwnd` is a valid top-level window of this thread.
            unsafe {
                w::SetForegroundWindow(hwnd);
                w::SetFocus(hwnd);
            }
            recenter_cursor();
            RECENTER.store(true, Ordering::SeqCst);
            0
        }
        w::WM_ACTIVATE => {
            if (wparam & 0xFFFF) != 0 {
                RECENTER.store(true, Ordering::SeqCst);
            }
            // SAFETY: default handling for WM_ACTIVATE.
            unsafe { w::DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => {
            // SAFETY: default handling for every other message.
            unsafe { w::DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Registers the window class, creates the fullscreen borderless window and
/// brings it to the foreground. Errors carry the Win32 error codes.
fn create_window(width: i32, height: i32) -> Result<w::Hwnd, String> {
    // SAFETY: GetModuleHandleW(NULL) returns the handle of this executable.
    let instance = unsafe { w::GetModuleHandleW(std::ptr::null()) };
    let class_wide = w::wide(CLASS_NAME);
    let title_wide = w::wide(WINDOW_TITLE);
    // SAFETY: LoadCursorW with the IDC_ARROW resource id and NULL instance is
    // the documented way to load the stock arrow cursor.
    let arrow = unsafe { w::LoadCursorW(std::ptr::null_mut(), w::IDC_ARROW as w::Lpcwstr) };

    let class = w::WndClassExW {
        cb_size: std::mem::size_of::<w::WndClassExW>() as u32,
        style: w::CS_HREDRAW | w::CS_VREDRAW,
        lpfn_wnd_proc: Some(wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: instance,
        h_icon: std::ptr::null_mut(),
        h_cursor: arrow,
        hbr_background: std::ptr::null_mut(),
        lpsz_menu_name: std::ptr::null(),
        lpsz_class_name: class_wide.as_ptr(),
        h_icon_sm: std::ptr::null_mut(),
    };
    // SAFETY: `class` is a fully initialised WNDCLASSEXW whose strings outlive
    // the call.
    let atom = unsafe { w::RegisterClassExW(&class) };
    let register_error = if atom == 0 { w::last_error() } else { 0 };

    // SAFETY: class name and title are NUL-terminated UTF-16 strings that
    // outlive the call; WS_POPUP + WS_VISIBLE is a borderless top-level window.
    let hwnd = unsafe {
        w::CreateWindowExW(
            w::WS_EX_TOPMOST,
            class_wide.as_ptr(),
            title_wide.as_ptr(),
            w::WS_POPUP | w::WS_VISIBLE,
            0,
            0,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return Err(format!(
            "CreateWindowExW failed: win32 error {} (RegisterClassExW error {register_error})",
            w::last_error()
        ));
    }
    // SAFETY: `hwnd` is a live top-level window created on this thread.
    unsafe {
        w::ShowWindow(hwnd, w::SW_SHOW);
        w::UpdateWindow(hwnd);
        w::SetForegroundWindow(hwnd);
        w::SetFocus(hwnd);
    }
    Ok(hwnd)
}

/// Pumps every pending window message. Returns false once the arena must exit.
fn pump_messages(quit: &mut bool) -> bool {
    let mut msg: w::Msg = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `msg` is a valid MSG; PM_REMOVE removes the message.
        let has_message = unsafe { w::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, w::PM_REMOVE) };
        if has_message == 0 {
            break;
        }
        if msg.message == w::WM_QUIT {
            *quit = true;
            return false;
        }
        // SAFETY: `msg` came from PeekMessageW on this thread.
        unsafe {
            w::TranslateMessage(&msg);
            w::DispatchMessageW(&msg);
        }
    }
    RUNNING.load(Ordering::SeqCst)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("[aimforge-arena] error: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if args.help {
        println!("{USAGE}");
        return Ok(());
    }

    // Primary monitor size, the same source aimforge-core uses for its
    // projection space (`GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)`).
    let (monitor_w, monitor_h) = unsafe { (w::GetSystemMetrics(w::SM_CXSCREEN), w::GetSystemMetrics(w::SM_CYSCREEN)) };
    let (width, height) = if monitor_w >= 640 && monitor_h >= 480 {
        (monitor_w, monitor_h)
    } else {
        FALLBACK_SIZE
    };
    SCREEN_WIDTH.store(width, Ordering::SeqCst);
    SCREEN_HEIGHT.store(height, Ordering::SeqCst);

    // Keep the three `.rdata` slots reachable from code so the linker can
    // never drop them: the AOB scan finds the magics there and reads the
    // pointer at +16.
    std::hint::black_box((
        &memory::ARENA_ENTITY_LIST_SLOT,
        &memory::ARENA_LOCAL_PLAYER_SLOT,
        &memory::ARENA_VIEW_MATRIX_SLOT,
    ));

    // Publish a valid world before the window (and therefore `ready`) exists.
    memory::init_local_player();
    let mut world = World::new();
    world.advance(0.0, 0.0, 0.0, width as u32, height as u32);
    world.write_memory();

    let hwnd = create_window(width, height)?;
    let renderer = Renderer::new(hwnd, width, height)?;

    recenter_cursor();
    // SAFETY: raises the freshly shown arena above whatever launched it.
    unsafe {
        w::SetForegroundWindow(hwnd);
        w::SetFocus(hwnd);
    }
    RUNNING.store(true, Ordering::SeqCst);
    RECENTER.store(true, Ordering::SeqCst);

    // SAFETY: raises the timer resolution to 1 ms for the 60 Hz sleep loop.
    unsafe {
        w::timeBeginPeriod(1);
    }

    println!("{READY_LINE}");
    let _ = std::io::stdout().flush();

    let auto_exit = args.auto_exit_ms.map(Duration::from_millis);
    let start = Instant::now();
    let frame_period = Duration::from_nanos(FRAME_NANOS);
    let mut next_frame = start;
    let mut yaw = 0.0f32;
    let mut pitch = 0.0f32;
    let mut was_foreground = false;
    let mut fps_mark = start;
    let mut fps_frames = 0u32;
    let mut fps = 60.0f32;
    let mut quit = false;

    while pump_messages(&mut quit) {
        // --- Mouse look -------------------------------------------------
        // Only while the arena is the foreground window; the cursor delta from
        // the screen centre turns the camera and the cursor is recentred.
        // SAFETY: window and cursor handles are plain Win32 calls.
        // Angles live in the local player struct: an external aim engine writes
        // them (angle sink) and the cursor deltas below still add to them.
        yaw = memory::local_yaw();
        pitch = memory::local_pitch();
        let foreground = unsafe { w::GetForegroundWindow() } == hwnd;
        if foreground {
            let mut point = w::Point::default();
            // SAFETY: `point` is a valid POINT for GetCursorPos.
            let got = unsafe { w::GetCursorPos(&mut point) } != 0;
            if got {
                let center = (width / 2, height / 2);
                let raw_dx = point.x - center.0;
                let raw_dy = point.y - center.1;
                let skip = !was_foreground || RECENTER.swap(false, Ordering::SeqCst);
                // SAFETY: screen coordinates of the primary monitor centre.
                unsafe {
                    w::SetCursorPos(center.0, center.1);
                }
                if !skip {
                    let dx = raw_dx.clamp(-MAX_DELTA_PER_FRAME, MAX_DELTA_PER_FRAME) as f32;
                    let dy = raw_dy.clamp(-MAX_DELTA_PER_FRAME, MAX_DELTA_PER_FRAME) as f32;
                    scene::apply_mouse_delta(&mut yaw, &mut pitch, dx, dy);
                }
            }
            was_foreground = true;
        } else {
            was_foreground = false;
        }

        // --- Simulate and publish memory --------------------------------
        memory::write_local_angles(yaw, pitch);
        let elapsed = start.elapsed().as_secs_f32();
        world.advance(elapsed, yaw, pitch, width as u32, height as u32);
        world.write_memory();

        // --- Render ------------------------------------------------------
        renderer.draw(&world, fps);

        fps_frames += 1;
        let window = fps_mark.elapsed();
        if window >= Duration::from_millis(500) {
            fps = fps_frames as f32 / window.as_secs_f32();
            fps_mark = Instant::now();
            fps_frames = 0;
        }

        // --- Exit conditions ---------------------------------------------
        if let Some(limit) = auto_exit {
            if start.elapsed() >= limit {
                break;
            }
        }

        // --- 60 Hz pacing ------------------------------------------------
        next_frame += frame_period;
        let now = Instant::now();
        if next_frame > now {
            let remaining = next_frame - now;
            if remaining > Duration::from_millis(2) {
                std::thread::sleep(remaining - Duration::from_millis(2));
            }
            while Instant::now() < next_frame {
                std::hint::spin_loop();
            }
        } else if now - next_frame > Duration::from_millis(250) {
            // Resynchronise after a long stall (debugger, window drag, ...).
            next_frame = now;
        }
    }

    if let Some(path) = &args.capture_bmp {
        // Make sure the back buffer holds a frame from the final state, then
        // dump it before the GDI objects are torn down.
        let elapsed = start.elapsed().as_secs_f32();
        world.advance(elapsed, yaw, pitch, width as u32, height as u32);
        world.write_memory();
        renderer.draw(&world, fps);
        renderer.capture_bmp(path)?;
    }

    // Tear down GDI before the window that owns the DC.
    drop(renderer);
    // SAFETY: `hwnd` is the window created above; the timer period was raised once.
    unsafe {
        w::DestroyWindow(hwnd);
        w::timeEndPeriod(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;

    fn parse(list: &[&str]) -> Result<Args, String> {
        let owned: Vec<String> = list.iter().map(|item| item.to_string()).collect();
        parse_args_from(&owned)
    }

    #[test]
    fn parse_auto_exit_in_both_forms() {
        assert_eq!(parse(&["--auto-exit-ms", "1500"]).unwrap().auto_exit_ms, Some(1500));
        assert_eq!(parse(&["--auto-exit-ms=250"]).unwrap().auto_exit_ms, Some(250));
        assert_eq!(parse(&[]).unwrap().auto_exit_ms, None);
        assert_eq!(parse(&["--auto-exit-ms", "0"]).unwrap().auto_exit_ms, Some(0));
    }

    #[test]
    fn parse_capture_and_help() {
        assert_eq!(
            parse(&["--capture", "frame.bmp"]).unwrap().capture_bmp.as_deref(),
            Some("frame.bmp")
        );
        assert_eq!(
            parse(&["--capture=out.bmp", "--auto-exit-ms=10"]).unwrap().capture_bmp.as_deref(),
            Some("out.bmp")
        );
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["-h"]).unwrap().help);
    }

    #[test]
    fn parse_rejects_bad_values_and_unknown_flags() {
        assert!(parse(&["--auto-exit-ms"]).is_err());
        assert!(parse(&["--auto-exit-ms", "abc"]).is_err());
        assert!(parse(&["--auto-exit-ms", "-5"]).is_err());
        assert!(parse(&["--capture"]).is_err());
        assert!(parse(&["--nope"]).is_err());
        // Positional arguments are ignored, not an error.
        assert_eq!(parse(&["launcher-token", "--auto-exit-ms", "5"]).unwrap().auto_exit_ms, Some(5));
    }

    #[test]
    fn palette_helpers_are_little_endian_colorref() {
        assert_eq!(render::rgb(0x11, 0x22, 0x33), 0x0033_2211);
        assert_eq!(render::rgb(255, 198, 107), 0x006B_C6FF);
    }
}
