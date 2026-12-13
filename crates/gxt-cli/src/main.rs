mod preset;

use std::env;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process;

use clap::builder::{BoolishValueParser, PossibleValue, PossibleValuesParser, TypedValueParser};
use clap::{ArgAction, Parser};
use gxt_core::{Encoding, Endian, HeaderType, KeyType, StringContainer, WriteFlags};
use gxt_txt::writer::write_txt_split;
use gxt_txt::{TxtParseOptions, parse_txt_files_into_container, write_txt};

use crate::preset::GamePreset;

#[derive(Clone, Debug)]
struct GxtFormat {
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

#[derive(clap::Args, Debug)]
struct FormatArgs {
    /// Charset table that is used for GXT
    #[arg(short = 't', value_name = "TABLE_FILE")]
    table_file: Option<PathBuf>,

    /// Type of keys used in GXT (CRC32 for SA, JENKINS for IV, CHAR8_TIME/CHAR12_TIME for MH2, CHAR8 for others)
    #[arg(short = 'k', value_name = "KEY_TYPE")]
    key_type: Option<KeyType>,

    /// Character width: 0 = one byte chars (some SA/IV versions), 1 = two byte chars
    #[arg(short = 'w', value_parser = BoolishValueParser::new())]
    wide: Option<bool>,

    /// Comma-separated keys that will have no conversion applied to them
    #[arg(short = 'f', value_delimiter = ',', value_name = "KEYS")]
    fallthrough_keys: Vec<String>,

    /// Enable big endian (only useful for MH2 Wii)
    #[arg(short = 'b')]
    big_endian: bool,

    /// Header format: 0 = none, 1 = GXT header (SA/IV), 2 = GTA 2 header
    #[arg(short = 'h', value_parser = header_type_parser(), help_heading = "Compilation Options")]
    header: Option<HeaderType>,

    /// Sort tables: 0 = don't sort (LCS/VCS), 1 = sort tables
    #[arg(short = 's', value_parser = BoolishValueParser::new(), help_heading = "Compilation Options")]
    sort_tables: Option<bool>,

    /// Sort keys in the main table: 0 = don't sort (IV), 1 = sort
    #[arg(short = 'm', value_parser = BoolishValueParser::new(), help_heading = "Compilation Options")]
    sort_main: Option<bool>,

    /// Key casing: 0 = leave as is (GTA 2), 1 = turn all keys to uppercase
    #[arg(short = 'u', value_parser = BoolishValueParser::new(), help_heading = "Compilation Options")]
    uppercase: Option<bool>,

    /// Repeated spaces: 0 = keep, 1 = remove repeated spaces
    #[arg(short = 'd', value_parser = BoolishValueParser::new(), help_heading = "Compilation Options")]
    remove_double_spaces: Option<bool>,
}

impl FormatArgs {
    fn apply_to(self, fmt: &mut GxtFormat) {
        if let Some(t) = self.table_file {
            fmt.table_file = Some(t);
        }
        if let Some(w) = self.wide {
            fmt.is_wide = w;
        }
        if let Some(k) = self.key_type {
            fmt.key_type = k;
        }
        if let Some(h) = self.header {
            fmt.header_type = h;
        }
        if let Some(s) = self.sort_tables {
            fmt.sort_tables = s;
        }
        if let Some(m) = self.sort_main {
            fmt.sort_main = m;
        }
        if let Some(u) = self.uppercase {
            fmt.uppercase = u;
        }
        if let Some(d) = self.remove_double_spaces {
            fmt.remove_double_spaces = d;
        }
        if self.big_endian {
            fmt.endian = Endian::Big;
        }
        if !self.fallthrough_keys.is_empty() {
            fmt.fallthrough_keys = self
                .fallthrough_keys
                .into_iter()
                .map(|f| f.to_uppercase())
                .collect();
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "gxt",
    version,
    about = "GXT Compiler/Decompiler (original by Sergeanur)",
    arg_required_else_help = true,
    disable_help_flag = true
)]
struct CliArgs {
    /// Print help
    #[arg(long = "help", action = ArgAction::Help, global = true)]
    help: Option<bool>,

    /// Game preset that configures default flags (can be overridden by explicit flags)
    #[arg(long = "game", value_enum)]
    game: Option<GamePreset>,

    /// List of TXT files/directories to compile into GXT, or a single GXT file to decompile into TXT
    #[arg(short = 'i', required = true, num_args = 1..)]
    input: Vec<PathBuf>,

    /// Path to the generated GXT/TXT file (or output directory when --split is used)
    #[arg(short = 'o', required = true)]
    output: PathBuf,

    #[command(flatten)]
    format: FormatArgs,

    /// TXT codepage ID if file isn't UTF-8/UTF-16 BOM
    #[arg(
        short = 'c',
        default_value = "1252",
        value_parser = parse_encoding,
        help_heading = "Compilation Options",
        value_name = "CODEPAGE"
    )]
    encoding: Encoding,

