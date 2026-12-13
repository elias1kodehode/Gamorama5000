//! Win32 extension for the winit-owned window. No game callback runs here.

mod dialogs;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::mem::size_of;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{
    GlobalFree, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::Ime::GCS_RESULTSTR;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, GetCapture, ReleaseCapture, VK_PROCESSKEY,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowThreadProcessId, WA_INACTIVE, WHEEL_DELTA, WM_ACTIVATE,
    WM_CAPTURECHANGED, WM_CHAR, WM_IME_CHAR, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_RBUTTONUP, WM_SYSCHAR, WM_SYSKEYDOWN, WM_XBUTTONUP,
};
use winit::event::MouseScrollDelta;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::{ClipboardError, Loss, Signal};
use crate::input::PointerLocation;
use crate::viewport::{PhysicalPoint, WindowMetrics};

const SIGNAL_LIMIT: usize = 256;
const TEXT_SIGNAL_LIMIT: usize = 224;
const CF_UNICODETEXT: u32 = 13;
const MAX_CLIPBOARD_UNITS: usize = (1024 * 1024) / size_of::<u16>();

#[derive(Default)]
struct Utf16Decoder(Option<u16>);

impl Utf16Decoder {
    fn push(&mut self, unit: u16) -> (Option<char>, bool) {
        let previous = self.0.take();
        match unit {
            0xd800..=0xdbff => {
                self.0 = Some(unit);
                (None, previous.is_some())
            }
            0xdc00..=0xdfff => {
                if let Some(high) = previous {
                    let scalar =
                        0x10000 + ((u32::from(high) - 0xd800) << 10) + (u32::from(unit) - 0xdc00);
                    (char::from_u32(scalar), false)
                } else {
                    (None, true)
                }
            }
            _ => (char::from_u32(u32::from(unit)), previous.is_some()),
        }
    }
}

#[derive(Clone, Copy)]
struct Wheel {
    horizontal: bool,
    value: i16,
    position: Option<PointerLocation>,
}

#[derive(Default)]
struct Messages {
    signals: VecDeque<Signal>,
    wheel: VecDeque<Wheel>,
    skipped_wheel: usize,
    loss: Loss,
    decoder: Utf16Decoder,
}

impl Messages {
    fn push(&mut self, signal: Signal) {
        if matches!(signal, Signal::Text(_)) && self.signals.len() >= TEXT_SIGNAL_LIMIT {
            self.drop_signal(signal);
            return;
        }
        if self.signals.len() >= SIGNAL_LIMIT {
            let i = self
                .signals
                .iter()
                .position(|v| matches!(v, Signal::Text(_)))
                .unwrap_or(0);
            if let Some(removed) = self.signals.remove(i) {
                self.drop_signal(removed);
            }
        }
        if self.signals.try_reserve(1).is_ok() {
            self.signals.push_back(signal);
        } else {
            self.drop_signal(signal);
        }
    }

    fn drop_signal(&mut self, signal: Signal) {
        self.loss.events = self.loss.events.saturating_add(1);
        if matches!(signal, Signal::Text(_)) {
            self.loss.text = self.loss.text.saturating_add(1);
        } else {
            self.loss.lifecycle = self.loss.lifecycle.saturating_add(1);
        }
    }

    fn reset_decoder(&mut self) {
        if self.decoder.0.take().is_some() {
            self.loss.invalid_utf16 = self.loss.invalid_utf16.saturating_add(1);
        }
    }
}

struct Registration {
    hwnd: HWND,
    registered: Cell<bool>,
    messages: RefCell<Messages>,
    active: Cell<Option<bool>>,
    text_enabled: Cell<bool>,
    ime_active: Cell<bool>,
    ime_result: Cell<bool>,
    releasing: Cell<bool>,
    dialog_returned: Cell<bool>,
    dialog_point: Cell<Option<PhysicalPoint>>,
}

/// The registration and its native reference live on one window thread.
pub(in crate::application) struct NativeWindow(Rc<Registration>);

