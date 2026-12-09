import * as THREE from 'three';

const PALETTES = {
  hearts: [0xff4d6d, 0xff758f, 0xc9184a],
  notes: [0x4ecb98, 0x7fd4c4, 0xf2c57c],
  redstone: [0xff2a3c, 0xff5964, 0x9b111e],
  damage: [0xff4444, 0xffffff, 0xff8888],
};

export class VoxelParticles {
  constructor(scene) {
    this.group = new THREE.Group();
    scene.add(this.group);
    this.geo = new THREE.BoxGeometry(1, 1, 1);
    this.items = [];
  }

  burst(kind = 'hearts', origin = new THREE.Vector3(0, 22, 2), count = 14) {
    const colors = PALETTES[kind] || PALETTES.hearts;
    for (let i = 0; i < count; i++) {
      const col = colors[i % colors.length];
      const mat = new THREE.MeshBasicMaterial({ color: col, transparent: true, opacity: 1 });
      const mesh = new THREE.Mesh(this.geo, mat);
      const scale = kind === 'redstone' ? 0.55 + Math.random() * 0.45 : 0.75 + Math.random() * 0.65;
      mesh.scale.setScalar(scale);
      mesh.position.set(
        origin.x + (Math.random() - 0.5) * 14,
        origin.y + (Math.random() - 0.5) * 8,
        origin.z + (Math.random() - 0.5) * 8,
      );
      const speed = kind === 'damage' ? 28 : 14;
      const vel = new THREE.Vector3(
        (Math.random() - 0.5) * speed,
        6 + Math.random() * speed,
        (Math.random() - 0.5) * speed,
      );
      this.group.add(mesh);
      this.items.push({
        mesh,
        mat,
        vel,
        life: 0,
        maxLife: 0.75 + Math.random() * 0.55,
        spin: (Math.random() - 0.5) * 5,
        gravity: kind === 'damage' ? -45 : kind === 'redstone' ? -15 : 4,
      });
    }
  }

  update(dt) {
    for (let i = this.items.length - 1; i >= 0; i--) {
      const p = this.items[i];
      p.life += dt;
      if (p.life >= p.maxLife) {
        this.group.remove(p.mesh);
        p.mat.dispose();
        this.items.splice(i, 1);
        continue;
      }
      p.vel.y += p.gravity * dt;
      p.mesh.position.addScaledVector(p.vel, dt);
      p.mesh.rotation.y += p.spin * dt;
      p.mesh.rotation.x += p.spin * 0.5 * dt;
      const t = p.life / p.maxLife;
      p.mat.opacity = 1 - t * t;
    }
  }
}
