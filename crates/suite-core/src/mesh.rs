//! 3D model maths for the Visualizer's imported venues (SketchUp Free exports STL only).
//!
//! * `parse_stl` reads binary and ASCII STL into triangles.
//! * `to_stage` converts file units to metres and SketchUp's Z-up to the stage's Y-up
//!   (x across, y up, z toward the audience).
//! * `split_parts` welds near-identical corners and splits the mesh into its connected pieces, so one
//!   whole-venue export still gives separate walls, steps, platforms and ceiling clouds.
//! * `limit_parts` merges the smallest pieces into one "Small details" part when there are too many.
//! * `centre_on_floor` centres the model across/deep and puts its lowest point on the floor.
//! * `write_stl` writes a binary STL (each part is saved as its own file the app loads).
//! * `match_parts` pairs the parts of a re-imported model with the old ones by size and position.

pub type Vec3 = [f32; 3];
pub type Tri = [Vec3; 3];

/// Metres per file unit ("in", "ft", "mm", "cm", "m").
pub fn unit_scale(unit: &str) -> f32 {
    match unit {
        "in" => 0.0254,
        "ft" => 0.3048,
        "mm" => 0.001,
        "cm" => 0.01,
        _ => 1.0,
    }
}

/// Binary or ASCII STL → triangles (in the file's units and axes).
pub fn parse_stl(bytes: &[u8]) -> Result<Vec<Tri>, String> {
    if bytes.len() >= 84 {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        // Some binary files start with "solid" too: the size decides.
        if n > 0 && 84 + n * 50 == bytes.len() {
            return Ok(parse_binary(bytes, n));
        }
    }
    let text = String::from_utf8_lossy(bytes);
    if text.trim_start().starts_with("solid") && text.contains("vertex") {
        return parse_ascii(&text);
    }
    if bytes.len() >= 84 {
        // A binary file whose triangle count is a little off (some exporters pad the end).
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        let fits = (bytes.len() - 84) / 50;
        if n > 0 && n <= fits {
            return Ok(parse_binary(bytes, n));
        }
    }
    Err("not an STL file (neither binary nor text STL)".into())
}

fn parse_binary(b: &[u8], n: usize) -> Vec<Tri> {
    let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    (0..n)
        .map(|i| {
            let o = 84 + i * 50 + 12; // skip the normal
            let v = |k: usize| [f(o + k * 12), f(o + k * 12 + 4), f(o + k * 12 + 8)];
            [v(0), v(1), v(2)]
        })
        .filter(|t| t.iter().flatten().all(|x| x.is_finite()))
        .collect()
}

fn parse_ascii(text: &str) -> Result<Vec<Tri>, String> {
    let mut out = Vec::new();
    let mut cur: Vec<Vec3> = Vec::with_capacity(3);
    for line in text.lines() {
        let mut w = line.split_whitespace();
        if w.next() != Some("vertex") {
            continue;
        }
        let nums: Vec<f32> = w.filter_map(|x| x.parse().ok()).collect();
        if nums.len() != 3 {
            return Err(format!("bad vertex line: {}", line.trim()));
        }
        cur.push([nums[0], nums[1], nums[2]]);
        if cur.len() == 3 {
            out.push([cur[0], cur[1], cur[2]]);
            cur.clear();
        }
    }
    if out.is_empty() {
        return Err("the STL file has no triangles".into());
    }
    Ok(out)
}

/// File units → metres, and (when `z_up`) SketchUp's Z-up → the stage's Y-up: (x, y, z) → (x, z, −y),
/// so the model's "front" (−y in SketchUp) faces the audience (+z). Triangle winding is kept.
pub fn to_stage(tris: &mut [Tri], unit: &str, z_up: bool) {
    let k = unit_scale(unit);
    for t in tris.iter_mut() {
        for v in t.iter_mut() {
            *v = if z_up { [v[0] * k, v[2] * k, -v[1] * k] } else { [v[0] * k, v[1] * k, v[2] * k] };
        }
    }
}