impl NativeWindow {
    pub fn attach(window: &Window) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        Self::install(handle.hwnd.get())
    }

    fn install(hwnd: HWND) -> Option<Self> {
        // SAFETY: these queries accept an HWND and a null process-ID output.
        // The result also guards the thread-affine installation below.
        if unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) != GetCurrentThreadId() } {
            return None;
        }
        let registration = Rc::new(Registration {
            hwnd,
            registered: Cell::new(true),
            messages: RefCell::new(Messages::default()),
            active: Cell::new(None),
            text_enabled: Cell::new(false),
            ime_active: Cell::new(false),
            ime_result: Cell::new(false),
            releasing: Cell::new(false),
            dialog_returned: Cell::new(false),
            dialog_point: Cell::new(None),
        });
        let address = Rc::into_raw(Rc::clone(&registration)) as usize;
        // SAFETY: installation is on the owning thread. The raw Rc owns one
        // reference for as long as comctl32 can invoke the matching callback.
        if unsafe { SetWindowSubclass(hwnd, Some(subclass), address, address) } == 0 {
            registration.release_native_reference();
            return None;
        }
        // SAFETY: reads the active window for this calling window thread.
        registration.activate(unsafe { GetActiveWindow() } == hwnd);
        Some(Self(registration))
    }

    pub fn poll(&self) -> Option<Signal> {
        self.0.messages.borrow_mut().signals.pop_front()
    }

    pub fn take_loss(&self) -> Loss {
        std::mem::take(&mut self.0.messages.borrow_mut().loss)
    }

    pub fn finish_dispatch(&self) {
        let mut messages = self.0.messages.borrow_mut();
        // The winit dispatch queue has reached AboutToWait. No unmatched
        // native wheel location may carry into a later event-loop batch.
        messages.wheel.clear();
        messages.skipped_wheel = 0;
    }

    pub fn wheel_position(&self, delta: &MouseScrollDelta) -> Option<PointerLocation> {
        let &MouseScrollDelta::LineDelta(x, y) = delta else {
            return None;
        };
        let mut messages = self.0.messages.borrow_mut();
        let Some(wheel) = messages.wheel.pop_front() else {
            messages.skipped_wheel = messages.skipped_wheel.saturating_sub(1);
            messages.loss.wheel_positions = messages.loss.wheel_positions.saturating_add(1);
            return None;
        };
        let expected = f32::from(wheel.value) / WHEEL_DELTA as f32;
        if (wheel.horizontal && x == -expected && y == 0.)
            || (!wheel.horizontal && x == 0. && y == expected)
        {
            wheel.position
        } else {
            messages.wheel.clear();
            messages.loss.wheel_positions = messages.loss.wheel_positions.saturating_add(1);
            None
        }
    }

    pub fn set_text_enabled(&self, enabled: bool) {
        if self.0.text_enabled.replace(enabled) != enabled {
            self.0.messages.borrow_mut().reset_decoder();
            self.0.ime_active.set(false);
            self.0.ime_result.set(false);
        }
    }

    pub fn dialog_click(&self) -> Option<PhysicalPoint> {
        self.0.dialog_point.take()
    }

    pub fn has_capture(&self) -> bool {
        // SAFETY: GetCapture queries only the calling thread. Rc keeps this
        // registration and the call confined to the thread that installed it.
        self.0.registered.get() && unsafe { GetCapture() == self.0.hwnd }
    }

    pub fn release_capture(&self) -> io::Result<bool> {
        if !self.has_capture() {
            return Ok(false);
        }
        let previous = self.0.releasing.replace(true);
        // SAFETY: this thread owns capture for this window. The native callback
        // may re-enter during ReleaseCapture; no RefCell borrow is held.
        let ok = unsafe { ReleaseCapture() } != 0;
        self.0.releasing.set(previous);
        if ok {
            Ok(true)
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn read_clipboard(&self) -> Result<Option<String>, ClipboardError> {
        if !self.0.registered.get() {
            return Err(ClipboardError::Unavailable);
        }
        read_clipboard(self.0.hwnd, None)
    }

    pub fn write_clipboard(&self, text: &str) -> Result<(), ClipboardError> {
        if !self.0.registered.get() {
            return Err(ClipboardError::Unavailable);
        }
        write_clipboard(self.0.hwnd, text, None)
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        self.0.detach();
    }
}

impl Registration {
    fn detach(&self) {
        if !self.registered.get() {
            return;
        }
        let address = std::ptr::from_ref(self) as usize;
        // SAFETY: same window thread, HWND, procedure and ID as installation.
        // A failed removal leaves the native reference alive for WM_NCDESTROY.
        if unsafe { RemoveWindowSubclass(self.hwnd, Some(subclass), address) } != 0 {
            self.release_native_reference();
        }
    }

    fn release_native_reference(&self) {
        if self.registered.replace(false) {
            // SAFETY: reclaim exactly the one Rc created by into_raw during
            // installation. A local Rc still owns the referenced state.
            unsafe { drop(Rc::from_raw(std::ptr::from_ref(self))) };
        }
    }

    fn activate(&self, active: bool) {
        if self.active.replace(Some(active)) != Some(active) {
            self.messages.borrow_mut().push(Signal::Activated(active));
        }
    }

    fn character(&self, value: usize) {
        if !self.text_enabled.get() || self.ime_active.get() {
            return;
        }
        let mut messages = self.messages.borrow_mut();
        if let Ok(unit) = u16::try_from(value) {
            let (character, malformed) = messages.decoder.push(unit);
            if malformed {
                messages.loss.invalid_utf16 = messages.loss.invalid_utf16.saturating_add(1);
            }
            if let Some(character) = character {
                messages.push(Signal::Text(character));
            }
        } else {
            messages.reset_decoder();
            messages.loss.invalid_utf16 = messages.loss.invalid_utf16.saturating_add(1);
        }
    }

    fn wheel(&self, horizontal: bool, wparam: WPARAM, lparam: LPARAM) {
        let position = wheel_location(self.hwnd, lparam);
        let mut messages = self.messages.borrow_mut();
        if messages.wheel.len() >= SIGNAL_LIMIT
            || messages.skipped_wheel != 0
            || messages.wheel.try_reserve(1).is_err()
        {
            // Keep the known FIFO prefix. A missing record must not lend the
            // next native coordinate to an earlier winit wheel event.
            messages.skipped_wheel = messages.skipped_wheel.saturating_add(1);
        } else {
            messages.wheel.push_back(Wheel {
                horizontal,
                value: (wparam >> 16) as i16,
                position,
            });
        }
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: comctl32 passes the pointer registered by install, while that
    // registration owns a strong reference. A temporary Rc protects this
    // invocation even if forwarding re-enters and removes the subclass.
    let registration = unsafe {
        let pointer = data as *const Registration;
        Rc::increment_strong_count(pointer);
        Rc::from_raw(pointer)
    };
    match message {
        // A stationary cursor may produce no winit motion after a picker
        // stole focus. Preserve only the first real client press on return.
        windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN
            if registration.dialog_returned.replace(false) =>
        {
            registration.dialog_point.set(Some(PhysicalPoint([
                f64::from(lparam as i16),
                f64::from((lparam >> 16) as i16),
            ])));
        }
        WM_NCDESTROY => registration.detach(),
        WM_ACTIVATE => registration.activate(wparam as u16 as u32 != WA_INACTIVE),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            registration.wheel(message == WM_MOUSEHWHEEL, wparam, lparam)
        }
        WM_CAPTURECHANGED if lparam != hwnd && !(lparam == 0 && registration.releasing.get()) => {
            registration.messages.borrow_mut().push(Signal::CaptureLost);
        }
        WM_KILLFOCUS => {
            registration.messages.borrow_mut().reset_decoder();
            registration.ime_active.set(false);
            registration.ime_result.set(false);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if wparam as u16 != VK_PROCESSKEY => {
            registration.ime_result.set(false);
        }
        WM_IME_STARTCOMPOSITION => {
            registration.messages.borrow_mut().reset_decoder();
            registration.ime_active.set(true);
            registration.ime_result.set(false);
        }
        WM_IME_COMPOSITION
            if registration.ime_active.get() && lparam as u32 & GCS_RESULTSTR != 0 =>
        {
            registration.ime_result.set(true)
        }
        // The result was supplied through winit's Ime::Commit. Do not let
        // DefWindowProc translate the same IME result into another WM_CHAR.
        WM_IME_CHAR if registration.ime_result.get() => return 0,
        _ => {}
    }
    let mouse_up = matches!(
        message,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP
    );
    let was_releasing = registration.releasing.get();
    if mouse_up {
        registration.releasing.set(true);
    }
    // SAFETY: the arguments belong to this active subclass callback. Winit
    // receives the message through the chain; no Rust cell is mutably borrowed.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if mouse_up {
        registration.releasing.set(was_releasing);
    }
    match message {
        // Forward first so the physical key event normally precedes its text.
        WM_CHAR | WM_SYSCHAR => registration.character(wparam),
        WM_IME_ENDCOMPOSITION => registration.ime_active.set(false),
        // WM_NCDESTROY is the last window notification. If removal failed,
        // forwarding has finished and no further callback can use this HWND.
        WM_NCDESTROY => registration.release_native_reference(),
        _ => {}
    }
    result
}

fn wheel_location(hwnd: HWND, lparam: LPARAM) -> Option<PointerLocation> {
    let mut point = POINT {
        x: i32::from(lparam as i16),
        y: i32::from((lparam >> 16) as i16),
    };
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: the current native message owns a live HWND. The APIs write only
    // to the provided initialized POINT and RECT, which live for these calls.
    let scale = unsafe {
        if ScreenToClient(hwnd, &mut point) == 0 || GetClientRect(hwnd, &mut rect) == 0 {
            return None;
        }
        f64::from(GetDpiForWindow(hwnd)) / 96.
    };
    let metrics = WindowMetrics::new(
        [rect.right.try_into().ok()?, rect.bottom.try_into().ok()?],
        scale,
    )
    .ok()?;
    PointerLocation::from_physical(
        PhysicalPoint([f64::from(point.x), f64::from(point.y)]),
        metrics,
    )
}

struct OpenedClipboard;

impl OpenedClipboard {
    fn open(hwnd: HWND) -> Result<Self, ClipboardError> {
        // SAFETY: hwnd belongs to the current window thread. The RAII guard
        // closes this successful open on every return path.
        if unsafe { OpenClipboard(hwnd) } == 0 {
            Err(ClipboardError::Busy)
        } else {
            Ok(Self)
        }
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        // SAFETY: this guard is created only after a successful OpenClipboard
        // and never moves to another thread.
        unsafe { CloseClipboard() };
    }
}

struct GlobalMemory(HGLOBAL);

impl Drop for GlobalMemory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this allocation still belongs to the writer, and its
            // lock guard was released before the writer guard can drop.
            unsafe { GlobalFree(self.0) };
        }
    }
}

