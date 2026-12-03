use std::sync::Arc;
use std::time::Duration;

use gamorama5000_engine::presentation::{PresentationConfig, PresentationFrame};
use gamorama5000_engine::text::{
    FontHandle, Fonts, HorizontalAlign as H, TextLayout, TextStyle, VerticalAlign as V,
};
use gamorama5000_engine::ui::{
    ButtonAppearance, ButtonId, ButtonStyle, PanelStyle, UiPainter, UiRect, UiScale, UiState,
};
use gamorama5000_engine::viewport::{Pick2d, Visibility2d};
use gamorama5000_engine::{
    ApplicationError, Camera2d, Color, InputState, Key, MouseButton, WindowConfig, run_presented,
};

const VISIBILITY: Visibility2d = Visibility2d::Fit {
    reference: [800.0, 600.0],
};
const START_GOLD: u32 = 35;
const START: ButtonId = ButtonId(1);
const SHOP: ButtonId = ButtonId(2);
const FINISH: ButtonId = ButtonId(3);
const SCALE: ButtonId = ButtonId(4);
const BUY: ButtonId = ButtonId(5);
const SHIELD: ButtonId = ButtonId(6);
const CLOSE: ButtonId = ButtonId(7);
const RESTART: ButtonId = ButtonId(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Start,
    Game,
    Shop,
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Control {
    id: ButtonId,
    rect: UiRect,
    enabled: bool,
}

struct Demo {
    ui: UiState,
    screen: Screen,
    scale: UiScale,
    fonts: Fonts,
    face: FontHandle,
    captions: [TextLayout; 8],
    headings: [TextLayout; 3],
    start_hint: TextLayout,
    shop_hint: TextLayout,
    earned_label: TextLayout,
    seconds: u32,
    gold: u32,
    clicks: u32,
    timer: TextLayout,
    balance: TextLayout,
    world_clicks: TextLayout,
    elapsed: Duration,
    marker: Option<[f64; 2]>,
    camera_x: f64,
    validation: bool,
    last_controls: [Option<Control>; 3],
}

fn text(fonts: &mut Fonts, face: FontHandle, value: &str, size: f32) -> TextLayout {
    fonts
        .layout(
            face,
            value,
            TextStyle {
                size,
                line_align: H::Center,
            },
        )
        .expect("UI fixture label")
}

fn neutral() -> Color {
    Color::rgba(0.84, 0.88, 0.94, 1.0)
}
fn gold() -> Color {
    Color::rgba(1.0, 0.69, 0.12, 1.0)
}
fn panel() -> PanelStyle {
    PanelStyle {
        background: Color::rgba(0.024, 0.042, 0.076, 1.0),
        border: Some((1.5, Color::rgba(0.23, 0.47, 0.76, 1.0))),
    }
}
fn button_style() -> ButtonStyle {
    let tint = neutral();
    let appearance = |fill, edge, width, tint| ButtonAppearance {
        panel: PanelStyle {
            background: fill,
            border: Some((width, edge)),
        },
        tint,
    };
    ButtonStyle {
        normal: appearance(
            Color::rgba(0.055, 0.16, 0.35, 1.0),
            Color::rgba(0.20, 0.48, 0.83, 1.0),
            1.5,
            tint,
        ),
        hovered: appearance(Color::rgba(0.083, 0.27, 0.52, 1.0), tint, 2.0, tint),
        pressed: appearance(Color::rgba(0.029, 0.080, 0.18, 1.0), gold(), 3.5, gold()),
        disabled: appearance(
            Color::rgba(0.075, 0.088, 0.11, 1.0),
            Color::rgba(0.13, 0.15, 0.18, 1.0),
            1.0,
            Color::rgba(0.43, 0.48, 0.54, 1.0),
        ),
        padding: 8.0,
    }
}

impl Demo {
    fn new(validation: bool) -> Self {
        let mut fonts = Fonts::new();
        let face = fonts
            .register(
                Arc::from(include_bytes!("../assets/fonts/noto-sans-regular.ttf").as_slice()),
                0,
            )
            .unwrap();
        let mut label = |value, size| text(&mut fonts, face, value, size);
        Self {
            ui: UiState::default(),
            screen: Screen::Start,
            scale: UiScale::ONE,
            captions: [
                "Start",
                "Shop",
                "End run",
                "UI scale",
                "Boost (20 gold)",
                "Shield (80 gold) · Locked",
                "Close",
                "Restart",
            ]
            .map(|s| label(s, 17.0)),
            headings: [
                label("UltraMegaPang", 36.0),
                label("Shop", 30.0),
                label("Game over", 32.0),
            ],
            start_hint: label("Native UI demo", 17.0),
            shop_hint: label("Paused · World pointer blocked", 16.0),
            earned_label: label("Gold earned 35", 18.0),
            seconds: 0,
            gold: START_GOLD,
            clicks: 0,
            timer: label("Survived 00:00", 18.0),
            balance: label("Gold 35", 18.0),
            world_clicks: label("World clicks 0", 16.0),
            elapsed: Duration::ZERO,
            marker: None,
            camera_x: 400.0,
            validation,
            last_controls: [None; 3],
            fonts,
            face,
        }
    }

    fn update(&mut self, delta: Duration, input: &InputState, frame: &mut PresentationFrame) {
        if self.screen == Screen::Game {
            self.elapsed = self.elapsed.saturating_add(delta);
            let direction = i32::from(input.is_key_down(Key::ArrowRight))
                - i32::from(input.is_key_down(Key::ArrowLeft));
            self.camera_x = (self.camera_x + f64::from(direction) * delta.as_secs_f64() * 170.0)
                .clamp(240.0, 560.0);
        }
        let second = self.elapsed.as_secs().min(u64::from(u32::MAX)) as u32;
        if self.seconds != second {
            self.seconds = second;
            self.timer = text(
                &mut self.fonts,
                self.face,
                &format!("Survived {:02}:{:02}", second / 60, second % 60),
                18.0,
            );
        }
        frame.set_view(
            VISIBILITY,
            Camera2d::new([self.camera_x, 300.0], 0.0, 1.0).unwrap(),
        );
        let Some(window) = frame.metrics().and_then(UiRect::window) else {
            self.ui
                .begin(self.screen as u64, self.screen != Screen::Game)
                .resolve(frame, input);
            return;
        };
        let content = frame
            .last_presented()
            .and_then(|p| UiRect::content(p.mapping))
            .unwrap_or(window);
        let scale = self.scale;
        let place = |container, size, offset, h, v| {
            scale
                .place(container, size, offset, h, v)
                .expect("finite demo placement")
        };
        let centered =
            |container, size, offset| place(container, size, offset, H::Center, V::Middle);
        let panel_rect = match self.screen {
            Screen::Start => centered(content, [402.0, 224.0], [0.0; 2]),
            Screen::Shop => centered(content, [400.0, 334.0], [0.0; 2]),
            Screen::Over => centered(content, [390.0, 240.0], [0.0; 2]),
            Screen::Game => place(content, [230.0, 85.0], [16.0, 16.0], H::Start, V::Top),
        };
        let control = |id, rect, enabled| Some(Control { id, rect, enabled });
        let [wx, _, ww, _] = window.bounds();
        let [cx, _, cw, _] = content.bounds();
        let bar = wx + ww - (cx + cw);
        let shop_size = UiScale::label_size(&self.captions[1], 18.0).unwrap();
        let shop_rect = if bar >= (shop_size[0] + 24.0) * scale.factor() {
            place(window, shop_size, [-12.0, 16.0], H::End, V::Top)
        } else {
            place(content, shop_size, [-16.0, 16.0], H::End, V::Top)
        };
        let controls = match self.screen {
            Screen::Start => [
                control(
                    START,
                    centered(panel_rect, [152.0, 46.0], [0.0, 54.0]),
                    true,
                ),
                None,
                None,
            ],
            Screen::Game => [
                control(SHOP, shop_rect, true),
                control(
                    FINISH,
                    place(window, [100.0, 38.0], [-12.0, -12.0], H::End, V::Bottom),
                    true,
                ),
                control(
                    SCALE,
                    place(window, [108.0, 38.0], [12.0, -12.0], H::Start, V::Bottom),
                    true,
                ),
            ],
            Screen::Shop => [
                control(
                    BUY,
                    centered(panel_rect, [268.0, 44.0], [0.0, 8.0]),
                    self.gold >= 20,
                ),
                control(
                    SHIELD,
                    centered(panel_rect, [268.0, 44.0], [0.0, 61.0]),
                    false,
                ),
                control(
                    CLOSE,
                    centered(panel_rect, [130.0, 40.0], [0.0, 118.0]),
                    true,
                ),
            ],
            Screen::Over => [
                control(
                    RESTART,
                    centered(panel_rect, [152.0, 46.0], [0.0, 64.0]),
                    true,
                ),
                None,
                None,
            ],
        };
        if self.validation && self.last_controls != controls {
            println!(
                "screen,{:?},{},{:?},{:?}",
                self.screen,
                scale.factor(),
                frame.metrics().unwrap().physical_size(),
                content.bounds()
            );
            for c in controls.into_iter().flatten() {
                let [x, y, w, h] = c.rect.bounds();
                println!("control,{},{x},{y},{w},{h},{}", c.id.0, c.enabled);
            }
            self.last_controls = controls;
        }
        let mut registration = self
            .ui
            .begin(self.screen as u64, self.screen != Screen::Game);
        if self.screen == Screen::Game {
            registration
                .block(panel_rect)
                .expect("HUD fits registration budget");
        }
        for c in controls.into_iter().flatten() {
            registration
                .button(c.id, c.rect, c.enabled)
                .expect("demo registers distinct controls");
        }
        let result = registration.resolve(frame, input);
        let buttons = controls.map(|entry| entry.map(|c| (c.id, result.button(c.id).unwrap())));
        let mut changed_clicks = false;
        for (index, event) in frame.pointer_button_events().iter().enumerate() {
            let world = result.world_available(index);
            if self.validation {
                println!("route,{:?},{},{world}", self.screen, event.pressed);
            }
            if self.screen == Screen::Game
                && event.pressed
                && event.button == MouseButton::Left
                && world
                && let Pick2d::Inside { world } = event.pick()
            {
                self.marker = Some(world);
                self.clicks = self.clicks.saturating_add(1);
                changed_clicks = true;
            }
        }
        if changed_clicks {
            self.world_clicks = text(
                &mut self.fonts,
                self.face,
                &format!("World clicks {}", self.clicks),
                16.0,
            );
            if self.validation {
                println!("world,{}", self.clicks);
            }
        }

        let mut world = frame.world();
        world.fill_rectangle(0.0, 0.0, 800.0, 600.0, Color::rgba(0.043, 0.081, 0.13, 1.0));
        world.stroke_rectangle(
            2.0,
            2.0,
            796.0,
            596.0,
            2.0,
            Color::rgba(0.16, 0.34, 0.54, 1.0),
        );
        for index in 1..8 {
            world.fill_rectangle(
                index as f32 * 100.0,
                0.0,
                1.0,
                600.0,
                Color::rgba(0.075, 0.13, 0.21, 1.0),
            );
        }
        world.fill_circle(300.0, 290.0, 32.0, Color::rgba(0.12, 0.41, 0.82, 1.0));
        world.fill_circle(560.0, 390.0, 21.0, gold());
        if let Some([x, y]) = self.marker {
            world.stroke_circle(x as f32, y as f32, 13.0, 2.0, neutral());
        }

        let mut painter = UiPainter::new(frame.overlay(), scale);
        if self.screen != Screen::Game {
            painter
                .panel(
                    window,
                    PanelStyle {
                        background: Color::rgba(0.008, 0.014, 0.026, 0.63),
                        border: None,
                    },
                )
                .unwrap();
        }
        painter.panel(panel_rect, panel()).unwrap();
        let mut line = |layout: &TextLayout, size, offset, tint| {
            painter
                .label_in(
                    layout,
                    centered(panel_rect, size, [0.0, offset]),
                    H::Center,
                    V::Middle,
                    tint,
                )
                .expect("demo text is within the frame glyph budget");
        };
        match self.screen {
            Screen::Start => {
                line(&self.headings[0], [365.0, 54.0], -55.0, neutral());
                line(&self.start_hint, [300.0, 27.0], -7.0, gold());
            }
            Screen::Game => {
                line(&self.timer, [200.0, 25.0], -23.0, neutral());
                line(&self.balance, [200.0, 23.0], 2.0, gold());
                line(&self.world_clicks, [200.0, 22.0], 24.0, neutral());
            }
            Screen::Shop => {
                line(&self.headings[1], [250.0, 42.0], -119.0, neutral());
                line(&self.shop_hint, [352.0, 24.0], -79.0, neutral());
                line(&self.balance, [240.0, 24.0], -49.0, gold());
            }
            Screen::Over => {
                line(&self.headings[2], [315.0, 44.0], -75.0, neutral());
                line(&self.timer, [280.0, 27.0], -31.0, neutral());
                line(&self.earned_label, [270.0, 27.0], -3.0, gold());
            }
        }
        for (id, response) in buttons.into_iter().flatten() {
            painter
                .button(response, &self.captions[id.0 as usize - 1], button_style())
                .expect("demo text is within the frame glyph budget");
        }
        if let Some((id, response)) = buttons
            .into_iter()
            .flatten()
            .find(|(_, r)| r.activations != 0)
        {
            if self.validation {
                println!("activate,{},{}", id.0, response.activations);
            }
            match id {
                START | RESTART => {
                    self.screen = Screen::Game;
                    self.elapsed = Duration::ZERO;
                    self.camera_x = 400.0;
                    self.marker = None;
                    self.clicks = 0;
                    self.world_clicks = text(&mut self.fonts, self.face, "World clicks 0", 16.0);
                    self.set_gold(START_GOLD);
                }
                SHOP => self.screen = Screen::Shop,
                CLOSE => self.screen = Screen::Game,
                FINISH => self.screen = Screen::Over,
                SCALE => {
                    self.scale = if self.scale == UiScale::ONE {
                        UiScale::new(1.25).unwrap()
                    } else {
                        UiScale::ONE
                    }
                }
                BUY => self.set_gold(self.gold.saturating_sub(20)),
                _ => {}
            }
        }
    }

    fn set_gold(&mut self, new: u32) {
        if self.gold != new {
            self.gold = new;
            self.balance = text(&mut self.fonts, self.face, &format!("Gold {new}"), 18.0);
        }
    }
}

pub(crate) fn run(mut config: WindowConfig, validation: bool) -> Result<(), ApplicationError> {
    config.title = "Gamorama5000 UI Demo".into();
    config.width = 1220;
    config.height = 650;
    let settings = PresentationConfig {
        visibility: VISIBILITY,
        camera: Camera2d::new([400.0, 300.0], 0.0, 1.0).unwrap(),
        background: Color::rgba(0.015, 0.025, 0.042, 1.0),
    };
    let mut demo = Demo::new(validation);
    #[cfg(feature = "profiling")]
    if validation {
        use gamorama5000_engine::profiling::{
            ProfileControl, ProfileEvent, run_profiled_presented_with_textures,
        };
        let mut frames = 0u32;
        return run_profiled_presented_with_textures(
            config,
            settings,
            |_| Ok(()),
            move |(), delta, input, frame| {
                demo.update(delta, input, frame);
                ProfileControl::Continue
            },
            move |event| match event {
                ProfileEvent::Started(window) => println!("window,{window:?}"),
                ProfileEvent::Render(r) if r.presented => {
                    frames += 1;
                    if frames <= 3 || frames.is_multiple_of(30) {
                        println!(
                            "glyphs,{frames},{},{},{},{}",
                            r.text.requested,
                            r.text.cache_hits,
                            r.text.raster_attempts,
                            r.text.queue_coverage_bytes
                        );
                    }
                }
                _ => {}
            },
        );
    }
    run_presented(config, settings, move |delta, input, frame| {
        demo.update(delta, input, frame)
    })
}