/// Lowest and highest corner of some triangles.
pub fn bounds(tris: &[Tri]) -> (Vec3, Vec3) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for v in tris.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    if tris.is_empty() {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

/// Move everything so the whole model is centred across (x) and deep (z) and its lowest point is on
/// the floor (y = 0). Returns the shift applied.
pub fn centre_on_floor(parts: &mut [Part]) -> Vec3 {
    let all: Vec<Tri> = parts.iter().flat_map(|p| p.tris.iter().copied()).collect();
    let (lo, hi) = bounds(&all);
    let shift = [-(lo[0] + hi[0]) / 2.0, -lo[1], -(lo[2] + hi[2]) / 2.0];
    for p in parts.iter_mut() {
        for v in p.tris.iter_mut().flatten() {
            for k in 0..3 {
                v[k] += shift[k];
            }
        }
        p.min = add(p.min, shift);
        p.max = add(p.max, shift);
    }
    shift
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// One connected piece of a model.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub tris: Vec<Tri>,
    pub min: Vec3,
    pub max: Vec3,
}

impl Part {
    fn new(tris: Vec<Tri>) -> Self {
        let (min, max) = bounds(&tris);
        Part { tris, min, max }
    }
    pub fn size(&self) -> Vec3 {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }
}

/// Split into connected pieces. Corners closer than `weld` (same units as the triangles) count as the
/// same point. Biggest pieces (by bounding-box volume, then triangle count) first.
pub fn split_parts(tris: &[Tri], weld: f32) -> Vec<Part> {
    use std::collections::HashMap;
    let q = weld.max(1e-7);
    let key = |v: &Vec3| ((v[0] / q).round() as i64, (v[1] / q).round() as i64, (v[2] / q).round() as i64);
    // Union-find over welded corners.
    let mut ids: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut corner = |v: &Vec3, parent: &mut Vec<usize>| -> usize {
        let n = ids.len();
        *ids.entry(key(v)).or_insert_with(|| {
            parent.push(n);
            n
        })
    };
    let mut tri_corner = Vec::with_capacity(tris.len());
    for t in tris {
        let a = corner(&t[0], &mut parent);
        let b = corner(&t[1], &mut parent);
        let c = corner(&t[2], &mut parent);
        for o in [b, c] {
            let (ra, ro) = (find(&mut parent, a), find(&mut parent, o));
            if ra != ro {
                parent[ra] = ro;
            }
        }
        tri_corner.push(a);
    }
    let mut groups: HashMap<usize, Vec<Tri>> = HashMap::new();
    for (t, a) in tris.iter().zip(tri_corner) {
        let r = find(&mut parent, a);
        groups.entry(r).or_default().push(*t);
    }
    let mut parts: Vec<Part> = groups.into_values().map(Part::new).collect();
    let vol = |p: &Part| {
        let s = p.size();
        (s[0].max(0.01) * s[1].max(0.01) * s[2].max(0.01), p.tris.len())
    };
    parts.sort_by(|a, b| {
        let (va, ta) = vol(a);
        let (vb, tb) = vol(b);
        vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal).then(tb.cmp(&ta)).then(a.min.partial_cmp(&b.min).unwrap_or(std::cmp::Ordering::Equal))
    });
    parts
}

/// Keep at most `max` parts: the smallest ones are merged into one last "small details" part.
/// Returns the parts and whether a merge happened.
pub fn limit_parts(mut parts: Vec<Part>, max: usize) -> (Vec<Part>, bool) {
    if parts.len() <= max.max(1) {
        return (parts, false);
    }
    let rest: Vec<Tri> = parts.drain(max.max(1) - 1..).flat_map(|p| p.tris).collect();
    parts.push(Part::new(rest));
    (parts, true)
}

/// A plain-language name for a piece from its shape (metres, Y up).
pub fn guess_name(p: &Part) -> &'static str {
    let [x, y, z] = p.size();
    let flat = x.max(z);
    let thin = x.min(z);
    if y < 0.35 && flat > 1.5 {
        if p.min[1] > 2.5 {
            "Ceiling piece"
        } else {
            "Floor / platform"
        }
    } else if y > 1.8 && thin < 0.5 && flat > 1.5 {
        "Wall"
    } else if y < 1.2 && flat > 1.0 && thin > 0.15 {
        "Step / riser"
    } else if x.max(y).max(z) < 0.8 {
        "Small piece"
    } else {
        "Block"
    }
}

