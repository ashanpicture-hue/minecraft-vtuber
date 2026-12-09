use crate::skin::Skin;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub struct FaceSpec {
    pub axis: usize,
    pub sign: f32,
    pub su: u32,
    pub sv: u32,
    pub cols: u32,
    pub rows: u32,
    pub kind: FaceKind,
}

#[derive(Debug, Clone, Copy)]
pub enum FaceKind {
    Right,
    Front,
    Left,
    Back,
    Top,
    Bottom,
}

impl FaceSpec {
    pub fn cell(&self, i: u32, j: u32, w: u32, h: u32, d: u32) -> [u32; 3] {
        match self.kind {
            FaceKind::Right => [0, h - 1 - j, i],
            FaceKind::Front => [i, h - 1 - j, d - 1],
            FaceKind::Left => [w - 1, h - 1 - j, d - 1 - i],
            FaceKind::Back => [w - 1 - i, h - 1 - j, 0],
            FaceKind::Top => [i, h - 1, j],
            FaceKind::Bottom => [i, 0, j],
        }
    }
}

pub fn face_specs(w: u32, h: u32, d: u32) -> [FaceSpec; 6] {
    [
        FaceSpec {
            axis: 0,
            sign: -1.0,
            su: 0,
            sv: d,
            cols: d,
            rows: h,
            kind: FaceKind::Right,
        },
        FaceSpec {
            axis: 2,
            sign: 1.0,
            su: d,
            sv: d,
            cols: w,
            rows: h,
            kind: FaceKind::Front,
        },
        FaceSpec {
            axis: 0,
            sign: 1.0,
            su: d + w,
            sv: d,
            cols: d,
            rows: h,
            kind: FaceKind::Left,
        },
        FaceSpec {
            axis: 2,
            sign: -1.0,
            su: 2 * d + w,
            sv: d,
            cols: w,
            rows: h,
            kind: FaceKind::Back,
        },
        FaceSpec {
            axis: 1,
            sign: 1.0,
            su: d,
            sv: 0,
            cols: w,
            rows: d,
            kind: FaceKind::Top,
        },
        FaceSpec {
            axis: 1,
            sign: -1.0,
            su: d + w,
            sv: 0,
            cols: w,
            rows: d,
            kind: FaceKind::Bottom,
        },
    ]
}

#[derive(Debug, Clone, Copy)]
pub struct PartDef {
    pub size: [u32; 3],
    pub uv: [u32; 2],
    pub outer: [u32; 2],
    pub min: [f32; 3],
    pub inflate: f32,
}

pub fn head_part_def() -> PartDef {
    PartDef {
        size: [8, 8, 8],
        uv: [0, 0],
        outer: [32, 0],
        min: [-4.0, 0.0, -4.0],
        inflate: 0.5,
    }
}

