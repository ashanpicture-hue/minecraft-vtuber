use crate::settings::NametagSettings;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NametagMode {
    Static,
    Rotate,
    Flat3d,
}

impl NametagMode {
    pub fn parse(s: &str) -> Self {
        match s {
            "rotate" => Self::Rotate,
            "flat3d" => Self::Flat3d,
            _ => Self::Static,
        }
    }
}

/// Resolves the displayed nametag text: override text -> Minecraft username -> "Player".
pub fn resolve_nametag_text<'a>(settings: &'a NametagSettings, username: &'a str) -> &'a str {
    let text = settings.text.trim();
    if !text.is_empty() {
        return text;
    }
    let user = username.trim();
    if !user.is_empty() {
        return user;
    }
    "Player"
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NametagTransform {
    pub position: [f32; 3],
    pub yaw_rad: f32,
    pub visible: bool,
    pub depth_test: bool,
}

/// Computes the world-space position and orientation mode for the nametag
/// given the head pivot position, avatar scale, head yaw, and settings.
pub fn compute_nametag_transform(
    head_world_pos: [f32; 3],
    avatar_scale: f32,
    head_yaw_rad: f32,
    settings: &NametagSettings,
) -> NametagTransform {
    if !settings.enabled {
        return NametagTransform {
            position: head_world_pos,
            yaw_rad: 0.0,
            visible: false,
            depth_test: false,
        };
    }
    let mode = NametagMode::parse(&settings.mode);
    let y_offset = (settings.offset_y as f32) * avatar_scale;
    let position = [
        head_world_pos[0],
        head_world_pos[1] + y_offset,
        head_world_pos[2],
    ];
    let (yaw_rad, depth_test) = match mode {
        NametagMode::Static => (0.0, false),
        NametagMode::Rotate => (head_yaw_rad, false),
        NametagMode::Flat3d => (head_yaw_rad, true),
    };
    NametagTransform {
        position,
        yaw_rad,
        visible: true,
        depth_test,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_override_then_username_then_player() {
        let mut s = NametagSettings::default();
        assert_eq!(resolve_nametag_text(&s, ""), "Player");
        assert_eq!(resolve_nametag_text(&s, "Steve"), "Steve");
        s.text = "CustomTag".to_string();
        assert_eq!(resolve_nametag_text(&s, "Steve"), "CustomTag");
    }

    #[test]
    fn flat3d_enables_depth_test_and_offset() {
        let s = NametagSettings {
            enabled: true,
            mode: "flat3d".to_string(),
            offset_y: 11.0,
            ..Default::default()
        };
        let tf = compute_nametag_transform([0.0, 24.0, 0.0], 2.0, 0.5, &s);
        assert!(tf.visible);
        assert!(tf.depth_test);
        assert_eq!(tf.position[1], 46.0);
        assert_eq!(tf.yaw_rad, 0.5);
    }
}
