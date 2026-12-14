use std::cmp::Ordering;
use std::io::{Read, Write};
use std::rc::Rc;

use crate::hash::{HashCrc32, HashDictionary, HashJenkins};
use crate::key_char::{KeyChar8, KeyChar16, KeyCharWithTime8, KeyCharWithTime12};
use crate::string_container::KeyType;
use crate::utils::{Endian, read_u32_endian, write_u32_endian};
use crate::{Crc32, Jenkins};

pub trait GxtKey: Ord + Clone + Default + 'static {
    const KEY_SIZE: usize;
    type Context: Clone + Default;

    fn from_u16_slice(s: &[u16]) -> Self;
    fn to_u16_vec(&self, ctx: &Self::Context) -> Vec<u16>;
    fn read_from<R: Read + ?Sized>(r: &mut R, endian: Endian) -> std::io::Result<Self>;
    fn write_to<W: Write + ?Sized>(&self, w: &mut W, endian: Endian) -> std::io::Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableEntry<K: GxtKey> {
    pub offset: u32,
    pub key: K,
}

impl<K: GxtKey> TableEntry<K> {
    /// Total binary size of an entry in the TKEY section (`offset` u32 + `key`).
    pub const ENTRY_SIZE: usize = 4 + K::KEY_SIZE;
}

impl<K: GxtKey> Ord for TableEntry<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}

impl<K: GxtKey> PartialOrd for TableEntry<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub struct TypedKeyList<K: GxtKey> {
    keys: Vec<TableEntry<K>>,
    is_sorted_by_keys: bool,
    context: K::Context,
}

impl<K: GxtKey> Default for TypedKeyList<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: GxtKey> TypedKeyList<K> {
    pub fn new() -> Self {
        Self {
            keys: Vec::new(),
            is_sorted_by_keys: false,
            context: K::Context::default(),
        }
    }

    pub fn set_context(&mut self, ctx: K::Context) {
        self.context = ctx;
    }

    fn get_key_offset_typed(&mut self, k: &K) -> u32 {
        self.sort_by_keys();
        match self.keys.binary_search_by(|entry| entry.key.cmp(k)) {
            Ok(idx) => self.keys[idx].offset,
            Err(_) => u32::MAX,
        }
    }

    fn clear(&mut self) {
        self.keys.clear();
        self.is_sorted_by_keys = false;
    }

    fn add_key(&mut self, key: &[u16], offset: u32) {
        self.keys.push(TableEntry {
            offset,
            key: K::from_u16_slice(key),
        });
        self.is_sorted_by_keys = false;
    }

    fn remove_key(&mut self, index: usize) {
        self.keys.remove(index);
    }

    fn get_key(&self, index: usize) -> (Vec<u16>, u32) {
        let entry = &self.keys[index];
        (entry.key.to_u16_vec(&self.context), entry.offset)
    }

    fn get_number_of_keys(&self) -> usize {
        self.keys.len()
    }

    fn sort_by_keys(&mut self) {
        if self.is_sorted_by_keys {
            return;
        }
        self.keys.sort();
        self.is_sorted_by_keys = true;
    }

    fn sort_by_offset(&mut self) {
        self.keys.sort_by_key(|entry| entry.offset);
        self.is_sorted_by_keys = false;
    }

    fn sort_by_offset_typed(&mut self, other: &mut TypedKeyList<K>) {
        other.sort_by_keys();
        self.keys.sort_by_cached_key(|entry| {
            let other_off = other.get_key_offset_typed(&entry.key);
            (other_off, entry.offset)
        });
        self.is_sorted_by_keys = false;
    }

    fn sort_by_offset_using(&mut self, other: &mut KeyStorage) {
        other.sort_by_keys();
        self.keys.sort_by_cached_key(|entry| {
            let other_off = other.get_key_offset(&entry.key.to_u16_vec(&self.context));
            (other_off, entry.offset)
        });
        self.is_sorted_by_keys = false;
    }

    fn get_size(&self) -> usize {
        self.keys.len() * TableEntry::<K>::ENTRY_SIZE
    }

    fn read<R: Read + ?Sized>(&mut self, r: &mut R, endian: Endian) -> std::io::Result<()> {
        let mut tag = [0u8; 4];
        r.read_exact(&mut tag)?;
        if &tag != b"TKEY" {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Expected TKEY tag, found {:?}", tag),
            ));
        }

        let byte_len = read_u32_endian(r, endian)? as usize;

        if !byte_len.is_multiple_of(TableEntry::<K>::ENTRY_SIZE) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "TKEY byte length {} is not aligned to entry size {}",
                    byte_len,
                    TableEntry::<K>::ENTRY_SIZE
                ),
            ));
        }

        let num_of_keys = byte_len / TableEntry::<K>::ENTRY_SIZE;
        let mut loaded = Vec::with_capacity(num_of_keys.min(16_384));

        for _ in 0..num_of_keys {
            let offset = read_u32_endian(r, endian)?;
            let key = K::read_from(r, endian)?;
            loaded.push(TableEntry { offset, key });
        }

        self.keys = loaded;
        self.is_sorted_by_keys = false;
        Ok(())
    }

    fn write<W: Write + ?Sized>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        w.write_all(b"TKEY")?;

        let n = (self.keys.len() * TableEntry::<K>::ENTRY_SIZE) as u32;
        write_u32_endian(w, n, endian)?;

        for entry in &self.keys {
            write_u32_endian(w, entry.offset, endian)?;
            entry.key.write_to(w, endian)?;
        }

        Ok(())
    }

    fn key_size(&self) -> usize {
        K::KEY_SIZE
    }

    fn get_key_offset(&mut self, key: &[u16]) -> u32 {
        let k = K::from_u16_slice(key);
        self.get_key_offset_typed(&k)
    }
}

