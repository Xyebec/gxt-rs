use std::{
    env,
    error::Error,
    fs::File,
    path::{Path, PathBuf},
    rc::Rc,
    str::FromStr,
};

use gxt_core::{
    ConversionTable, Crc32, Endian, HeaderType, Jenkins, KeyType, StringContainer,
    hash::HashDictionary, string_container::KeyDictionary,
};

#[derive(Clone, Debug)]
pub struct GxtFormat {
    pub table_file: Option<PathBuf>,
    pub key_type: KeyType,
    pub is_wide: bool,
    pub fallthrough_keys: Vec<String>,
    pub endian: Endian,
    pub remove_double_spaces: bool,
    pub header_type: HeaderType,
    pub sort_tables: bool,
    pub sort_main: bool,
    pub uppercase: bool,
}

impl Default for GxtFormat {
    fn default() -> Self {
        Self {
            table_file: None,
            key_type: KeyType::Char8,
            is_wide: true,
            fallthrough_keys: Vec::new(),
            endian: Endian::Little,
            remove_double_spaces: true,
            header_type: HeaderType::default(),
            sort_tables: true,
            sort_main: true,
            uppercase: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GamePreset<T = ()> {
    pub name: String,
    pub description: Option<String>,
    pub format: GxtFormat,
    pub extra: T,
}

pub fn load_presets() -> Result<Vec<GamePreset>, String> {
    load_presets_with(|_, _, _, _| Ok(()))
}

pub fn load_presets_with<T, F>(on_extra: F) -> Result<Vec<GamePreset<T>>, String>
where
    T: Default,
    F: FnMut(&mut T, &str, &str, usize) -> Result<(), String>,
{
    let path = resolve_asset_path("presets.txt");
    if !path.exists() {
        return Err(format!("Could not find '{}'", path.display()));
    }

    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;

    parse_presets(&content, on_extra)
}

fn parse_presets<T, F>(content: &str, mut on_extra: F) -> Result<Vec<GamePreset<T>>, String>
where
    T: Default,
    F: FnMut(&mut T, &str, &str, usize) -> Result<(), String>,
{
    let mut presets = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_desc: Option<String> = None;
    let mut current_fmt = GxtFormat::default();
    let mut current_extra = T::default();

    for (line_idx, raw_line) in content.lines().enumerate() {
        let line_num = line_idx + 1;
        let line = raw_line.split(['#', ';']).next().unwrap_or("").trim();

        if line.is_empty() {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            if let Some(prev_name) = current_name.take() {
                presets.push(GamePreset {
                    name: prev_name,
                    description: current_desc.take(),
                    format: std::mem::take(&mut current_fmt),
                    extra: std::mem::take(&mut current_extra),
                });
            }

            let section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            if section.is_empty() {
                return Err(format!("Line {}: empty preset name", line_num));
            }

            current_name = Some(section);
            continue;
        }

        if current_name.is_none() {
            return Err(format!(
                "Line {}: key-value pair found before any [preset] header",
                line_num
            ));
        }

        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| format!("Line {}: expected 'key = value'", line_num))?;

        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();

        match key.as_str() {
            "description" => {
                if !val.is_empty() {
                    current_desc = Some(val.to_string());
                }
            }
            "table" => {
                current_fmt.table_file = Some(resolve_asset_path(val));
            }
            "key_type" => {
                current_fmt.key_type = KeyType::from_str(val)
                    .map_err(|e| format!("Line {}: invalid key_type '{}': {}", line_num, val, e))?;
            }
            "wide" => {
                current_fmt.is_wide = parse_bool(val, line_num)?;
            }
            "big_endian" => {
                current_fmt.endian = if parse_bool(val, line_num)? {
                    Endian::Big
                } else {
                    Endian::Little
                };
            }
            "header" => {
                let num: u32 = val
                    .parse()
                    .map_err(|_| format!("Line {}: invalid header number '{}'", line_num, val))?;
                current_fmt.header_type =
                    HeaderType::try_from(num).map_err(|e| format!("Line {}: {}", line_num, e))?;
            }
            "sort_tables" => {
                current_fmt.sort_tables = parse_bool(val, line_num)?;
            }
            "sort_main" => {
                current_fmt.sort_main = parse_bool(val, line_num)?;
            }
            "uppercase" => {
                current_fmt.uppercase = parse_bool(val, line_num)?;
            }
            "remove_double_spaces" => {
                current_fmt.remove_double_spaces = parse_bool(val, line_num)?;
            }
            "fallthrough" => {
                current_fmt.fallthrough_keys = val
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_uppercase)
                    .collect();
            }
            other => {
                on_extra(&mut current_extra, other, val, line_num)?;
            }
        }
    }

    if let Some(last_name) = current_name {
        presets.push(GamePreset {
            name: last_name,
            description: current_desc,
            format: current_fmt,
            extra: current_extra,
        });
    }

    Ok(presets)
}

fn parse_bool(val: &str, line_num: usize) -> Result<bool, String> {
    match val.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(format!("Line {}: invalid boolean '{}'", line_num, val)),
    }
}

