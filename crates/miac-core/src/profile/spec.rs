//! Shared by the build script and the online MIoT catalog loader.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Property {
    pub siid: u16,
    pub piid: u16,
    pub readable: bool,
    pub writable: bool,
    pub format: String,
    pub range: Option<[f64; 3]>,
    pub choices: Vec<(i64, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub model: String,
    pub description: String,
    pub spec_status: String,
    pub properties: BTreeMap<String, Property>,
}

pub(super) fn kind(value: &Value) -> &str {
    value["type"]
        .as_str()
        .unwrap_or("")
        .split(':')
        .nth(3)
        .unwrap_or("")
}

pub(super) fn integer_format(format: &str) -> Option<(bool, u32)> {
    match format {
        "uint8" => Some((false, 8)),
        "uint16" => Some((false, 16)),
        "uint32" => Some((false, 32)),
        "uint64" => Some((false, 64)),
        "int8" => Some((true, 8)),
        "int16" => Some((true, 16)),
        "int32" => Some((true, 32)),
        "int64" => Some((true, 64)),
        _ => None,
    }
}

pub(super) fn property_range(prop: &Value) -> Option<[f64; 3]> {
    let values = prop["value-range"].as_array()?;
    let range = [
        values.first()?.as_f64()?,
        values.get(1)?.as_f64()?,
        values.get(2)?.as_f64()?,
    ];
    (range.iter().all(|n| n.is_finite()) && range[0] < range[1] && range[2] > 0.0).then_some(range)
}

impl Profile {
    pub fn parse(model: &str, spec: &Value) -> Result<Self, String> {
        if kind(spec) != "air-conditioner" {
            return Err("该型号不是 MIoT 空调设备".into());
        }
        let mut profile = Self {
            model: model.into(),
            description: spec["description"].as_str().unwrap_or("米家空调").into(),
            spec_status: spec["status"].as_str().unwrap_or("unknown").into(),
            ..Self::default()
        };
        for service in spec["services"].as_array().into_iter().flatten() {
            for prop in service["properties"].as_array().into_iter().flatten() {
                let name = match (kind(service), kind(prop)) {
                    ("air-conditioner", "on") => "on",
                    ("air-conditioner", "mode") => "mode",
                    ("air-conditioner", "target-temperature") => "targetTemp",
                    ("air-conditioner", "fault") => "fault",
                    ("air-conditioner", "eco") => "eco",
                    ("air-conditioner", "heater") => "heater",
                    ("air-conditioner", "dryer") => "dryer",
                    ("air-conditioner", "sleep-mode") => "sleep",
                    ("air-conditioner" | "fan-control", "fan-level") => "fanLevel",
                    ("air-conditioner" | "fan-control", "horizontal-swing") => "horizontalSwing",
                    ("air-conditioner" | "fan-control", "vertical-swing") => "verticalSwing",
                    ("environment", "temperature") => "roomTemp",
                    ("environment", "relative-humidity") => "indoorHumidity",
                    ("indicator-light", "on") => "light",
                    ("alarm", "alarm") => "buzzer",
                    // Vendor extensions deliberately limited to the verified family.
                    ("electricity", "electricity") if model.starts_with("xiaomi.") => "electricity",
                    ("maintenance", "running-duration") if model.starts_with("xiaomi.") => {
                        "runDuration"
                    }
                    _ => continue,
                };
                let Some(siid) = service["iid"]
                    .as_u64()
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|v| *v > 0)
                else {
                    continue;
                };
                let Some(piid) = prop["iid"]
                    .as_u64()
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|v| *v > 0)
                else {
                    continue;
                };
                let access = |mode: &str| {
                    prop["access"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(mode)))
                };
                let format = prop["format"].as_str().unwrap_or("").to_string();
                if [
                    "on",
                    "eco",
                    "heater",
                    "dryer",
                    "sleep",
                    "horizontalSwing",
                    "verticalSwing",
                    "light",
                    "buzzer",
                ]
                .contains(&name)
                    && format != "bool"
                {
                    continue;
                }
                let range = property_range(prop);
                let mut choices: Vec<_> = prop["value-list"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| {
                        Some((
                            c["value"].as_i64()?,
                            label(c["description"].as_str().unwrap_or("")),
                        ))
                    })
                    .collect();
                if choices.is_empty() && name == "fanLevel" {
                    if let Some([min, max, step]) = range {
                        if (max - min) / step <= 20.0 && step.fract() == 0.0 && min.fract() == 0.0 {
                            choices = (0..=((max - min) / step) as i64)
                                .map(|i| {
                                    let v = min as i64 + i * step as i64;
                                    (
                                        v,
                                        if v == 0 {
                                            "自动".into()
                                        } else {
                                            v.to_string()
                                        },
                                    )
                                })
                                .collect();
                        }
                    }
                }
                let name = if name == "fanLevel" && profile.properties.contains_key(name) {
                    if range.is_none() || !choices.is_empty() {
                        continue;
                    }
                    "fanPercent"
                } else {
                    name
                };
                profile.properties.entry(name.into()).or_insert(Property {
                    siid,
                    piid,
                    readable: access("read"),
                    writable: access("write"),
                    format,
                    range,
                    choices,
                });
            }
        }
        if !profile
            .properties
            .get("on")
            .is_some_and(|p| p.readable && p.writable)
            || !profile.properties.get("targetTemp").is_some_and(|p| {
                p.readable
                    && p.writable
                    && p.range.is_some()
                    && (p.format == "float" || integer_format(&p.format).is_some())
            })
        {
            return Err("该型号未公开可安全读写的开关和目标温度规格".into());
        }
        if let Some(mode) = profile.properties.get_mut("mode") {
            if mode.choices.is_empty() {
                mode.writable = false;
            }
        }
        Ok(profile)
    }
}

fn label(name: &str) -> String {
    match name.to_lowercase().as_str() {
        "cool" | "cooling" => "制冷",
        "heat" | "heating" => "制热",
        "dry" => "除湿",
        "fan" => "送风",
        "auto" | "automatic" => "自动",
        "low" => "低速",
        "medium" | "mid" => "中速",
        "high" => "高速",
        "silent" | "quiet" => "静音",
        "turbo" => "强劲",
        _ => name,
    }
    .to_string()
}
