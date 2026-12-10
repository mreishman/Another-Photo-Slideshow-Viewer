use crate::{preferences::MAX_INTERVAL, win::*};
use std::ptr::null;

const DURATION_EDIT: i32 = 100;
const OK: usize = 1;
const CANCEL: usize = 2;

pub unsafe fn choose(parent: Handle, current: u64) -> Option<u64> {
    // Standard Win32 dialog template. Items begin on DWORD boundaries.
    // The template uses dialog units and lets Windows pick the system font.
    let mut words = vec![0x0880, 0x80c8, 0, 0, 4, 0, 0, 196, 70, 0, 0];
    words.extend(wide("Custom slide duration"));
    for (style, [x, y, w, h], id, class, title) in [
        (
            0x5000_0000u32,
            [8, 9, 180, 12],
            0xffff,
            0x82,
            "Seconds per photo (1 to 3600)",
        ),
        (0x5081_2080, [8, 24, 58, 14], DURATION_EDIT as u16, 0x81, ""),
        (0x5001_0001, [84, 47, 48, 14], OK as u16, 0x80, "OK"),
        (
            0x5001_0000,
            [138, 47, 48, 14],
            CANCEL as u16,
            0x80,
            "Cancel",
        ),
    ] {
        if words.len() % 2 != 0 {
            words.push(0);
        }
        words.extend([
            style as u16,
            (style >> 16) as u16,
            0,
            0,
            x,
            y,
            w,
            h,
            id,
            0xffff,
            class,
        ]);
        words.extend(wide(title));
        words.push(0);
    }
    if words.len() % 2 != 0 {
        words.push(0);
    }
    let template: Vec<_> = words
        .chunks_exact(2)
        .map(|pair| u32::from(pair[0]) | (u32::from(pair[1]) << 16))
        .collect();
    let result = DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        template.as_ptr(),
        parent,
        dialog_proc,
        current as isize,
    );
    u64::try_from(result)
        .ok()
        .filter(|seconds| (1..=MAX_INTERVAL).contains(seconds))
}

unsafe extern "system" fn dialog_proc(
    dialog: Handle,
    message: u32,
    command: usize,
    data: isize,
) -> isize {
    match message {
        0x0110 => {
            SetDlgItemInt(dialog, DURATION_EDIT, data as u32, 0);
            1
        }
        0x0111 if command & 0xffff == OK => {
            let mut valid = 0;
            let seconds = u64::from(GetDlgItemInt(dialog, DURATION_EDIT, &mut valid, 0));
            if valid != 0 && (1..=MAX_INTERVAL).contains(&seconds) {
                EndDialog(dialog, seconds as isize);
            } else {
                MessageBoxW(
                    dialog,
                    wide("Enter a whole number from 1 to 3600.").as_ptr(),
                    wide("Custom slide duration").as_ptr(),
                    0x30,
                );
            }
            1
        }
        0x0010 => {
            EndDialog(dialog, 0);
            1
        }
        0x0111 if command & 0xffff == CANCEL => {
            EndDialog(dialog, 0);
            1
        }
        _ => 0,
    }
}
