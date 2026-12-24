//! Resolve the bundled MIoT catalog once at build time. The desktop app, CLI
//! and assistant only need the capabilities of the selected model.
#[path = "src/miot.rs"]
mod miot;
#[path = "src/profile/spec.rs"]
mod spec;

use serde_json::Value;
use spec::{property_range, Profile, Property};
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

impl Profile {
    fn legacy(spec: &Value) -> Self {
        let mut profile = Self {
            model: miot::EXPECT_MODEL.into(),
            description: "米家空调".into(),
            spec_status: "legacy".into(),
            ..Self::default()
        };
        for &(name, (siid, piid)) in miot::PROPS {
            let boolean = [
                "on",
                "eco",
                "heater",
                "dryer",
                "sleep",
                "favoriteOn",
                "horizontalSwing",
                "verticalSwing",
                "windSensation",
                "buzzer",
                "light",
            ]
            .contains(&name);
            // Keep the verified addresses and Chinese labels, while enforcing
            // the numeric contract published for this exact bundled model.
            let published = spec["services"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|service| service["iid"].as_u64() == Some(siid as u64))
                .and_then(|service| service["properties"].as_array())
                .and_then(|properties| {
                    properties
                        .iter()
                        .find(|prop| prop["iid"].as_u64() == Some(piid as u64))
                });
            let choices = match name {
                "mode" => miot::MODE_NAME,
                "fanLevel" => miot::FAN_NAME,
                "windDirection" => miot::WIND_NAME,
                "verticalPos" | "horizontalPos" => miot::POS_NAME,
                "lightBright" => miot::BRIGHT_NAME,
                "coolingEffect" | "heatingEffect" => miot::EFFECT_NAME,
                _ => &[],
            };
            profile.properties.insert(
                name.into(),
                Property {
                    siid,
                    piid,
                    readable: true,
                    writable: boolean
                        || matches!(
                            name,
                            "mode"
                                | "targetTemp"
                                | "fanLevel"
                                | "windDirection"
                                | "verticalPos"
                                | "horizontalPos"
                                | "lightBright"
                                | "coolingEffect"
                                | "heatingEffect"
                                | "fanPercent"
                        ),
                    format: published
                        .and_then(|prop| prop["format"].as_str())
                        .unwrap_or(if boolean { "bool" } else { "float" })
                        .into(),
                    range: published
                        .and_then(property_range)
                        .or_else(|| (name == "targetTemp").then_some([16.0, 31.0, 0.5])),
                    choices: choices.iter().map(|(v, n)| (*v, (*n).into())).collect(),
                },
            );
        }
        profile
    }
}

fn main() {
    const CATALOG: &str = "specs/air-conditioners.json";
    println!("cargo:rerun-if-changed={CATALOG}");
    println!("cargo:rerun-if-changed=src/miot.rs");
    println!("cargo:rerun-if-changed=src/profile/spec.rs");

    let specs: BTreeMap<String, Value> = serde_json::from_slice(&fs::read(CATALOG).unwrap())
        .expect("invalid bundled MIoT specifications");
    assert!(
        specs.contains_key(miot::EXPECT_MODEL),
        "missing legacy model"
    );
    // BTreeMap iteration gives the sorted order required by binary_search.
    // Emit strings as escaped Rust literals, including any quotes in labels.
    let mut profiles = String::from("&[\n");
    for (model, spec) in specs {
        let profile = if model == miot::EXPECT_MODEL {
            Profile::legacy(&spec)
        } else {
            Profile::parse(&model, &spec).unwrap_or_else(|error| panic!("{model}: {error}"))
        };
        writeln!(
            profiles,
            "BuiltinModel {{ model: {model:?}, description: {:?}, status: {:?}, properties: &[",
            profile.description, profile.spec_status,
        )
        .unwrap();
        for (name, property) in &profile.properties {
            let Property {
                siid,
                piid,
                readable,
                writable,
                format,
                range,
                choices,
            } = property;
            writeln!(
                profiles,
                "BuiltinProperty {{ name: {name:?}, siid: {siid}, piid: {piid}, \
                    readable: {readable}, writable: {writable}, format: {format:?}, \
                    range: {range:?}, choices: &{choices:?} }},"
            )
            .unwrap();
        }
        profiles.push_str("]},\n");
    }
    profiles.push(']');
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("profiles.rs");
    fs::write(out, profiles).unwrap();
}