pub fn resolve_asset_path(rel_path: impl AsRef<Path>) -> PathBuf {
    let normalized_rel: PathBuf = rel_path.as_ref().components().collect();
    let asset_rel = Path::new("assets").join(normalized_rel);
    if asset_rel.exists() {
        return asset_rel;
    }

    get_application_path().join(asset_rel)
}

pub fn get_application_path() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn build_container(
    key_type: KeyType,
    is_wide: bool,
    special_tagging: bool,
    table_file: Option<&Path>,
    fallthrough_keys: &[String],
) -> Result<StringContainer, Box<dyn Error>> {
    let conversion_table = match table_file {
        Some(table) => {
            let file = File::open(table)
                .map_err(|e| format!("Failed to open table file '{}': {e}", table.display()))?;
            ConversionTable::from_reader(file)
                .map_err(|e| format!("Failed to read table file '{}': {e}", table.display()))?
        }
        None => ConversionTable::new(),
    };

    let mut container = StringContainer::with_conversion_table(
        key_type,
        is_wide,
        special_tagging,
        conversion_table,
    );

    container.converter.add_fallthrough_keys(fallthrough_keys);
    Ok(container)
}

#[derive(Debug)]
pub enum DictLoadStatus {
    /// This KeyType does not use dictionaries (e.g., Char8)
    NotRequired,
    /// Dictionary successfully loaded
    Loaded { path: PathBuf, entries: usize },
    /// File not found (keys will remain in hex)
    NotFound { path: PathBuf },
    /// Error reading or parsing file
    Failed { path: PathBuf, error: String },
}

pub fn load_dictionary_for_container(
    container: &mut StringContainer,
    custom_path: Option<&Path>,
) -> DictLoadStatus {
    let default_rel = match container.converter.key_type {
        KeyType::Crc32 => Some("dicts/crc32_dictionary.txt"),
        KeyType::Jenkins => Some("dicts/jenkins_dictionary.txt"),
        _ => None,
    };

    let Some(rel_path) = default_rel else {
        return DictLoadStatus::NotRequired;
    };

    let path = match custom_path {
        Some(p) => p.to_path_buf(),
        None => resolve_asset_path(rel_path),
    };

    if !path.exists() {
        return DictLoadStatus::NotFound { path };
    }

    let file = match File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            return DictLoadStatus::Failed {
                path,
                error: e.to_string(),
            };
        }
    };

    match container.converter.key_type {
        KeyType::Crc32 => match HashDictionary::<Crc32>::from_reader(file) {
            Ok(dict) => {
                let entries = dict.len();
                container.set_dictionary(KeyDictionary::Crc32(Rc::new(dict)));
                DictLoadStatus::Loaded { path, entries }
            }
            Err(e) => DictLoadStatus::Failed {
                path,
                error: e.to_string(),
            },
        },
        KeyType::Jenkins => match HashDictionary::<Jenkins>::from_reader(file) {
            Ok(dict) => {
                let entries = dict.len();
                container.set_dictionary(KeyDictionary::Jenkins(Rc::new(dict)));
                DictLoadStatus::Loaded { path, entries }
            }
            Err(e) => DictLoadStatus::Failed {
                path,
                error: e.to_string(),
            },
        },
        _ => DictLoadStatus::NotRequired,
    }
}