struct LockedGlobal {
    id: HGLOBAL,
    pointer: *mut std::ffi::c_void,
}

impl LockedGlobal {
    fn lock(id: HGLOBAL) -> Result<Self, ClipboardError> {
        // SAFETY: id came from GlobalAlloc or the open Unicode clipboard.
        // A successful lock keeps the address stable until Drop unlocks it.
        let pointer = unsafe { GlobalLock(id) };
        if pointer.is_null() {
            Err(os_error())
        } else {
            Ok(Self { id, pointer })
        }
    }
}

impl Drop for LockedGlobal {
    fn drop(&mut self) {
        // SAFETY: exactly one unlock for this guard's successful lock.
        unsafe { GlobalUnlock(self.id) };
    }
}

fn os_error() -> ClipboardError {
    ClipboardError::System(io::Error::last_os_error())
}

fn read_clipboard(
    hwnd: HWND,
    sequence: Option<&Cell<u32>>,
) -> Result<Option<String>, ClipboardError> {
    let _open = OpenedClipboard::open(hwnd)?;
    check_sequence(sequence)?;
    // SAFETY: clipboard is open on this thread; these are format queries.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
        return if unsafe { CountClipboardFormats() } == 0 {
            Ok(None)
        } else {
            Err(ClipboardError::UnsupportedFormat)
        };
    }
    // SAFETY: a CF_UNICODETEXT handle borrowed while the clipboard is open.
    let id = unsafe { GetClipboardData(CF_UNICODETEXT) } as HGLOBAL;
    if id.is_null() {
        return Err(os_error());
    }
    // SAFETY: GlobalSize is queried on this borrowed global allocation only.
    let available = unsafe { GlobalSize(id) } / size_of::<u16>();
    if available == 0 {
        return Err(ClipboardError::InvalidText);
    }
    let mut copy = vec![0_u16; available.min(MAX_CLIPBOARD_UNITS)];
    let locked = LockedGlobal::lock(id)?;
    let bytes = copy.len() * size_of::<u16>();
    let mut copied = 0;
    // SAFETY: copy only within the locked allocation into an initialized
    // writable destination of equal byte length. The OS copies the raw
    // bytes even if a foreign producer left allocation padding unspecified.
    // Rust never creates a reference to the foreign memory.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            locked.pointer,
            copy.as_mut_ptr().cast(),
            bytes,
            &mut copied,
        )
    };
    if ok == 0 || copied != bytes {
        return Err(os_error());
    }
    Ok(Some(decode_clipboard(&copy, available > copy.len())?))
}

