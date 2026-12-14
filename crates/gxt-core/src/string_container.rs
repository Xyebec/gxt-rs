use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::rc::Rc;
use std::str::FromStr;

use crate::conversion_table::ConversionTable;
use crate::data_container::DataStorage;
use crate::hash::{HashDictionary, UNREACHABLE_ID_KEY};
use crate::key_char::TableName;
use crate::key_container::KeyStorage;
use crate::utils::{Endian, read_u32_endian, write_u16_endian, write_u32_endian};
use crate::{Crc32, Jenkins};

pub type U16String = Vec<u16>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyType {
    None,
    Char8,
    Char16,
    Crc32,
    Jenkins,
    Char8Time,
    Char12Time,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseKeyTypeError(pub String);

impl fmt::Display for ParseKeyTypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid key type: {}", self.0)
    }
}

impl Error for ParseKeyTypeError {}

impl FromStr for KeyType {
    type Err = ParseKeyTypeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_uppercase().as_str() {
            "CHAR8" => Ok(Self::Char8),
            "CHAR16" => Ok(Self::Char16),
            "CRC32" => Ok(Self::Crc32),
            "JENKINS" => Ok(Self::Jenkins),
            "CHAR8_TIME" => Ok(Self::Char8Time),
            "CHAR12_TIME" => Ok(Self::Char12Time),
            _ => Err(ParseKeyTypeError(value.to_string())),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum HeaderType {
    /// Don't write GXT header
    #[default]
    None = 0,
    /// Write GXT header (SA and IV only)
    Standard = 1,
    /// Write GTA 2 header
    Gta2 = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidHeaderTypeError(pub u32);

impl fmt::Display for InvalidHeaderTypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid header type '{}': expected 0, 1, or 2", self.0)
    }
}

impl Error for InvalidHeaderTypeError {}

impl TryFrom<u32> for HeaderType {
    type Error = InvalidHeaderTypeError;