/// Binary STL bytes for some triangles (normals worked out from the winding).
pub fn write_stl(tris: &[Tri]) -> Vec<u8> {
    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    let mut header = [0u8; 80];
    let label = b"Production Control model part";
    header[..label.len()].copy_from_slice(label);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for t in tris {
        let u = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
        let v = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
        let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 0.0 {
            n = [n[0] / len, n[1] / len, n[2] / len];
        }
        for x in n.iter().chain(t.iter().flatten()) {
            out.extend_from_slice(&x.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
    }
    out
}

/// Pair each new part with an old one (index into `old`) by size and position, or `None` when it's new.
/// Closest pairs first; each old part is used once. `tol` (metres) = how far a match may be off.
pub fn match_parts(old: &[(Vec3, Vec3)], new: &[(Vec3, Vec3)], tol: f32) -> Vec<Option<usize>> {
    let centre = |(lo, hi): &(Vec3, Vec3)| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let size = |(lo, hi): &(Vec3, Vec3)| [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
    for (i, n) in new.iter().enumerate() {
        for (j, o) in old.iter().enumerate() {
            let (cn, co, sn, so) = (centre(n), centre(o), size(n), size(o));
            let mut cost = 0.0f32;
            let mut ok = true;
            for k in 0..3 {
                let d = (cn[k] - co[k]).abs() + (sn[k] - so[k]).abs();
                // Allow a little more slack on big pieces (a wall made 5 % longer is still that wall).
                if d > tol + 0.05 * so[k].max(sn[k]) {
                    ok = false;
                }
                cost += d;
            }
            if ok {
                pairs.push((cost, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![None; new.len()];
    let mut used = vec![false; old.len()];
    for (_, i, j) in pairs {
        if out[i].is_none() && !used[j] {
            out[i] = Some(j);
            used[j] = true;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two triangles = one square face, offset by `at`.
    fn square(at: Vec3, s: f32) -> Vec<Tri> {
        let p = |x: f32, y: f32| [at[0] + x * s, at[1] + y * s, at[2]];
        vec![[p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0)], [p(0.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)]]
    }

    #[test]
    fn binary_and_ascii_stl_round_trip() {
        let tris = [square([0.0, 0.0, 0.0], 2.0), square([5.0, 0.0, 0.0], 1.0)].concat();
        let bin = write_stl(&tris);
        assert_eq!(bin.len(), 84 + 4 * 50);
        assert_eq!(parse_stl(&bin).unwrap(), tris);
        let ascii = "solid test\n facet normal 0 0 1\n  outer loop\n   vertex 0 0 0\n   vertex 1 0 0\n   vertex 1 1 0\n  endloop\n endfacet\nendsolid test\n";
        assert_eq!(parse_stl(ascii.as_bytes()).unwrap(), vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]]);
        // A binary file that happens to start with "solid".
        let mut sneaky = bin.clone();
        sneaky[..5].copy_from_slice(b"solid");
        assert_eq!(parse_stl(&sneaky).unwrap().len(), 4);
        assert!(parse_stl(b"hello").is_err());
    }

    #[test]
    fn sketchup_inches_z_up_become_metres_y_up() {
        // A point 100 in to the right, 50 in "back" (+y in SketchUp) and 10 in up.
        let mut t = vec![[[100.0, 50.0, 10.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]];
        to_stage(&mut t, "in", true);
        let v = t[0][0];
        assert!((v[0] - 2.54).abs() < 1e-5 && (v[1] - 0.254).abs() < 1e-5 && (v[2] + 1.27).abs() < 1e-5, "{v:?}");
        let mut m = vec![[[1000.0, 2000.0, 3000.0], [0.0; 3], [0.0; 3]]];
        to_stage(&mut m, "mm", false);
        assert!(m[0][0].iter().zip([1.0, 2.0, 3.0]).all(|(a, b)| (a - b).abs() < 1e-5), "{:?}", m[0][0]);
        assert_eq!(unit_scale("ft"), 0.3048);
    }

    #[test]
    fn splits_connected_pieces_and_welds_close_corners() {
        // Piece A: two squares sharing an edge whose corners differ by 1e-5 (export rounding).
        let mut a = square([0.0, 0.0, 0.0], 1.0);
        let mut b = square([1.00001, 0.0, 0.0], 1.0);
        a.append(&mut b);
        // Piece B: far away.
        let c = square([10.0, 0.0, 0.0], 3.0);
        let all = [a, c].concat();
        let parts = split_parts(&all, 1e-3);
        assert_eq!(parts.len(), 2, "the near-touching squares are one piece");
        assert_eq!(parts[0].tris.len(), 2, "biggest piece first");
        assert_eq!(parts[1].tris.len(), 4);
        // Without welding they'd be three pieces.
        assert_eq!(split_parts(&all, 1e-7).len(), 3);
        let (limited, merged) = limit_parts(parts, 1);
        assert!(merged && limited.len() == 1 && limited[0].tris.len() == 6);
    }

    #[test]
    fn centres_on_the_floor() {
        let mut parts = vec![Part::new(square([4.0, 2.0, -3.0], 2.0))];
        let shift = centre_on_floor(&mut parts);
        assert_eq!(shift, [-5.0, -2.0, 3.0]);
        assert_eq!(parts[0].min, [-1.0, 0.0, 0.0]);
        assert_eq!(parts[0].max, [1.0, 2.0, 0.0]);
    }

    #[test]
    fn re_import_matches_parts_by_size_and_place() {
        let wall = ([-5.0, 0.0, -4.0], [5.0, 3.0, -3.8]);
        let stage = ([-4.0, 0.0, -3.0], [4.0, 0.6, 0.0]);
        let cloud = ([-1.0, 5.0, 1.0], [1.0, 5.2, 2.0]);
        let old = [wall, stage, cloud];
        // New export: order changed, the wall 20 cm longer, the cloud gone, a new step added.
        let new = [([-1.0, 0.0, 0.0], [1.0, 0.3, 0.5]), stage, ([-5.1, 0.0, -4.0], [5.1, 3.0, -3.8])];
        assert_eq!(match_parts(&old, &new, 0.1), vec![None, Some(1), Some(0)]);
    }

    #[test]
    fn names_from_shape() {
        assert_eq!(guess_name(&Part::new(vec![[[0.0, 0.0, 0.0], [8.0, 3.0, 0.0], [8.0, 0.0, 0.2]]])), "Wall");
        assert_eq!(guess_name(&Part::new(vec![[[0.0, 0.0, 0.0], [8.0, 0.1, 0.0], [8.0, 0.0, 6.0]]])), "Floor / platform");
        assert_eq!(guess_name(&Part::new(vec![[[0.0, 4.0, 0.0], [3.0, 4.1, 0.0], [3.0, 4.0, 2.0]]])), "Ceiling piece");
    }
}
