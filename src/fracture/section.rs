//! Intersect a whole source shell with a bisecting plane first. Then trim its
//! cap against the other Voronoi planes. This works for cells wholly inside the
//! source, curved silhouettes, concavities and sections containing holes.
use super::{Cell, DVec3, Plane, PlaneClip, Triangle};
use spade::{ConstrainedDelaunayTriangulation as Cdt, Point2, Triangulation};
use std::collections::{BTreeMap, HashMap, VecDeque};

type Segment = [DVec3; 2];
pub(super) struct Cut {
    pub i: usize,
    pub j: usize,
    pub normal: DVec3,
    pub faces: Vec<[DVec3; 3]>,
    pub skipped: usize,
}
pub(super) fn section(triangles: &[Triangle], i: usize, j: usize, plane: Plane, cell: &Cell, eps: f64) -> Cut {
    let mut shells: BTreeMap<usize, Vec<Segment>> = BTreeMap::new();
    for tri in triangles {
        if tri.sheet {
            continue;
        }
        let d = tri.p.map(|p| plane.distance(p));
        let side = d.map(|v| v > 0.);
        if side[0] == side[1] && side[1] == side[2] {
            continue;
        }
        let mut ends = [DVec3::ZERO; 2];
        let mut n = 0;
        for k in 0..3 {
            let l = (k + 1) % 3;
            if side[k] != side[l] {
                ends[n] = tri.p[k].lerp(tri.p[l], d[k] / (d[k] - d[l]));
                n += 1;
            }
        }
        if ends[0].distance_squared(ends[1]) > eps * eps {
            shells.entry(tri.shell).or_default().push(ends);
        }
    }
    let mut result = Cut { i, j, normal: plane.normal, faces: vec![], skipped: 0 };
    let mut clip = PlaneClip::default();
    for segments in shells.into_values() {
        let Some(faces) = fill(segments, plane, eps) else {
            result.skipped += 1;
            continue;
        };
        for face in faces {
            clip.triangle(face);
            if clip.clip(cell.neighbors.iter().filter(|(k, _)| *k != j).map(|(_, p)| *p)) {
                result.faces.extend(clip.triangles().map(|t| t.map(|p| p.p)));
            }
        }
    }
    result
}

fn fill(edges: Vec<Segment>, plane: Plane, eps: f64) -> Option<Vec<[DVec3; 3]>> {
    let (u, v) = plane.normal.any_orthonormal_pair();
    let origin = edges[0][0];
    let mut map = HashMap::new();
    let mut points = Vec::new();
    let mut segments = Vec::new();
    let mut degree = Vec::new();
    for [a, b] in edges {
        let [a, b] = [a, b].map(|p| {
            let d = p - origin;
            let point = Point2::new(u.dot(d), v.dot(d));
            let key = [(point.x / eps).round() as i64, (point.y / eps).round() as i64];
            *map.entry(key).or_insert_with(|| {
                points.push(point);
                degree.push(0usize);
                points.len() - 1
            })
        });
        if a == b {
            continue;
        }
        degree[a] += 1;
        degree[b] += 1;
        segments.push([a, b]);
    }
    // A cut through a sheet is an open edge. Leave it open rather than
    // inventing solid volume between unrelated pieces of the source.
    if points.len() < 3 || degree.iter().any(|n| n % 2 == 1) {
        return None;
    }
    let mut conflict = false;
    let cdt = Cdt::<Point2<f64>>::try_bulk_load_cdt(points, segments, |_| conflict = true).ok()?;
    if conflict {
        return None;
    }
    let mut adjacency = vec![Vec::new(); cdt.num_all_faces()];
    for edge in cdt.undirected_edges() {
        let half = edge.as_directed();
        let a = half.face().index();
        let b = half.rev().face().index();
        let toggles = edge.is_constraint_edge();
        adjacency[a].push((b, toggles));
        adjacency[b].push((a, toggles));
    }
    // Flood the dual graph from the outer face. Each contour switches
    // between solid and empty, keeping the centre of a pipe empty.
    let mut parity = vec![None; adjacency.len()];
    parity[0] = Some(false);
    let mut queue = VecDeque::from([0]);
    while let Some(face) = queue.pop_front() {
        let inside = parity[face]?;
        for &(neighbor, toggle) in &adjacency[face] {
            let expected = inside ^ toggle;
            if let Some(prev) = parity[neighbor] {
                if prev != expected {
                    return None;
                }
            } else {
                parity[neighbor] = Some(expected);
                queue.push_back(neighbor);
            }
        }
    }
    Some(
        cdt.inner_faces()
            .filter(|f| parity[f.index()] == Some(true))
            .map(|face| {
                let mut p = face.positions().map(|p| origin + u * p.x + v * p.y);
                if (p[1] - p[0]).cross(p[2] - p[0]).dot(plane.normal) < 0. {
                    p.swap(1, 2);
                }
                p
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn section_respects_holes_and_open_silhouettes() {
        let square = |s: f64| {
            let p = [[-s, -s], [s, -s], [s, s], [-s, s]].map(|[x, y]| DVec3::new(x, y, 0.));
            (0..4).map(move |i| [p[i], p[(i + 1) % 4]])
        };
        let p = Plane::through(DVec3::ZERO, DVec3::Z);
        let annulus = fill(square(2.).chain(square(1.)).collect(), p, 1e-10).unwrap();
        let area = annulus.iter().map(|[a, b, c]| (*b - *a).cross(*c - *a).z * 0.5).sum::<f64>();
        assert!((area - 12.).abs() < 1e-8);
        assert!(fill(square(1.).take(3).collect(), p, 1e-10).is_none());
    }
}
