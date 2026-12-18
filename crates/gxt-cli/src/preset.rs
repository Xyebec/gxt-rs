use clap::builder::{PossibleValue, PossibleValuesParser, TypedValueParser};
use gxt_common::GamePreset;

pub fn dummy_game_preset_parser() -> clap::builder::ValueParser {
    clap::builder::ValueParser::new(|_: &str| -> Result<GamePreset, String> { unreachable!() })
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
