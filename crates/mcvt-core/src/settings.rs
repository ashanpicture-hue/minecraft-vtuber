use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NametagSettings {
    pub enabled: bool,
    pub text: String,
    pub mode: String,
    pub scale: f64,
    #[serde(rename = "offsetY")]
    pub offset_y: f64,
    pub font_size: u32,
    pub color: String,
    pub bg_color: String,
    pub bg_alpha: f64,
    pub shadow: bool,
    pub font: String,
}

impl Default for NametagSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            text: String::new(),
            mode: "static".to_string(),
            scale: 1.0,
            offset_y: 11.0,
            font_size: 48,
            color: "#ffffff".to_string(),
            bg_color: "#000000".to_string(),
            bg_alpha: 0.3,
            shadow: true,
            font: "minecraft".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSettings {
    pub voxel_size: f32,
    pub show_outer: bool,
    pub outer_style: String,
    pub outer_thickness: f32,
    pub shading: String,
    pub roughness: f32,
    pub show_legs: bool,
    pub scale: f32,
    pub elbows: bool,
    pub elbow_row: u8,
    pub cape: bool,
    pub held_item: String,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            voxel_size: 1.0,
            show_outer: true,
            outer_style: "voxel".to_string(),
            outer_thickness: 0.75,
            shading: "lit".to_string(),
            roughness: 0.85,
            show_legs: true,
            scale: 1.0,
            elbows: true,
            elbow_row: 5,
            cape: false,
            held_item: "none".to_string(),
        }
    }
}

/// Deep-merges partial user/saved JSON onto `defaults` so newly added fields
/// are always populated when loading older `state.json` files.
pub fn merge_json(base: &Value, saved: &Value) -> Value {
    match (base, saved) {
        (Value::Object(b), Value::Object(s)) => {
            let mut out = b.clone();
            for (k, v) in s {
                let merged = match b.get(k) {
                    Some(bv) => merge_json(bv, v),
                    None => v.clone(),
                };
                out.insert(k.clone(), merged);
            }
            Value::Object(out)
        }
        (_, Value::Null) => base.clone(),
        (_, other) => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn merge_preserves_new_defaults_for_old_saves() {
        let base = json!({
            "nametag": NametagSettings::default(),
            "model": ModelSettings::default(),
        });
        let old_save = json!({
            "model": { "scale": 1.5 }
        });
        let merged = merge_json(&base, &old_save);
        assert_eq!(merged["model"]["scale"], 1.5);
        assert_eq!(merged["model"]["cape"], false);
        assert_eq!(merged["nametag"]["mode"], "static");
        assert_eq!(merged["nametag"]["font"], "minecraft");
    }
}
