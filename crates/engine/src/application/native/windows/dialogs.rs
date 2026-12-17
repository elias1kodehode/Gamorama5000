//! Owned common dialogs. The registration's Rc confines calls to the window thread.
use super::NativeWindow;
use crate::FileDialog;
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::SendMessageW},
};

// windows-sys 0.52 gates these two exports on an unavailable Shell_Common
// feature. Mirror the Windows SDK BROWSEINFOW layout. PIDLs stay opaque.
use std::ffi::c_void;
#[repr(C)]
struct BrowseInfo {
    owner: HWND,
    root: *const c_void,
    display: *mut u16,
    title: *const u16,
    flags: u32,
    callback: Option<unsafe extern "system" fn(HWND, u32, LPARAM, LPARAM) -> i32>,
    data: LPARAM,
    image: i32,
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHBrowseForFolderW(info: *mut BrowseInfo) -> *mut c_void;
    fn SHGetPathFromIDListEx(item: *const c_void, path: *mut u16, count: u32, flags: u32) -> i32;
}

const UNITS: usize = 32768;
fn path(buffer: &[u16]) -> io::Result<Option<PathBuf>> {
    let end = buffer
        .iter()
        .position(|&c| c == 0)
        .filter(|&n| n > 0)
        .ok_or_else(|| io::Error::other("Invalid picker result"))?;
    Ok(Some(OsString::from_wide(&buffer[..end]).into()))
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: constructed only for S_OK or S_FALSE and dropped on this thread.
        unsafe { CoUninitialize() }
    }
}

impl NativeWindow {
    pub(in crate::application) fn choose_path(
        &self,
        kind: FileDialog<'_>,
        initial: &Path,
        confirm_overwrite: bool,
    ) -> io::Result<Option<PathBuf>> {
        let wide: Vec<_> = initial.as_os_str().encode_wide().collect();
        if wide.len() >= UNITS || wide.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.release_capture()?;
        // SAFETY: null reserved argument. Each success owns one apartment reference.
        let hr = unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        if hr < 0 {
            return Err(io::Error::other(format!(
                "Dialog COM initialization failed ({hr:#x})"
            )));
        }
        let _apartment = Apartment;
        if !self.0.registered.get() {
            return Err(io::Error::other("Window closed"));
        }
        self.0.dialog_returned.set(true);
        let owner = self.0.hwnd;
        let mut buffer = vec![0u16; UNITS];
        let ext = match kind {
            FileDialog::Directory => {
                buffer[..wide.len()].copy_from_slice(&wide);
                return folder(owner, &buffer);
            }
            FileDialog::Open(ext) | FileDialog::SaveAs(ext) => ext,
        };
        if ext.is_empty() || ext.len() > 32 || !ext.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let filter: Vec<_> = format!("*.{ext}\0*.{ext}\0\0").encode_utf16().collect();
        let suffix: Vec<_> = format!("{ext}\0").encode_utf16().collect();
        let save = matches!(kind, FileDialog::SaveAs(_));
        if save && let Some(name) = initial.file_name() {
            for (dest, c) in buffer.iter_mut().zip(name.encode_wide()) {
                *dest = c;
            }
        }
        let directory: Vec<_> = initial
            .parent()
            .unwrap_or(initial)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        // SAFETY: all unused fields are integer zeros, null pointers or None
        // (optional hook). No hook, template or custom filter is requested.
        let mut spec: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        spec.lStructSize = std::mem::size_of_val(&spec) as u32;
        spec.hwndOwner = owner;
        spec.lpstrFilter = filter.as_ptr();
        spec.nFilterIndex = 1;
        spec.lpstrDefExt = suffix.as_ptr();
        spec.lpstrInitialDir = directory.as_ptr();
        spec.lpstrFile = buffer.as_mut_ptr();
        spec.nMaxFile = UNITS as u32;
        spec.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT
            | file_dialog_mode_flags(save, confirm_overwrite);
        // SAFETY: registered owner borrowed for this synchronous call. All
        // strings live through return, filter is double terminated, exclusive
        // output capacity is in UTF-16 units. No native state borrow across dispatch.
        let ok = unsafe {
            if save {
                GetSaveFileNameW(&mut spec)
            } else {
                GetOpenFileNameW(&mut spec)
            }
        };
        if ok == 0 {
            // SAFETY: queried immediately on this thread after a failed dialog.
            let code = unsafe { CommDlgExtendedError() };
            return if code == 0 {
                Ok(None)
            } else {
                Err(io::Error::other(format!("File dialog error {code:#x}")))
            };
        }
        path(&buffer)
    }
}

