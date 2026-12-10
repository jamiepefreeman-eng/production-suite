// Gobo pictures for the 3D stage: each gobo slot of a fixture gets a pattern, projected by its spotlight
// (`SpotLight.map`, so it lands on walls, floor and people) and echoed as streaks in its haze beam.
// The real fixtures' glass gobos aren't known (the library only has DMX values), so slot N always draws
// pattern N — enough to see that a gobo is in and that different slots look different.
import * as THREE from "three";

const SIZE = 256;
const cache = new Map<string, THREE.Texture>();

function canvas() {
  const c = document.createElement("canvas");
  c.width = c.height = SIZE;
  const g = c.getContext("2d")!;
  g.fillStyle = "#000";
  g.fillRect(0, 0, SIZE, SIZE);
  return { c, g };
}

/** Soft round edge, like the gate of a real fixture. */
function gate(g: CanvasRenderingContext2D) {
  const r = SIZE / 2;
  const grad = g.createRadialGradient(r, r, r * 0.82, r, r, r * 0.98);
  grad.addColorStop(0, "rgba(0,0,0,0)");
  grad.addColorStop(1, "rgba(0,0,0,1)");
  g.fillStyle = grad;
  g.fillRect(0, 0, SIZE, SIZE);
}

/** Small seeded random so a slot always looks the same. */
function rand(seed: number) {
  let s = seed * 9301 + 49297;
  return () => ((s = (s * 9301 + 49297) % 233280) / 233280);
}

const PATTERNS: ((g: CanvasRenderingContext2D) => void)[] = [
  // 1 dots ring
  (g) => {
    const r = SIZE / 2;
    for (let i = 0; i < 8; i++) {
      const a = (i / 8) * Math.PI * 2;
      g.beginPath();
      g.arc(r + Math.cos(a) * r * 0.55, r + Math.sin(a) * r * 0.55, r * 0.16, 0, Math.PI * 2);
      g.fill();
    }
    g.beginPath();
    g.arc(r, r, r * 0.18, 0, Math.PI * 2);
    g.fill();
  },
  // 2 star
  (g) => {
    const r = SIZE / 2;
    g.beginPath();
    for (let i = 0; i < 10; i++) {
      const a = (i / 10) * Math.PI * 2 - Math.PI / 2;
      const d = i % 2 ? r * 0.32 : r * 0.85;
      g.lineTo(r + Math.cos(a) * d, r + Math.sin(a) * d);
    }
    g.closePath();
    g.fill();
  },
  // 3 leaf breakup
  (g) => {
    const rnd = rand(3);
    for (let i = 0; i < 34; i++) {
      g.beginPath();
      g.ellipse(rnd() * SIZE, rnd() * SIZE, 8 + rnd() * 22, 5 + rnd() * 12, rnd() * Math.PI, 0, Math.PI * 2);
      g.fill();
    }
  },
  // 4 bars
  (g) => {
    for (let x = 0; x < SIZE; x += 36) g.fillRect(x, 0, 18, SIZE);
  },
  // 5 spokes
  (g) => {
    const r = SIZE / 2;
    for (let i = 0; i < 12; i++) {
      const a0 = (i / 12) * Math.PI * 2;
      g.beginPath();
      g.moveTo(r, r);
      g.arc(r, r, r, a0, a0 + Math.PI / 14);
      g.closePath();
      g.fill();
    }
  },
  // 6 rings
  (g) => {
    const r = SIZE / 2;
    g.lineWidth = 14;
    for (let d = r * 0.2; d < r; d += r * 0.22) {
      g.beginPath();
      g.arc(r, r, d, 0, Math.PI * 2);
      g.stroke();
    }
  },
  // 7 triangle cluster
  (g) => {
    const r = SIZE / 2;
    for (let i = 0; i < 3; i++) {
      const a = (i / 3) * Math.PI * 2 - Math.PI / 2;
      const cx = r + Math.cos(a) * r * 0.42;
      const cy = r + Math.sin(a) * r * 0.42;
      g.beginPath();
      for (let k = 0; k < 3; k++) {
        const b = a + (k / 3) * Math.PI * 2;
        g.lineTo(cx + Math.cos(b) * r * 0.3, cy + Math.sin(b) * r * 0.3);
      }
      g.closePath();
      g.fill();
    }
  },
  // 8 dot grid
  (g) => {
    for (let y = 20; y < SIZE; y += 40) for (let x = 20; x < SIZE; x += 40) g.fillRect(x - 9, y - 9, 18, 18);
  },
];

/** Light pattern for gobo `slot` (0 = open: a plain soft-edged circle). */
export function goboTexture(slot: number): THREE.Texture {
  const key = `l${slot}`;
  const hit = cache.get(key);
  if (hit) return hit;
  const { c, g } = canvas();
  g.fillStyle = "#fff";
  if (slot <= 0) {
    g.fillRect(0, 0, SIZE, SIZE);
  } else {
    PATTERNS[(slot - 1) % PATTERNS.length](g);
  }
  gate(g);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  cache.set(key, t);
  return t;
}

/** Streaks for the haze beam: how much light passes at each angle around the cone (u) — a cross-section of the gobo. */
export function beamTexture(slot: number): THREE.Texture {
  const key = `b${slot}`;
  const hit = cache.get(key);
  if (hit) return hit;
  const c = document.createElement("canvas");
  c.width = 128;
  c.height = 4;
  const g = c.getContext("2d")!;
  g.fillStyle = "#fff";
  g.fillRect(0, 0, 128, 4);
  if (slot > 0) {
    // Sample the light pattern around a ring at 60 % radius.
    const src = goboTexture(slot).image as HTMLCanvasElement;
    const sg = src.getContext("2d")!;
    const data = sg.getImageData(0, 0, SIZE, SIZE).data;
    for (let x = 0; x < 128; x++) {
      const a = (x / 128) * Math.PI * 2;
      let sum = 0;
      for (const rr of [0.35, 0.5, 0.65]) {
        const px = Math.round(SIZE / 2 + Math.cos(a) * rr * SIZE * 0.5);
        const py = Math.round(SIZE / 2 + Math.sin(a) * rr * SIZE * 0.5);
        sum += data[(py * SIZE + px) * 4];
      }
      const v = Math.round(40 + (sum / 3 / 255) * 215);
      g.fillStyle = `rgb(${v},${v},${v})`;
      g.fillRect(x, 0, 1, 4);
    }
  }
  const t = new THREE.CanvasTexture(c);
  t.wrapS = THREE.RepeatWrapping;
  cache.set(key, t);
  return t;
}
