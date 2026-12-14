# GXT (de)compiler

A simple CLI tool for compiling and decompiling Rockstar Games' `.gxt` text archives.\
Based on the [original GXT-compiler](https://github.com/Sergeanur/GXT-compiler) by Sergeanur.

## Features

* **Game Presets (`--game`)**: Automatically sets up the correct format, sorting, and character tables for specific games using `presets.txt`.
* **Folder & Batch Support**: Can compile an entire folder of `.txt` files at once, or split a `.gxt` archive into separate table files.

---

## Build

```sh
cargo build --release

# With original quirks (skips last label on compile, appends [DUMMY] on decompile)
cargo build --release --features legacy-compat
```

---

## Usage

### Compile (`compile` / `c`)
```sh
gxt compile -i <INPUT> -o <OUTPUT> [OPTIONS]
```

### Decompile (`decompile` / `d`)
```sh
gxt decompile -i <INPUT> -o <OUTPUT> [OPTIONS]
```

### Examples
```sh
# Decompile San Andreas GXT into separate table files
gxt decompile --game sa -i american.gxt -o ./out/

# Decompile GTA IV GXT with English reference comments and original key order
gxt decompile --game iv-pc -i russian.gxt --original-i american.gxt --original-s -o american.txt

# Compile a directory of Windows-1251 TXT files with tag highlighting
gxt c --game vc -i ./src/ -o american.gxt -c 1251 -~
```

---

## Game Presets (`--game`)

Presets are loaded from `presets.txt` and configure default flags automatically (any explicit flag will override the preset):

| Preset | Game / Platform |
| --- | --- |
| `iii` | Grand Theft Auto III (PS2, PC, Mobile) |
| `iii-pc-pl` | Grand Theft Auto III (PC Polish) |
| `iii-pc-ru` | Grand Theft Auto III (PC Russian) |
| `iii-mobile-jp` | Grand Theft Auto III (Mobile Japanese) |
| `iii-mobile-kr` | Grand Theft Auto III (Mobile Korean) |
| `vc` | Grand Theft Auto: Vice City (PS2, PC) |
| `vc-mobile` | Grand Theft Auto: Vice City (Mobile) |
| `vc-mobile-jp` | Grand Theft Auto: Vice City (Mobile Japanese) |
| `vc-mobile-kr` | Grand Theft Auto: Vice City (Mobile Korean) |
| `vc-mobile-ru` | Grand Theft Auto: Vice City (Mobile Russian) |
| `sa` | Grand Theft Auto: San Andreas (PS2, PC) |
| `iv-pc` | Grand Theft Auto IV (PC) |
| `lcs` | Grand Theft Auto: Liberty City Stories (PS2, PSP) |
| `vcs` | Grand Theft Auto: Vice City Stories (PS2, PSP) |
| `mh1` | Manhunt (PS2, PC) |

---

## CLI Reference

### Common Options

| Flag | Description |
| :--- | :--- |
| `-i <INPUT>` | Input `.txt` file(s)/directories (for compile) or `.gxt` file (for decompile) |
| `-o <OUTPUT>` | Output `.gxt`/`.txt` file or directory (to split tables on decompile) |
| `--game <PRESET>` | Load default settings for a specific game |
| `-t <TABLE_FILE>` | Custom charset table file |
| `-k <KEY_TYPE>` | Key format: `CHAR8`, `CHAR16`, `CRC32` (SA), `JENKINS` (IV), `CHAR8_TIME`, `CHAR12_TIME` (MH2) |
| `-w <0\|1>` | Character width: `0` = 1-byte chars (some SA/IV versions), `1` = 2-byte chars |
| `-f <KEYS>` | Comma-separated list of keys to skip character conversion |
| `-b` | Enable Big Endian byte order (used only by Manhunt 2 Wii) |
| `-q, --quiet` | Suppress informational output |

### Compile-Only Options

| Flag | Description |
| :--- | :--- |
| `-c <CODEPAGE>` | Input TXT codepage if not UTF-8/UTF-16 BOM (default: `1252`) |
| `-~` | Highlight `~TAGS~` with `0x8000` (required for some non-Latin localizations) |
| `-h <0\|1\|2>` | Header type: `0` = none, `1` = GXT header (SA/IV), `2` = GTA 2 header |
| `-s <0\|1>` | Sort tables: `0` = keep order (LCS/VCS), `1` = sort |
| `-m <0\|1>` | Sort keys in `MAIN` table: `0` = keep order (IV), `1` = sort |
| `-u <0\|1>` | Key casing: `0` = preserve case (GTA 2), `1` = convert to uppercase |
| `-d <0\|1>` | Repeated spaces: `0` = keep, `1` = collapse repeated spaces |
| `-l <LANGUAGE>` | Language ID for GTA 2 (default: `E`) |

### Decompile-Only Options

| Flag | Description |
| :--- | :--- |
| `--dict <DICT_FILE>` | Dictionary file for resolving `CRC32` / `Jenkins` key hashes |
| `--original-i <FILE>` | Untranslated `.gxt` file to embed original text as `{ comments }` |
| `--original-t <FILE>` | Charset table for the untranslated `.gxt` |
| `--original-dict <FILE>` | Dictionary file for the untranslated `.gxt` |
| `--original-k <TYPE>` | Key type for the untranslated `.gxt` (defaults to `-k`) |
| `--original-w <0\|1>` | Character width for the untranslated `.gxt` (defaults to `-w`) |
| `--original-f <KEYS>` | Fallthrough keys for the untranslated `.gxt` |
| `--original-b` | Enable Big Endian for the untranslated `.gxt` |
| `--original-s` | Sort output keys using the order from the untranslated `.gxt` |

---

## TXT Format
```ini
{ Curly braces are comments }
[KEY]
Text in MAIN table.

[KEY:TABLE]
Text in a mission table.

[KEY 1500]
Text with display duration in milliseconds (Manhunt 2).

[#C3B9DF3A]
Raw hex hash for CRC32 or Jenkins keys.
```

### Charset Table Syntax
Maps Unicode hex codes to GXT character hex codes:
```ini
Unicode_HEX=GXT_HEX

# Example:
0152=008C
0153=009C
0160=008A
```