fn encode_clipboard(text: &str) -> Result<Vec<u16>, ClipboardError> {
    if text.contains('\0') {
        return Err(ClipboardError::InvalidText);
    }
    let len = text.encode_utf16().take(MAX_CLIPBOARD_UNITS).count();
    if len >= MAX_CLIPBOARD_UNITS {
        return Err(ClipboardError::TextLimit);
    }
    let mut data = Vec::with_capacity(len + 1);
    data.extend(text.encode_utf16());
    data.push(0);
    Ok(data)
}

fn decode_clipboard(data: &[u16], truncated: bool) -> Result<String, ClipboardError> {
    let end = data
        .iter()
        .position(|&unit| unit == 0)
        .ok_or(if truncated {
            ClipboardError::TextLimit
        } else {
            ClipboardError::InvalidText
        })?;
    String::from_utf16(&data[..end]).map_err(|_| ClipboardError::InvalidText)
}

fn write_clipboard(
    hwnd: HWND,
    text: &str,
    sequence: Option<&Cell<u32>>,
) -> Result<(), ClipboardError> {
    let data = encode_clipboard(text)?;
    write_format(hwnd, CF_UNICODETEXT, &data, sequence)
}

fn current_sequence() -> u32 {
    // SAFETY: reads the caller's clipboard generation without exposing data.
    unsafe { GetClipboardSequenceNumber() }
}

