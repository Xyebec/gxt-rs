use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct ConversionTable {
    map: BTreeMap<u16, u16>,
    reverse_map: BTreeMap<u16, u16>,
}

impl ConversionTable {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn get_gxt_char(&self, wc: u16) -> u16 {
        self.map.get(&wc).copied().unwrap_or(wc)
    }

    #[inline]
    pub fn get_unicode_char(&self, gxtc: u16) -> u16 {
        self.reverse_map.get(&gxtc).copied().unwrap_or(gxtc)
    }

    #[inline]
    pub fn set_unicode_char(&mut self, wc: u16, gxtc: u16) {
        self.map.entry(wc).or_insert(gxtc);
        self.reverse_map.entry(gxtc).or_insert(wc);
    }

    pub fn read_from_file(&mut self, path: &Path) -> Result<(), String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("ERROR: Failed to read table file {}: {}", path.display(), e))?;

        self.map.clear();
        self.reverse_map.clear();

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }

            let Some((lhs, rhs)) = line.split_once('=') else {
                break;
            };

            let lhs = lhs.trim().trim_start_matches("0x").trim_start_matches("0X");
            let rhs = rhs.trim().trim_start_matches("0x").trim_start_matches("0X");

            let (Ok(wc), Ok(gxtc)) = (u32::from_str_radix(lhs, 16), u32::from_str_radix(rhs, 16))
            else {
                break;
            };

            self.set_unicode_char(wc as u16, gxtc as u16);
        }

        Ok(())
    }
}
