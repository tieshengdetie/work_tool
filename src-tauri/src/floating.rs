//! All coordinates are physical desktop pixels, including negative screen origins.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f64,
}

impl Screen {
    pub fn key(&self) -> (i32, i32) {
        (self.bounds.x, self.bounds.y)
    }

    pub fn button_size(&self) -> u32 {
        (64.0 * self.scale).round() as u32
    }
}

pub fn cursor_screen(screens: &[Screen], x: f64, y: f64) -> Option<usize> {
    // Half-open bounds give a shared edge to exactly one screen.
    screens
        .iter()
        .position(|s| {
            let b = s.bounds;
            x >= b.x as f64
                && x < b.x as f64 + b.width as f64
                && y >= b.y as f64
                && y < b.y as f64 + b.height as f64
        })
        .or_else(|| {
            screens
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    distance(a.bounds, x, y).total_cmp(&distance(b.bounds, x, y))
                })
                .map(|(i, _)| i)
        })
}

fn distance(b: Rect, x: f64, y: f64) -> f64 {
    (x - x.clamp(b.x as f64, b.x as f64 + b.width as f64)).powi(2)
        + (y - y.clamp(b.y as f64, b.y as f64 + b.height as f64)).powi(2)
}

pub fn window_screen(
    screens: &[Screen],
    window: Rect,
    preferred: Option<(i32, i32)>,
) -> Option<usize> {
    if let Some(index) = screens.iter().position(|s| Some(s.key()) == preferred) {
        return Some(index);
    }
    let overlap = |b: Rect| {
        let width = ((window.x as i64 + window.width as i64).min(b.x as i64 + b.width as i64)
            - (window.x as i64).max(b.x as i64))
        .max(0);
        let height = ((window.y as i64 + window.height as i64).min(b.y as i64 + b.height as i64)
            - (window.y as i64).max(b.y as i64))
        .max(0);
        width * height
    };
    let best = screens
        .iter()
        .enumerate()
        .max_by_key(|(_, s)| overlap(s.bounds));
    if let Some((index, screen)) = best {
        if overlap(screen.bounds) > 0 {
            return Some(index);
        }
    }
    cursor_screen(
        screens,
        window.x as f64 + window.width as f64 / 2.0,
        window.y as f64 + window.height as f64 / 2.0,
    )
}

pub fn drag_position(screen: Screen, cursor: (f64, f64), anchor: (f64, f64)) -> (i32, i32) {
    let size = screen.button_size();
    let area = screen.work;
    let x = (cursor.0 - anchor.0 * size as f64).round() as i32;
    let y = (cursor.1 - anchor.1 * size as f64).round() as i32;
    (
        x.clamp(area.x, area.x + area.width.saturating_sub(size) as i32),
        y.clamp(area.y, area.y + area.height.saturating_sub(size) as i32),
    )
}

pub fn snap_position(screen: Screen, x: i32, y: i32) -> (i32, i32) {
    let size = screen.button_size();
    let area = screen.work;
    (
        if x as i64 + ((size / 2) as i64) < area.x as i64 + (area.width / 2) as i64 {
            area.x
        } else {
            area.x + area.width.saturating_sub(size) as i32
        },
        y.clamp(area.y, area.y + area.height.saturating_sub(size) as i32),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(x: i32, y: i32, width: u32, height: u32, scale: f64) -> Screen {
        let bounds = Rect {
            x,
            y,
            width,
            height,
        };
        Screen {
            bounds,
            work: bounds,
            scale,
        }
    }
    #[test]
    fn approaching_shared_edge_stays_inside_until_cursor_crosses() {
        let screens = [
            screen(0, 0, 1920, 1080, 1.0),
            screen(1920, 0, 2560, 1440, 1.5),
        ];
        assert_eq!(cursor_screen(&screens, 1919.0, 500.0), Some(0));
        assert_eq!(
            drag_position(screens[0], (1919.0, 500.0), (0.1, 0.5)),
            (1856, 468)
        );
        assert_eq!(cursor_screen(&screens, 1920.0, 500.0), Some(1));
        assert_eq!(
            drag_position(screens[1], (1920.0, 500.0), (0.1, 0.5)),
            (1920, 452)
        );
        assert_eq!(snap_position(screens[0], 1856, 468), (1856, 468));
    }
    #[test]
    fn negative_and_stacked_screens_have_unambiguous_boundaries() {
        let screens = [
            screen(-1920, 0, 1920, 1080, 1.0),
            screen(0, 0, 1920, 1080, 1.0),
            screen(0, -1440, 2560, 1440, 2.0),
        ];
        assert_eq!(cursor_screen(&screens, -0.5, 10.0), Some(0));
        assert_eq!(cursor_screen(&screens, 0.0, 10.0), Some(1));
        assert_eq!(cursor_screen(&screens, 500.0, -0.5), Some(2));
        assert_eq!(cursor_screen(&screens, 500.0, 0.0), Some(1));
        assert_eq!(snap_position(screens[0], -1800, -30), (-1920, 0));
        assert_eq!(snap_position(screens[0], -100, 1500), (-64, 1016));
    }
    #[test]
    fn delayed_dpi_moves_keep_selected_screen_and_removal_recovers() {
        let screens = [
            screen(0, 0, 1920, 1080, 1.0),
            screen(1920, 0, 2560, 1440, 1.5),
        ];
        let window = Rect {
            x: 1900,
            y: 500,
            width: 96,
            height: 96,
        };
        assert_eq!(window_screen(&screens, window, Some((0, 0))), Some(0));
        assert_eq!(window_screen(&screens, window, None), Some(1));
        assert_eq!(
            window_screen(&screens[..1], window, Some((1920, 0))),
            Some(0)
        );
        assert_eq!(window_screen(&[], window, None), None);
    }
    #[test]
    fn work_area_and_dpi_keep_entire_button_visible() {
        let mut s = screen(0, 0, 1920, 1080, 1.5);
        s.work.height = 1040;
        assert_eq!(drag_position(s, (1919.0, 1079.0), (0.5, 0.5)), (1824, 944));
        assert_eq!(snap_position(s, 1800, 2000), (1824, 944));
        assert_eq!(cursor_screen(&[s], -3000.0, -3000.0), Some(0));
    }
}
