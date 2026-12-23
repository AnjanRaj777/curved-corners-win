use std::env;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows::core::{w, Error, Result, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("CurvedCorners");

pub fn is_enabled() -> bool {
    let mut hkey = HKEY::default();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_READ, &mut hkey) };
    if status != WIN32_ERROR(0) {
        return false;
    }

    let exists = unsafe { RegQueryValueExW(hkey, VALUE_NAME, None, None, None, None) }
        == WIN32_ERROR(0);
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    exists
}

pub fn set_enabled(enable: bool) -> Result<()> {
    let mut hkey = HKEY::default();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_WRITE, &mut hkey) };
    if status != WIN32_ERROR(0) {
        return Err(Error::from_hresult(status.to_hresult()));
    }

    let result = if enable {
        match env::current_exe() {
            Ok(exe_path) => {
                let quoted = format!("\"{}\"", exe_path.display());
                let wide: Vec<u16> = OsStr::new(&quoted)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let bytes = unsafe {
                    std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
                };
                let st = unsafe { RegSetValueExW(hkey, VALUE_NAME, 0, REG_SZ, Some(bytes)) };
                if st == WIN32_ERROR(0) {
                    Ok(())
                } else {
                    Err(Error::from_hresult(st.to_hresult()))
                }
            }
            Err(e) => Err(Error::new(
                windows::core::HRESULT(-1),
                format!("Failed to get executable path: {e}"),
            )),
        }
    } else {
        let st = unsafe { RegDeleteValueW(hkey, VALUE_NAME) };
        if st == WIN32_ERROR(0) || st == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(Error::from_hresult(st.to_hresult()))
        }
    };

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    result
}