#[derive(Debug, Clone, Default)]
pub struct MeshBuffers {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

fn srgb_to_linear(c: u8) -> f32 {
    let s = c as f32 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

impl MeshBuffers {
    pub fn push_box_face(
        &mut self,
        c: [f32; 3],
        hs: [f32; 3],
        axis: usize,
        sign: f32,
        color: [f32; 3],
    ) {
        let a1 = (axis + 1) % 3;
        let a2 = (axis + 2) % 3;
        let mut corners = [[-1.0f32, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        if sign < 0.0 {
            corners.reverse();
        }
        let base = self.positions.len() as u32;
        let mut n = [0.0f32; 3];
        n[axis] = sign;
        for [s1, s2] in corners {
            let mut p = c;
            p[axis] += sign * hs[axis];
            p[a1] += s1 * hs[a1];
            p[a2] += s2 * hs[a2];
            self.positions.push(p);
            self.normals.push(n);
            self.colors.push(color);
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn push_box(&mut self, c: [f32; 3], hs: [f32; 3], color: [f32; 3]) {
        for axis in 0..3 {
            self.push_box_face(c, hs, axis, 1.0, color);
            self.push_box_face(c, hs, axis, -1.0, color);
        }
    }
}

struct VoxelCell {
    coords: [u32; 3],
    colors: [[f32; 3]; 6],
    present: [bool; 6],
}

/// Builds base + outer voxel geometry for one body part, using greedy meshing
/// on solid outer layers to minimize vertex count.
pub fn build_part(
    def: PartDef,
    skin: &Skin,
    voxel_size: f32,
    show_outer: bool,
    outer_thickness: f32,
) -> MeshBuffers {
    let s = skin.scale;
    let e = 1.0 / s as f32;
    let [w, h, d] = [def.size[0] * s, def.size[1] * s, def.size[2] * s];
    let dims = [def.size[0] as f32, def.size[1] as f32, def.size[2] as f32];
    let specs = face_specs(w, h, d);
    let mut buf = MeshBuffers::default();

    let mut cells: HashMap<u32, VoxelCell> = HashMap::new();
    let [bu, bv] = [def.uv[0] * s, def.uv[1] * s];
    for f in specs {
        let fk = f.axis * 2 + usize::from(f.sign > 0.0);
        for j in 0..f.rows {
            for i in 0..f.cols {
                let [r, g, b, _] = skin.pixel(bu + f.su + i, bv + f.sv + j);
                let coords = f.cell(i, j, w, h, d);
                let key = coords[0] + w * (coords[1] + h * coords[2]);
                let entry = cells.entry(key).or_insert(VoxelCell {
                    coords,
                    colors: [[0.0; 3]; 6],
                    present: [false; 6],
                });
                entry.colors[fk] = [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b)];
                entry.present[fk] = true;
            }
        }
    }

    let hs_base = [voxel_size * e * 0.5; 3];
    for cell in cells.values() {
        let c = [
            def.min[0] + (cell.coords[0] as f32 + 0.5) * e,
            def.min[1] + (cell.coords[1] as f32 + 0.5) * e,
            def.min[2] + (cell.coords[2] as f32 + 0.5) * e,
        ];
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                let fk = axis * 2 + usize::from(sign > 0.0);
                if cell.present[fk] {
                    buf.push_box_face(c, hs_base, axis, sign, cell.colors[fk]);
                }
            }
        }
    }

    if show_outer && voxel_size > 0.999 {
        let [ou, ov] = [def.outer[0] * s, def.outer[1] * s];
        for f in specs {
            let a1 = (f.axis + 1) % 3;
            let a2 = (f.axis + 2) % 3;
            let surface = def.min[f.axis] + if f.sign > 0.0 { dims[f.axis] } else { 0.0 };
            let mut used = vec![false; (f.cols * f.rows) as usize];
            for j in 0..f.rows {
                for i in 0..f.cols {
                    let idx = (j * f.cols + i) as usize;
                    if used[idx] {
                        continue;
                    }
                    let [r, g, b, a] = skin.pixel(ou + f.su + i, ov + f.sv + j);
                    if a < 128 {
                        continue;
                    }
                    let key = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                    let mut rw = 1u32;
                    while i + rw < f.cols && !used[(j * f.cols + i + rw) as usize] {
                        let [nr, ng, nb, na] = skin.pixel(ou + f.su + i + rw, ov + f.sv + j);
                        if na < 128
                            || (((nr as u32) << 16) | ((ng as u32) << 8) | (nb as u32)) != key
                        {
                            break;
                        }
                        rw += 1;
                    }
                    let mut rh = 1u32;
                    'outer_h: while j + rh < f.rows {
                        for k in 0..rw {
                            let n_idx = ((j + rh) * f.cols + i + k) as usize;
                            if used[n_idx] {
                                break 'outer_h;
                            }
                            let [nr, ng, nb, na] =
                                skin.pixel(ou + f.su + i + k, ov + f.sv + j + rh);
                            if na < 128
                                || (((nr as u32) << 16) | ((ng as u32) << 8) | (nb as u32)) != key
                            {
                                break 'outer_h;
                            }
                        }
                        rh += 1;
                    }
                    for dj in 0..rh {
                        for di in 0..rw {
                            used[((j + dj) * f.cols + i + di) as usize] = true;
                        }
                    }
                    let c0 = f.cell(i, j, w, h, d);
                    let c1 = f.cell(i + rw - 1, j + rh - 1, w, h, d);
                    let mut c = [
                        def.min[0] + ((c0[0] + c1[0]) as f32 * 0.5 + 0.5) * e,
                        def.min[1] + ((c0[1] + c1[1]) as f32 * 0.5 + 0.5) * e,
                        def.min[2] + ((c0[2] + c1[2]) as f32 * 0.5 + 0.5) * e,
                    ];
                    c[f.axis] = surface + f.sign * outer_thickness * 0.5;
                    let mut hs = [0.0f32; 3];
                    hs[f.axis] = outer_thickness * 0.5;
                    hs[a1] = ((c1[a1] as i32 - c0[a1] as i32).abs() as f32 + 1.0) * e * 0.5;
                    hs[a2] = ((c1[a2] as i32 - c0[a2] as i32).abs() as f32 + 1.0) * e * 0.5;
                    buf.push_box(
                        c,
                        hs,
                        [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b)],
                    );
                }
            }
        }
    }

    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::default_skin;

    #[test]
    fn builds_head_mesh_with_valid_indices() {
        let skin = default_skin();
        let mesh = build_part(head_part_def(), &skin, 1.0, true, 0.75);
        assert!(!mesh.positions.is_empty());
        assert_eq!(mesh.positions.len(), mesh.normals.len());
        assert_eq!(mesh.positions.len(), mesh.colors.len());
        assert_eq!(mesh.indices.len() % 3, 0);
        let max_idx = *mesh.indices.iter().max().unwrap() as usize;
        assert!(max_idx < mesh.positions.len());
    }
}
