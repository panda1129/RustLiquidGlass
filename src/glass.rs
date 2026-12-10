//! Standalone state and geometry for the glass tab bar.

mod animation;

use animation::{Spring, VelocityTracker};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub density: f32,
    pub center_y: f32,
    pub tab_width: f32,
    pub count: usize,
    pub rtl: bool,
    pub dark: bool,
}

impl Layout {
    pub fn new(
        width: u32,
        height: u32,
        density: f32,
        bottom: f32,
        count: usize,
        rtl: bool,
    ) -> Self {
        assert!(count > 0);
        let density = density.max(0.5).min(width as f32 / 160.0).max(0.05);
        Self {
            width: width as f32,
            height: height as f32,
            density,
            center_y: (height as f32 * 0.5 + 48.0 * density)
                .min(bottom.min(height as f32) - 40.0 * density)
                .max(32.0 * density),
            tab_width: (width as f32 - 80.0 * density) / count as f32,
            count,
            rtl,
            dark: false,
        }
    }

    fn index_at(self, x: f32) -> f32 {
        let x = if self.rtl { self.width - x } else { x };
        (x - 40.0 * self.density) / self.tab_width - 0.5
    }

    fn hit(self, x: f32, y: f32) -> bool {
        x >= 32.0 * self.density
            && x <= self.width - 32.0 * self.density
            && (y - self.center_y).abs() <= 38.0 * self.density
    }

    pub fn lens_bounds(self) -> [f32; 4] {
        let top = (self.center_y - 88.0 * self.density).max(0.0).floor();
        let bottom = (self.center_y + 88.0 * self.density)
            .min(self.height)
            .ceil();
        [0.0, top, self.width, (bottom - top).max(1.0)]
    }
}

const PRESSED_SCALE: f32 = 78.0 / 56.0;

struct Pointer {
    id: i32,
    start: [f32; 2],
    last: [f32; 2],
    tab: usize,
    on_slider: bool,
    tap: bool,
}

pub struct Tabs {
    selected: usize,
    position: Spring,
    press: Spring,
    scale_x: Spring,
    scale_y: Spring,
    offset: Spring,
    lighting: Spring,
    light_origin: Option<[f32; 2]>,
    velocity: Spring,
    velocity_tracker: VelocityTracker,
    pointer: Option<Pointer>,
    range: f32,
    panel_width: f32,
    sample_time_ms: i64,
    preview_time_ns: u64,
    track_position: bool,
    release_pending: bool,
    responsive: bool,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub index: f32,
    pub press: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub panel_offset_dp: f32,
    pub lighting: f32,
    pub light_origin: Option<[f32; 2]>,
}

impl Tabs {
    pub fn new(selected: usize) -> Self {
        Self::with_responsive_motion(selected, false)
    }

