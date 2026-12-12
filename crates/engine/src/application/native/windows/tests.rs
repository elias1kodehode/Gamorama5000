use super::*;
use windows_sys::Win32::System::DataExchange::{GetClipboardOwner, RegisterClipboardFormatW};
use windows_sys::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_NAME,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SendMessageW, WS_POPUP,
};

#[test]
fn split_utf16_scanning_drops_malformed_units_and_resumes() {
    let mut decoder = Utf16Decoder::default();
    assert_eq!(decoder.push(0xd83d), (None, false));
    assert_eq!(decoder.push(0xde00), (Some('😀'), false));
    assert_eq!(decoder.push(0xde00), (None, true));
    assert_eq!(decoder.push(0xd800), (None, false));
    assert_eq!(decoder.push(0x00f8), (Some('ø'), true));
    assert_eq!(decoder.push(0xd800), (None, false));
    assert_eq!(decoder.push(0xd801), (None, true));
    assert_eq!(decoder.push(0xdc37), (Some('𐐷'), false));
    assert_eq!(decoder.push(0x0061), (Some('a'), false));
}

#[test]
fn clipboard_codec_validates_terminator_surrogates_nul_and_limit() {
    let original = "æØå 😀 𐐷\r\n日本語";
    let data = encode_clipboard(original).unwrap();
    assert_eq!(decode_clipboard(&data, false).unwrap(), original);
    assert_eq!(decode_clipboard(&[0], false).unwrap(), "");
    assert!(matches!(
        decode_clipboard(&[0xd800, 0], false),
        Err(ClipboardError::InvalidText)
    ));
    assert!(matches!(
        decode_clipboard(&[65], false),
        Err(ClipboardError::InvalidText)
    ));
    assert!(matches!(
        decode_clipboard(&[65], true),
        Err(ClipboardError::TextLimit)
    ));
    assert!(matches!(
        encode_clipboard("a\0b"),
        Err(ClipboardError::InvalidText)
    ));
    assert!(matches!(
        encode_clipboard(&"a".repeat(MAX_CLIPBOARD_UNITS)),
        Err(ClipboardError::TextLimit)
    ));
}

struct TestWindow(HWND);

impl TestWindow {
    fn new() -> Self {
        let class: Vec<_> = "STATIC\0".encode_utf16().collect();
        // SAFETY: this thread creates an ordinary hidden window of a system
        // control class. The NUL-terminated class name survives the call.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                20,
                20,
                0,
                0,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(window, 0, "{}", io::Error::last_os_error());
        Self(window)
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: this guard owns the still-live hidden HWND on this thread.
        unsafe { DestroyWindow(self.0) };
    }
}

#[test]
fn retired_and_destroyed_native_subclasses_reclaim_the_callback_reference() {
    let window = TestWindow::new();
    for i in 0..64 {
        let native = NativeWindow::install(window.0).unwrap();
        let weak = Rc::downgrade(&native.0);
        assert_eq!(Rc::strong_count(&native.0), 2);
        while native.poll().is_some() {}
        // SAFETY: synthetic activation goes only to this test-owned HWND.
        unsafe {
            SendMessageW(window.0, WM_ACTIVATE, 0, 0);
            SendMessageW(window.0, WM_ACTIVATE, 1 + (i % 2), 0);
        }
        assert!(std::iter::from_fn(|| native.poll()).any(|s| matches!(s, Signal::Activated(true))));
        drop(native);
        assert!(weak.upgrade().is_none());
        // SAFETY: the original HWND is live. Probe the window chain after the
        // subclass state has been reclaimed, before the next installation.
        unsafe { SendMessageW(window.0, WM_ACTIVATE, 0, 0) };
    }
    let native = NativeWindow::install(window.0).unwrap();
    let weak = Rc::downgrade(&native.0);
    drop(window); // Real WM_NCDESTROY arrives with the Rust wrapper still alive.
    assert!(!native.0.registered.get());
    assert_eq!(Rc::strong_count(&native.0), 1);
    drop(native);
    assert!(weak.upgrade().is_none());
}

