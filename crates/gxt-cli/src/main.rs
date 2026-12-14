mod log;
mod preset;

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::rc::Rc;

use clap::builder::{BoolishValueParser, PossibleValue, PossibleValuesParser, TypedValueParser};
use clap::{ArgAction, CommandFactory, FromArgMatches, Parser, value_parser};
use gxt_core::hash::HashDictionary;
use gxt_core::string_container::KeyDictionary;
use gxt_core::{
    ConversionTable, Crc32, Encoding, Endian, HeaderType, KeyType, StringContainer, WriteFlags,
};
use gxt_txt::{
    TxtParseOptions, parse_txt_sources_into_container, write_txt_split_with, write_txt_to_writer,
};

use crate::log::{Level, setup_terminal};
use crate::preset::{GamePreset, load_all_presets, preset_value_parser};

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
struct GxtFormatArgs {
    /// Charset table that is used for GXT
    #[arg(short = 't', value_name = "TABLE_FILE")]
    table_file: Option<PathBuf>,

    /// Type of keys used in GXT (CRC32 for SA, JENKINS for IV, CHAR8_TIME/CHAR12_TIME for MH2, CHAR8 for others)
    #[arg(short = 'k', value_name = "KEY_TYPE")]
    key_type: Option<KeyType>,

    /// Character width: 0 = one byte chars (some SA/IV versions), 1 = two byte chars
    #[arg(short = 'w', value_name = "0|1", value_parser = BoolishValueParser::new())]
    wide: Option<bool>,

    /// Comma-separated keys that will have no conversion applied to them
    #[arg(short = 'f', value_delimiter = ',', value_name = "KEYS")]
    fallthrough_keys: Vec<String>,

    /// Enable big endian (only useful for MH2 Wii)
    #[arg(short = 'b')]
    big_endian: bool,
}

impl GxtFormatArgs {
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

    /// Suppress informational output
    #[arg(short = 'q', long = "quiet", global = true)]
    quiet: bool,

    /// Enable verbose debug output
    #[arg(short = 'v', long = "verbose", global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand, Debug)]
enum Command {
    /// Compile TXT files/directories into a GXT file
    #[command(visible_alias = "c")]
    Compile(CompileArgs),

    /// Decompile a GXT file into TXT
    #[command(visible_alias = "d")]
    Decompile(DecompileArgs),
}

#[derive(clap::Args, Debug)]
struct CommonArgs {
    /// Game preset from presets.txt that configures default flags (can be overridden by explicit flags)
    #[arg(long = "game", value_name = "PRESET", value_parser = GamePreset::dummy_parser())]
    game: Option<GamePreset>,

    /// Path to the generated file, or an output directory to split GXT tables into separate TXT files
    #[arg(short = 'o', required = true)]
    output: PathBuf,

    #[command(flatten)]
    format: GxtFormatArgs,
}

#[derive(clap::Args, Debug)]
struct CompileArgs {
    /// List of TXT files/directories to compile into GXT
    #[arg(short = 'i', required = true, num_args = 1..)]
    input: Vec<PathBuf>,

    #[command(flatten)]
    common: CommonArgs,

