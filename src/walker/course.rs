//! Centripetal path sampling with a distance table. The phase of a step
//! is measured in metres. Tightly spaced waypoints never change cadence.
use super::*;
use glam::Mat2;

const SUBDIVISIONS: usize = 24;

#[derive(Clone, Copy, Debug)]
pub struct Station {
    pub distance: f32,
    pub point: Vec2,
    pub forward: Vec2,
}

/// World XZ samples, heading and accumulated distance along the path.
pub struct Course {
    pub samples: Vec<Station>,
    pub length: f32,
    pub closed: bool,
    pub scale: f32,
    pub floor: f32,
}

fn unit(v: Vec2, fallback: Vec2) -> Vec2 {
    v.try_normalize().unwrap_or(fallback)
}

impl Course {
    pub fn build(home: Mat4, walk: &Walker) -> Self {
        let scale = home.x_axis.truncate().length().max(0.0001);
        let origin = home.w_axis.xz();
        let forward = unit(-home.z_axis.xz(), Vec2::NEG_Y);
        let basis = Mat2::from_cols(forward.perp(), -forward) * scale;
        let mut path = vec![origin];
        for &p in &walk.route {
            let p = origin + basis * p;
            if path.last().unwrap().distance_squared(p) > 1e-6 {
                path.push(p);
            }
        }
        if walk.closed && path.len() > 2 && path.last().unwrap().distance_squared(origin) <= 1e-6 {
            path.pop();
        }
        let count = path.len();
        let closed = walk.closed && count >= 3;
        let mut samples = Vec::with_capacity(count * SUBDIVISIONS + 1);
        let mut length = 0.;
        if count == 1 {
            samples.push(Station { distance: 0., point: origin, forward });
        } else {
            // Estimate a tangent in centripetal parameter space. Mirror the
            // neighbouring chord at each open endpoint to avoid a dead patch.
            let point = |i: isize| {
                if closed {
                    path[i.rem_euclid(count as isize) as usize]
                } else if i < 0 {
                    2. * path[0] - path[1]
                } else if i >= count as isize {
                    2. * path[count - 1] - path[count - 2]
                } else {
                    path[i as usize]
                }
            };
            let tangent = |i: isize| {
                let (a, b, c) = (point(i - 1), point(i), point(i + 1));
                let da = (b - a).length().sqrt().max(0.001);
                let db = (c - b).length().sqrt().max(0.001);
                (b - a) / da - (c - a) / (da + db) + (c - b) / db
            };
            let mut previous = origin;
            for k in 0..(count - usize::from(!closed)) {
                let i = k as isize;
                let (a, b) = (point(i), point(i + 1));
                let chord = (b - a).length().sqrt();
                let (u, v) = (tangent(i) * chord, tangent(i + 1) * chord);
                for j in usize::from(k > 0)..=SUBDIVISIONS {
                    let t = j as f32 / SUBDIVISIONS as f32;
                    let s = 1. - t;
                    let p = a.lerp(b, t * t * (3. - 2. * t)) + t * s * (s * u - t * v);
                    let d = 6. * t * s * (b - a) + (1. - 3. * t) * s * u + (3. * t - 2.) * t * v;
                    length += p.distance(previous);
                    previous = p;
                    samples.push(Station {
                        distance: length,
                        point: p,
                        forward: unit(d, unit(b - a, forward)),
                    });
                }
            }
        }
        Self { samples, length, closed, scale, floor: home.w_axis.y }
    }

    pub fn at(&self, distance: f32) -> Station {
        if self.length < 1e-5 {
            return self.samples[0];
        }
        let d = if self.closed { distance.rem_euclid(self.length) } else { distance.clamp(0., self.length) };
        let index = self.samples.partition_point(|p| p.distance < d);
        if index == 0 {
            return self.samples[0];
        }
        let a = self.samples[index - 1];
        let b = self.samples[index.min(self.samples.len() - 1)];
        let t = ((d - a.distance) / (b.distance - a.distance).max(1e-6)).clamp(0., 1.);
        Station {
            distance: d,
            point: a.point.lerp(b.point, t),
            forward: unit(a.forward.lerp(b.forward, t), b.forward),
        }
    }

    pub fn stride(&self, walk: &Walker) -> f32 {
        let nominal = walk.stride.max(0.02) * self.scale;
        // Fit a whole number of cycles on the course. Both ends of a
        // non-looping take can then settle into a supported pose.
        if self.length > 1e-4 { self.length / (self.length / nominal).round().max(1.) } else { nominal }
    }

    fn ramp(&self, walk: &Walker) -> f32 {
        if self.closed { 0. } else { walk.ramp.clamp(0., self.length / walk.speed.max(0.01)) }
    }
    pub fn duration(&self, walk: &Walker) -> f32 {
        self.length / walk.speed.max(0.01) + self.ramp(walk)
    }
    /// Invert the exact acceleration, cruise and braking spans.
    pub fn time_at(&self, walk: &Walker, distance: f32) -> f32 {
        let speed = walk.speed.max(0.01);
        if self.closed {
            return distance / speed;
        }
        let d = distance.clamp(0., self.length);
        let r = self.ramp(walk);
        if d < r * speed * 0.5 {
            (2. * d * r / speed).sqrt()
        } else if self.length - d < r * speed * 0.5 {
            self.duration(walk) - (2. * (self.length - d) * r / speed).sqrt()
        } else {
            d / speed + r * 0.5
        }
    }
    pub fn distance(&self, walk: &Walker, time: f32) -> f32 {
        let v = walk.speed.max(0.01);
        let end = self.duration(walk);
        if end <= 0. {
            return 0.;
        }
        if self.closed {
            return time.rem_euclid(end) * v;
        }
        let t = time.clamp(0., end);
        let ramp = self.ramp(walk);
        if t < ramp {
            v * t * t * 0.5 / ramp
        } else if end - t < ramp {
            self.length - v * (end - t).powi(2) * 0.5 / ramp
        } else {
            v * (t - 0.5 * ramp)
        }
    }
}