#[test]
fn native_capture_theft_delivers_loss_and_explicit_release_is_not_theft() {
    let a = TestWindow::new();
    let b = TestWindow::new();
    let active = NativeWindow::install(a.0).unwrap();
    while active.poll().is_some() {}
    // SAFETY: both hidden test HWNDs belong to the current thread.
    unsafe { SetCapture(a.0) };
    assert!(active.has_capture());
    // SAFETY: acquiring capture for the second owned HWND synchronously
    // delivers a real WM_CAPTURECHANGED to the first window.
    unsafe { SetCapture(b.0) };
    assert!(!active.has_capture());
    assert!(matches!(active.poll(), Some(Signal::CaptureLost)));
    // SAFETY: restore capture to the first owned test HWND.
    unsafe { SetCapture(a.0) };
    assert!(active.release_capture().unwrap());
    assert!(!active.has_capture());
    assert!(active.poll().is_none());
}

fn require_private_clipboard() {
    let mut buffer = [0u16; 256];
    let mut size = 0;
    // SAFETY: GetProcessWindowStation borrows the current process handle.
    // The name query writes at most the supplied array size.
    let ok = unsafe {
        GetUserObjectInformationW(
            GetProcessWindowStation(),
            UOI_NAME,
            buffer.as_mut_ptr().cast(),
            size_of::<[u16; 256]>() as u32,
            &mut size,
        )
    };
    assert_ne!(ok, 0);
    let len = buffer.iter().position(|&unit| unit == 0).unwrap();
    let station = String::from_utf16(&buffer[..len]).unwrap();
    assert!(
        station.starts_with("GamoramaClipboard_"),
        "use the private station verifier, not {station}"
    );
    println!("clipboard-window-station,{station}");
}

#[test]
#[ignore = "requires a private Windows window station so the user clipboard stays untouched"]
fn private_station_clipboard_round_trips() {
    require_private_clipboard();
    clipboard_round_trips(false);
}

#[test]
#[ignore = "requires explicit approval and the guarded interactive verifier"]
fn guarded_interactive_clipboard_round_trips() {
    let mode = std::env::var("GAMORAMA_CLIPBOARD_FIXTURE_MODE").unwrap_or_default();
    let replace = match mode.as_str() {
        "empty" => false,
        "replace" => true,
        _ => panic!("prepare the interactive clipboard and use the guarded verifier"),
    };
    clipboard_round_trips(replace);
}

struct TestClipboard {
    owner: HWND,
    original: u32,
    latest: Cell<u32>,
    cleared: bool,
}

impl TestClipboard {
    fn new(owner: HWND, replace: bool) -> Self {
        let _open = OpenedClipboard::open(owner).unwrap();
        // SAFETY: metadata query while holding the clipboard lock. The test
        // checks the starting condition before accessing any fixture data.
        let format_count = unsafe { CountClipboardFormats() };
        assert!(
            replace || format_count == 0,
            "clipboard contains data; no data was read or changed"
        );
        let original = current_sequence();
        Self {
            owner,
            original,
            latest: Cell::new(original),
            cleared: false,
        }
    }

    fn read(&self, native: &NativeWindow) -> Result<Option<String>, ClipboardError> {
        read_clipboard(native.0.hwnd, Some(&self.latest))
    }

    fn write(&self, native: &NativeWindow, text: &str) -> Result<(), ClipboardError> {
        let writer = native.0.hwnd;
        write_clipboard(writer, text, Some(&self.latest))?;
        self.accept_committed_write(writer)
    }

    fn raw(&self, format: u32, data: &[u16]) {
        write_format(self.owner, format, data, Some(&self.latest)).unwrap();
        self.accept_committed_write(self.owner).unwrap();
    }

    fn accept_committed_write(&self, writer: HWND) -> Result<(), ClipboardError> {
        let _open = OpenedClipboard::open(self.owner)?;
        // Closing a write can advance the generation. Only refresh under lock
        // while the test's exact writer still owns the clipboard.
        // SAFETY: a metadata query while the current thread holds the lock.
        if unsafe { GetClipboardOwner() } != writer {
            return Err(ClipboardError::System(io::Error::other(
                "clipboard owner changed after the fixture write",
            )));
        }
        self.latest.set(current_sequence());
        Ok(())
    }

