use glam::{Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PoseLandmark {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub visibility: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArmAim {
    Wrist,
    Elbow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArmSettings {
    pub enabled: bool,
    pub elbows: bool,
    pub mirror: bool,
    pub aim: ArmAim,
    pub depth: f32,
    pub hand_twist: bool,
    pub twist_amount: f32,
    #[serde(rename = "twistOffset")]
    pub twist_offset_deg: f32,
    pub smoothing: f32,
    pub min_visibility: f32,
}

impl Default for ArmSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            elbows: true,
            mirror: true,
            aim: ArmAim::Wrist,
            depth: 0.6,
            hand_twist: true,
            twist_amount: 1.0,
            twist_offset_deg: 0.0,
            smoothing: 0.55,
            min_visibility: 0.6,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArmOutput {
    pub q: [f32; 4],
    pub qe: [f32; 4],
    pub w: f32,
    pub seen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArmsOutput {
    pub left: ArmOutput,
    pub right: ArmOutput,
}

struct ArmState {
    q: Quat,
    qe: Quat,
    w: f32,
    seen: bool,
    bend_dir: Vec3,
    hand: Vec3,
    hand_seen: bool,
}

impl Default for ArmState {
    fn default() -> Self {
        Self {
            q: Quat::IDENTITY,
            qe: Quat::IDENTITY,
            w: 0.0,
            seen: false,
            bend_dir: Vec3::Z,
            hand: Vec3::Z,
            hand_seen: false,
        }
    }
}

impl ArmState {
    fn to_output(&self) -> ArmOutput {
        ArmOutput {
            q: self.q.to_array(),
            qe: self.qe.to_array(),
            w: (self.w * 1000.0).round() / 1000.0,
            seen: self.seen,
        }
    }
}

struct SideIdx {
    shoulder: usize,
    elbow: usize,
    wrist: usize,
    pinky: usize,
    index: usize,
}

const LEFT_IDX: SideIdx = SideIdx {
    shoulder: 11,
    elbow: 13,
    wrist: 15,
    pinky: 17,
    index: 19,
};

const RIGHT_IDX: SideIdx = SideIdx {
    shoulder: 12,
    elbow: 14,
    wrist: 16,
    pinky: 18,
    index: 20,
};

const DOWN: Vec3 = Vec3::NEG_Y;
const FORWARD: Vec3 = Vec3::Z;
const Y_AXIS: Vec3 = Vec3::Y;

fn signed_angle(a: Vec3, b: Vec3, axis: Vec3) -> f32 {
    a.cross(b).dot(axis).atan2(a.dot(b))
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn perp_to(v: Vec3, axis: Vec3) -> Option<Vec3> {
    let p = v - axis * v.dot(axis);
    let len = p.length();
    if len < 1e-4 {
        None
    } else {
        Some(p / len)
    }
}

fn to_avatar_vec(lm: PoseLandmark, mirror: bool, depth: f32) -> Vec3 {
    Vec3::new(lm.x * if mirror { -1.0 } else { 1.0 }, -lm.y, -lm.z * depth)
}

fn in_frame(image: &[PoseLandmark], idx: usize) -> bool {
    image
        .get(idx)
        .is_some_and(|p| p.x > -0.05 && p.x < 1.05 && p.y > -0.05 && p.y < 1.05)
}

pub struct ArmFilter {
    left: ArmState,
    right: ArmState,
}

impl Default for ArmFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl ArmFilter {
    pub fn new() -> Self {
        Self {
            left: ArmState::default(),
            right: ArmState::default(),
        }
    }

    pub fn reset(&mut self) {
        self.left = ArmState::default();
        self.right = ArmState::default();
    }

    pub fn update(
        &mut self,
        image: Option<&[PoseLandmark]>,
        world: Option<&[PoseLandmark]>,
        s: &ArmSettings,
        dt: f32,
    ) -> ArmsOutput {
        let alpha = 1.0 - s.smoothing.min(0.97).powf(dt * 60.0 * 0.5 + 1e-4);
        let offset_rad = s.twist_offset_deg.to_radians();

        for is_left in [true, false] {
            let arm = if is_left {
                &mut self.left
            } else {
                &mut self.right
            };
            let offset = if is_left { offset_rad } else { -offset_rad };
            let src = if s.mirror == is_left {
                &RIGHT_IDX
            } else {
                &LEFT_IDX
            };
            let need_end = if s.elbows {
                src.wrist
            } else {
                match s.aim {
                    ArmAim::Elbow => src.elbow,
                    ArmAim::Wrist => src.wrist,
                }
            };

            let valid = match (image, world) {
                (Some(img), Some(wld)) if s.enabled && img.len() > 20 && wld.len() > 20 => {
                    let vis_min = img[src.shoulder]
                        .visibility
                        .min(img[src.elbow].visibility)
                        .min(img[need_end].visibility);
                    vis_min >= s.min_visibility && in_frame(img, need_end)
                }
                _ => false,
            };
            arm.seen = valid;

            if let (true, Some(img), Some(wld)) = (valid, image, world) {
                let s_pos = to_avatar_vec(wld[src.shoulder], s.mirror, s.depth);
                let e_pos = to_avatar_vec(wld[src.elbow], s.mirror, s.depth);
                let w_pos = to_avatar_vec(wld[src.wrist], s.mirror, s.depth);

                if img[src.index].visibility.min(img[src.pinky].visibility)
                    >= s.min_visibility.min(0.4)
                {
                    let diff = to_avatar_vec(wld[src.index], s.mirror, 1.0)
                        - to_avatar_vec(wld[src.pinky], s.mirror, 1.0);
                    if diff.length_squared() > 1e-8 {
                        arm.hand = diff.normalize();
                        arm.hand_seen = true;
                    }
                }
                let use_hand = s.hand_twist && arm.hand_seen;

                let (mut q_u, mut q_e) = (Quat::IDENTITY, Quat::IDENTITY);
                let mut skip = false;

                if s.elbows {
                    let u_raw = e_pos - s_pos;
                    let f_raw = w_pos - e_pos;
                    if u_raw.length_squared() < 1e-6 || f_raw.length_squared() < 1e-6 {
                        skip = true;
                    } else {
                        let u = u_raw.normalize();
                        let f = f_raw.normalize();
                        let mut z = f - u * f.dot(u);
                        let bentness = smoothstep(0.15, 0.5, z.length());
                        let have_bend = z.length_squared() > 1e-6;
                        if have_bend {
                            z = z.normalize();
                        }
                        let hand_perp = if use_hand {
                            perp_to(arm.hand, u).map(|h| Quat::from_axis_angle(u, -offset) * h)
                        } else {
                            None
                        };

                        if let (true, Some(h)) = (have_bend, hand_perp) {
                            let blend = h * (1.0 - bentness) + z * bentness;
                            if blend.length_squared() > 0.01 {
                                z = blend.normalize();
                            } else if bentness < 0.5 {
                                z = h;
                            }
                        } else if let Some(h) = hand_perp {
                            z = h;
                        } else if !have_bend || bentness < 1.0 {
                            z = perp_to(arm.bend_dir, u)
                                .or_else(|| perp_to(FORWARD, u))
                                .unwrap_or(Vec3::X);
                        }
                        arm.bend_dir = z;

                        let y = -u;
                        let x = y.cross(z).normalize();
                        let z_ortho = x.cross(y);
                        q_u = Quat::from_mat3(&Mat3::from_cols(x, y, z_ortho));

                        let b = q_u.inverse() * f;
                        q_e = Quat::from_rotation_arc(DOWN, b.normalize());

                        let q_w = q_u * q_e;
                        if use_hand {
                            if let Some(a) = perp_to(arm.hand, f) {
                                let a_rot = Quat::from_axis_angle(f, -offset) * a;
                                if let Some(b_fwd) = perp_to(q_w * FORWARD, f) {
                                    let q_t = Quat::from_axis_angle(
                                        Y_AXIS,
                                        -signed_angle(b_fwd, a_rot, f) * s.twist_amount,
                                    );
                                    q_e *= q_t;
                                }
                            }
                        }
                    }
                } else {
                    let target_pt = match s.aim {
                        ArmAim::Elbow => e_pos,
                        ArmAim::Wrist => w_pos,
                    };
                    let f_raw = target_pt - s_pos;
                    if f_raw.length_squared() < 1e-6 {
                        skip = true;
                    } else {
                        let f = f_raw.normalize();
                        q_u = Quat::from_rotation_arc(DOWN, f);
                        if use_hand {
                            if let Some(a) = perp_to(arm.hand, f) {
                                let a_rot = Quat::from_axis_angle(f, -offset) * a;
                                if let Some(b_fwd) = perp_to(q_u * FORWARD, f) {
                                    let q_t = Quat::from_axis_angle(
                                        f,
                                        signed_angle(b_fwd, a_rot, f) * s.twist_amount,
                                    );
                                    q_u = q_t * q_u;
                                }
                            }
                        }
                    }
                }

                if !skip {
                    if arm.w < 0.01 {
                        arm.q = q_u;
                        arm.qe = q_e;
                    }
                    arm.q = arm.q.slerp(q_u, alpha);
                    arm.qe = arm.qe.slerp(q_e, alpha);
                }
            } else {
                arm.hand_seen = false;
            }

            let target = if arm.seen { 1.0 } else { 0.0 };
            let rate = if arm.seen { 8.0 } else { 3.0 };
            arm.w += (target - arm.w) * (dt * rate).min(1.0);
        }

        ArmsOutput {
            left: self.left.to_output(),
            right: self.right.to_output(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unseen_arms_fade_to_zero() {
        let mut filter = ArmFilter::new();
        let out = filter.update(None, None, &ArmSettings::default(), 1.0 / 60.0);
        assert!(!out.left.seen);
        assert!(!out.right.seen);
        assert_eq!(out.left.w, 0.0);
    }

    #[test]
    fn tracks_visible_arm_and_raises_weight() {
        let mut filter = ArmFilter::new();
        let mut img = vec![
            PoseLandmark {
                x: 0.5,
                y: 0.5,
                z: 0.0,
                visibility: 0.95
            };
            23
        ];
        let mut wld = vec![PoseLandmark::default(); 23];
        // Right side in mirrored mode feeds left arm
        wld[12] = PoseLandmark {
            x: -0.2,
            y: 0.0,
            z: 0.0,
            visibility: 0.95,
        };
        wld[14] = PoseLandmark {
            x: -0.2,
            y: 0.25,
            z: 0.0,
            visibility: 0.95,
        };
        wld[16] = PoseLandmark {
            x: -0.2,
            y: 0.25,
            z: -0.25,
            visibility: 0.95,
        };
        img[16].x = 0.5;
        img[16].y = 0.5;

        let out = filter.update(Some(&img), Some(&wld), &ArmSettings::default(), 0.05);
        assert!(out.left.seen);
        assert!(out.left.w > 0.1);
    }
}