    /// Enable highlighting ~TAGS~ with 0x8000
    #[arg(short = '~', help_heading = "Compilation Options")]
    special_tagging: bool,

    /// Language ID (only useful for GTA 2)
    #[arg(
        short = 'l',
        default_value_t = 'E',
        value_parser = parse_lang_id,
        help_heading = "Compilation Options",
        value_name = "LANGUAGE"
    )]
    lang_id: char,

    // Decompilation Only
    /// Split each GXT table into a separate TXT file inside the output directory specified by -o
    #[arg(long = "split", help_heading = "Decompilation Options")]
    split_tables: bool,

    /// GXT file of an untranslated text to add comments of the original text to each line
    #[arg(
        long = "original-i",
        help_heading = "Decompilation Options",
        value_name = "INPUT_FILE"
    )]
    original_input: Option<PathBuf>,

    /// Charset table used for the untranslated GXT
    #[arg(
        long = "original-t",
        help_heading = "Decompilation Options",
        value_name = "TABLE_FILE"
    )]
    original_table: Option<PathBuf>,

    /// Type of keys used in the untranslated GXT (defaults to -k)
    #[arg(
        long = "original-k",
        help_heading = "Decompilation Options",
        value_name = "KEY_TYPE"
    )]
    original_key_type: Option<KeyType>,

    /// Character width for untranslated GXT: 0 = one byte, 1 = two byte (defaults to -w)
    #[arg(
        long = "original-w",
        value_parser = BoolishValueParser::new(),
        help_heading = "Decompilation Options"
    )]
    original_wide: Option<bool>,

    /// Comma-separated fallthrough keys for the untranslated GXT
    #[arg(
        long = "original-f",
        value_delimiter = ',',
        help_heading = "Decompilation Options",
        value_name = "KEYS"
    )]
    original_fallthrough_keys: Vec<String>,

    /// Enable big endian for the untranslated GXT
    #[arg(long = "original-b", help_heading = "Decompilation Options")]
    original_big_endian: bool,

    /// Sort keys using order from the original untranslated GXT
    #[arg(long = "original-s", help_heading = "Decompilation Options")]
    original_sort: bool,
}

fn header_type_parser() -> impl TypedValueParser<Value = HeaderType> {
    PossibleValuesParser::new([
        PossibleValue::new("0").help("Don't write GXT header"),
        PossibleValue::new("1").help("Write GXT header (SA and IV only)"),
        PossibleValue::new("2").help("Write GTA 2 header"),
    ])
    .try_map(|s| {
        let num = s.parse::<u32>().map_err(|e| e.to_string())?;
        HeaderType::try_from(num).map_err(|e| e.to_string())
    })
}

fn parse_encoding(val: &str) -> Result<Encoding, String> {
    val.parse::<u32>()
        .ok()
        .and_then(|code| Encoding::try_from(code).ok())
        .ok_or_else(|| format!("invalid or unsupported codepage: {}", val))
}

fn parse_lang_id(val: &str) -> Result<char, String> {
    val.chars()
        .next()
        .map(|c| c.to_ascii_uppercase())
        .ok_or_else(|| "language ID cannot be empty".to_string())
}

fn collect_txt_from_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("ERROR: Failed to read directory {}: {}", dir.display(), e))?;

    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        })
        .collect();

    files.sort();
    Ok(files)
}

enum InputSource {
    Txt(Vec<PathBuf>),
    Gxt(PathBuf),
}

struct CliConfig {
    input: InputSource,
    output_file: PathBuf,
    format: GxtFormat,
    special_tagging_operation: bool,
    lang_id: char,
    encoding: Encoding,
    original_input_gxt_file: Option<PathBuf>,
    original_is_wide: Option<bool>,
    original_key_type: Option<KeyType>,
    original_table_file: Option<PathBuf>,
    original_str_fallthrough_keys: Vec<String>,
    original_endian: Endian,
    original_used_for_sorting: bool,
    split_tables: bool,
}

impl TryFrom<CliArgs> for CliConfig {
    type Error = String;

