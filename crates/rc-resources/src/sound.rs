//! Parsing and selection for the 1.8.9 `sounds.json` event table.

use crate::{ResourceError, Result};
use serde_json::Value;

/// One concrete sound file entry from `sounds.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundDef {
    /// File name relative to `assets/minecraft/sounds/` without `.ogg`.
    pub name: String,
    /// Either `"file"` or a nested `"event"`.
    pub kind: String,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
    pub stream: bool,
}

impl SoundDef {
    pub fn is_event(&self) -> bool {
        self.kind == "event"
    }
}

fn as_f32(v: Option<&Value>, default: f32) -> f32 {
    v.and_then(|x| x.as_f64())
        .map(|x| x as f32)
        .unwrap_or(default)
}

/// Recursively expand an event into its file entries.
pub(crate) fn collect_event(
    root: &Value,
    event: &str,
    parent_volume: f32,
    parent_pitch: f32,
    out: &mut Vec<SoundDef>,
    depth: u8,
) -> Result<()> {
    if depth > 8 {
        return Err(ResourceError::BadSound(format!(
            "sound event nesting too deep at '{event}'"
        )));
    }
    let node = root
        .get(event)
        .ok_or_else(|| ResourceError::NotFound(format!("sound event '{event}'")))?;
    let sounds = node
        .get("sounds")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            ResourceError::BadSound(format!("sound event '{event}' has no sounds array"))
        })?;

    for entry in sounds {
        match entry {
            Value::String(name) => out.push(SoundDef {
                name: name.clone(),
                kind: "file".to_string(),
                volume: parent_volume,
                pitch: parent_pitch,
                weight: 1,
                stream: false,
            }),
            Value::Object(map) => {
                let name = map.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
                    ResourceError::BadSound(format!("sound in '{event}' lacks a name"))
                })?;
                let kind = map.get("type").and_then(|v| v.as_str()).unwrap_or("file");
                let volume = parent_volume * as_f32(map.get("volume"), 1.0);
                let pitch = parent_pitch * as_f32(map.get("pitch"), 1.0);
                let weight = map
                    .get("weight")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1)
                    .clamp(1, 1000) as u32;
                let stream = map.get("stream").and_then(|v| v.as_bool()).unwrap_or(false);
                if kind == "event" {
                    let before = out.len();
                    collect_event(root, name, volume, pitch, out, depth + 1)?;
                    for def in &mut out[before..] {
                        // Keep the event's volume/pitch/stream/weight context.
                        def.stream |= stream;
                        if !def.is_event() {
                            def.weight = def.weight.saturating_mul(weight);
                        }
                    }
                } else {
                    out.push(SoundDef {
                        name: name.to_string(),
                        kind: kind.to_string(),
                        volume,
                        pitch,
                        weight,
                        stream,
                    });
                }
            }
            _ => {
                return Err(ResourceError::BadSound(format!(
                    "unsupported sound entry in '{event}'"
                )))
            }
        }
    }
    Ok(())
}

/// Choose a weighted entry using `variant` (typically a random number).
pub fn pick_weighted(variants: &[SoundDef], variant: usize) -> SoundDef {
    if variants.is_empty() {
        return SoundDef {
            name: String::new(),
            kind: "file".to_string(),
            volume: 1.0,
            pitch: 1.0,
            weight: 0,
            stream: false,
        };
    }
    let total: u64 = variants.iter().map(|v| v.weight.max(1) as u64).sum();
    let mut pick = (variant as u64) % total.max(1);
    for def in variants {
        let w = def.weight.max(1) as u64;
        if pick < w {
            return def.clone();
        }
        pick -= w;
    }
    variants.last().cloned().expect("non-empty variants")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nested_events_flatten_with_volume_and_pitch() {
        let doc = json!({
            "footsteps.stone": { "sounds": [ { "name": "step/stone1", "volume": 0.5, "pitch": 0.8 }, "step/stone2" ] },
            "dig.stone": { "sounds": [ { "name": "footsteps.stone", "type": "event", "volume": 0.4, "weight": 2 } ] }
        });
        let mut out = Vec::new();
        collect_event(&doc, "dig.stone", 1.0, 1.0, &mut out, 0).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "step/stone1");
        assert!((out[0].volume - 0.2).abs() < 1e-6);
        assert!((out[0].pitch - 0.8).abs() < 1e-6);
        assert_eq!(out[0].weight, 2);
        assert_eq!(out[1].name, "step/stone2");
        assert!((out[1].volume - 0.4).abs() < 1e-6);
    }

    #[test]
    fn weighted_pick_covers_distribution() {
        let v = vec![
            SoundDef {
                name: "a".into(),
                kind: "file".into(),
                volume: 1.0,
                pitch: 1.0,
                weight: 1,
                stream: false,
            },
            SoundDef {
                name: "b".into(),
                kind: "file".into(),
                volume: 1.0,
                pitch: 1.0,
                weight: 3,
                stream: false,
            },
        ];
        assert_eq!(pick_weighted(&v, 0).name, "a");
        assert_eq!(pick_weighted(&v, 1).name, "b");
        assert_eq!(pick_weighted(&v, 3).name, "b");
        assert_eq!(pick_weighted(&v, 4).name, "a");
    }
}
