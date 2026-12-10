//! Compose spring timing and LSQ2 velocity sampling used by the original tabs.
//! Adapted from AndroidX (Copyright 2020 The Android Open Source Project, Apache-2.0).

use std::collections::VecDeque;

#[derive(Clone, Copy)]
pub(super) struct SpringSpec {
    frequency: f64,
    damping: f64,
    threshold: f32,
}

impl SpringSpec {
    pub(super) fn new(stiffness: f64, damping: f32, threshold: f32) -> Self {
        Self {
            frequency: stiffness.sqrt(),
            damping: f64::from(damping),
            threshold,
        }
    }

    fn duration_ms(self, displacement: f32, velocity: f32) -> u64 {
        if displacement == 0.0 && velocity == 0.0 {
            return 0;
        }
        let r = -self.frequency * self.damping;
        let p = f64::from(displacement / self.threshold).abs();
        let v = f64::from(velocity / self.threshold) * if displacement < 0.0 { -1.0 } else { 1.0 };
        let slope = v - r * p;
        let seconds = if self.damping < 1.0 {
            let angular = self.frequency * (1.0 - self.damping * self.damping).sqrt();
            (1.0 / p.hypot(slope / angular)).ln() / r
        } else {
            // Compose estimates the final crossing of the visibility threshold.
            let t1 = (1.0 / p).ln() / r;
            let guess = (1.0 / slope.abs()).ln();
            let mut t2 = guess;
            for _ in 0..6 {
                t2 = guess - (t2 / r).abs().ln();
            }
            t2 /= r;
            let mut time = if !t1.is_finite() {
                t2
            } else if !t2.is_finite() {
                t1
            } else {
                t1.max(t2)
            };
            let turning_point = -(r * p + slope) / (r * slope);
            let signed_threshold = if turning_point.is_nan() || turning_point <= 0.0 {
                -1.0
            } else if -((p + slope * turning_point) * (r * turning_point).exp()) < 1.0 {
                if slope < 0.0 && p > 0.0 {
                    time = 0.0;
                }
                -1.0
            } else {
                time = -(2.0 / r) - p / slope;
                1.0
            };
            for _ in 0..100 {
                let envelope = (r * time).exp();
                let value = (p + slope * time) * envelope;
                let derivative = (slope * (r * time + 1.0) + p * r) * envelope;
                let change = (value + signed_threshold) / derivative;
                time -= change;
                if change.abs() <= 0.001 || !time.is_finite() {
                    break;
                }
            }
            time
        };
        (seconds * 1000.0) as u64
    }

    fn sample(self, displacement: f32, velocity: f32, time_ms: u64) -> (f64, f32) {
        let t = time_ms as f64 / 1000.0;
        let r = -self.frequency * self.damping;
        let p = f64::from(displacement);
        let slope = f64::from(velocity) - r * p;
        let envelope = (r * t).exp();
        let (position, derivative) = if self.damping == 1.0 {
            (p + slope * t, slope)
        } else {
            let angular = self.frequency * (1.0 - self.damping * self.damping).sqrt();
            let (sin, cos) = (angular * t).sin_cos();
            (
                p * cos + slope / angular * sin,
                -p * angular * sin + slope * cos,
            )
        };
        (
            position * envelope,
            ((derivative + r * position) * envelope) as f32,
        )
    }
}

struct Run {
    displacement: f32,
    initial_velocity: f32,
    duration_ms: u64,
    start_ns: Option<u64>,
}

pub(super) struct Spring {
    pub(super) value: f32,
    pub(super) target: f32,
    velocity: f32,
    last_frame_ns: Option<u64>,
    spec: SpringSpec,
    run: Option<Run>,
}

impl Spring {
    pub(super) fn new(value: f32, stiffness: f64, damping: f32, threshold: f32) -> Self {
        Self {
            value,
            target: value,
            velocity: 0.0,
            last_frame_ns: None,
            spec: SpringSpec::new(stiffness, damping, threshold),
            run: None,
        }
    }

    pub(super) fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
        self.last_frame_ns = None;
        self.run = None;
    }

    // Animatable inherits the last frame time and instantaneous velocity on
    // interruption. A new animation at rest waits for the next display frame.
    pub(super) fn animate_to(&mut self, target: f32) -> bool {
        let displacement = self.value - target;
        self.target = target;
        self.run = Some(Run {
            displacement,
            initial_velocity: self.velocity,
            duration_ms: self.spec.duration_ms(displacement, self.velocity),
            start_ns: self.last_frame_ns,
        });
        self.last_frame_ns.is_some_and(|time| self.step(time))
    }

    // Returns whether the animation callback ran, including the final frame.
    pub(super) fn step(&mut self, frame_ns: u64) -> bool {
        let Some(run) = self.run.as_mut() else {
            return false;
        };
        let elapsed_ms = frame_ns.saturating_sub(*run.start_ns.get_or_insert(frame_ns)) / 1_000_000;
        if elapsed_ms >= run.duration_ms {
            self.snap(self.target);
        } else {
            let (displacement, velocity) =
                self.spec
                    .sample(run.displacement, run.initial_velocity, elapsed_ms);
            self.value = (f64::from(self.target) + displacement) as f32;
            self.velocity = velocity;
            self.last_frame_ns = Some(frame_ns);
        }
        true
    }
}

const HISTORY_SIZE: usize = 20;

#[derive(Default)]
pub(super) struct VelocityTracker(VecDeque<(i64, f32)>);

impl VelocityTracker {
    pub(super) fn reset(&mut self) {
        self.0.clear();
    }

    pub(super) fn sample(&mut self, now_ms: i64, position: f32) -> f32 {
        if self.0.len() == HISTORY_SIZE {
            self.0.pop_front();
        }
        self.0.push_back((now_ms, position));
        let mut time = [0.0; HISTORY_SIZE];
        let mut values = [0.0; HISTORY_SIZE];
        let mut count = 0;
        let mut previous_ms = now_ms;
        for &(sample_ms, value) in self.0.iter().rev() {
            let age = now_ms - sample_ms;
            if age > 100 || previous_ms.abs_diff(sample_ms) > 40 {
                break;
            }
            time[count] = -age as f32;
            values[count] = value;
            count += 1;
            previous_ms = sample_ms;
        }
        if count < 3 {
            return 0.0;
        }

        // LSQ2: QR decomposition of the constant, linear and quadratic terms
        // in newest-first order. The linear coefficient is the current slope.
        let dot = |a: &[f32], b: &[f32]| a[..count].iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        let a = [[1.0; HISTORY_SIZE], time, time.map(|t| t * t)];
        let mut q = a;
        for j in 0..q.len() {
            let (basis, remaining) = q.split_at_mut(j);
            let row = &mut remaining[0];
            for vector in basis {
                let projection = dot(row, vector);
                for (sample, component) in row.iter_mut().zip(vector).take(count) {
                    *sample -= projection * *component;
                }
            }
            let inverse_norm = 1.0 / dot(row, row).sqrt().max(1e-6);
            for sample in &mut row[..count] {
                *sample *= inverse_norm;
            }
        }
        let quadratic = dot(&q[2], &values) / dot(&q[2], &a[2]);
        let slope = (dot(&q[1], &values) - dot(&q[1], &a[2]) * quadratic) / dot(&q[1], &a[1]);
        if slope.is_finite() {
            slope * 1000.0
        } else {
            0.0
        }
    }
}
