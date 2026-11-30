//! Currently only support utf8 mode

#![no_std]

extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

#[cfg(feature = "std")]
use std::io::{self, Write};

const UTF8_START: &[u8] = &[0x1B, 0x25, 0x47];
const UTF8_END: &[u8] = &[0x1B, 0x25, 0x40];

/// Wrapper for reduce allocation
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct CText<'s> {
    utf8: &'s str,
}

impl<'s> fmt::Debug for CText<'s> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.utf8)
    }
}

impl<'s> fmt::Display for CText<'s> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.utf8)
    }
}

impl<'s> CText<'s> {
    pub const fn new(utf8: &'s str) -> Self {
        Self { utf8 }
    }

    pub const fn len(self) -> usize {
        self.utf8.len() + UTF8_START.len() + UTF8_END.len()
    }

    #[cfg(feature = "std")]
    pub fn write(self, mut out: impl Write) -> io::Result<usize> {
        let mut writed = 0;
        writed += out.write(UTF8_START)?;
        writed += out.write(self.utf8.as_bytes())?;
        writed += out.write(UTF8_END)?;
        Ok(writed)
    }
}

/// Encoding utf8 to COMPOUND_TEXT with utf8 escape
pub fn utf8_to_compound_text(text: &str) -> Vec<u8> {
    let mut ret = Vec::with_capacity(text.len() + 6);
    ret.extend_from_slice(UTF8_START);
    ret.extend_from_slice(text.as_bytes());
    ret.extend_from_slice(UTF8_END);
    ret
}

#[derive(Debug, Clone)]
pub enum DecodeError {
    InvalidEncoding,
    UnsupportedEncoding,
    Utf8Error(alloc::string::FromUtf8Error),
}

impl From<alloc::string::FromUtf8Error> for DecodeError {
    fn from(err: alloc::string::FromUtf8Error) -> Self {
        DecodeError::Utf8Error(err)
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEncoding => write!(f, "Invalid compound text"),
            Self::UnsupportedEncoding => write!(f, "This encoding is not supported yet"),
            Self::Utf8Error(e) => write!(f, "Not a valid utf8 {}", e),
        }
    }
}

/// Patched (flotilla): decodes every segment with the charset its escape
/// sequence designates. Upstream decoded everything after the first escape with
/// one charset and rejected GB 2312, so Pinyin input (which mixes GB 2312 and
/// JIS X 0208 segments) came out garbled or made zed-xim panic.
pub fn compound_text_to_utf8(bytes: &[u8]) -> Result<String, DecodeError> {
    let (mut gl, mut gr) = (Charset::Ascii, Charset::Latin1);
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1B {
            let (len, new_gl, new_gr) = match &bytes[i + 1..] {
                [0x28, 0x42, ..] => (2, Some(Charset::Ascii), None),
                [0x2D, 0x41, ..] => (2, None, Some(Charset::Latin1)),
                [0x24, 0x28, f, ..] => (3, Some(Charset::double(*f)?), None),
                [0x24, 0x29, f, ..] => (3, None, Some(Charset::double(*f)?)),
                [0x25, 0x47, ..] => (2, Some(Charset::Utf8), Some(Charset::Utf8)),
                [0x25, 0x40, ..] => (2, Some(Charset::Ascii), Some(Charset::Latin1)),
                _ => return Err(DecodeError::UnsupportedEncoding),
            };
            gl = new_gl.unwrap_or(gl);
            gr = new_gr.unwrap_or(gr);
            i += 1 + len;
            continue;
        }
        let end = bytes[i..].iter().position(|&b| b == 0x1B).map_or(bytes.len(), |p| i + p);
        let run = &bytes[i..end];
        if gl == Charset::Utf8 {
            out.push_str(core::str::from_utf8(run).map_err(|_| DecodeError::InvalidEncoding)?);
        } else {
            // Within a run, GL bytes (< 0x80) and GR bytes (>= 0x80) use different sets.
            let mut j = 0;
            while j < run.len() {
                let high = run[j] >= 0x80;
                let k = run[j..].iter().position(|&b| (b >= 0x80) != high).map_or(run.len(), |p| j + p);
                decode_segment(if high { gr } else { gl }, &run[j..k], &mut out)?;
                j = k;
            }
        }
        i = end;
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
enum Charset {
    Ascii,
    Latin1,
    Gb2312,
    Jis0208,
    Ksc5601,
    Utf8,
}

impl Charset {
    fn double(final_byte: u8) -> Result<Self, DecodeError> {
        match final_byte {
            0x41 => Ok(Charset::Gb2312),
            0x42 => Ok(Charset::Jis0208),
            0x43 => Ok(Charset::Ksc5601),
            _ => Err(DecodeError::UnsupportedEncoding),
        }
    }
}

fn decode_segment(charset: Charset, bytes: &[u8], out: &mut String) -> Result<(), DecodeError> {
    let encoding = match charset {
        Charset::Ascii | Charset::Latin1 | Charset::Utf8 => {
            out.extend(bytes.iter().map(|&b| b as char)); // ASCII and Latin-1 map 1:1 to code points
            return Ok(());
        }
        Charset::Gb2312 => encoding_rs::GBK,
        Charset::Jis0208 => encoding_rs::EUC_JP,
        Charset::Ksc5601 => encoding_rs::EUC_KR,
    };
    // 94x94 sets: setting the high bit turns GL bytes into their EUC form.
    let euc: Vec<u8> = bytes.iter().map(|b| b | 0x80).collect();
    let (text, _, had_errors) = encoding.decode(&euc);
    if had_errors {
        return Err(DecodeError::InvalidEncoding);
    }
    out.push_str(&text);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn korean() {
        const UTF8: &str = "가나다";
        const COMP: &[u8] = &[
            27, 37, 71, 234, 176, 128, 235, 130, 152, 235, 139, 164, 27, 37, 64,
        ];
        assert_eq!(crate::utf8_to_compound_text(UTF8), COMP);
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn mixed_gb2312_and_jis() {
        // Captured from ibus-libpinyin over XIM: 你 (GB 2312) then 好 (JIS X 0208).
        const COMP: &[u8] = &[27, 36, 40, 65, 68, 99, 27, 36, 40, 66, 57, 37];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), "你好");
    }

    #[test]
    fn ascii_then_latin1() {
        assert_eq!(crate::compound_text_to_utf8(b"ab\xe9").unwrap(), "abé");
    }

    #[test]
    fn gb2312() {
        const COMP: &[u8] = &[27, 36, 40, 65, 0x44, 0x63, 0x3A, 0x43];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), "你好");
    }

    #[test]
    fn iso_2011_jp() {
        const UTF8: &str = "東京";
        const COMP: &[u8] = &[27, 36, 40, 66, 69, 108, 53, 126];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }
}