    pub fn with_responsive_motion(selected: usize, responsive: bool) -> Self {
        let (position, press, scale, scale_damping_x, scale_damping_y) = if responsive {
            (1440.0, 1200.0, 510.0, 0.78, 0.82)
        } else {
            (1000.0, 1000.0, 250.0, 0.6, 0.7)
        };
        Self {
            selected,
            position: Spring::new(selected as f32, position, 1.0, 0.001),
            press: Spring::new(0.0, press, 1.0, 0.001),
            scale_x: Spring::new(1.0, scale, scale_damping_x, 0.001),
            scale_y: Spring::new(1.0, scale, scale_damping_y, 0.001),
            offset: Spring::new(0.0, 300.0, 1.0, 0.5),
            lighting: Spring::new(0.0, 300.0, 0.5, 0.001),
            light_origin: None,
            velocity: Spring::new(0.0, 300.0, 0.5, 0.01),
            velocity_tracker: VelocityTracker::default(),
            pointer: None,
            range: 0.0,
            panel_width: 1.0,
            sample_time_ms: 0,
            preview_time_ns: 0,
            track_position: false,
            release_pending: false,
            responsive,
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn select(&mut self, layout: Layout, index: usize) {
        let index = index.min(layout.count - 1);
        if self.selected == index && self.position.target == index as f32 {
            return;
        }
        self.range = (layout.count - 1) as f32;
        self.animate_to_tab(index);
    }

    fn press(&mut self) {
        self.velocity_tracker.reset();
        self.press.animate_to(1.0);
        self.scale_x.animate_to(PRESSED_SCALE);
        self.scale_y.animate_to(PRESSED_SCALE);
    }

    fn move_to(&mut self, index: f32) {
        self.track_position = true;
        if self.position.animate_to(index) {
            self.sample_velocity();
        }
    }

    fn sample_velocity(&mut self) {
        let speed = self
            .velocity_tracker
            .sample(self.sample_time_ms, self.position.value);
        self.velocity.animate_to(if self.range > 0.0 {
            speed / self.range
        } else {
            0.0
        });
    }

    pub fn down(&mut self, layout: Layout, id: i32, x: f32, y: f32) -> bool {
        let local_x = x - self.panel_offset_dp() * layout.density;
        if self.pointer.is_some() || !layout.hit(local_x, y) {
            return false;
        }
        self.range = (layout.count - 1) as f32;
        self.panel_width = layout.width - 72.0 * layout.density;
        let index = layout.index_at(local_x);
        let on_slider = (index - self.position.value).abs() <= 0.5
            && (y - layout.center_y).abs() <= 28.0 * layout.density;
        self.pointer = Some(Pointer {
            id,
            start: [x, y],
            last: [x, y],
            tab: index.round().clamp(0.0, self.range) as usize,
            on_slider,
            tap: true,
        });
        if on_slider {
            if self.responsive {
                self.release_pending = false;
                if !self.track_position {
                    // A fresh grip anchors the visible capsule and arrests the old snap.
                    self.position
                        .snap(self.position.value.clamp(0.0, self.range));
                }
            }
            self.lighting.animate_to(1.0);
            self.light_origin = Some([x, y]);
            self.press();
            // The first onDrag call carries Offset.Zero.
            self.move_to(self.position.target);
            self.offset.snap(self.offset.value);
        }
        true
    }

    pub fn drag(&mut self, layout: Layout, id: i32, x: f32, y: f32) -> bool {
        let Some(pointer) = self.pointer.as_mut().filter(|p| p.id == id) else {
            return false;
        };
        if pointer.last == [x, y] {
            return false;
        }
        let dx = x - pointer.last[0];
        pointer.last = [x, y];
        pointer.tap &= (x - pointer.start[0]).hypot(y - pointer.start[1]) <= 8.0 * layout.density;
        if pointer.on_slider {
            self.light_origin = Some([x, y]);
            let direction = if layout.rtl { -1.0 } else { 1.0 };
            let target =
                (self.position.target + dx / layout.tab_width * direction).clamp(0.0, self.range);
            self.move_to(target);
            self.offset.snap(self.offset.value + dx);
        }
        true
    }

    #[cfg(any(test, target_os = "android"))]
    pub(crate) fn hand_off(&mut self, id: i32, next_id: i32, x: f32, y: f32) -> bool {
        let Some(pointer) = self.pointer.as_mut().filter(|p| p.id == id && p.on_slider) else {
            return false;
        };
        pointer.id = next_id;
        pointer.last = [x, y];
        self.light_origin = Some([x, y]);
        true
    }

    pub fn up(&mut self, layout: Layout, id: i32, x: f32) -> Option<usize> {
        if self.pointer.as_ref().is_none_or(|pointer| pointer.id != id) {
            return None;
        }
        let pointer = self.pointer.take().expect("pointer ID was checked");
        if pointer.on_slider {
            self.release_slider();
            Some(self.selected)
        } else if pointer.tap && (x - pointer.start[0]).abs() <= 8.0 * layout.density {
            self.select(layout, pointer.tab);
            Some(self.selected)
        } else {
            None
        }
    }

    pub fn release(&mut self) {
        if self.pointer.take().is_some_and(|pointer| pointer.on_slider) {
            self.release_slider();
        }
    }

    fn release_slider(&mut self) {
        self.lighting.animate_to(0.0);
        self.animate_to_tab(self.position.target.round() as usize);
        self.offset.animate_to(0.0);
    }

    fn animate_to_tab(&mut self, index: usize) {
        self.selected = index;
        self.press();
        self.track_position = false;
        self.position.animate_to(index as f32);
        if self.velocity.value != 0.0 {
            self.velocity.animate_to(0.0);
        }
        self.release_pending = true;
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.preview_time_ns += (f64::from(dt) * 1e9).round() as u64;
        self.step_at(
            self.preview_time_ns,
            (self.preview_time_ns / 1_000_000) as i64,
        )
    }

    #[cfg(target_os = "android")]
    pub(crate) fn set_sample_time(&mut self, sample_time_ms: i64) {
        self.sample_time_ms = sample_time_ms;
    }

    pub(crate) fn step_at(&mut self, frame_ns: u64, sample_time_ms: i64) -> bool {
        self.sample_time_ms = sample_time_ms;
        let animating = self.press.step(frame_ns)
            | self.scale_x.step(frame_ns)
            | self.scale_y.step(frame_ns)
            | self.offset.step(frame_ns)
            | self.lighting.step(frame_ns)
            | self.velocity.step(frame_ns);
        let position_sampled = self.position.step(frame_ns);
        if position_sampled && self.track_position {
            self.sample_velocity();
        }
        let release_threshold = if self.responsive { 0.05 } else { 0.025 };
        if self.release_pending
            && (self.position.value == self.position.target
                || (self.position.value - self.position.target).abs()
                    < self.range * release_threshold)
        {
            // Release observes the position after awaitFrame (or its first
            // subsequent sample inside the threshold).
            self.press.animate_to(0.0);
            self.scale_x.animate_to(1.0);
            self.scale_y.animate_to(1.0);
            self.release_pending = false;
            return true;
        }
        position_sampled || animating || self.release_pending
    }

    fn panel_offset_dp(&self) -> f32 {
        let fraction = (self.offset.value / self.panel_width).clamp(-1.0, 1.0);
        if fraction == 0.0 || fraction.abs() == 1.0 {
            return 4.0 * fraction;
        }
        // Invert the x coordinate of Compose's cubic EaseOut (0, 0, .58, 1).
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..24 {
            let t = (lo + hi) * 0.5;
            let x = t * t * (1.74 * (1.0 - t) + t);
            if x < fraction.abs() {
                lo = t;
            } else {
                hi = t;
            }
        }
        let t = (lo + hi) * 0.5;
        4.0 * fraction.signum() * t * t * (3.0 - 2.0 * t)
    }

    pub fn frame(&self) -> Frame {
        let velocity = self.velocity.value / 10.0;
        Frame {
            index: self.position.value,
            press: self.press.value,
            scale_x: self.scale_x.value / (1.0 - (velocity * 0.75).clamp(-0.2, 0.2)),
            scale_y: self.scale_y.value * (1.0 - (velocity * 0.25).clamp(-0.2, 0.2)),
            panel_offset_dp: self.panel_offset_dp(),
            lighting: self.lighting.value.max(0.0),
            light_origin: self.light_origin,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        Layout::new(400, 800, 1.0, 800.0, 4, false)
    }

    #[test]
    fn release_uses_target_and_ignores_up_position() {
        let l = layout();
        let mut tabs = Tabs::new(0);
        assert!(!tabs.down(l, 1, 60.0, 100.0));
        assert!(tabs.down(l, 1, 80.0, l.center_y));
        assert!(!tabs.drag(l, 99, 390.0, l.center_y));
        assert!(tabs.drag(l, 1, 220.0, l.center_y));
        assert_eq!(tabs.up(l, 1, 700.0), Some(2));
        assert_eq!(tabs.frame().index, 0.0);
        for _ in 0..120 {
            tabs.step(1.0 / 120.0);
        }
        assert_eq!(tabs.frame().index, 2.0);
        assert_eq!(tabs.frame().press, 0.0);
        assert_eq!(tabs.frame().scale_x, 1.0);
        assert_eq!(tabs.frame().scale_y, 1.0);
    }

    #[test]
    fn cancellation_commits_target_and_remaining_finger_can_continue() {
        let l = layout();
        let mut tabs = Tabs::new(0);
        assert!(tabs.down(l, 1, 80.0, l.center_y));
        assert!(tabs.drag(l, 1, 160.0, l.center_y));
        assert!(tabs.hand_off(1, 2, 300.0, l.center_y));
        assert!(!tabs.drag(l, 1, 320.0, l.center_y));
        assert!(tabs.drag(l, 2, 380.0, l.center_y));
        tabs.release();
        assert_eq!(tabs.selected(), 2);
    }

    #[test]
    fn rtl_and_one_tab_have_valid_targets() {
        let l = Layout::new(400, 800, 1.0, 800.0, 4, true);
        let mut tabs = Tabs::new(0);
        assert!(tabs.down(l, 1, 320.0, l.center_y));
        assert!(tabs.drag(l, 1, 60.0, l.center_y));
        assert_eq!(tabs.up(l, 1, 60.0), Some(3));
        let l = Layout::new(400, 800, 1.0, 800.0, 1, false);
        tabs.select(l, 0);
        assert!(tabs.down(l, 1, 200.0, l.center_y));
        assert_eq!(tabs.up(l, 1, 350.0), Some(0));
    }

    #[test]
    fn clamping_at_endpoint_keeps_no_debt_when_drag_reverses() {
        let l = layout();
        let mut tabs = Tabs::new(0);
        assert!(tabs.down(l, 1, 80.0, l.center_y));
        assert!(tabs.drag(l, 1, 0.0, l.center_y));
        assert_eq!(tabs.position.target, 0.0);
        assert!(tabs.drag(l, 1, 10.0, l.center_y));
        assert_eq!(tabs.position.target, 0.125);
    }

    #[test]
    fn regrab_holds_the_moving_slider_until_the_new_finger_lifts() {
        let l = layout();
        let mut tabs = Tabs::with_responsive_motion(0, true);
        assert!(tabs.down(l, 1, 80.0, l.center_y));
        assert!(tabs.drag(l, 1, 320.0, l.center_y));
        assert_eq!(tabs.up(l, 1, 320.0), Some(3));
        for _ in 0..5 {
            tabs.step(1.0 / 60.0);
        }
        assert!(tabs.release_pending);
        let before = tabs.frame();
        assert!((0.0..2.5).contains(&before.index));
        let x = 80.0 + before.index * l.tab_width + before.panel_offset_dp * l.density;
        assert!(tabs.down(l, 2, x, l.center_y));
        assert!((tabs.frame().index - before.index).abs() < 0.001);
        for _ in 0..30 {
            tabs.step(1.0 / 60.0);
            assert!((tabs.frame().index - before.index).abs() < 0.001);
        }
        assert_eq!(tabs.frame().press, 1.0);
        assert!(tabs.drag(l, 2, x - l.tab_width, l.center_y));
        let selected = tabs.up(l, 2, x - l.tab_width).unwrap();
        for _ in 0..60 {
            tabs.step(1.0 / 60.0);
        }
        assert_eq!(tabs.frame().index, selected as f32);
        assert_eq!(tabs.frame().press, 0.0);
    }

    #[test]
    fn matches_compose_motion_trace() {
        let l = layout();
        let mut tabs = Tabs::new(0);
        let mut previous_case = "";
        for line in include_str!("glass/fixtures/compose-motion.csv")
            .lines()
            .skip(1)
        {
            let columns: Vec<_> = line.split(',').collect();
            let case = columns[0];
            if case != previous_case {
                tabs = Tabs::new(columns[1].parse().unwrap());
                previous_case = case;
            }
            let time_ns: u64 = columns[2].parse().unwrap();
            let time_ms = (time_ns / 1_000_000) as i64;
            let x: f32 = columns[4].parse().unwrap();
            tabs.sample_time_ms = time_ms - 3;
            match columns[3] {
                "down" => assert!(tabs.down(l, 1, x, l.center_y)),
                "move" => assert!(tabs.drag(l, 1, x, l.center_y)),
                "up" => assert!(tabs.up(l, 1, x).is_some()),
                "cancel" => tabs.release(),
                "select" => tabs.select(l, x as usize),
                "-" => {}
                action => panic!("unexpected action {action}"),
            }
            tabs.step_at(time_ns, time_ms);
            let frame = tabs.frame();
            let values = [
                frame.index,
                frame.press,
                frame.scale_x,
                frame.scale_y,
                frame.panel_offset_dp,
                frame.lighting,
            ];
            for (column, (actual, expected)) in values.into_iter().zip(&columns[5..11]).enumerate()
            {
                let expected: f32 = expected.parse().unwrap();
                assert!(
                    (actual - expected).abs() < 0.0001,
                    "{case} at {time_ns} ns column {column}: expected {expected}, got {actual}"
                );
            }
            assert_eq!(tabs.selected(), columns[11].parse::<usize>().unwrap());
        }
    }

    #[test]
    fn responsive_motion_tracks_closer_and_finishes_at_the_same_tabs() {
        let l = layout();
        for (hz, label) in [(60, "right-60"), (120, "right-120")] {
            let mut reference = Tabs::new(0);
            let mut candidate = Tabs::with_responsive_motion(0, true);
            let mut lag = [0.0f32; 2];
            let mut motion_end = [None; 2];
            let mut moves = 0;
            let mut released_at = 0;
            for line in include_str!("glass/fixtures/compose-motion.csv")
                .lines()
                .skip(1)
            {
                let columns: Vec<_> = line.split(',').collect();
                if columns[0] != label {
                    continue;
                }
                let time: u64 = columns[2].parse().unwrap();
                let time_ms = (time / 1_000_000) as i64;
                let x: f32 = columns[4].parse().unwrap();
                if columns[3] == "move" {
                    moves += 1;
                } else if columns[3] == "up" {
                    released_at = time;
                }
                for (i, tabs) in [&mut reference, &mut candidate].into_iter().enumerate() {
                    tabs.sample_time_ms = time_ms - 3;
                    match columns[3] {
                        "down" => assert!(tabs.down(l, 1, x, l.center_y)),
                        "move" => assert!(tabs.drag(l, 1, x, l.center_y)),
                        "up" => assert!(tabs.up(l, 1, x).is_some()),
                        "-" => {}
                        action => panic!("unexpected action {action}"),
                    }
                    tabs.step_at(time, time_ms);
                    let frame = tabs.frame();
                    if columns[3] == "move" {
                        lag[i] += (l.index_at(x).clamp(0.0, 3.0) - frame.index).abs() * l.tab_width;
                    }
                    if released_at != 0
                        && (frame.index - tabs.selected() as f32).abs() < 0.01
                        && frame.press < 0.05
                        && (frame.scale_x - 1.0).abs() < 0.05
                        && (frame.scale_y - 1.0).abs() < 0.05
                    {
                        motion_end[i].get_or_insert(time - released_at);
                    }
                }
                assert_eq!(reference.selected(), candidate.selected());
            }
            let tail = motion_end.map(|time| time.unwrap() as f64 / 1e6);
            println!(
                "{hz} Hz: mean tracking gap (dp) {:?}, release (ms) {tail:?}",
                lag.map(|value| value / moves as f32)
            );
            assert!(lag[1] < lag[0] && tail[1] < tail[0]);
        }
    }
}