fn check_sequence(sequence: Option<&Cell<u32>>) -> Result<(), ClipboardError> {
    if sequence.is_some_and(|expected| expected.get() != current_sequence()) {
        Err(ClipboardError::System(io::Error::other(
            "clipboard changed during the verification",
        )))
    } else {
        Ok(())
    }
}

fn write_format(
    hwnd: HWND,
    format: u32,
    data: &[u16],
    sequence: Option<&Cell<u32>>,
) -> Result<(), ClipboardError> {
    let bytes = std::mem::size_of_val(data);
    // SAFETY: request a movable allocation of the bounded, nonzero size
    // required by SetClipboardData. Until transfer, the guard owns it.
    let mut owned = GlobalMemory(unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) });
    if owned.0.is_null() {
        return Err(os_error());
    }
    {
        let locked = LockedGlobal::lock(owned.0)?;
        // SAFETY: distinct Rust and OS allocations, both valid for exactly
        // bytes bytes. Copy through u8, which imposes no extra alignment.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), locked.pointer.cast(), bytes)
        };
    }
    let _open = OpenedClipboard::open(hwnd)?;
    check_sequence(sequence)?;
    // SAFETY: clipboard is open with the owned, non-null HWND.
    if unsafe { EmptyClipboard() } == 0 {
        return Err(os_error());
    }
    // SAFETY: the global allocation is unlocked and initialized for format.
    // On success ownership transfers to Windows and the guard is disarmed.
    let transferred = unsafe { SetClipboardData(format, owned.0 as isize) } != 0;
    let result = if transferred {
        owned.0 = std::ptr::null_mut();
        Ok(())
    } else {
        Err(os_error())
    };
    if let Some(verify) = sequence {
        verify.set(current_sequence());
    }
    result
}

#[cfg(test)]
mod tests;
