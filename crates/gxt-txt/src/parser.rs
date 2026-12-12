use gxt_core::utils::read_file_to_string;
use gxt_core::{Encoding, StringContainer};
use std::borrow::Cow;
use std::error::Error;
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct TxtParseOptions {
    pub codepage: Encoding,
    pub uppercase_keys: bool,
    pub remove_double_spaces: bool,
}

impl Default for TxtParseOptions {
    fn default() -> Self {
        Self {
            codepage: Encoding::Windows1252,
            uppercase_keys: true,
            remove_double_spaces: true,
        }
    }
}

pub fn remove_returns_and_comments(s: &str) -> Result<String, Box<dyn Error>> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if chars.by_ref().find(|&inner| inner == '}').is_none() {
                    return Err("ERROR: Unclosed comment bracket '{'".into());
                }
            }
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push(' ');
            }
            '\n' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    Ok(out)
}

pub fn read_and_preprocess_txt(
    filename: &Path,
    suggested_encoding: Encoding,
) -> Result<String, Box<dyn Error>> {
    let raw = read_file_to_string(filename, suggested_encoding)?;
    // Trim only ASCII whitespace to match original logic
    let mut content = raw.trim_matches([' ', '\r', '\n', '\t']);

    if let Some(rest) = content.strip_prefix("start") {
        let first_key = rest
            .find('[')
            .ok_or_else(|| format!("ERROR: File {} has no keys.", filename.display()))?;

        let end_pos = rest.find("end").ok_or_else(|| {
            format!(
                "ERROR: Couldn't find 'end' for the 'start' block in file {}.",
                filename.display()
            )
        })?;

        if end_pos > first_key {
            return Err(format!(
                "ERROR: 'end' for the 'start' block is located after the first key in file {}, this is wrong.",
                filename.display()
            ).into());
        }

        content = &rest[end_pos + 3..];
    }

    remove_returns_and_comments(content)
}

fn process_chunk(
    raw_key: &str,
    text_part: &str,
    container: &mut StringContainer,
    opts: &TxtParseOptions,
) {
    let (key_part, table_name) = raw_key.split_once(':').unwrap_or((raw_key, ""));
    let key_name = if opts.uppercase_keys {
        Cow::Owned(key_part.to_uppercase())
    } else {
        Cow::Borrowed(key_part)
    };

    // Trim only ASCII space to match original logic
    let trimmed = text_part.trim_matches(' ');
    if trimmed.is_empty() {
        return;
    }

    let text = if opts.remove_double_spaces && trimmed.contains("  ") {
        let mut owned = trimmed.to_string();
        let mut prev_space = false;
        owned.retain(|c| {
            let keep = !(c == ' ' && prev_space);
            prev_space = c == ' ';
            keep
        });
        Cow::Owned(owned)
    } else {
        Cow::Borrowed(trimmed)
    };

    container.add_string_str(table_name, &key_name, &text);
}

pub fn parse_txt_files_into_container<P: AsRef<Path>>(
    files: &[P],
    container: &mut StringContainer,
    opts: &TxtParseOptions,
) -> Result<(), Box<dyn Error>> {
    #[cfg(feature = "legacy-compat")]
    {
        let mut combined = String::new();
        for path in files {
            combined.push_str(&read_and_preprocess_txt(path.as_ref(), opts.codepage)?);
        }

        let first_bracket = combined.find('[').unwrap_or(combined.len());
        let mut chunks = combined[first_bracket..].split('[').skip(1).peekable();
        while let Some(chunk) = chunks.next() {
            let Some((raw_key, text_part)) = chunk.split_once(']') else {
                let preview: String = chunk.chars().take(15).collect();
                return Err(
                    format!("ERROR: Didn't find closing key bracket near [{}", preview).into(),
                );
            };

            if chunks.peek().is_none() {
                break;
            }

            process_chunk(raw_key, text_part, container, opts);
        }
        return Ok(());
    }

    #[cfg(not(feature = "legacy-compat"))]
    {
        for path in files {
            let path_ref = path.as_ref();
            let content = read_and_preprocess_txt(path_ref, opts.codepage)?;

            let Some(first_bracket) = content.find('[') else {
                continue;
            };

            for chunk in content[first_bracket..].split('[').skip(1) {
                let Some((raw_key, text_part)) = chunk.split_once(']') else {
                    let preview: String = chunk.chars().take(15).collect();
                    return Err(format!(
                        "ERROR: Didn't find closing key bracket near [{} in file {}",
                        preview,
                        path_ref.display()
                    )
                    .into());
                };

                process_chunk(raw_key, text_part, container, opts);
            }
        }
        Ok(())
    }
}
