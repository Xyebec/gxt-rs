use std::str::FromStr;

use clap::builder::{PossibleValue, PossibleValuesParser, TypedValueParser};
use gxt_core::{Endian, KeyType};

use crate::{GxtFormat, HeaderType, resolve_asset_path};

#[derive(Clone, Debug)]
pub struct GamePreset {
    pub name: String,
    pub description: Option<String>,
    pub format: GxtFormat,
}

impl GamePreset {
    pub fn dummy_parser() -> clap::builder::ValueParser {
        clap::builder::ValueParser::new(|_: &str| -> Result<Self, String> { unreachable!() })
    }
}

pub fn load_all_presets() -> Result<Vec<GamePreset>, String> {
    let path = resolve_asset_path("presets.txt");
    if !path.exists() {
        return Err(format!("Could not find '{}'", path.display()));
    }

    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;

    parse_presets(&content)
}

pub fn preset_value_parser(presets: Vec<GamePreset>) -> impl TypedValueParser<Value = GamePreset> {
    let possible_values: Vec<PossibleValue> = presets
        .iter()
        .map(|p| {
            let name: &'static str = Box::leak(p.name.clone().into_boxed_str());
            let mut pv = PossibleValue::new(name);
            if let Some(ref desc) = p.description {
                let help: &'static str = Box::leak(desc.clone().into_boxed_str());
                pv = pv.help(help);
            }
            pv
        })
        .collect();

    PossibleValuesParser::new(possible_values).try_map(move |val| {
        presets
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&val))
            .cloned()
            .ok_or_else(|| format!("Unknown game preset '{}'", val))
    })
}

fn parse_presets(content: &str) -> Result<Vec<GamePreset>, String> {
    let mut presets = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_desc: Option<String> = None;
    let mut current_fmt = GxtFormat::default();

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
                    format: current_fmt,
                });
            }

            let section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            if section.is_empty() {
                return Err(format!("Line {}: empty preset name", line_num));
            }

            current_name = Some(section);
            current_desc = None;
            current_fmt = GxtFormat::default();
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
                return Err(format!(
                    "Line {}: unknown preset option '{}'",
                    line_num, other
                ));
            }
        }
    }

    if let Some(last_name) = current_name {
        presets.push(GamePreset {
            name: last_name,
            description: current_desc,
            format: current_fmt,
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
