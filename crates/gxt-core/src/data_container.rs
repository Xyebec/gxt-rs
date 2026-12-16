use std::collections::HashSet;
use std::io::{Read, Write};

use crate::utils::{Endian, read_u32_endian, write_u32_endian};

/// A trait for storing GXT characters (`u8` for 1-byte GXT, `u16` for 2-byte wide GXT).
pub trait GxtChar: Copy + Default + PartialEq + 'static {
    const CHAR_SIZE: usize;
    const ZERO: Self;

    fn from_u16(c: u16) -> Self;
    fn to_u16(self) -> u16;
    fn read_vec<R: Read + ?Sized>(
        r: &mut R,
        count: usize,
        endian: Endian,
    ) -> std::io::Result<Vec<Self>>;
    fn write_slice<W: Write + ?Sized>(
        slice: &[Self],
        w: &mut W,
        endian: Endian,
    ) -> std::io::Result<()>;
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

    fn read_vec<R: Read + ?Sized>(
        r: &mut R,
        count: usize,
        _endian: Endian,
    ) -> std::io::Result<Vec<Self>> {
        let mut loaded = Vec::with_capacity(count.min(65_536));
        let mut remaining = count;
        let mut chunk = [0u8; 8192];
        while remaining > 0 {
            let to_read = remaining.min(chunk.len());
            r.read_exact(&mut chunk[..to_read])?;
            loaded.extend_from_slice(&chunk[..to_read]);
            remaining -= to_read;
        }
        Ok(loaded)
    }

    fn write_slice<W: Write + ?Sized>(
        slice: &[Self],
        w: &mut W,
        _endian: Endian,
    ) -> std::io::Result<()> {
        w.write_all(slice)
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

    fn read_vec<R: Read + ?Sized>(
        r: &mut R,
        count: usize,
        endian: Endian,
    ) -> std::io::Result<Vec<Self>> {
        let mut loaded = Vec::with_capacity(count.min(65_536));
        let mut remaining = count;
        let mut chunk = [0u8; 8192];

        while remaining > 0 {
            let chars_to_read = remaining.min(chunk.len() / 2);
            let bytes_slice = &mut chunk[..chars_to_read * 2];
            r.read_exact(bytes_slice)?;

            let (pairs, _remainder) = bytes_slice.as_chunks::<2>();
            match endian {
                Endian::Little => loaded.extend(pairs.iter().copied().map(u16::from_le_bytes)),
                Endian::Big => loaded.extend(pairs.iter().copied().map(u16::from_be_bytes)),
            }

            remaining -= chars_to_read;
        }
        Ok(loaded)
    }

    fn write_slice<W: Write + ?Sized>(
        slice: &[Self],
        w: &mut W,
        endian: Endian,
    ) -> std::io::Result<()> {
        #[cfg(target_endian = "little")]
        if endian == Endian::Little {
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    slice.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(slice),
                )
            };
            return w.write_all(bytes);
        }

        let mut chunk = [0u8; 8192];
        for chars in slice.chunks(chunk.len() / 2) {
            let mut pos = 0;
            for &c in chars {
                let bytes = match endian {
                    Endian::Little => c.to_le_bytes(),
                    Endian::Big => c.to_be_bytes(),
                };
                chunk[pos..pos + 2].copy_from_slice(&bytes);
                pos += 2;
            }
            w.write_all(&chunk[..pos])?;
        }
        Ok(())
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
        self.data.extend(text.iter().map(|&c| C::from_u16(c)));
        self.data.push(C::ZERO);
    }

    fn get_string(&self, offset: u32) -> Vec<u16> {
        let offset = offset as usize;
        if !offset.is_multiple_of(C::CHAR_SIZE) {
            return Vec::new();
        }

        let idx = offset / C::CHAR_SIZE;
        self.data
            .get(idx..)
            .into_iter()
            .flatten()
            .take_while(|&&ch| ch != C::ZERO)
            .map(|&ch| ch.to_u16())
            .collect()
    }

    fn get_all_strings_offsets(&self) -> HashSet<u32> {
        if self.data.is_empty() {
            return HashSet::new();
        }

        let mut set = HashSet::with_capacity(self.data.len() / 16);
        set.insert(0);
        for (i, &ch) in self.data[..self.data.len() - 1].iter().enumerate() {
            if ch == C::ZERO {
                set.insert(((i + 1) * C::CHAR_SIZE) as u32);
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
        self.data = C::read_vec(r, num_of_chars, endian)?;
        Ok(())
    }

    fn write<W: Write + ?Sized>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        w.write_all(b"TDAT")?;

        let n = (self.data.len() * C::CHAR_SIZE) as u32;
        write_u32_endian(w, n, endian)?;

        C::write_slice(&self.data, w, endian)?;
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
