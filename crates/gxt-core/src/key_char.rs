use std::cmp::Ordering;
use std::fmt;
use std::io::{Read, Write};

use crate::key_container::GxtKey;
use crate::utils::{Endian, read_u32_endian, write_u32_endian};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeyChar<const N: usize> {
    pub value: [u8; N],
}

impl<const N: usize> Default for KeyChar<N> {
    fn default() -> Self {
        Self { value: [0u8; N] }
    }
}

impl<const N: usize> KeyChar<N> {
    pub fn from_bytes(val: &[u8]) -> Self {
        let mut value = [0u8; N];
        if N > 0 {
            let max_len = N - 1;
            let len = val
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(val.len())
                .min(max_len);
            value[..len].copy_from_slice(&val[..len]);
        }
        Self { value }
    }

    pub fn from_u16_slice(val: &[u16]) -> Self {
        let mut value = [0u8; N];
        if N > 0 {
            for (i, dst) in value.iter_mut().enumerate().take(N - 1) {
                match val.get(i) {
                    Some(&0) | None => break,
                    Some(&ch) => *dst = ch as u8,
                }
            }
        }
        Self { value }
    }

    pub fn as_bytes_trimmed(&self) -> &[u8] {
        let len = self.value.iter().position(|&b| b == 0).unwrap_or(N);
        &self.value[..len]
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(self.as_bytes_trimmed()).unwrap_or("")
    }

    pub fn to_u16_vec(self) -> Vec<u16> {
        self.as_bytes_trimmed().iter().map(|&b| b as u16).collect()
    }
}

impl<const N: usize> GxtKey for KeyChar<N> {
    const KEY_SIZE: usize = N;
    type Context = ();

    fn from_u16_slice(s: &[u16]) -> Self {
        Self::from_u16_slice(s)
    }

    fn to_u16_vec(&self, _ctx: &Self::Context) -> Vec<u16> {
        (*self).to_u16_vec()
    }

    fn read_from<R: Read + ?Sized>(r: &mut R, _endian: Endian) -> std::io::Result<Self> {
        let mut value = [0u8; N];
        r.read_exact(&mut value)?;
        Ok(Self { value })
    }

    fn write_to<W: Write + ?Sized>(&self, w: &mut W, _endian: Endian) -> std::io::Result<()> {
        w.write_all(&self.value)
    }
}

pub type KeyChar8 = KeyChar<8>;
pub type KeyChar16 = KeyChar<16>;

/// Case-insensitive 8-byte table key.
#[derive(Debug, Clone, Copy, Default)]
pub struct TableName(KeyChar8);

impl TableName {
    pub const SIZE: usize = 8;

    pub fn main() -> Self {
        Self::from("MAIN")
    }

    pub fn as_bytes(&self) -> &[u8; 8] {
        &self.0.value
    }

    pub fn as_bytes_mut(&mut self) -> &mut [u8; 8] {
        &mut self.0.value
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub fn is_empty_or_main(&self) -> bool {
        self.0.value[0] == 0 || self.as_str().eq_ignore_ascii_case("MAIN")
    }
}

impl<T: AsRef<[u8]>> From<T> for TableName {
    fn from(value: T) -> Self {
        Self(KeyChar8::from_bytes(value.as_ref()))
    }
}

impl fmt::Display for TableName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PartialEq for TableName {
    fn eq(&self, other: &Self) -> bool {
        self.0
            .as_bytes_trimmed()
            .eq_ignore_ascii_case(other.0.as_bytes_trimmed())
    }
}

impl Eq for TableName {}

impl Ord for TableName {
    fn cmp(&self, other: &Self) -> Ordering {
        let l = self.0.as_bytes_trimmed().iter().map(u8::to_ascii_lowercase);
        let r = other
            .0
            .as_bytes_trimmed()
            .iter()
            .map(u8::to_ascii_lowercase);
        l.cmp(r)
    }
}

impl PartialOrd for TableName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Keys with timing for Manhunt 2.
#[derive(Debug, Clone, Copy)]
pub struct KeyCharWithTime<const N: usize> {
    pub key: KeyChar<N>,
    pub time: i32,
}

impl<const N: usize> Default for KeyCharWithTime<N> {
    fn default() -> Self {
        Self {
            key: KeyChar::default(),
            time: -1,
        }
    }
}

impl<const N: usize> KeyCharWithTime<N> {
    pub fn from_u16_slice(val: &[u16]) -> Self {
        let space = ' ' as u16;
        if let Some(space_pos) = val.iter().rposition(|&c| c == space) {
            let name_part = &val[..space_pos];
            let time_str = String::from_utf16_lossy(&val[space_pos + 1..]);
            let time = time_str.trim().parse::<i32>().unwrap_or(-1);
            Self {
                key: KeyChar::from_u16_slice(name_part),
                time,
            }
        } else {
            Self {
                key: KeyChar::from_u16_slice(val),
                time: -1,
            }
        }
    }

    pub fn to_u16_vec(self) -> Vec<u16> {
        let mut out = self.key.to_u16_vec();
        // TODO: if self.time >= 0?
        if self.time > 0 {
            out.push(' ' as u16);
            out.extend(self.time.to_string().encode_utf16());
        }
        out
    }
}

impl<const N: usize> PartialEq for KeyCharWithTime<N> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl<const N: usize> Eq for KeyCharWithTime<N> {}

impl<const N: usize> Ord for KeyCharWithTime<N> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}

impl<const N: usize> PartialOrd for KeyCharWithTime<N> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<const N: usize> GxtKey for KeyCharWithTime<N> {
    const KEY_SIZE: usize = N + 4; // Char array (N) + i32 time (4)
    type Context = ();

    fn from_u16_slice(s: &[u16]) -> Self {
        Self::from_u16_slice(s)
    }

    fn to_u16_vec(&self, _ctx: &Self::Context) -> Vec<u16> {
        (*self).to_u16_vec()
    }

    fn read_from<R: Read + ?Sized>(r: &mut R, endian: Endian) -> std::io::Result<Self> {
        let key = KeyChar::<N>::read_from(r, endian)?;
        let time = read_u32_endian(r, endian)? as i32;
        Ok(Self { key, time })
    }

    fn write_to<W: Write + ?Sized>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        self.key.write_to(w, endian)?;
        write_u32_endian(w, self.time as u32, endian)
    }
}

pub type KeyCharWithTime8 = KeyCharWithTime<8>;
pub type KeyCharWithTime12 = KeyCharWithTime<12>;
