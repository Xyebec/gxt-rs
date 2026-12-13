use std::{env, path::PathBuf};

use clap::ValueEnum;
use gxt_core::KeyType;

use crate::{GxtFormat, HeaderType};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum GamePreset {
    /// Grand Theft Auto III (PS2, PC, Mobile)
    #[value(name = "iii")]
    Gta3,
    /// Grand Theft Auto III (PC Polish)
    #[value(name = "iii-pc-pl")]
    Gta3PcPolish,
    /// Grand Theft Auto III (PC Russian)
    #[value(name = "iii-pc-ru")]
    Gta3PcRussian,
    /// Grand Theft Auto III (Mobile Japanese)
    #[value(name = "iii-mobile-jp")]
    Gta3MobileJapanese,
    /// Grand Theft Auto III (Mobile Korean)
    #[value(name = "iii-mobile-kr")]
    Gta3MobileKorean,

    /// Grand Theft Auto: Vice City (PS2, PC)
    #[value(name = "vc")]
    GtaVc,
    /// Grand Theft Auto: Vice City (Mobile)
    #[value(name = "vc-mobile")]
    GtaVcMobile,
    /// Grand Theft Auto: Vice City (Mobile Japanese)
    #[value(name = "vc-mobile-jp")]
    GtaVcMobileJapanese,
    /// Grand Theft Auto: Vice City (Mobile Korean)
    #[value(name = "vc-mobile-kr")]
    GtaVcMobileKorean,
    /// Grand Theft Auto: Vice City (Mobile Russian)
    #[value(name = "vc-mobile-ru")]
    GtaVcMobileRussian,

    /// Grand Theft Auto: San Andreas (PS2, PC)
    #[value(name = "sa")]
    GtaSa,

    /// Grand Theft Auto IV (PC)
    #[value(name = "iv-pc")]
    Gta4Pc,

    /// Grand Theft Auto: Liberty City Stories (PS2, PSP)
    #[value(name = "lcs")]
    GtaLcs,

    // Grand Theft Auto: Vice City Stories (PS2, PSP)
    #[value(name = "vcs")]
    GtaVcs,

    /// Manhunt (PS2, PC)
    #[value(name = "mh1")]
    Mh1,
}

impl GamePreset {
    pub fn table_path(self) -> &'static str {
        match self {
            Self::Gta3 => "tables/iii_table.txt",
            Self::Gta3PcPolish => "tables/iii_table_pl.txt",
            Self::Gta3PcRussian => "tables/iii_table_rus.txt",
            Self::Gta3MobileJapanese => "tables/iii_table_mob_jpn.txt",
            Self::Gta3MobileKorean => "tables/iii_table_mob_kor.txt",
            Self::GtaVc => "tables/vc_sa_table.txt",
            Self::GtaVcMobile => "tables/vc_sa_table_mob.txt",
            Self::GtaVcMobileJapanese => "tables/vc_table_mob_jpn.txt",
            Self::GtaVcMobileKorean => "tables/vc_table_mob_kor.txt",
            Self::GtaVcMobileRussian => "tables/vc_table_mob_rus.txt",
            Self::GtaSa => "tables/vc_sa_table.txt",
            Self::Gta4Pc | Self::GtaVcs => "tables/iv_table.txt",
            Self::GtaLcs => "tables/lcs_table.txt",
            Self::Mh1 => "tables/mh1_table.txt",
        }
    }

    pub fn format(self) -> GxtFormat {
        let mut fmt = GxtFormat {
            table_file: Some(resolve_preset_table(self.table_path())),
            ..Default::default()
        };

        match self {
            Self::Gta3PcRussian => {
                fmt.fallthrough_keys = ["WIN_95", "WIN_DX", "WIN_RSZ", "WIN_TTL", "WIN_VDM"]
                    .map(String::from)
                    .to_vec();
            }
            Self::Gta3MobileKorean => {
                fmt.remove_double_spaces = false;
            }
            Self::GtaVcMobileKorean => {
                fmt.remove_double_spaces = false;
            }
            Self::GtaSa => {
                fmt.key_type = KeyType::Crc32;
                fmt.is_wide = false;
                fmt.header_type = HeaderType::Standard;
            }
            Self::Gta4Pc => {
                fmt.key_type = KeyType::Jenkins;
                fmt.header_type = HeaderType::Standard;
                fmt.sort_main = false;
            }
            Self::GtaVcs => {
                fmt.sort_tables = false;
            }
            Self::GtaLcs => {
                fmt.sort_tables = false;
            }
            _ => {}
        };

        fmt
    }
}

fn resolve_preset_table(rel_path: &str) -> PathBuf {
    let path = PathBuf::from(rel_path);
    if path.exists() {
        return path;
    }

    env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(rel_path)))
        .unwrap_or(path)
}