    fn clear(&mut self) -> Result<(), ClipboardError> {
        if self.cleared || self.latest.get() == self.original {
            return Ok(());
        }
        let _open = OpenedClipboard::open(self.owner)?;
        check_sequence(Some(&self.latest))?;
        // SAFETY: the clipboard is exclusively open and its generation still
        // belongs to our fixture. A concurrent copier's data is never cleared.
        if unsafe { EmptyClipboard() } == 0 {
            return Err(os_error());
        }
        self.cleared = true;
        // SAFETY: count only, while the verified cleanup still holds the lock.
        assert_eq!(unsafe { CountClipboardFormats() }, 0);
        Ok(())
    }
}

impl Drop for TestClipboard {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}

fn clipboard_round_trips(replace: bool) {
    let window = TestWindow::new();
    let other = TestWindow::new();
    let writer = NativeWindow::install(window.0).unwrap();
    let reader = NativeWindow::install(other.0).unwrap();
    let mut fixture = TestClipboard::new(other.0, replace);
    if !replace {
        assert_eq!(fixture.read(&reader).unwrap(), None);
    }
    let text = "Gamorama æøå ÆØÅ 😀 𐐷\r\n日本語";
    fixture.write(&writer, text).unwrap();
    assert_eq!(fixture.read(&reader).unwrap().as_deref(), Some(text));
    assert!(matches!(
        fixture.write(&writer, "bad\0text"),
        Err(ClipboardError::InvalidText)
    ));
    assert_eq!(fixture.read(&reader).unwrap().as_deref(), Some(text));
    drop(writer);
    drop(window);
    assert_eq!(fixture.read(&reader).unwrap().as_deref(), Some(text));
    fixture.write(&reader, "").unwrap();
    assert_eq!(fixture.read(&reader).unwrap().as_deref(), Some(""));
    fixture.raw(CF_UNICODETEXT, &[0xd800, 0]);
    assert!(matches!(
        fixture.read(&reader),
        Err(ClipboardError::InvalidText)
    ));
    let name: Vec<_> = "GamoramaPrivateTestFormat\0".encode_utf16().collect();
    // SAFETY: the format name is NUL-terminated and valid for this call.
    let format = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
    assert_ne!(format, 0);
    fixture.raw(format, &[1, 0]);
    assert!(matches!(
        fixture.read(&reader),
        Err(ClipboardError::UnsupportedFormat)
    ));
    let (opened, wait) = std::sync::mpsc::channel();
    let (release, done) = std::sync::mpsc::channel();
    let owner = std::thread::spawn(move || {
        let window = TestWindow::new();
        let _open = OpenedClipboard::open(window.0).unwrap();
        opened.send(()).unwrap();
        done.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
    });
    wait.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let access = fixture.read(&reader);
    release.send(()).unwrap();
    owner.join().unwrap();
    assert!(matches!(access, Err(ClipboardError::Busy)));
    fixture.write(&reader, text).unwrap();
    assert_eq!(fixture.read(&reader).unwrap().as_deref(), Some(text));

    let competing_window = TestWindow::new();
    let competing_writer = NativeWindow::install(competing_window.0).unwrap();
    let before = fixture.latest.get();
    let mut competing_fixture = TestClipboard {
        owner: competing_window.0,
        original: before,
        latest: Cell::new(before),
        cleared: false,
    };
    competing_fixture
        .write(&competing_writer, "competing fixture")
        .unwrap();
    assert!(matches!(
        fixture.read(&reader),
        Err(ClipboardError::System(_))
    ));
    assert!(matches!(
        fixture.write(&reader, text),
        Err(ClipboardError::System(_))
    ));
    assert!(matches!(fixture.clear(), Err(ClipboardError::System(_))));
    assert_eq!(
        competing_fixture.read(&reader).unwrap().as_deref(),
        Some("competing fixture"),
    );
    competing_fixture.clear().unwrap();
    println!(
        "clipboard-native,unicode=true,empty=true,invalid=true,unsupported=true,busy=true,writer_destroyed=true,fixture_cleared=true,generation_guard=true"
    );
}