    /// TXT codepage ID if file isn't UTF-8/UTF-16 BOM
    #[arg(
        short = 'c',
        default_value = "1252",
        value_parser = value_parser!(u32).try_map(Encoding::try_from),
        value_name = "CODEPAGE"
    )]
    encoding: Encoding,

    /// Enable highlighting ~TAGS~ with 0x8000
    #[arg(short = '~')]
    special_tagging: bool,

    /// Language ID (only useful for GTA 2)
    #[arg(short = 'l', default_value_t = 'E', value_parser = value_parser!(char), value_name = "LANGUAGE")]
    lang_id: char,

    /// Header format
    #[arg(short = 'h', value_name = "TYPE", value_parser = header_type_parser())]
    header: Option<HeaderType>,

    /// Sort tables: 0 = don't sort (LCS/VCS), 1 = sort tables
    #[arg(short = 's', value_name = "0|1", value_parser = BoolishValueParser::new())]
    sort_tables: Option<bool>,

    /// Sort keys in the main table: 0 = don't sort (IV), 1 = sort
    #[arg(short = 'm', value_name = "0|1", value_parser = BoolishValueParser::new())]
    sort_main: Option<bool>,

    /// Key casing: 0 = leave as is (GTA 2), 1 = turn all keys to uppercase
    #[arg(short = 'u', value_name = "0|1", value_parser = BoolishValueParser::new())]
    uppercase: Option<bool>,

    /// Repeated spaces: 0 = keep, 1 = remove repeated spaces
    #[arg(short = 'd', value_name = "0|1", value_parser = BoolishValueParser::new())]
    remove_double_spaces: Option<bool>,
}

#[derive(clap::Args, Debug)]
struct DecompileArgs {
    /// GXT file to decompile into TXT
    #[arg(short = 'i', required = true)]
    input: PathBuf,

    #[command(flatten)]
    common: CommonArgs,

    /// Dictionary file for resolving hashed keys (CRC32/Jenkins)
    #[arg(long = "dict", value_name = "DICT_FILE")]
    dict_file: Option<PathBuf>,

    /// GXT file of an untranslated text to add comments of the original text to each line
    #[arg(long = "original-i", value_name = "INPUT_FILE")]
    original_input: Option<PathBuf>,

    /// Charset table used for the untranslated GXT
    #[arg(long = "original-t", value_name = "TABLE_FILE")]
    original_table: Option<PathBuf>,

    /// Dictionary file for resolving hashed keys in the untranslated GXT
    #[arg(long = "original-dict", value_name = "DICT_FILE")]
    original_dict_file: Option<PathBuf>,

    /// Type of keys used in the untranslated GXT (defaults to -k)
    #[arg(long = "original-k", value_name = "KEY_TYPE")]
    original_key_type: Option<KeyType>,

    /// Character width for untranslated GXT: 0 = one byte, 1 = two byte (defaults to -w)
    #[arg(
        long = "original-w",
        value_name = "0|1",
        value_parser = BoolishValueParser::new()
    )]
    original_wide: Option<bool>,

    /// Comma-separated fallthrough keys for the untranslated GXT
    #[arg(long = "original-f", value_delimiter = ',', value_name = "KEYS")]
    original_fallthrough_keys: Vec<String>,

    /// Enable big endian for the untranslated GXT
    #[arg(long = "original-b")]
    original_big_endian: bool,

    /// Sort keys using order from the original untranslated GXT
    #[arg(long = "original-s")]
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

