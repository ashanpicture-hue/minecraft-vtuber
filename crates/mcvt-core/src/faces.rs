use crate::skin::Skin;
use serde::{Deserialize, Serialize};

pub type Patch = [Option<[u8; 3]>; 64];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FacePatches {
    pub neutral: Option<Vec<Option<String>>>,
    pub blink: Option<Vec<Option<String>>>,
    pub mouth_quiet: Option<Vec<Option<String>>>,
    pub mouth_loud: Option<Vec<Option<String>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FaceState {
    pub eye_r: bool,
    pub eye_l: bool,
    pub mouth: u8,
    pub expr: Expression,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Expression {
    #[default]
    None,
    Happy,
    Angry,
    Surprised,
    Sunglasses,
}

fn parse_hex(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r, g, b])
}

fn outer_covers(skin: &Skin, c: u32, r: u32, show_outer: bool) -> bool {
    show_outer && skin.pixel((40 + c) * skin.scale, (8 + r) * skin.scale)[3] >= 128
}

fn apply_hex_patch(
    out: &mut [u8],
    skin: &Skin,
    patch: &[Option<String>],
    show_outer: bool,
    col_filter: impl Fn(u32) -> bool,
) {
    let s = skin.scale;
    for (i, maybe_hex) in patch.iter().take(64).enumerate() {
        let Some(hex) = maybe_hex.as_deref() else {
            continue;
        };
        let Some([r_col, g_col, b_col]) = parse_hex(hex) else {
            continue;
        };
        let c = (i % 8) as u32;
        let r = (i / 8) as u32;
        if !col_filter(c) {
            continue;
        }
        let u = if outer_covers(skin, c, r, show_outer) {
            40 + c
        } else {
            8 + c
        };
        let v = 8 + r;
        for y in (v * s)..((v + 1) * s) {
            for x in (u * s)..((u + 1) * s) {
                let k = ((y * skin.width + x) * 4) as usize;
                out[k] = r_col;
                out[k + 1] = g_col;
                out[k + 2] = b_col;
                out[k + 3] = 255;
            }
        }
    }
}

fn apply_expr_overlay(out: &mut [u8], skin: &Skin, expr: Expression, show_outer: bool) {
    let pairs: &[(usize, &str)] = match expr {
        Expression::None => return,
        Expression::Happy => &[
            (17, "#1b1d24"),
            (18, "#1b1d24"),
            (21, "#1b1d24"),
            (22, "#1b1d24"),
            (32, "#ff7b9c"),
            (39, "#ff7b9c"),
            (43, "#2b1b17"),
            (44, "#2b1b17"),
        ],
        Expression::Angry => &[
            (9, "#22181c"),
            (10, "#22181c"),
            (13, "#22181c"),
            (14, "#22181c"),
            (19, "#7a1c24"),
            (20, "#7a1c24"),
            (43, "#2b1b17"),
            (44, "#2b1b17"),
        ],
        Expression::Surprised => &[
            (17, "#ffffff"),
            (18, "#1b1d24"),
            (21, "#1b1d24"),
            (22, "#ffffff"),
            (43, "#2b1b17"),
            (44, "#2b1b17"),
            (51, "#d96b78"),
            (52, "#d96b78"),
        ],
        Expression::Sunglasses => &[
            (16, "#14161c"),
            (17, "#202634"),
            (18, "#14161c"),
            (19, "#14161c"),
            (20, "#14161c"),
            (21, "#202634"),
            (22, "#14161c"),
            (23, "#14161c"),
            (25, "#14161c"),
            (26, "#14161c"),
            (29, "#14161c"),
            (30, "#14161c"),
        ],
    };
    let mut patch = vec![None; 64];
    for &(idx, hex) in pairs {
        patch[idx] = Some(hex.to_string());
    }
    apply_hex_patch(out, skin, &patch, show_outer, |_| true);
}

/// Composes a skin copy with expression patches applied for one `FaceState`.
pub fn compose_state(
    skin: &Skin,
    patches: &FacePatches,
    show_outer: bool,
    state: FaceState,
) -> Vec<u8> {
    let mut out = skin.data.clone();
    if let Some(p) = &patches.neutral {
        apply_hex_patch(&mut out, skin, p, show_outer, |_| true);
    }
    if state.eye_r {
        if let Some(p) = &patches.blink {
            apply_hex_patch(&mut out, skin, p, show_outer, |c| c < 4);
        }
    }
    if state.eye_l {
        if let Some(p) = &patches.blink {
            apply_hex_patch(&mut out, skin, p, show_outer, |c| c >= 4);
        }
    }
    if state.mouth > 0 {
        let loud = state.mouth == 2
            && patches
                .mouth_loud
                .as_ref()
                .is_some_and(|v| v.iter().any(Option::is_some));
        let p = if loud {
            patches.mouth_loud.as_ref()
        } else {
            patches.mouth_quiet.as_ref()
        };
        if let Some(patch) = p {
            apply_hex_patch(&mut out, skin, patch, show_outer, |_| true);
        }
    }
    apply_expr_overlay(&mut out, skin, state.expr, show_outer);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::default_skin;

    #[test]
    fn sunglasses_overlay_paints_face_pixels() {
        let skin = default_skin();
        let patches = FacePatches::default();
        let out = compose_state(
            &skin,
            &patches,
            true,
            FaceState {
                eye_r: false,
                eye_l: false,
                mouth: 0,
                expr: Expression::Sunglasses,
            },
        );
        // Pixel (0, 2) on face -> (8 + 0, 8 + 2) = (8, 10)
        let k = ((10 * 64 + 8) * 4) as usize;
        assert_eq!(&out[k..k + 4], &[0x14, 0x16, 0x1c, 0xff]);
    }
}
