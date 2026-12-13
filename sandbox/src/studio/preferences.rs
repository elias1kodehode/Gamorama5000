//! Native placement stays with the OS. Only restore bounded logical sizes.
use super::*;
use std::{fs, io::Read};

pub(super) struct Preferences {
    pub path: PathBuf,
    pub size: [u32; 2],
    pub maximized: bool,
    pub scale: f64,
    light: bool,
    inspector: Option<bool>,
    width: f32,
    snap: bool,
    grid: f64,
    degrees: f64,
}
impl Preferences {
    pub fn read() -> Self {
        let path = std::env::var_os("GAMORAMA_STUDIO_PREFS")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
                    .map(|dir| PathBuf::from(dir).join("Gamorama5000/studio.prefs"))
            })
            .unwrap_or_default();
        let mut p = Self {
            path,
            size: [1280, 720],
            maximized: true,
            scale: 1.,
            light: false,
            inspector: None,
            width: 328.,
            snap: false,
            grid: 0.25,
            degrees: 15.,
        };
        let mut text = String::new();
        if let Ok(f) = fs::File::open(&p.path)
            && f.take(513).read_to_string(&mut text).is_ok()
            && text.len() <= 512
        {
            p.parse(&text);
        }
        p
    }
    fn parse(&mut self, text: &str) -> Option<()> {
        let fields: Vec<_> = text.split_whitespace().collect();
        let [
            "v1",
            x,
            y,
            max,
            scale,
            light,
            panel,
            width,
            snap,
            grid,
            degrees,
        ] = fields[..]
        else {
            return None;
        };
        let next = Self {
            path: self.path.clone(),
            size: [x.parse().ok()?, y.parse().ok()?],
            maximized: max.parse().ok()?,
            scale: scale.parse().ok()?,
            light: light.parse().ok()?,
            inspector: if panel == "auto" {
                None
            } else {
                Some(panel.parse().ok()?)
            },
            width: width.parse().ok()?,
            snap: snap.parse().ok()?,
            grid: grid.parse().ok()?,
            degrees: degrees.parse().ok()?,
        };
        if !(640..=3840).contains(&next.size[0])
            || !(480..=2160).contains(&next.size[1])
            || !(0.75..=2.).contains(&next.scale)
            || !(276.0..=2400.).contains(&next.width)
            || ![0.125, 0.25, 0.5, 1.].contains(&next.grid)
            || ![5., 15., 30., 45.].contains(&next.degrees)
        {
            return None;
        }
        *self = next;
        Some(())
    }
    pub fn apply(&self, a: &mut Studio) {
        a.inspector_open = self.inspector;
        a.inspector_width = self.width;
        a.snapping = self.snap;
        a.grid = self.grid;
        a.degrees = self.degrees;
        if self.light {
            let mut sheet = themes(true);
            if sheet.reload(&mut a.ui, true).is_ok() {
                a.theme = sheet;
                a.light = true;
            }
        }
    }
    pub fn observe(&mut self, e: &InputEvent, a: &Studio) {
        if let InputEvent::Window { state, .. } = e
            && state.minimized != Some(true)
        {
            self.maximized = state.maximized;
            if !self.maximized
                && let Some(metrics) = state.metrics()
            {
                let [w, h] = metrics.logical_size();
                self.size = [
                    (w.round() as u32).clamp(640, 3840),
                    (h.round() as u32).clamp(480, 2160),
                ];
            }
        }
        if matches!(e, InputEvent::CloseRequested(_)) && !self.path.as_os_str().is_empty() {
            let panel = a.inspector_open.map_or("auto".into(), |v| v.to_string());
            let text = format!(
                "v1 {} {} {} {} {} {} {} {} {} {}",
                self.size[0],
                self.size[1],
                self.maximized,
                a.ui_scale,
                a.light,
                panel,
                a.inspector_width.clamp(276., 2400.),
                a.snapping,
                a.grid,
                a.degrees
            );
            if let Some(dir) = self.path.parent() {
                let _ = fs::create_dir_all(dir);
            }
            if let Err(e) = fs::write(&self.path, text) {
                eprintln!("Workspace preferences unavailable: {e}");
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrupt_settings_leave_previous_values() {
        let mut p = Preferences::read();
        p.parse("v1 940 580 false 1.25 true false 356 true 0.5 30")
            .unwrap();
        assert_eq!(p.size, [940, 580]);
        assert!(p.snap);
        assert!(
            p.parse("v1 1200 600 true NaN true auto 300 false 0 5")
                .is_none()
        );
        assert_eq!(p.size, [940, 580]);
        assert_eq!(p.scale, 1.25);
    }
}
