use gxt_core::utils::decode_bytes_to_string;
use gxt_core::{Encoding, StringContainer};
use std::borrow::Cow;
use std::error::Error;
use std::io::Read;

#[derive(Debug, Clone, Copy)]
pub struct TxtParseOptions {
    pub encoding: Encoding,
    pub uppercase_keys: bool,
    pub remove_double_spaces: bool,
}

impl Default for TxtParseOptions {
    fn default() -> Self {
        Self {
            encoding: Encoding::Windows1252,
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
                    return Err("Unclosed comment bracket '{'".into());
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

pub fn preprocess_txt_str(raw: &str) -> Result<String, Box<dyn Error>> {
    // Trim only ASCII whitespace to match original logic
    let mut content = raw.trim_ascii();

    if let Some(rest) = content.strip_prefix("start") {
        let first_key = rest.find('[').ok_or("No keys found after 'start' block")?;

        let end_pos = rest
            .find("end")
            .ok_or("Couldn't find 'end' for the 'start' block")?;

        if end_pos > first_key {
            return Err("'end' for the 'start' block is located after the first key".into());
        }

        content = &rest[end_pos + 3..];
    }

    remove_returns_and_comments(content)
}

pub fn parse_txt_str_into_container(
    raw: &str,
    container: &mut StringContainer,
    opts: &TxtParseOptions,
) -> Result<(), Box<dyn Error>> {
    let preprocessed = preprocess_txt_str(raw)?;
    parse_preprocessed_chunks(&preprocessed, container, opts)
}

pub fn read_and_preprocess_txt<R: Read>(
    mut reader: R,
    source_name: &str,
    suggested_encoding: Encoding,
) -> Result<String, Box<dyn Error>> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    let raw = decode_bytes_to_string(&bytes, suggested_encoding);
    preprocess_txt_str(&raw).map_err(|e| format!("In '{}': {}", source_name, e).into())
}

fn parse_preprocessed_chunks(
    content: &str,
    container: &mut StringContainer,
    opts: &TxtParseOptions,
) -> Result<(), Box<dyn Error>> {
    let Some(first_bracket) = content.find('[') else {
        return Ok(());
    };

    let mut chunks = content[first_bracket..].split('[').skip(1).peekable();

    #[allow(clippy::while_let_on_iterator)]
    while let Some(chunk) = chunks.next() {
        let Some((raw_key, text_part)) = chunk.split_once(']') else {
            let preview: String = chunk.chars().take(15).collect();
            return Err(format!("Didn't find closing key bracket near [{}", preview).into());
        };

        #[cfg(feature = "legacy-compat")]
        if chunks.peek().is_none() {
            break;
        }

        process_chunk(raw_key, text_part, container, opts);
    }

    Ok(())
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

pub fn parse_txt_sources_into_container<I, S, R>(
    sources: I,
    container: &mut StringContainer,
    opts: &TxtParseOptions,
) -> Result<(), Box<dyn Error>>
where
    I: IntoIterator<Item = (S, R)>,
    S: AsRef<str>,
    R: Read,
{
    #[cfg(feature = "legacy-compat")]
    {
        let mut combined = String::new();
        for (name, reader) in sources {
            combined.push_str(&read_and_preprocess_txt(
                reader,
                name.as_ref(),
                opts.encoding,
            )?);
        }
        parse_preprocessed_chunks(&combined, container, opts)
    }

    #[cfg(not(feature = "legacy-compat"))]
    {
        for (name, reader) in sources {
            let name_ref = name.as_ref();
            let content = read_and_preprocess_txt(reader, name_ref, opts.encoding)?;
            parse_preprocessed_chunks(&content, container, opts)
                .map_err(|e| format!("In '{}': {}", name_ref, e))?;
        }
        Ok(())
    }
}