    fn try_from(args: CliArgs) -> Result<Self, Self::Error> {
        let mut input_txt = Vec::new();
        let mut input_gxt = Vec::new();

        for path in args.input {
            if path.is_dir() {
                input_txt.extend(collect_txt_from_dir(&path)?);
            } else {
                match path.extension().and_then(|e| e.to_str()) {
                    Some(ext) if ext.eq_ignore_ascii_case("gxt") => input_gxt.push(path),
                    Some(ext) if ext.eq_ignore_ascii_case("txt") => input_txt.push(path),
                    _ => {
                        return Err(format!(
                            "ERROR: Unsupported file extension for input file {}",
                            path.display()
                        ));
                    }
                }
            }
        }

        let input = match (input_txt.is_empty(), input_gxt.len()) {
            (true, 0) => return Err("ERROR: No valid input files found.".into()),
            (false, 1..) => {
                return Err("ERROR: You have provided both GXT and TXT files. You should only provide either TXT files or GXT files".into());
            }
            (true, 2..) => return Err("ERROR: You have to provide only one GXT file.".into()),
            (true, 1) => InputSource::Gxt(input_gxt.pop().unwrap()),
            (false, 0) => InputSource::Txt(input_txt),
        };

        let mut format = args.game.map(GamePreset::format).unwrap_or_default();
        args.format.apply_to(&mut format);

        Ok(Self {
            input,
            output_file: args.output,
            format,
            special_tagging_operation: args.special_tagging,
            lang_id: args.lang_id,
            encoding: args.encoding,
            original_input_gxt_file: args.original_input,
            original_is_wide: args.original_wide,
            original_key_type: args.original_key_type,
            original_table_file: args.original_table,
            original_str_fallthrough_keys: args
                .original_fallthrough_keys
                .iter()
                .map(|k| k.to_uppercase())
                .collect(),
            original_endian: if args.original_big_endian {
                Endian::Big
            } else {
                Endian::Little
            },
            original_used_for_sorting: args.original_sort,
            split_tables: args.split_tables,
        })
    }
}

fn build_container(
    key_type: KeyType,
    is_wide: bool,
    special_tagging: bool,
    table_file: Option<&Path>,
    fallthrough_keys: &[String],
) -> Result<StringContainer, Box<dyn Error>> {
    let mut container = StringContainer::new(key_type, is_wide, special_tagging);
    if let Some(tbl) = table_file {
        container.conversion_table.read_from_file(tbl)?;
    }

    container.add_fallthrough_keys(fallthrough_keys);
    Ok(container)
}

fn decompile_gxt(
    gxt_path: &Path,
    cfg: &CliConfig,
    container: &mut StringContainer,
) -> Result<(), Box<dyn Error>> {
    println!("Converting GXT to TXT...");

    let mut orig_container = if let Some(ref orig_gxt) = cfg.original_input_gxt_file {
        let orig_kt = cfg.original_key_type.unwrap_or(cfg.format.key_type);
        let orig_wide = cfg.original_is_wide.unwrap_or(cfg.format.is_wide);
        let mut c2 = build_container(
            orig_kt,
            orig_wide,
            false,
            cfg.original_table_file.as_deref(),
            &cfg.original_str_fallthrough_keys,
        )?;

        if !c2.read_gxt(orig_gxt, cfg.original_endian) {
            return Err(format!(
                "ERROR: Failed to read original GXT file {}.",
                orig_gxt.display()
            )
            .into());
        }

        Some(c2)
    } else {
        None
    };

    if !container.read_gxt(gxt_path, cfg.format.endian) {
        return Err(format!("ERROR: Failed to read GXT file {}.", gxt_path.display()).into());
    }

    let written = if cfg.split_tables {
        std::fs::create_dir_all(&cfg.output_file)?;

        write_txt_split(
            container,
            &cfg.output_file,
            orig_container.as_mut(),
            cfg.original_used_for_sorting,
        )?
    } else {
        write_txt(
            container,
            &cfg.output_file,
            orig_container.as_mut(),
            cfg.original_used_for_sorting,
        )?
    };

    if !written {
        return Err(format!(
            "ERROR: Failed to write output to {}.",
            cfg.output_file.display()
        )
        .into());
    }

    Ok(())
}

fn compile_txt(
    txt_files: &[PathBuf],
    cfg: &CliConfig,
    container: &mut StringContainer,
) -> Result<(), Box<dyn Error>> {
    println!("Converting TXT to GXT...");

    let parse_opts = TxtParseOptions {
        encoding: cfg.encoding,
        uppercase_keys: cfg.format.uppercase,
        remove_double_spaces: cfg.format.remove_double_spaces,
    };

    parse_txt_files_into_container(txt_files, container, &parse_opts)?;

    if cfg.format.sort_tables {
        container.sort_mission_tables();
    }

    let flags = WriteFlags {
        lang_id: cfg.lang_id,
        header_type: cfg.format.header_type,
        sort_main_table_keys: cfg.format.sort_main,
    };

    if !container.write_gxt_to_path(&cfg.output_file, &flags, cfg.format.endian) {
        return Err(format!(
            "ERROR: Output file {} could not be created.",
            cfg.output_file.display()
        )
        .into());
    }

    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let args = CliArgs::parse();

    println!(
        "GXT Compiler/Decompiler {} (original by Sergeanur)",
        env!("CARGO_PKG_VERSION")
    );

    let cfg = CliConfig::try_from(args)?;

    let mut container = build_container(
        cfg.format.key_type,
        cfg.format.is_wide,
        cfg.special_tagging_operation,
        cfg.format.table_file.as_deref(),
        &cfg.format.fallthrough_keys,
    )?;

    match &cfg.input {
        InputSource::Gxt(gxt_path) => decompile_gxt(gxt_path, &cfg, &mut container),
        InputSource::Txt(txt_files) => compile_txt(txt_files, &cfg, &mut container),
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{}", e);
        process::exit(1);
    }
}
