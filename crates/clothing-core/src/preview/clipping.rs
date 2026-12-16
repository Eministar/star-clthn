//! Strict surface crossings, in original GTA coordinates. Excludes contact and coplanar faces.
use super::{invalid, Engine, Result, Serialize, STANDARD};
use base64::Engine as _;
type V = [f64; 3];
type Face = [V; 3];
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normal(f: Face) -> V {
    cross(sub(f[1], f[0]), sub(f[2], f[0]))
}
fn lerp(a: V, b: V, t: f64) -> V {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

// A strict straddle cuts the triangle into a segment. Project onto the
// dominant coordinate of the intersection line to compare both intervals.
fn cut(f: Face, origin: V, n: V, axis: usize) -> Option<[V; 2]> {
    let d = f.map(|p| dot(sub(p, origin), n));
    let eps = 1e-8 * dot(n, n).sqrt();
    if !d.iter().any(|&v| v > eps) || !d.iter().any(|&v| v < -eps) {
        return None;
    }
    let mut hits = [[0.; 3]; 2];
    let mut k = 0;
    for i in 0..3 {
        let j = (i + 1) % 3;
        if (d[i] > 0.) != (d[j] > 0.) {
            hits[k] = lerp(f[i], f[j], d[i] / (d[i] - d[j]));
            k += 1
        }
    }
    if hits[0][axis] > hits[1][axis] {
        hits.swap(0, 1)
    }
    Some(hits)
}
fn crossing(a: Face, b: Face) -> Option<[V; 2]> {
    let (na, nb) = (normal(a), normal(b));
    let dir = cross(na, nb);
    if dot(dir, dir) <= 1e-16 * dot(na, na) * dot(nb, nb) {
        return None;
    }
    let axis = (0..3).max_by(|&i, &j| dir[i].abs().total_cmp(&dir[j].abs()))?;
    let [l, r] = cut(a, b[0], nb, axis)?;
    let [u, v] = cut(b, a[0], na, axis)?;
    let start = if l[axis] > u[axis] { l } else { u };
    let end = if r[axis] < v[axis] { r } else { v };
    (end[axis] - start[axis] > 1e-8).then_some([start, end])
}

struct Triangle {
    points: Face,
    lo: V,
    hi: V,
    part: usize,
}
impl Triangle {
    fn new(points: Face, part: usize) -> Self {
        let [a, b, c] = points;
        Self {
            points,
            part,
            lo: std::array::from_fn(|i| a[i].min(b[i]).min(c[i])),
            hi: std::array::from_fn(|i| a[i].max(b[i]).max(c[i])),
        }
    }
}
#[derive(Serialize)]
pub struct Hit {
    parts: [usize; 2],
    segment: [V; 2],
}
#[derive(Serialize)]
pub struct Report {
    models: Vec<String>,
    triangles: usize,
    hits: Vec<Hit>,
    truncated: bool,
    scope: &'static str,
}
fn scan(mut faces: Vec<Triangle>, models: Vec<String>, clothing_count: usize) -> Report {
    let mut report = Report {
        models,
        triangles: faces.len(),
        hits: vec![],
        truncated: false,
        scope:
            "Static YDD, first LOD, strict non-coplanar crossings. Not proof of a visual defect.",
    };
    faces.sort_unstable_by(|a, b| a.lo[2].total_cmp(&b.lo[2]));
    let mut remaining = 25_000_000;
    for (i, a) in faces.iter().enumerate() {
        for b in &faces[i + 1..] {
            if b.lo[2] > a.hi[2] {
                break;
            }
            if remaining == 0 || report.hits.len() >= 4096 {
                report.truncated = true;
                return report;
            }
            remaining -= 1;
            if (a.part >= clothing_count && b.part >= clothing_count)
                || a.part == b.part
                || (0..3).any(|k| a.hi[k] < b.lo[k] || b.hi[k] < a.lo[k])
            {
                continue;
            }
            if let Some(segment) = crossing(a.points, b.points) {
                report.hits.push(Hit {
                    parts: [a.part, b.part],
                    segment,
                })
            }
        }
    }
    report
}
impl Engine {
    pub fn static_crossings(&self, ids: &[i64]) -> Result<Report> {
        self.crossings_with_body(ids, Vec::new())
    }
    pub fn crossings_with_body(
        &self,
        ids: &[i64],
        body: Vec<super::freemode::BodyPart>,
    ) -> Result<Report> {
        if ids.is_empty()
            || ids.len() + body.len() < 2
            || ids.len() > 16
            || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len()
        {
            return Err(invalid("2–16 distinct YDDs required"));
        }
        let project = self.current()?;
        let conn = project.conn()?;
        let mut faces = Vec::new();
        let mut models = Vec::new();
        let mut add = |part: usize, geo: super::Geometry| -> Result<()> {
            for mesh in geo.meshes {
                let vb = STANDARD.decode(mesh.vertices).map_err(invalid)?;
                let ib = STANDARD.decode(mesh.indices).map_err(invalid)?;
                if faces.len() + ib.len() / 12 > 250000 {
                    return Err(invalid("Clipping limit: 250000 triangles"));
                }
                for f in ib.chunks_exact(12) {
                    let mut points = [[0.; 3]; 3];
                    for (p, idx) in points.iter_mut().zip(f.chunks_exact(4)) {
                        let offset = u32::from_le_bytes(idx.try_into().unwrap()) as usize * 48;
                        let xyz = vb
                            .get(offset..offset + 12)
                            .ok_or_else(|| invalid("Index"))?;
                        for (coord, b) in p.iter_mut().zip(xyz.chunks_exact(4)) {
                            *coord = f32::from_le_bytes(b.try_into().unwrap()) as f64
                        }
                    }
                    faces.push(Triangle::new(points, part));
                }
            }
            Ok(())
        };
        for (part, &id) in ids.iter().enumerate() {
            let file = crate::catalog::get_file(&conn, id)?;
            models.push(file.file_name);
            let info = self.model_info(id)?;
            let [model] = info.as_slice() else {
                return Err(invalid("Ambiguous drawable"));
            };
            let lod = model.lods.first().ok_or_else(|| invalid("LOD"))?;
            let geo = self.model_geometry(id, 0, Some(lod))?;
            add(part, geo)?;
        }
        for piece in body {
            add(models.len(), piece.geometry)?;
            models.push(piece.model);
        }
        if !std::sync::Arc::ptr_eq(&project, &self.current()?) {
            return Err(invalid("Project changed"));
        }
        Ok(scan(faces, models, ids.len()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_crossings_only() {
        let a = [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]];
        let b = [[0.5, 0.25, -1.], [0.5, 0.25, 1.], [0.5, 1.25, 0.]];
        assert_eq!(crossing(a, b), Some([[0.5, 0.25, 0.], [0.5, 1.25, 0.]]));
        assert_eq!(crossing(a, b), crossing(b, a));
        assert!(crossing(a, a).is_none());
        assert!(crossing(a, [[0.; 3]; 3]).is_none());
        assert!(crossing(a, b.map(|p| [p[0], p[1], p[2] + 1.])).is_none());
        assert!(crossing(a, b.map(|p| [p[0] + 2., p[1], p[2]])).is_none());
        let r = scan(
            vec![
                Triangle::new(a, 0),
                Triangle::new(b, 0),
                Triangle::new(a, 1),
            ],
            vec![],
            2,
        );
        assert_eq!(r.hits.len(), 1);
        assert!(
            scan(vec![Triangle::new(a, 1), Triangle::new(b, 2)], vec![], 1)
                .hits
                .is_empty()
        );
    }
}
