use gxt_core::utils::write_u16_endian;
use gxt_core::{Endian, StringContainer, Table, TableName, U16String, UNREACHABLE_ID_KEY};
use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

pub fn write_txt(
    container: &mut StringContainer,
    path: &Path,
    mut other_gxt: Option<&mut StringContainer>,
    sort_using_original: bool,
) -> Result<bool, Box<dyn Error>> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }

    let Ok(file) = File::create(path) else {
        return Ok(false);
    };
    let mut w = BufWriter::new(file);
    write_u16_le(&mut w, [0xFEFF])?;

    let mut main_tbl = std::mem::replace(
        &mut container.main_table,
        Table::new(container.key_type, container.is_wide),
    );
    let res = write_table_to_txt(
        container,
        &mut w,
        &mut main_tbl,
        other_gxt.as_deref_mut(),
        sort_using_original,
        &TableName::default(),
    );
    container.main_table = main_tbl;
    res?;

    let mut mission_tables = std::mem::take(&mut container.mission_tables);
    let res = mission_tables
        .iter_mut()
        .filter(|(_, tbl)| tbl.keys.get_number_of_keys() > 0)
        .try_for_each(|(tbl_name, tbl)| {
            write_table_to_txt(
                container,
                &mut w,
                tbl,
                other_gxt.as_deref_mut(),
                sort_using_original,
                tbl_name,
            )
        });
    container.mission_tables = mission_tables;
    res?;

    write_legacy_dummy(&mut w)?;
    w.flush()?;
    Ok(true)
}

pub fn write_txt_split(
    container: &mut StringContainer,
    output_dir: &Path,
    mut other_gxt: Option<&mut StringContainer>,
    sort_using_original: bool,
) -> Result<bool, Box<dyn Error>> {
    std::fs::create_dir_all(output_dir)
        .map_err(|e| format!("ERROR: Failed to create output directory: {}", e))?;

    let write_single_file = |file_name: &str,
                             cont: &StringContainer,
                             tbl: &mut Table,
                             other: Option<&mut StringContainer>,
                             tbl_name: &TableName|
     -> Result<(), Box<dyn Error>> {
        let safe_name: String = file_name
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect();

        let file_path = output_dir.join(format!("{}.txt", safe_name));
        let file = File::create(&file_path)
            .map_err(|e| format!("ERROR: Failed to create {}: {}", file_path.display(), e))?;

        let mut w = BufWriter::new(file);
        write_u16_le(&mut w, [0xFEFF])?;

        write_table_to_txt(cont, &mut w, tbl, other, sort_using_original, tbl_name)?;

        write_legacy_dummy(&mut w)?;
        w.flush()?;
        Ok(())
    };

    if container.main_table.keys.get_number_of_keys() > 0 {
        let mut main_tbl = std::mem::replace(
            &mut container.main_table,
            Table::new(container.key_type, container.is_wide),
        );
        let res = write_single_file(
            "MAIN",
            container,
            &mut main_tbl,
            other_gxt.as_deref_mut(),
            &TableName::default(),
        );
        container.main_table = main_tbl;
        res?;
    }

    let mut mission_tables = std::mem::take(&mut container.mission_tables);
    let res = mission_tables
        .iter_mut()
        .filter(|(_, tbl)| tbl.keys.get_number_of_keys() > 0)
        .try_for_each(|(tbl_name, tbl)| {
            let name_str = if tbl_name.as_bytes()[0] == 0 {
                "MAIN"
            } else {
                tbl_name.as_str()
            };
            write_single_file(name_str, container, tbl, other_gxt.as_deref_mut(), tbl_name)
        });
    container.mission_tables = mission_tables;
    res?;

    Ok(true)
}

fn write_table_to_txt<W: Write>(
    container: &StringContainer,
    w: &mut W,
    table: &mut Table,
    other_gxt: Option<&mut StringContainer>,
    sort_using_original: bool,
    table_name: &TableName,
) -> Result<(), Box<dyn Error>> {
    let mut other_ref = other_gxt.filter(|o| o.has_table(table_name));
    if let Some(other) = other_ref.as_deref_mut() {
        let t = other.get_table_mut_checked(table_name)?;
        t.keys.sort_by_keys();
    }

    table.find_unreachable_strings();

    match (sort_using_original, other_ref.as_deref_mut()) {
        (true, Some(other)) => {
            let ot = other.get_table_mut_checked(table_name)?;
            table.keys.sort_by_offset_using(Some(&mut ot.keys));
        }
        _ => table.keys.sort_by_offset(),
    }

    let tbl_str = if table_name.as_bytes()[0] == 0 {
        ""
    } else {
        table_name.as_str()
    };

    if !tbl_str.is_empty() {
        let comment = format!(
            "{{=================================== MISSION TABLE {} ===================================}}\r\n\r\n",
            tbl_str
        );
        write_u16_le(w, comment.encode_utf16())?;
    }

    let unreachable_key: U16String = UNREACHABLE_ID_KEY.encode_utf16().collect();
    let num_keys = table.keys.get_number_of_keys();

    for i in 0..num_keys {
        let (key, offset) = table.keys.get_key(i);
        let mut str_u16 = table.data.get_string(offset);

        if key == unreachable_key {
            write_u16_le(w, "{ UNREACHABLE TEXT:\r\n".encode_utf16())?;
            container.convert_gxt_to_unicode_in_place(&mut str_u16, false);
            write_u16_le(w, str_u16)?;
            write_u16_le(w, " }\r\n\r\n".encode_utf16())?;
            continue;
        }

        write_u16_le(w, "[".encode_utf16())?;
        write_u16_le(w, key.iter().copied())?;
        if !tbl_str.is_empty() {
            write_u16_le(w, ":".encode_utf16())?;
            write_u16_le(w, tbl_str.encode_utf16())?;
        }
        write_u16_le(w, "]\r\n".encode_utf16())?;

        let is_fallthrough = container.fallthrough_keys.contains(&key);
        container.convert_gxt_to_unicode_in_place(&mut str_u16, is_fallthrough);

        if let Some(other) = other_ref.as_deref_mut() {
            let mut orig_str = other.get_table_mut_checked(table_name)?.get_string(&key);
            let orig_ft = other.fallthrough_keys.contains(&key);
            other.convert_gxt_to_unicode_in_place(&mut orig_str, orig_ft);

            if !orig_str.is_empty() && orig_str != str_u16 {
                write_u16_le(w, "{".encode_utf16())?;
                write_u16_le(w, orig_str)?;
                write_u16_le(w, "}\r\n".encode_utf16())?;
            }
        }

        write_u16_le(w, str_u16)?;
        write_u16_le(w, "\r\n\r\n".encode_utf16())?;
    }

    table.remove_unreachable_strings();
    Ok(())
}

#[cfg(feature = "legacy-compat")]
fn write_legacy_dummy<W: Write>(w: &mut W) -> Result<(), Box<dyn Error>> {
    write_u16_le(
        w,
        "[DUMMY]\r\nTHIS LABEL NEEDS TO BE HERE !!!\r\nAS THE LAST LABEL DOES NOT GET COMPILED!!"
            .encode_utf16(),
    )?;
    Ok(())
}

#[cfg(not(feature = "legacy-compat"))]
fn write_legacy_dummy<W: Write>(_w: &mut W) -> Result<(), Box<dyn Error>> {
    Ok(())
}

fn write_u16_le<W: Write>(
    w: &mut W,
    units: impl IntoIterator<Item = u16>,
) -> Result<(), Box<dyn Error>> {
    for unit in units {
        write_u16_endian(w, unit, Endian::Little)?;
    }
    Ok(())
}