fn file_dialog_mode_flags(save: bool, confirm_overwrite: bool) -> u32 {
    if save {
        OFN_NOTESTFILECREATE
            | if confirm_overwrite {
                OFN_OVERWRITEPROMPT
            } else {
                0
            }
    } else {
        OFN_FILEMUSTEXIST
    }
}

unsafe extern "system" fn select_initial(hwnd: HWND, msg: u32, _: LPARAM, data: LPARAM) -> i32 {
    if msg == BFFM_INITIALIZED && data != 0 {
        // SAFETY: shell supplied this dialog HWND and returned the still-live
        // initial path pointer. TRUE means a UTF-16 path, consumed synchronously.
        unsafe {
            SendMessageW(hwnd, BFFM_SETSELECTIONW, 1, data);
        }
    }
    0
}

fn folder(owner: HWND, initial: &[u16]) -> io::Result<Option<PathBuf>> {
    let mut buffer = vec![0u16; UNITS];
    let mut display = [0u16; 260];
    let title: Vec<_> = "Select directory\0".encode_utf16().collect();
    assert_eq!(initial.last(), Some(&0));
    let mut info = BrowseInfo {
        owner,
        root: ptr::null(),
        display: display.as_mut_ptr(),
        title: title.as_ptr(),
        flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX | BIF_NONEWFOLDERBUTTON,
        callback: Some(select_initial),
        data: initial.as_ptr() as LPARAM,
        image: 0,
    };
    // SAFETY: STA initialized, borrowed registered owner and NUL-terminated
    // initial path remain alive for all synchronous callbacks. The shell has exclusive
    // access to iImage and a writable MAX_PATH display buffer.
    let item = unsafe { SHBrowseForFolderW(&mut info) };
    if item.is_null() {
        return Ok(None);
    }
    // SAFETY: the shell transfers a single PIDL. Use it before freeing it
    // exactly once on both conversion paths. No early return in this block.
    let ok = unsafe {
        let result = SHGetPathFromIDListEx(item, buffer.as_mut_ptr(), UNITS as u32, 0);
        CoTaskMemFree(item.cast());
        result
    };
    if ok == 0 {
        return Err(io::Error::other("No filesystem path for this folder"));
    }
    path(&buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialog_sdk_layout_and_paths() {
        use std::mem::{align_of, offset_of, size_of};
        let unit = size_of::<usize>();
        let offsets = [
            offset_of!(BrowseInfo, owner),
            offset_of!(BrowseInfo, root),
            offset_of!(BrowseInfo, display),
            offset_of!(BrowseInfo, title),
            offset_of!(BrowseInfo, flags),
            offset_of!(BrowseInfo, callback),
            offset_of!(BrowseInfo, data),
            offset_of!(BrowseInfo, image),
        ];
        assert_eq!(offsets, std::array::from_fn(|i| unit * i));
        assert_eq!(align_of::<BrowseInfo>(), unit);
        assert_eq!(size_of::<BrowseInfo>(), unit * 8);
        println!(
            "BrowseInfo size={} alignment={unit} offsets={offsets:?}",
            unit * 8
        );
        assert!(path(&[0]).is_err() && path(&[65]).is_err());
        let units = [0x00f8, 0xd83c, 0xdf10, 0];
        assert_eq!(
            path(&units)
                .unwrap()
                .unwrap()
                .as_os_str()
                .encode_wide()
                .collect::<Vec<_>>(),
            units[..3]
        );
    }

    #[test]
    fn legacy_save_prompts_and_selection_only_save_leaves_consent_to_caller() {
        assert_eq!(
            file_dialog_mode_flags(true, true),
            OFN_OVERWRITEPROMPT | OFN_NOTESTFILECREATE
        );
        assert_eq!(file_dialog_mode_flags(true, false), OFN_NOTESTFILECREATE);
        assert_eq!(file_dialog_mode_flags(false, true), OFN_FILEMUSTEXIST);
        assert_eq!(file_dialog_mode_flags(false, false), OFN_FILEMUSTEXIST);
    }
}