pub enum KeyStorage {
    Char8(TypedKeyList<KeyChar8>),
    Char16(TypedKeyList<KeyChar16>),
    Crc32(TypedKeyList<HashCrc32>),
    Jenkins(TypedKeyList<HashJenkins>),
    Char8Time(TypedKeyList<KeyCharWithTime8>),
    Char12Time(TypedKeyList<KeyCharWithTime12>),
}

macro_rules! dispatch_keys {
    ($self:expr, $inner:ident => $body:expr) => {
        match $self {
            KeyStorage::Char8($inner) => $body,
            KeyStorage::Char16($inner) => $body,
            KeyStorage::Crc32($inner) => $body,
            KeyStorage::Jenkins($inner) => $body,
            KeyStorage::Char8Time($inner) => $body,
            KeyStorage::Char12Time($inner) => $body,
        }
    };
}

impl KeyStorage {
    pub fn new(key_type: KeyType) -> Self {
        match key_type {
            KeyType::Char8 => Self::Char8(TypedKeyList::new()),
            KeyType::Char16 => Self::Char16(TypedKeyList::new()),
            KeyType::Crc32 => Self::Crc32(TypedKeyList::new()),
            KeyType::Jenkins => Self::Jenkins(TypedKeyList::new()),
            KeyType::Char8Time => Self::Char8Time(TypedKeyList::new()),
            KeyType::Char12Time => Self::Char12Time(TypedKeyList::new()),
            KeyType::None => panic!("Cannot create KeyStorage with KeyType::None"),
        }
    }

    pub fn set_crc32_dictionary(&mut self, dict: Option<Rc<HashDictionary<Crc32>>>) {
        if let Self::Crc32(list) = self {
            list.set_context(dict);
        }
    }

    pub fn set_jenkins_dictionary(&mut self, dict: Option<Rc<HashDictionary<Jenkins>>>) {
        if let Self::Jenkins(list) = self {
            list.set_context(dict);
        }
    }

    pub fn clear(&mut self) {
        dispatch_keys!(self, k => k.clear())
    }

    pub fn read<R: Read + ?Sized>(&mut self, r: &mut R, endian: Endian) -> std::io::Result<()> {
        dispatch_keys!(self, k => k.read(r, endian))
    }

    pub fn write<W: Write + ?Sized>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        dispatch_keys!(self, k => k.write(w, endian))
    }

    pub fn add_key(&mut self, key: &[u16], offset: u32) {
        dispatch_keys!(self, k => k.add_key(key, offset))
    }

    pub fn remove_key(&mut self, index: usize) {
        dispatch_keys!(self, k => k.remove_key(index))
    }

    pub fn get_key(&self, index: usize) -> (Vec<u16>, u32) {
        dispatch_keys!(self, k => k.get_key(index))
    }

    pub fn get_key_offset(&mut self, key: &[u16]) -> u32 {
        dispatch_keys!(self, k => k.get_key_offset(key))
    }

    pub fn get_number_of_keys(&self) -> usize {
        dispatch_keys!(self, k => k.get_number_of_keys())
    }

    pub fn get_size(&self) -> usize {
        dispatch_keys!(self, k => k.get_size())
    }

    pub fn key_size(&self) -> usize {
        dispatch_keys!(self, k => k.key_size())
    }

    pub fn sort_by_keys(&mut self) {
        dispatch_keys!(self, k => k.sort_by_keys())
    }

    pub fn sort_by_offset(&mut self) {
        dispatch_keys!(self, k => k.sort_by_offset())
    }

    pub fn sort_by_offset_using(&mut self, other: Option<&mut KeyStorage>) {
        match (self, other) {
            (Self::Char8(a), Some(Self::Char8(b))) => a.sort_by_offset_typed(b),
            (Self::Char16(a), Some(Self::Char16(b))) => a.sort_by_offset_typed(b),
            (Self::Crc32(a), Some(Self::Crc32(b))) => a.sort_by_offset_typed(b),
            (Self::Jenkins(a), Some(Self::Jenkins(b))) => a.sort_by_offset_typed(b),
            (Self::Char8Time(a), Some(Self::Char8Time(b))) => a.sort_by_offset_typed(b),
            (Self::Char12Time(a), Some(Self::Char12Time(b))) => a.sort_by_offset_typed(b),
            (this, Some(other_keys)) => {
                dispatch_keys!(this, k => k.sort_by_offset_using(other_keys))
            }
            (this, None) => this.sort_by_offset(),
        }
    }
}
