//! A defect's message as a lasting C string that keeps every byte of the
//! Text it quotes (CHI-194). A control's message is a C string, so a U+0000
//! in it would end the message early; it is stored as the two bytes
//! `C0 80` (the overlong form Java's modified UTF-8 uses), which no valid
//! UTF-8 contains, and read back as U+0000 wherever the message leaves the
//! runtime as Text or JSON.

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::ffi::{CStr, c_char};
use core::ptr;

unsafe extern "C" {
    fn chimi_runtime_exhausted_memory() -> !;
}

const NUL_FORM: [u8; 2] = [0xc0, 0x80];

/// A copy of `message` outside every heap, with each U+0000 in its stored
/// form: a control's message is not traced, and a loop region or a child
/// task's heap may be freed while the defect it ended with is still read.
pub fn lasting(message: &[u8]) -> *const c_char {
    let nuls = message.iter().filter(|&&byte| byte == 0).count();
    let length = message.len() + nuls;
    // SAFETY: a plain allocation; failure exits.
    let copy = unsafe { libc::malloc(length + 1) }.cast::<u8>();
    if copy.is_null() {
        // SAFETY: exits.
        unsafe { chimi_runtime_exhausted_memory() }
    }
    // SAFETY: the block holds `length` bytes and the terminator.
    unsafe {
        if nuls == 0 {
            ptr::copy_nonoverlapping(message.as_ptr(), copy, length);
        } else {
            let mut at = 0;
            for &byte in message {
                if byte == 0 {
                    *copy.add(at) = NUL_FORM[0];
                    *copy.add(at + 1) = NUL_FORM[1];
                    at += 2;
                } else {
                    *copy.add(at) = byte;
                    at += 1;
                }
            }
        }
        *copy.add(length) = 0;
    }
    copy.cast()
}

/// The bytes of a defect message, each stored U+0000 read back.
///
/// # Safety
/// `message` is a C string.
pub unsafe fn bytes<'a>(message: *const c_char) -> Cow<'a, [u8]> {
    // SAFETY: the caller's contract.
    let stored = unsafe { CStr::from_ptr(message) }.to_bytes();
    if !stored.windows(2).any(|pair| pair == NUL_FORM) {
        return Cow::Borrowed(stored);
    }
    let mut read = Vec::with_capacity(stored.len());
    let mut index = 0;
    while index < stored.len() {
        if stored[index..].starts_with(&NUL_FORM) {
            read.push(0);
            index += 2;
        } else {
            read.push(stored[index]);
            index += 1;
        }
    }
    Cow::Owned(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_keeps_its_nul_bytes() {
        for message in [&b""[..], b"plain", b"a\0b", b"\0", b"\0\0x\0", "caf\u{e9}\0".as_bytes()] {
            let stored = lasting(message);
            // SAFETY: `lasting` returns a C string.
            assert_eq!(&*unsafe { bytes(stored) }, message);
            // SAFETY: `lasting` allocated it with malloc.
            unsafe { libc::free(stored.cast_mut().cast()) };
        }
    }
}
