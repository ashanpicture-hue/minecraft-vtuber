use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParticleKind {
    Hearts,
    Notes,
    Redstone,
    Damage,
}

impl ParticleKind {
    pub fn palette(self) -> [u32; 3] {
        match self {
            Self::Hearts => [0xff4d6d, 0xff758f, 0xc9184a],
            Self::Notes => [0x4ecb98, 0x7fd4c4, 0xf2c57c],
            Self::Redstone => [0xff2a3c, 0xff5964, 0x9b111e],
            Self::Damage => [0xff4444, 0xffffff, 0xff8888],
        }
    }

    pub fn gravity(self) -> f32 {
        match self {
            Self::Damage => -45.0,
            Self::Redstone => -15.0,
            Self::Hearts | Self::Notes => 4.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Particle {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub color: u32,
    pub scale: f32,
    pub life: f32,
    pub max_life: f32,
    pub gravity: f32,
    pub opacity: f32,
}

#[derive(Debug, Default)]
pub struct VoxelParticleSystem {
    pub items: Vec<Particle>,
}

impl VoxelParticleSystem {
    pub fn burst(&mut self, kind: ParticleKind, origin: [f32; 3], count: usize) {
        let palette = kind.palette();
        let gravity = kind.gravity();
        let speed = if kind == ParticleKind::Damage {
            28.0
        } else {
            14.0
        };
        for i in 0..count {
            let frac = ((i as f32 + 0.5) / count.max(1) as f32) - 0.5;
            self.items.push(Particle {
                position: [origin[0] + frac * 14.0, origin[1], origin[2] + frac * 6.0],
                velocity: [frac * speed, 6.0 + speed * 0.5, -frac * speed * 0.5],
                color: palette[i % palette.len()],
                scale: if kind == ParticleKind::Redstone {
                    0.75
                } else {
                    1.0
                },
                life: 0.0,
                max_life: 1.0,
                gravity,
                opacity: 1.0,
            });
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.items.retain_mut(|p| {
            p.life += dt;
            if p.life >= p.max_life {
                return false;
            }
            p.velocity[1] += p.gravity * dt;
            p.position[0] += p.velocity[0] * dt;
            p.position[1] += p.velocity[1] * dt;
            p.position[2] += p.velocity[2] * dt;
            let t = p.life / p.max_life;
            p.opacity = (1.0 - t * t).clamp(0.0, 1.0);
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_spawns_and_expires_particles() {
        let mut sys = VoxelParticleSystem::default();
        sys.burst(ParticleKind::Hearts, [0.0, 22.0, 2.0], 10);
        assert_eq!(sys.items.len(), 10);
        sys.update(0.5);
        assert_eq!(sys.items.len(), 10);
        assert!(sys.items[0].opacity < 1.0);
        sys.update(0.6);
        assert!(sys.items.is_empty());
    }
}