    fn try_from(val: u32) -> Result<Self, Self::Error> {
        match val {
            0 => Ok(Self::None),
            1 => Ok(Self::Standard),
            2 => Ok(Self::Gta2),
            _ => Err(InvalidHeaderTypeError(val)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WriteFlags {
    pub lang_id: char,
    pub header_type: HeaderType,
    pub sort_main_table_keys: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct HeaderTableEntry {
    table_name: TableName,
    offset: u32,
}

impl HeaderTableEntry {
    const SIZE: usize = 12; // TableName (8) + offset (4)

    fn write_to<W: Write>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        w.write_all(self.table_name.as_bytes())?;
        write_u32_endian(w, self.offset, endian)
    }

    fn read_from<R: Read>(r: &mut R, endian: Endian) -> std::io::Result<Self> {
        let mut table_name = TableName::default();
        r.read_exact(table_name.as_bytes_mut())?;

        Ok(Self {
            table_name,
            offset: read_u32_endian(r, endian)?,
        })
    }
}

pub struct Table {
    pub keys: KeyStorage,
    pub data: DataStorage,
}

impl Table {
    pub fn new(key_type: KeyType, is_wide: bool) -> Self {
        Self {
            keys: KeyStorage::new(key_type),
            data: DataStorage::new(is_wide),
        }
    }

    pub fn clear(&mut self) {
        self.keys.clear();
        self.data.clear();
    }

    pub fn read<R: Read>(&mut self, r: &mut R, endian: Endian) -> std::io::Result<()> {
        self.keys.read(r, endian)?;
        self.data.read(r, endian)?;
        Ok(())
    }

    pub fn write<W: Write>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        self.keys.write(w, endian)?;
        self.data.write(w, endian)?;
        Ok(())
    }

    pub fn add_string(&mut self, key: &[u16], text: &[u16]) {
        self.add_key(key);
        self.data.add_string(text);
    }

    pub fn get_string(&mut self, key: &[u16]) -> U16String {
        let offset = self.keys.get_key_offset(key);
        if offset == u32::MAX {
            return Vec::new();
        }

        self.data.get_string(offset)
    }

    pub fn find_unreachable_strings(&mut self) {
        let mut set = self.data.get_all_strings_offsets();
        for i in 0..self.keys.get_number_of_keys() {
            let (_, offset) = self.keys.get_key(i);
            set.remove(&offset);
        }

        let unreachable_key: U16String = UNREACHABLE_ID_KEY.encode_utf16().collect();
        for offset in set {
            self.keys.add_key(&unreachable_key, offset);
        }
    }

    pub fn remove_unreachable_strings(&mut self) {
        let unreachable_key: U16String = UNREACHABLE_ID_KEY.encode_utf16().collect();
        for i in (0..self.keys.get_number_of_keys()).rev() {
            let (key, _) = self.keys.get_key(i);
            if key == unreachable_key {
                self.keys.remove_key(i);
            }
        }
    }

    fn add_key(&mut self, key: &[u16]) -> usize {
        let offset = self.data.get_size();
        self.keys.add_key(key, offset as u32);
        offset
    }
}

#[derive(Debug, Clone)]
pub enum KeyDictionary {
    Crc32(Rc<HashDictionary<Crc32>>),
    Jenkins(Rc<HashDictionary<Jenkins>>),
}

pub struct TextConverter {
    pub key_type: KeyType,
    pub is_wide: bool,
    pub enable_tag_highlight: bool,
    pub fallthrough_keys: HashSet<U16String>,
    pub conversion_table: ConversionTable,
    pub dictionary: Option<KeyDictionary>,
}

impl TextConverter {
    pub fn convert_unicode_to_gxt_in_place(&self, str_buf: &mut [u16], is_fallthrough: bool) {
        let tilde = '~' as u16;
        let mut is_tag = false;

        for c in str_buf.iter_mut() {
            let mut just_set = false;
            if !is_tag && self.enable_tag_highlight {
                is_tag = *c == tilde;
                just_set = true;
            }

            if (is_fallthrough && is_tag) || is_tag {
                *c |= 0x8000;
            } else {
                *c = self.conversion_table.get_gxt_char(*c);
            }

            if *c == (tilde | 0x8000) && !just_set {
                is_tag = false;
            }
        }
    }

    pub fn convert_gxt_to_unicode_in_place(&self, str_buf: &mut [u16], is_fallthrough: bool) {
        if is_fallthrough {
            return;
        }

        let tilde = '~' as u16;
        let mut is_tag = false;
        let b807e_is_busy =
            self.conversion_table.get_unicode_char(0x8000 | tilde) != (0x8000 | tilde);

        for wc in str_buf.iter_mut() {
            let mut just_set = false;
            if !is_tag {
                is_tag = if b807e_is_busy {
                    *wc == tilde
                } else {
                    (*wc & 0x7FFF) == tilde
                };
                just_set = true;
            }

            let closing_tilde = if b807e_is_busy {
                *wc == tilde
            } else {
                (*wc & 0x7FFF) == tilde
            };

            if !is_tag {
                *wc = self.conversion_table.get_unicode_char(*wc);
            } else {
                *wc &= 0x7FFF;
            }

            if is_tag && !just_set {
                is_tag = !closing_tilde;
            }
        }
    }

    pub fn convert_unicode_to_gxt(&self, text: &[u16], is_fallthrough: bool) -> U16String {
        let mut buf = text.to_vec();
        self.convert_unicode_to_gxt_in_place(&mut buf, is_fallthrough);
        buf
    }

    pub fn add_fallthrough_keys<I, S>(&mut self, keys: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for key in keys {
            let key = key.as_ref();
            if !key.is_empty() {
                self.add_fallthrough_key(key.encode_utf16().collect());
            }
        }
    }

    pub fn add_fallthrough_key(&mut self, key: U16String) {
        self.fallthrough_keys.insert(key);
    }
}

pub struct StringContainer {
    pub converter: TextConverter,
    pub mission_tables: Vec<(TableName, Table)>,
    pub main_table: Table,
}

impl StringContainer {
    pub fn new(key_type: KeyType, is_wide: bool, enable_tag_highlight: bool) -> Self {
        Self {
            converter: TextConverter {
                key_type,
                is_wide,
                enable_tag_highlight,
                fallthrough_keys: HashSet::new(),
                conversion_table: ConversionTable::new(),
                dictionary: None,
            },
            mission_tables: Vec::new(),
            main_table: Table::new(key_type, is_wide),
        }
    }

    pub fn set_dictionary(&mut self, dict: KeyDictionary) {
        Self::apply_dictionary_to_table_inner(&mut self.main_table, Some(&dict));
        for (_, tbl) in &mut self.mission_tables {
            Self::apply_dictionary_to_table_inner(tbl, Some(&dict));
        }
        self.converter.dictionary = Some(dict);
    }

    fn apply_dictionary_to_table_inner(table: &mut Table, dict: Option<&KeyDictionary>) {
        match dict {
            Some(KeyDictionary::Crc32(d)) => table.keys.set_crc32_dictionary(Some(Rc::clone(d))),
            Some(KeyDictionary::Jenkins(d)) => {
                table.keys.set_jenkins_dictionary(Some(Rc::clone(d)))
            }
            None => {}
        }
    }

    pub fn clear(&mut self) {
        self.main_table.clear();
        self.mission_tables.clear();
    }

    pub fn sort_mission_tables(&mut self) {
        self.mission_tables
            .sort_by(|(l, _), (r, _)| l.as_str().cmp(r.as_str()));
    }

    pub fn total_tables(&self) -> usize {
        1 + self.mission_tables.len()
    }

    pub fn total_keys(&self) -> usize {
        self.main_table.keys.get_number_of_keys()
            + self
                .mission_tables
                .iter()
                .map(|(_, t)| t.keys.get_number_of_keys())
                .sum::<usize>()
    }

    pub fn add_string(&mut self, table_name: &TableName, key: &[u16], text: &[u16]) {
        let is_fallthrough = self.converter.fallthrough_keys.contains(key);
        let converted = self.converter.convert_unicode_to_gxt(text, is_fallthrough);
        let table = self.get_table_mut(table_name);
        table.add_string(key, &converted);
    }

    pub fn add_string_str(&mut self, table_name: &str, key: &str, text: &str) {
        let tbl = TableName::from(table_name);
        let key_u16: U16String = key.encode_utf16().collect();
        let text_u16: U16String = text.encode_utf16().collect();
        self.add_string(&tbl, &key_u16, &text_u16);
    }

    fn get_table_mut(&mut self, name: &TableName) -> &mut Table {
        if name.is_empty_or_main() {
            return &mut self.main_table;
        }

        if let Some(pos) = self.mission_tables.iter().position(|(n, _)| n == name) {
            return &mut self.mission_tables[pos].1;
        }

        let mut tbl = Table::new(self.converter.key_type, self.converter.is_wide);
        Self::apply_dictionary_to_table_inner(&mut tbl, self.converter.dictionary.as_ref());
        self.mission_tables.push((*name, tbl));
        &mut self.mission_tables.last_mut().unwrap().1
    }

    pub fn get_table_mut_checked(&mut self, name: &TableName) -> Result<&mut Table, String> {
        if name.is_empty_or_main() {
            return Ok(&mut self.main_table);
        }

        self.mission_tables
            .iter_mut()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t)
            .ok_or_else(|| format!("Missing table {}", name.as_str()))
    }

    pub fn has_table(&self, name: &TableName) -> bool {
        if name.is_empty_or_main() {
            return true;
        }

        self.mission_tables.iter().any(|(n, _)| n == name)
    }

    fn write_gxt_table_list<W: Write + Seek>(
        &self,
        w: &mut W,
        endian: Endian,
    ) -> std::io::Result<()> {
        const SECTION_HEADER_SIZE: u32 = 8; // TKEY/TDAT/TABL (4) + size (4)

        if !self.mission_tables.is_empty() {
            let start_pos = w.stream_position()? as u32;
            w.write_all(b"TABL")?;

            let n = ((self.mission_tables.len() + 1) * HeaderTableEntry::SIZE) as u32;
            write_u32_endian(w, n, endian)?;

            let mut pos = start_pos + SECTION_HEADER_SIZE + n;

            let main_entry = HeaderTableEntry {
                table_name: TableName::main(),
                offset: pos,
            };
            main_entry.write_to(w, endian)?;

            pos += SECTION_HEADER_SIZE
                + self.main_table.keys.get_size() as u32
                + SECTION_HEADER_SIZE
                + self.main_table.data.get_size() as u32;
            pos = pos.next_multiple_of(4);

            for (name, mission_table) in &self.mission_tables {
                let entry = HeaderTableEntry {
                    table_name: *name,
                    offset: pos,
                };
                entry.write_to(w, endian)?;

                pos += TableName::SIZE as u32;
                pos += SECTION_HEADER_SIZE
                    + mission_table.keys.get_size() as u32
                    + SECTION_HEADER_SIZE
                    + mission_table.data.get_size() as u32;
                pos = pos.next_multiple_of(4);
            }
        }
        Ok(())
    }

    fn write_gxt_file_header<W: Write>(&self, w: &mut W, endian: Endian) -> std::io::Result<()> {
        let key_size = self.main_table.keys.key_size() as u16;
        let char_bits: u16 = if self.converter.is_wide { 16 } else { 8 };

        write_u16_endian(w, key_size, endian)?;
        write_u16_endian(w, char_bits, endian)
    }

    pub fn read_gxt(&mut self, path: impl AsRef<Path>, endian: Endian) -> bool {
        let Ok(file) = File::open(path) else {
            return false;
        };

        let mut r = BufReader::new(file);
        let mut buf = [0u8; 4];
        if r.read_exact(&mut buf).is_err() {
            return false;
        }

        enum Found {
            Nothing,
            NoTables,
            Multitable,
        }

        let stuff_found = match &buf {
            b"TKEY" => Found::NoTables,
            b"TABL" => Found::Multitable,
            [b'G', b'B', b'L', _] => {
                // GTA 2
                if r.seek(SeekFrom::Current(2)).is_err() || r.read_exact(&mut buf).is_err() {
                    return false;
                }
                if &buf == b"TKEY" {
                    Found::NoTables
                } else {
                    Found::Nothing
                }
            }
            _ => {
                if r.read_exact(&mut buf).is_err() {
                    return false;
                }
                match &buf {
                    b"TKEY" => Found::NoTables,
                    b"TABL" => Found::Multitable,
                    _ => Found::Nothing,
                }
            }
        };

        match stuff_found {
            Found::Nothing => return false,
            Found::NoTables => {
                self.clear();

                if r.seek(SeekFrom::Current(-4)).is_err() {
                    return false;
                }

                if self.main_table.read(&mut r, endian).is_err() {
                    return false;
                }
            }
            Found::Multitable => {
                self.clear();
                let Ok(table_bytes_u32) = read_u32_endian(&mut r, endian) else {
                    return false;
                };

                let table_bytes = table_bytes_u32 as usize;
                let num_tables = table_bytes / HeaderTableEntry::SIZE;
                if !table_bytes.is_multiple_of(HeaderTableEntry::SIZE) {
                    return false;
                }

                let mut all_tables = Vec::with_capacity(num_tables);
                for _ in 0..num_tables {
                    let Ok(entry) = HeaderTableEntry::read_from(&mut r, endian) else {
                        return false;
                    };
                    all_tables.push(entry);
                }

                for (i, table_entry) in all_tables.into_iter().enumerate() {
                    if i == 0 {
                        if r.seek(SeekFrom::Start(table_entry.offset as u64)).is_err() {
                            return false;
                        }

                        if self.main_table.read(&mut r, endian).is_err() {
                            return false;
                        }
                    } else {
                        let offset = table_entry.offset as u64 + TableName::SIZE as u64;
                        if r.seek(SeekFrom::Start(offset)).is_err() {
                            return false;
                        }

                        let mut tbl = Table::new(self.converter.key_type, self.converter.is_wide);
                        Self::apply_dictionary_to_table_inner(
                            &mut tbl,
                            self.converter.dictionary.as_ref(),
                        );
                        if tbl.read(&mut r, endian).is_err() {
                            return false;
                        }

                        self.mission_tables.push((table_entry.table_name, tbl));
                    }
                }
            }
        }
        true
    }

    pub fn write_gxt_to_path(&mut self, path: &Path, flags: &WriteFlags, endian: Endian) -> bool {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }

        let Ok(file) = File::create(path) else {
            return false;
        };

        let mut w = BufWriter::new(file);
        self.write_gxt(&mut w, flags, endian).is_ok()
    }

    pub fn write_gxt<W: Write + Seek>(
        &mut self,
        w: &mut W,
        flags: &WriteFlags,
        endian: Endian,
    ) -> std::io::Result<()> {
        match flags.header_type {
            HeaderType::None => {}
            HeaderType::Standard => {
                self.write_gxt_file_header(w, endian)?;
            }
            HeaderType::Gta2 => {
                let gbl_header = [b'G', b'B', b'L', flags.lang_id as u8, b'd', 0];
                w.write_all(&gbl_header)?;
            }
        }

        self.write_gxt_table_list(w, endian)?;

        if flags.sort_main_table_keys {
            self.main_table.keys.sort_by_keys();
        } else {
            self.main_table.keys.sort_by_offset();
        }

        self.main_table.write(w, endian)?;
        for (key, tbl) in &mut self.mission_tables {
            let pad = (4 - (w.stream_position()? as usize & 3)) & 3;
            w.write_all(&[0u8; 3][..pad])?;
            w.write_all(key.as_bytes())?;
            tbl.keys.sort_by_keys();

            tbl.write(w, endian)?;
        }

        Ok(())
    }
}
