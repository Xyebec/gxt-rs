use std::collections::HashSet;
use std::io::{Read, Write};

use crate::utils::{Endian, read_u16_endian, read_u32_endian, write_u16_endian, write_u32_endian};

/// A trait for storing GXT characters (`u8` for 1-byte GXT, `u16` for 2-byte wide GXT).
pub trait GxtChar: Copy + Default + PartialEq + 'static {
    const CHAR_SIZE: usize;
    const ZERO: Self;

    fn from_u16(c: u16) -> Self;
    fn to_u16(self) -> u16;
    fn write_to<W: Write + ?Sized>(self, w: &mut W, endian: Endian) -> std::io::Result<()>;
    fn read_from<R: Read + ?Sized>(r: &mut R, endian: Endian) -> std::io::Result<Self>;
}

impl GxtChar for u8 {
    const CHAR_SIZE: usize = 1;
    const ZERO: Self = 0;

    fn from_u16(c: u16) -> Self {
        debug_assert!(c < 0x100, "Character 0x{:04X} overflows 1-byte GXT char", c);
        c as u8
    }

    fn to_u16(self) -> u16 {
        self as u16
    }

    fn write_to<W: Write + ?Sized>(self, w: &mut W, _endian: Endian) -> std::io::Result<()> {
        w.write_all(&[self])
    }

    fn read_from<R: Read + ?Sized>(r: &mut R, _endian: Endian) -> std::io::Result<Self> {
        let mut buf = [0u8; 1];
        r.read_exact(&mut buf)?;
        Ok(buf[0])
    }
}

impl GxtChar for u16 {
    const CHAR_SIZE: usize = 2;
    const ZERO: Self = 0;

    fn from_u16(c: u16) -> Self {
        c
    }

    fn to_u16(self) -> u16 {
        self
    }

    fn write_to<W: Write + ?Sized>(self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        write_u16_endian(w, self, endian)
    }

    fn read_from<R: Read + ?Sized>(r: &mut R, endian: Endian) -> std::io::Result<Self> {
        read_u16_endian(r, endian)
    }
}

pub struct DataContainerImpl<C: GxtChar> {
    data: Vec<C>,
}

impl<C: GxtChar> Default for DataContainerImpl<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C: GxtChar> DataContainerImpl<C> {
    pub fn new() -> Self {
        Self { data: Vec::new() }
    }

    fn clear(&mut self) {
        self.data.clear();
    }

    fn add_string(&mut self, text: &[u16]) {
        self.data.reserve(text.len() + 1);
        for &c in text {
            self.data.push(C::from_u16(c));
        }
        self.data.push(C::ZERO);
    }

    fn get_string(&self, offset: u32) -> Vec<u16> {
        let mut idx = (offset as usize) / C::CHAR_SIZE;
        let mut out = Vec::new();

        while idx < self.data.len() {
            let ch = self.data[idx];
            if ch == C::ZERO {
                break;
            }
            out.push(ch.to_u16());
            idx += 1;
        }

        out
    }

    fn get_all_strings_offsets(&self) -> HashSet<u32> {
        let mut set = HashSet::new();
        if self.data.is_empty() {
            return set;
        }

        set.insert(0);
        for i in 1..self.data.len() {
            if self.data[i - 1] == C::ZERO {
                set.insert((i * C::CHAR_SIZE) as u32);
            }
        }
        set
    }

    fn get_size(&self) -> usize {
        self.data.len() * C::CHAR_SIZE
    }

    fn read<R: Read + ?Sized>(&mut self, r: &mut R, endian: Endian) -> std::io::Result<()> {
        let mut tag = [0u8; 4];
        r.read_exact(&mut tag)?;
        if &tag != b"TDAT" {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Expected TDAT tag, found {:?}", tag),
            ));
        }

        let byte_len = read_u32_endian(r, endian)? as usize;

        if !byte_len.is_multiple_of(C::CHAR_SIZE) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "TDAT byte length {} is not aligned to char size {}",
                    byte_len,
                    C::CHAR_SIZE
                ),
            ));
        }

        let num_of_chars = byte_len / C::CHAR_SIZE;
        let mut loaded = Vec::with_capacity(num_of_chars);
        for _ in 0..num_of_chars {
            loaded.push(C::read_from(r, endian)?);
        }

        self.data = loaded;
        Ok(())
    }

    fn write<W: Write + ?Sized>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        w.write_all(b"TDAT")?;

        let n = (self.data.len() * C::CHAR_SIZE) as u32;
        write_u32_endian(w, n, endian)?;

        for &c in &self.data {
            c.write_to(w, endian)?;
        }

        Ok(())
    }
}

pub enum DataStorage {
    Byte(DataContainerImpl<u8>),
    Wide(DataContainerImpl<u16>),
}

macro_rules! dispatch_data {
    ($self:expr, $inner:ident => $body:expr) => {
        match $self {
            DataStorage::Byte($inner) => $body,
            DataStorage::Wide($inner) => $body,
        }
    };
}

impl DataStorage {
    pub fn new(is_wide: bool) -> Self {
        if is_wide {
            Self::Wide(DataContainerImpl::new())
        } else {
            Self::Byte(DataContainerImpl::new())
        }
    }

    pub fn clear(&mut self) {
        dispatch_data!(self, d => d.clear())
    }

    pub fn read<R: Read + ?Sized>(&mut self, r: &mut R, endian: Endian) -> std::io::Result<()> {
        dispatch_data!(self, d => d.read(r, endian))
    }

    pub fn write<W: Write + ?Sized>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        dispatch_data!(self, d => d.write(w, endian))
    }

    pub fn add_string(&mut self, text: &[u16]) {
        dispatch_data!(self, d => d.add_string(text))
    }

    pub fn get_string(&self, offset: u32) -> Vec<u16> {
        dispatch_data!(self, d => d.get_string(offset))
    }

    pub fn get_all_strings_offsets(&self) -> HashSet<u32> {
        dispatch_data!(self, d => d.get_all_strings_offsets())
    }

    pub fn get_size(&self) -> usize {
        dispatch_data!(self, d => d.get_size())
    }
}
