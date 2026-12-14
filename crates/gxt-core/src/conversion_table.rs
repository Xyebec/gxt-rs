use std::io::{BufRead, BufReader, Read};

#[derive(Debug, Clone)]
pub struct ConversionTable {
    map: Box<[u16; 65536]>,
    reverse_map: Box<[u16; 65536]>,
}

impl Default for ConversionTable {
    fn default() -> Self {
        Self::new()
    }
}

impl ConversionTable {
    pub fn new() -> Self {
        let identity = Self::identity_table();

        Self {
            map: identity.clone(),
            reverse_map: identity,
        }
    }

    fn identity_table() -> Box<[u16; 65536]> {
        let mut table = vec![0u16; 65536].into_boxed_slice();
        for (i, slot) in table.iter_mut().enumerate() {
            *slot = i as u16;
        }
        table.try_into().unwrap()
    }

    #[inline]
    pub fn get_gxt_char(&self, wc: u16) -> u16 {
        self.map[wc as usize]
    }

    #[inline]
    pub fn get_unicode_char(&self, gxtc: u16) -> u16 {
        self.reverse_map[gxtc as usize]
    }

    #[inline]
    pub fn set_unicode_char(&mut self, wc: u16, gxtc: u16) {
        if self.map[wc as usize] == wc {
            self.map[wc as usize] = gxtc;
        }

        if self.reverse_map[gxtc as usize] == gxtc {
            self.reverse_map[gxtc as usize] = wc;
        }
    }

    pub fn read_from<R: Read>(&mut self, reader: R) -> std::io::Result<()> {
        for (i, slot) in self.map.iter_mut().enumerate() {
            *slot = i as u16;
        }
        for (i, slot) in self.reverse_map.iter_mut().enumerate() {
            *slot = i as u16;
        }

        let mut buf_reader = BufReader::new(reader);
        let mut line = String::new();

        while buf_reader.read_line(&mut line)? != 0 {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                line.clear();
                continue;
            }

            let Some((lhs, rhs)) = trimmed.split_once('=') else {
                break;
            };

            let lhs = strip_hex_prefix(lhs.trim());
            let rhs = strip_hex_prefix(rhs.trim());

            let (Ok(wc), Ok(gxtc)) = (u16::from_str_radix(lhs, 16), u16::from_str_radix(rhs, 16))
            else {
                break;
            };

            self.set_unicode_char(wc, gxtc);
            line.clear();
        }

        Ok(())
    }
}

fn strip_hex_prefix(s: &str) -> &str {
    s.strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s)
}
