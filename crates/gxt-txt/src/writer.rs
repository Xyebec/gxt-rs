use gxt_core::utils::write_u16_endian;
use gxt_core::{
    Endian, StringContainer, Table, TableName, TextConverter, U16String, UNREACHABLE_ID_KEY,
};
use std::error::Error;
use std::io::Write;

pub fn write_txt_to_writer<W: Write>(
    w: &mut W,
    container: &mut StringContainer,
    mut other_gxt: Option<&mut StringContainer>,
    sort_using_original: bool,
) -> Result<(), Box<dyn Error>> {
    write_u16_le(w, [0xFEFF])?;

    for_each_non_empty_table_mut(container, |converter, tbl_name, tbl| {
        write_table_to_txt(
            converter,
            w,
            tbl,
            other_gxt.as_deref_mut(),
            sort_using_original,
            tbl_name,
            true,
        )
    })?;

    write_legacy_dummy(w)?;
    w.flush()?;
    Ok(())
}

pub fn write_txt_split_with<W, F>(
    container: &mut StringContainer,
    mut other_gxt: Option<&mut StringContainer>,
    sort_using_original: bool,
    mut make_writer: F,
) -> Result<(), Box<dyn Error>>
where
    W: Write,
    F: FnMut(&str) -> Result<W, Box<dyn Error>>,
{
    for_each_non_empty_table_mut(container, |ctx, tbl_name, tbl| {
        let name_str = if tbl_name.is_empty_or_main() {
            "MAIN"
        } else {
            tbl_name.as_str()
        };

        let mut w = make_writer(name_str)?;
        write_u16_le(&mut w, [0xFEFF])?;
        write_table_to_txt(
            ctx,
            &mut w,
            tbl,
            other_gxt.as_deref_mut(),
            sort_using_original,
            tbl_name,
            false,
        )?;
        write_legacy_dummy(&mut w)?;
        w.flush()?;
        Ok(())
    })
}

fn for_each_non_empty_table_mut<F>(
    container: &mut StringContainer,
    mut f: F,
) -> Result<(), Box<dyn Error>>
where
    F: FnMut(&TextConverter, &TableName, &mut Table) -> Result<(), Box<dyn Error>>,
{
    let converter = &container.converter;
    let main_name = TableName::default();

    std::iter::once((&main_name, &mut container.main_table))
        .chain(
            container
                .mission_tables
                .iter_mut()
                .map(|(name, tbl)| (&*name, tbl)),
        )
        .filter(|(_, tbl)| tbl.keys.get_number_of_keys() > 0)
        .try_for_each(|(name, tbl)| f(converter, name, tbl))
}

fn write_table_to_txt<W: Write>(
    converter: &TextConverter,
    w: &mut W,
    table: &mut Table,
    other_gxt: Option<&mut StringContainer>,
    sort_using_original: bool,
    table_name: &TableName,
    write_table_header: bool,
) -> Result<(), Box<dyn Error>> {
    let mut other_ctx = other_gxt.and_then(|o| {
        let table = if table_name.is_empty_or_main() {
            Some(&mut o.main_table)
        } else {
            o.mission_tables
                .iter_mut()
                .find(|(n, _)| n == table_name)
                .map(|(_, t)| t)
        };
        table.map(|tbl| (tbl, &o.converter))
    });

    if let Some((ot, _)) = &mut other_ctx {
        ot.keys.sort_by_keys();
    }

    table.find_unreachable_strings();

    match (sort_using_original, &mut other_ctx) {
        (true, Some((ot, _))) => table.keys.sort_by_offset_using(Some(&mut ot.keys)),
        _ => table.keys.sort_by_offset(),
    }

    let tbl_str = if table_name.is_empty_or_main() {
        ""
    } else {
        table_name.as_str()
    };

    if write_table_header && !tbl_str.is_empty() {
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
            converter.convert_gxt_to_unicode_in_place(&mut str_u16, false);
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

        let is_fallthrough = converter.fallthrough_keys.contains(&key);
        converter.convert_gxt_to_unicode_in_place(&mut str_u16, is_fallthrough);

        if let Some((ot, other_converter)) = &mut other_ctx {
            let mut orig_str = ot.get_string(&key);
            let orig_ft = other_converter.fallthrough_keys.contains(&key);
            other_converter.convert_gxt_to_unicode_in_place(&mut orig_str, orig_ft);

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