fn collect_txt_from_dir(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory '{}': {}", dir.display(), e))?;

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

struct CompileConfig {
    txt_files: Vec<PathBuf>,
    output_file: PathBuf,
    format: GxtFormat,
    special_tagging: bool,
    lang_id: char,
    encoding: Encoding,
}

struct OriginalGxtConfig {
    gxt_file: PathBuf,
    key_type: KeyType,
    is_wide: bool,
    table_file: Option<PathBuf>,
    dict_file: Option<PathBuf>,
    fallthrough_keys: Vec<String>,
    endian: Endian,
}

struct DecompileConfig {
    gxt_file: PathBuf,
    output_path: PathBuf,
    format: GxtFormat,
    dict_file: Option<PathBuf>,
    original: Option<OriginalGxtConfig>,
    sort_by_original: bool,
}

impl TryFrom<CompileArgs> for CompileConfig {
    type Error = String;

    fn try_from(args: CompileArgs) -> Result<Self, Self::Error> {
        let mut txt_files = Vec::new();

        for path in args.input {
            if path.is_dir() {
                txt_files.extend(collect_txt_from_dir(&path)?);
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
            {
                txt_files.push(path);
            } else {
                return Err(format!(
                    "Expected a .txt file or directory, got '{}'",
                    path.display()
                ));
            }
        }

        if txt_files.is_empty() {
            return Err("No valid TXT input files found".into());
        }

        let mut format = args.common.game.map(|p| p.format).unwrap_or_default();
        args.common.format.apply_to(&mut format);

        if let Some(h) = args.header {
            format.header_type = h;
        }
        if let Some(s) = args.sort_tables {
            format.sort_tables = s;
        }
        if let Some(m) = args.sort_main {
            format.sort_main = m;
        }
        if let Some(u) = args.uppercase {
            format.uppercase = u;
        }
        if let Some(d) = args.remove_double_spaces {
            format.remove_double_spaces = d;
        }

        Ok(Self {
            txt_files,
            output_file: args.common.output,
            format,
            special_tagging: args.special_tagging,
            lang_id: args.lang_id.to_ascii_uppercase(),
            encoding: args.encoding,
        })
    }
}

impl From<DecompileArgs> for DecompileConfig {
    fn from(args: DecompileArgs) -> Self {
        let mut format = args.common.game.map(|p| p.format).unwrap_or_default();
        args.common.format.apply_to(&mut format);

        let original = args.original_input.map(|gxt_file| OriginalGxtConfig {
            gxt_file,
            key_type: args.original_key_type.unwrap_or(format.key_type),
            is_wide: args.original_wide.unwrap_or(format.is_wide),
            table_file: args.original_table,
            dict_file: args.original_dict_file,
            fallthrough_keys: args
                .original_fallthrough_keys
                .into_iter()
                .map(|k| k.to_uppercase())
                .collect(),
            endian: if args.original_big_endian {
                Endian::Big
            } else {
                Endian::Little
            },
        });

        Self {
            gxt_file: args.input,
            output_path: args.common.output,
            format,
            dict_file: args.dict_file,
            original,
            sort_by_original: args.original_sort,
        }
    }
}

fn build_container(
    key_type: KeyType,
    is_wide: bool,
    special_tagging: bool,
    table_file: Option<&Path>,
    fallthrough_keys: &[String],
) -> Result<StringContainer, Box<dyn Error>> {
    let conversion_table = match table_file {
        Some(table) => {
            info!("Loading charset table '{}'...", table.display());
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

fn load_dictionary_for_container(container: &mut StringContainer, custom_path: Option<&Path>) {
    let default_rel = match container.converter.key_type {
        KeyType::Crc32 => Some("dicts/crc32_dictionary.txt"),
        KeyType::Jenkins => Some("dicts/jenkins_dictionary.txt"),
        _ => None,
    };

    let Some(rel_path) = default_rel else {
        debug!(
            "Key type {:?} does not require a hash dictionary",
            container.converter.key_type
        );
        return;
    };

    let path = match custom_path {
        Some(p) => p.to_path_buf(),
        None => resolve_asset_path(rel_path),
    };
    debug!("Resolving dictionary at '{}'", path.display());

    if !path.exists() {
        warn!(
            "Dictionary '{}' not found, hashed keys will be formatted as hex",
            path.display()
        );
        return;
    }

    let Ok(file) = File::open(&path) else {
        warn!("Failed to open dictionary '{}'", path.display());
        return;
    };

    match container.converter.key_type {
        KeyType::Crc32 => match HashDictionary::<Crc32>::from_reader(file) {
            Ok(dict) => {
                info!(
                    "Dictionary '{}' loaded ({} entries)",
                    path.display(),
                    dict.len()
                );
                container.set_dictionary(KeyDictionary::Crc32(Rc::new(dict)));
            }
            Err(e) => warn!("Failed to read dictionary '{}': {}", path.display(), e),
        },
        KeyType::Jenkins => {
            match gxt_core::hash::HashDictionary::<gxt_core::hash::Jenkins>::from_reader(file) {
                Ok(dict) => {
                    info!(
                        "Dictionary '{}' loaded ({} entries)",
                        path.display(),
                        dict.len()
                    );
                    container.set_dictionary(KeyDictionary::Jenkins(Rc::new(dict)));
                }
                Err(e) => warn!("Failed to read dictionary '{}': {}", path.display(), e),
            }
        }
        _ => {}
    }
}

fn is_output_dir(path: &Path) -> bool {
    path.is_dir()
        || path.to_str().is_some_and(|s| s.ends_with(['/', '\\']))
        || path.extension().is_none()
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect()
}

fn load_gxt_from_file(
    container: &mut StringContainer,
    path: &Path,
    endian: Endian,
) -> std::io::Result<()> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    container.read_gxt(&mut reader, endian)
}

fn save_gxt_to_file(
    container: &mut StringContainer,
    path: &Path,
    flags: &WriteFlags,
    endian: Endian,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);
    container.write_gxt(&mut writer, flags, endian)?;
    writer.flush()
}

fn decompile_gxt(cfg: DecompileConfig) -> Result<(), Box<dyn Error>> {
    info!("Decompiling '{}'...", cfg.gxt_file.display());
    debug!("Format config: {:?}", cfg.format);
    debug!("Sort by original: {}", cfg.sort_by_original);

    let mut container = build_container(
        cfg.format.key_type,
        cfg.format.is_wide,
        false,
        cfg.format.table_file.as_deref(),
        &cfg.format.fallthrough_keys,
    )?;
    load_dictionary_for_container(&mut container, cfg.dict_file.as_deref());

    let mut orig_container = if let Some(ref orig) = cfg.original {
        info!("Loading original GXT '{}'...", orig.gxt_file.display());
        debug!(
            "Original GXT config: key_type={:?}, is_wide={}, endian={:?}, table={:?}, fallthrough={:?}",
            orig.key_type, orig.is_wide, orig.endian, orig.table_file, orig.fallthrough_keys
        );

        let mut c2 = build_container(
            orig.key_type,
            orig.is_wide,
            false,
            orig.table_file.as_deref(),
            &orig.fallthrough_keys,
        )?;
        load_dictionary_for_container(&mut c2, orig.dict_file.as_deref());

        load_gxt_from_file(&mut c2, &orig.gxt_file, orig.endian).map_err(|e| {
            format!(
                "Failed to read original GXT file '{}': {e}",
                orig.gxt_file.display()
            )
        })?;

        info!(
            "Loaded {} original table(s) ({} keys)",
            c2.total_tables(),
            c2.total_keys()
        );
        log_table_stats(&c2);

        Some(c2)
    } else {
        None
    };

    load_gxt_from_file(&mut container, &cfg.gxt_file, cfg.format.endian)
        .map_err(|e| format!("Failed to read GXT file '{}': {e}", cfg.gxt_file.display()))?;

    info!(
        "Loaded {} table(s) ({} keys)",
        container.total_tables(),
        container.total_keys()
    );
    log_table_stats(&container);

    if is_output_dir(&cfg.output_path) {
        info!(
            "Writing split TXT tables to directory '{}'...",
            cfg.output_path.display()
        );
        std::fs::create_dir_all(&cfg.output_path).map_err(|e| {
            format!(
                "Failed to create output directory '{}': {e}",
                cfg.output_path.display()
            )
        })?;

        write_txt_split_with(
            &mut container,
            orig_container.as_mut(),
            cfg.sort_by_original,
            |table_name| {
                let safe_name = sanitize_filename(table_name);
                let file_path = cfg.output_path.join(format!("{safe_name}.txt"));
                let file = File::create(&file_path)
                    .map_err(|e| format!("Failed to create '{}': {e}", file_path.display()))?;
                Ok(BufWriter::new(file))
            },
        )?
    } else {
        info!("Writing TXT to '{}'...", cfg.output_path.display());
        if let Some(parent) = cfg.output_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let file = File::create(&cfg.output_path).map_err(|e| {
            format!(
                "Failed to create output file '{}': {e}",
                cfg.output_path.display()
            )
        })?;
        let mut writer = BufWriter::new(file);
        write_txt_to_writer(
            &mut writer,
            &mut container,
            orig_container.as_mut(),
            cfg.sort_by_original,
        )?
    };

    success!("Done");
    Ok(())
}

fn compile_txt(cfg: CompileConfig) -> Result<(), Box<dyn Error>> {
    info!(
        "Compiling {} TXT file(s) into '{}'...",
        cfg.txt_files.len(),
        cfg.output_file.display()
    );
    debug!("Format config: {:?}", cfg.format);
    debug!(
        "Compile options: encoding={:?}, special_tagging={}, lang_id='{}'",
        cfg.encoding, cfg.special_tagging, cfg.lang_id
    );

    let mut container = build_container(
        cfg.format.key_type,
        cfg.format.is_wide,
        cfg.special_tagging,
        cfg.format.table_file.as_deref(),
        &cfg.format.fallthrough_keys,
    )?;

    let parse_opts = TxtParseOptions {
        encoding: cfg.encoding,
        uppercase_keys: cfg.format.uppercase,
        remove_double_spaces: cfg.format.remove_double_spaces,
    };

    info!("Parsing TXT files...");
    let mut sources = Vec::with_capacity(cfg.txt_files.len());
    for path in &cfg.txt_files {
        debug!("Opening TXT file '{}'", path.display());
        let label = path.display().to_string();
        let file =
            File::open(path).map_err(|e| format!("Failed to open TXT file '{}': {e}", label))?;
        sources.push((label, file));
    }
    parse_txt_sources_into_container(sources, &mut container, &parse_opts)?;

    info!(
        "Parsed {} table(s) ({} keys)",
        container.total_tables(),
        container.total_keys()
    );

    if cfg.format.sort_tables {
        debug!("Sorting mission tables...");
        container.sort_mission_tables();
    }

    let flags = WriteFlags {
        lang_id: cfg.lang_id,
        header_type: cfg.format.header_type,
        sort_main_table_keys: cfg.format.sort_main,
    };
    debug!("Write flags: {:?}", flags);

    log_table_stats(&container);
    info!("Writing GXT to '{}'...", cfg.output_file.display());
    save_gxt_to_file(&mut container, &cfg.output_file, &flags, cfg.format.endian).map_err(|e| {
        format!(
            "Output file '{}' could not be created: {e}",
            cfg.output_file.display()
        )
    })?;

    success!("Done");
    Ok(())
}

fn log_table_stats(container: &StringContainer) {
    debug!(
        "Table MAIN has {} keys",
        container.main_table.keys.get_number_of_keys()
    );

    for (name, tbl) in &container.mission_tables {
        debug!(
            "Table {} has {} keys",
            name.as_str(),
            tbl.keys.get_number_of_keys()
        );
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let presets = load_all_presets().unwrap_or_else(|err| {
        warn!("{}", err);
        Vec::new()
    });

    let mut cmd = CliArgs::command();
    for sub in cmd.get_subcommands_mut() {
        *sub = std::mem::take(sub).mut_arg("game", |arg| {
            arg.value_parser(preset_value_parser(presets.clone()))
        });
    }

    let matches = cmd.get_matches();
    let args = CliArgs::from_arg_matches(&matches)?;

    let log_level = if args.quiet {
        Level::Error
    } else if args.verbose {
        Level::Debug
    } else {
        Level::Info
    };
    log::set_level(log_level);

    info!(
        "GXT Compiler/Decompiler {} (original by Sergeanur)",
        env!("CARGO_PKG_VERSION")
    );

    match args.command {
        Command::Compile(compile_args) => compile_txt(CompileConfig::try_from(compile_args)?),
        Command::Decompile(decompile_args) => decompile_gxt(DecompileConfig::from(decompile_args)),
    }
}

fn main() {
    setup_terminal();

    if let Err(e) = run() {
        error_msg!("{}", e);
        process::exit(1);
    }
}
