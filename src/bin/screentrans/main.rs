#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod desktop;

#[cfg(windows)]
fn main() {
    desktop::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("ScreenTrans requires Windows 10 or later.");
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[cfg(any(windows, test))]
impl Area {
    // Monitor bounds and pointer positions use signed physical screen coordinates.
    fn select(self, start: (i32, i32), end: (i32, i32)) -> Option<Self> {
        let (x, y) = start;
        let u = end.0.clamp(self.x, self.x + self.w - 1);
        let v = end.1.clamp(self.y, self.y + self.h - 1);
        if x == u || y == v {
            return None;
        }
        Some(Self {
            x: x.min(u),
            y: y.min(v),
            w: (u - x).abs() + 1,
            h: (v - y).abs() + 1,
        })
    }

    fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = (self.x + self.w).min(other.x + other.w) - x;
        let h = (self.y + self.h).min(other.y + other.h) - y;
        (w > 0 && h > 0).then_some(Self { x, y, w, h })
    }

    fn border(self) -> Self {
        Self {
            x: self.x - 1,
            y: self.y - 1,
            w: self.w + 2,
            h: self.h + 2,
        }
    }

    // Split into at most four strips, excluding the unchanged bright interior.
    fn outside(self, other: Option<Self>, mut emit: impl FnMut(Self)) {
        let Some(i) = other.and_then(|a| self.intersection(a)) else {
            emit(self);
            return;
        };
        let bottom = i.y + i.h;
        let right = i.x + i.w;
        for strip in [
            Self {
                h: i.y - self.y,
                ..self
            },
            Self {
                y: bottom,
                h: self.y + self.h - bottom,
                ..self
            },
            Self {
                x: self.x,
                w: i.x - self.x,
                ..i
            },
            Self {
                x: right,
                w: self.x + self.w - right,
                ..i
            },
        ] {
            if strip.w > 0 && strip.h > 0 {
                emit(strip)
            }
        }
    }

    fn local(self, desktop: Self) -> Self {
        Self {
            x: self.x - desktop.x,
            y: self.y - desktop.y,
            ..self
        }
    }
}

#[test]
fn reverse_drag_on_left_monitor() {
    let screen = Area {
        x: -1920,
        y: -180,
        w: 1920,
        h: 1080,
    };
    let region = screen.select((-1, 899), (-3000, -300)).unwrap();
    assert_eq!(region, screen);
    assert_eq!(
        region.local(screen),
        Area {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080
        }
    );
}

#[test]
fn clip_at_monitor_boundary_and_ignore_clicks() {
    let screen = Area {
        x: 0,
        y: 0,
        w: 1280,
        h: 1024,
    };
    assert_eq!(screen.select((10, 10), (10, 10)), None);
    assert_eq!(
        screen.select((10, 10), (-10, 60)),
        Some(Area {
            x: 0,
            y: 10,
            w: 11,
            h: 51
        })
    );
}

#[test]
fn moving_one_edge_does_not_redraw_the_interior() {
    let a = Area {
        x: 20,
        y: 20,
        w: 3000,
        h: 1800,
    };
    let b = Area { w: 3001, ..a };
    let mut pixels = 0;
    for (old, new) in [(a, b), (b, a)] {
        old.border().outside(Some(new), |strip| {
            assert!(strip.intersection(a).is_none());
            pixels += strip.w * strip.h;
        });
    }
    assert!(pixels < 25_000);
}

#[test]
fn strips_cover_only_the_difference() {
    let r = Area {
        x: 0,
        y: 0,
        w: 8,
        h: 6,
    };
    for x in -5..10 {
        for y in -4..8 {
            let other = Area { x, y, w: 5, h: 4 };
            let mut strips = Vec::new();
            r.outside(Some(other), |s| strips.push(s));
            for x in 0..8 {
                for y in 0..6 {
                    let p = Area { x, y, w: 1, h: 1 };
                    assert_eq!(
                        strips
                            .iter()
                            .filter(|s| s.intersection(p).is_some())
                            .count(),
                        usize::from(p.intersection(other).is_none())
                    );
                }
            }
        }
    }
}
