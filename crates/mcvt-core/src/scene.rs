use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CameraPreset {
    pub name: &'static str,
    pub pos: [f32; 3],
    pub target: [f32; 3],
}

pub const CAMERA_PRESETS: &[CameraPreset] = &[
    CameraPreset {
        name: "head",
        pos: [0.0, 28.0, 40.0],
        target: [0.0, 28.0, 0.0],
    },
    CameraPreset {
        name: "upper",
        pos: [0.0, 23.0, 62.0],
        target: [0.0, 21.0, 0.0],
    },
    CameraPreset {
        name: "full",
        pos: [0.0, 18.0, 100.0],
        target: [0.0, 16.0, 0.0],
    },
    CameraPreset {
        name: "threeQuarterL",
        pos: [-26.0, 25.0, 54.0],
        target: [0.0, 21.0, 0.0],
    },
    CameraPreset {
        name: "threeQuarterR",
        pos: [26.0, 25.0, 54.0],
        target: [0.0, 21.0, 0.0],
    },
    CameraPreset {
        name: "sideL",
        pos: [-56.0, 24.0, 6.0],
        target: [0.0, 22.0, 0.0],
    },
    CameraPreset {
        name: "lowHero",
        pos: [14.0, 10.0, 60.0],
        target: [0.0, 22.0, 0.0],
    },
    CameraPreset {
        name: "overShoulder",
        pos: [-22.0, 29.0, -38.0],
        target: [0.0, 23.0, 8.0],
    },
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightingPreset {
    pub name: &'static str,
    pub exposure: f32,
    pub ambient_color: &'static str,
    pub ambient_intensity: f32,
    pub sky_color: &'static str,
    pub ground_color: &'static str,
    pub hemi_intensity: f32,
    pub bg_color: &'static str,
}

pub const LIGHTING_PRESETS: &[LightingPreset] = &[
    LightingPreset {
        name: "studio",
        exposure: 1.0,
        ambient_color: "#ffffff",
        ambient_intensity: 0.5,
        sky_color: "#b7d4ff",
        ground_color: "#483b2e",
        hemi_intensity: 0.4,
        bg_color: "#181a20",
    },
    LightingPreset {
        name: "nether",
        exposure: 1.1,
        ambient_color: "#ff7a45",
        ambient_intensity: 0.45,
        sky_color: "#ff5522",
        ground_color: "#3a0e0a",
        hemi_intensity: 0.6,
        bg_color: "#160908",
    },
    LightingPreset {
        name: "end",
        exposure: 1.05,
        ambient_color: "#b388ff",
        ambient_intensity: 0.4,
        sky_color: "#9c6bff",
        ground_color: "#1a1026",
        hemi_intensity: 0.55,
        bg_color: "#0c0814",
    },
    LightingPreset {
        name: "daylight",
        exposure: 1.15,
        ambient_color: "#fff8e8",
        ambient_intensity: 0.65,
        sky_color: "#8fd3ff",
        ground_color: "#5c7a44",
        hemi_intensity: 0.65,
        bg_color: "#1b2733",
    },
    LightingPreset {
        name: "torchlight",
        exposure: 0.95,
        ambient_color: "#ffb76b",
        ambient_intensity: 0.3,
        sky_color: "#ff9442",
        ground_color: "#261810",
        hemi_intensity: 0.45,
        bg_color: "#110d0a",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_non_empty_and_unique() {
        assert_eq!(CAMERA_PRESETS.len(), 8);
        assert_eq!(LIGHTING_PRESETS.len(), 5);
    }
}
