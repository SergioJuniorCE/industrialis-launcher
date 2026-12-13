//! Native backdrop inspired by https://www.ff.bio/ui/evangelion/components/hex-field.
//! The bands stay outside the scroll areas. Only the artwork is clipped.
use gpui::{
    canvas, div, point, prelude::*, px, AnyElement, App, Bounds, ClickEvent, DispatchPhase, Div,
    MouseMoveEvent, PathBuilder, Pixels, Point, Rgba, Window,
};
use industrialis_core::launcher_settings::{HexBands, HexMode, HexSettings};
use std::time::{Duration, Instant};
mod modes;
use modes::Spread;

use crate::theme::{ActiveTheme, HexPalette};
use crate::ui::{mix, tint};

const RIPPLE_DURATION: Duration = Duration::from_millis(1100);

struct Field {
    start: Instant,
    clicks: Vec<(Point<Pixels>, Instant)>,
    tick_pending: bool,
    spread: Spread,
}

#[cfg(windows)]
fn system_reduces_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled = 1i32;
    // SPI_GETCLIENTAREAANIMATION writes a Win32 BOOL into the supplied buffer.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
        .is_ok()
            && enabled == 0
    }
}

#[cfg(target_os = "macos")]
fn system_reduces_motion() -> bool {
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let workspace: *mut objc::runtime::Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let reduced: objc::runtime::BOOL =
            msg_send![workspace, accessibilityDisplayShouldReduceMotion];
        reduced == objc::runtime::YES
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_reduces_motion() -> bool {
    false
}

pub(super) fn workspace(
    theme: &ActiveTheme,
    mut settings: HexSettings,
    content: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    settings.reduce_motion |= system_reduces_motion();
    // Restart the clock when the mode or spread timing changes.
    let key = (settings.mode as usize) << 16
        | (settings.spread_curve as usize) << 8
        | settings.spread_seconds as usize;
    let field = window.use_keyed_state(("hex-animation", key), cx, |_, _| Field {
        start: Instant::now(),
        clicks: Vec::new(),
        tick_pending: false,
        spread: Spread::default(),
    });
    let clicks = field.clone();
    let palette = theme.hex_palette(settings.mode, settings.style);
    let offset = if settings.reduce_motion {
        px(0.)
    } else {
        stripe_offset(field.read(cx).start.elapsed(), palette.stripe_pitch)
    };
    let (top, bottom) = match settings.bands {
        HexBands::Both => (true, true),
        HexBands::Top => (true, false),
        HexBands::Bottom => (false, true),
        HexBands::None => (false, false),
    };
    let interactive = settings.interactive && !settings.reduce_motion;
    let painted = settings.clone();
    div()
        .debug_selector(|| "hex-field".into())
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .when(top, |el| el.child(band(palette, true, offset)))
        .child(
            div()
                .id("hex-stage")
                .when(settings.interactive, |el| el.cursor_crosshair())
                .on_click(move |event, _, cx| {
                    if interactive && !matches!(event, ClickEvent::Keyboard(_)) {
                        clicks.update(cx, |field, cx| {
                            field.clicks.push((event.position(), Instant::now()));
                            cx.notify();
                        });
                    }
                })
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div().absolute().inset_0().overflow_hidden().child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                let now = Instant::now();
                                field.update(cx, |field, cx| {
                                    field.clicks.retain(|(_, start)| {
                                        !painted.reduce_motion
                                            && now.duration_since(*start) < RIPPLE_DURATION
                                    });
                                    if !field.clicks.is_empty() {
                                        window.request_animation_frame();
                                    } else if !painted.reduce_motion
                                        && window.is_visible()
                                        && !field.tick_pending
                                    {
                                        // Share one timer for the pulse and the scrolling bands.
                                        field.tick_pending = true;
                                        cx.spawn(async move |field, cx| {
                                            cx.background_executor()
                                                .timer(Duration::from_millis(40))
                                                .await;
                                            let _ = field.update(cx, |field, cx| {
                                                field.tick_pending = false;
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    }
                                    paint_field(bounds, palette, field, &painted, now, window);
                                });
                            },
                        )
                        .size_full(),
                    ),
                )
                .when(settings.frame, |el| {
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .border_l_2()
                            .border_r_2()
                            .border_color(palette.frame)
                            .when(palette.glow, |el| {
                                el.shadow(vec![glow(palette.frame, 0.45, 14.).inset()])
                            }),
                    )
                })
                .when(settings.labels, |el| el.child(labels(&settings, palette)))
                .child(content),
        )
        .when(bottom, |el| el.child(band(palette, false, -offset)))
}

fn glow(color: Rgba, alpha: f32, radius: f32) -> gpui::BoxShadow {
    gpui::BoxShadow::new(px(0.), px(0.), tint(color, alpha).into()).blur_radius(px(radius))
}

fn glows(palette: HexPalette, shadows: Vec<gpui::BoxShadow>) -> Vec<gpui::BoxShadow> {
    if palette.glow {
        shadows
    } else {
        Vec::new()
    }
}

/// Plate lines, falling back to the built-in text for blank settings.
fn plate_text(settings: &HexSettings) -> [String; 3] {
    let headline = match settings.mode {
        HexMode::Operation => "SHIELD HOLDING",
        HexMode::Breach => "SHIELD BREACHED",
        HexMode::Spread => "FIELD SPREAD",
    };
    [
        (&settings.eyebrow, "KESTREL-04".to_string()),
        (&settings.title, headline.to_string()),
        (
            &settings.subtitle,
            format!("LOAD AT {}% OF LIMIT", settings.intensity),
        ),
    ]
    .map(|(text, fallback)| {
        let text = text.trim();
        if text.is_empty() {
            fallback
        } else {
            text.to_uppercase()
        }
    })
}

fn labels(settings: &HexSettings, palette: HexPalette) -> Div {
    use gpui::FontWeight;
    let (tags, alarm_line, alarm_word) = match settings.mode {
        HexMode::Operation => ([("FIELD", "OPERATION"), ("UNIT", "KESTREL-04")], "FIELD STATUS", "NOMINAL"),
        HexMode::Breach => ([("FIELD", "BREACH"), ("ZONE", "A-17")], "SHIELD", "ALERT"),
        HexMode::Spread => ([("ZONE", "A-17"), ("SECTOR", "EDGE CACHE")], "AFFECTED AREA", "ALERT"),
    };
    let [eyebrow, title, subtitle] = plate_text(settings);
    let backing = if palette.original {
        gpui::rgba(0x0a04029e)
    } else {
        palette.plate
    };
    let tag = |(code, label): (&'static str, &'static str)| {
        div()
            .border_2()
            .border_color(palette.border)
            .bg(backing)
            .shadow(glows(palette, vec![glow(palette.border, 0.35, 10.)]))
            .px(px(8.))
            .pt(px(3.))
            .pb(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(gpui::relative(1.))
                    .child(code),
            )
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(FontWeight::BOLD)
                    .line_height(gpui::relative(1.05))
                    .child(label),
            )
    };
    // CSS outline with a 3 px offset: an outer ring around the bordered box.
    let alarm = div()
        .border_2()
        .border_color(palette.border)
        .p(px(3.))
        .shadow(glows(palette, vec![glow(palette.border, 0.4, 12.)]))
        .child(
            div()
                .border_2()
                .border_color(palette.border)
                .bg(backing)
                .px(px(9.))
                .pt(px(3.))
                .pb(px(2.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(gpui::relative(1.1))
                        .border_b_2()
                        .border_color(palette.border)
                        .child(alarm_line),
                )
                .child(
                    div()
                        .text_size(px(36.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .line_height(gpui::relative(0.95))
                        .child(alarm_word),
                ),
        );
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .text_color(palette.label)
        .child(
            // The original pins these to the top; the bottom keeps the group headers clear.
            div()
                .absolute()
                .bottom(gpui::relative(0.045))
                .left(gpui::relative(0.05))
                .right(gpui::relative(0.05))
                .flex()
                .justify_between()
                .items_end()
                .child(div().flex().flex_col().gap(px(6.)).children(tags.map(tag)))
                .child(alarm),
        )
        .child(
            div()
                .absolute()
                .bottom(gpui::relative(0.09))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(320.))
                        .max_w(gpui::relative(0.76))
                        .p(px(4.))
                        .rounded(px(10.))
                        .border_2()
                        .border_color(palette.border)
                        .bg(if palette.original {
                            gpui::rgba(0x0e06038f)
                        } else {
                            palette.plate
                        })
                        .shadow(glows(
                            palette,
                            vec![
                                glow(palette.border, 0.45, 14.),
                                glow(palette.border, 0.18, 10.).inset(),
                            ],
                        ))
                        .child(
                            div()
                                .border_2()
                                .border_color(palette.border)
                                .rounded(px(6.))
                                .px(px(12.))
                                .pt(px(8.))
                                .pb(px(9.))
                                .child(
                                    div()
                                        .text_size(px(32.))
                                        .font_weight(FontWeight::BOLD)
                                        .line_height(gpui::relative(0.92))
                                        .text_color(palette.eyebrow)
                                        .child(eyebrow),
                                )
                                .child(
                                    div()
                                        .text_size(px(24.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .line_height(gpui::relative(1.))
                                        .whitespace_nowrap()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .mt(px(5.))
                                        .mb(px(4.))
                                        .h(px(2.))
                                        .bg(palette.border)
                                        .shadow(glows(palette, vec![glow(palette.border, 0.6, 6.)])),
                                )
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .line_height(gpui::relative(1.05))
                                        .whitespace_nowrap()
                                        .child(subtitle),
                                ),
                        ),
                ),
        )
}

const MINCHO_FONT: &str = "Shippori Mincho B1";

fn stripe_offset(elapsed: Duration, pitch: f32) -> Pixels {
    // One full repeat per second, independent of redraw frequency.
    px(elapsed.subsec_nanos() as f32 * 1e-9 * pitch)
}

fn band(palette: HexPalette, top: bool, offset: Pixels) -> Div {
    div()
        .debug_selector(move || {
            if top {
                "hex-top".into()
            } else {
                "hex-bottom".into()
            }
        })
        .relative()
        .flex_shrink_0()
        .h(px(if top { 32.0 } else { 28.0 }))
        .overflow_hidden()
        .flex()
        .justify_center()
        .bg(palette.band)
        .border_2()
        .border_color(palette.border)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let mut stripes = PathBuilder::fill();
                    // Start offscreen so the slanted leading edge stays filled at wraparound.
                    let pitch = palette.stripe_pitch;
                    let width = pitch * palette.stripe_fill;
                    let mut x = bounds.left() - px(2.0 * pitch) + offset;
                    let slant = bounds.size.height * 0.53;
                    while x < bounds.right() {
                        stripes.move_to(point(x, bounds.bottom()));
                        stripes.line_to(point(x + slant, bounds.top()));
                        stripes.line_to(point(x + slant + px(width), bounds.top()));
                        stripes.line_to(point(x + px(width), bounds.bottom()));
                        stripes.close();
                        x += px(pitch);
                    }
                    if let Ok(path) = stripes.build() {
                        window.paint_path(path, palette.stripe);
                    }
                    if palette.glow {
                        window.paint_inset_shadows(
                            bounds,
                            Default::default(),
                            &[glow(palette.border, 0.35, 10.).inset()],
                        );
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .when(top, |bar| {
            bar.child(
                div()
                    .bg(palette.plate)
                    .border_l_2()
                    .border_r_2()
                    .border_color(palette.border)
                    .px_1()
                    .flex()
                    .items_center()
                    .when(palette.original, |el| el.font_family(MINCHO_FONT))
                    .text_size(px(if palette.original { 17.0 } else { 14.0 }))
                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                    .text_color(palette.label)
                    .child(
                        div()
                            .h_full()
                            .flex()
                            .items_center()
                            .border_l_2()
                            .border_r_2()
                            .border_color(tint(palette.border, 0.85))
                            .px_2()
                            .child("防壁"),
                    ),
            )
        })
}

struct Ripple {
    origin: Point<f32>,
    age: f32,
}

impl Ripple {
    fn energy(&self, cell: Point<f32>) -> f32 {
        let distance = (cell.x - self.origin.x).hypot(cell.y - self.origin.y);
        let band = (1.0 - (distance - self.age * 0.42).abs() / 0.065).max(0.0);
        band * (1.0 - self.age) * 0.92
    }
}

fn glow_level(
    cell: Point<f32>,
    pointer: Option<Point<f32>>,
    ripples: &[Ripple],
    seconds: f32,
    settings: &HexSettings,
) -> Option<usize> {
    let strength = (settings.intensity as f32 / 100.).clamp(0.15, 1.);
    let breach = settings.mode == HexMode::Breach;
    let mut energy = if breach {
        modes::breach(cell, seconds, strength)
    } else {
        let distance = (cell.x - 0.5).hypot(cell.y - 0.43) * 1.05;
        let pulse = 0.012 * (seconds * 2.6 + cell.x * 6.0 + cell.y * 5.0).sin();
        let radius = 0.08 + strength * 0.065 + pulse;
        1.0 - distance / radius
    };
    if let Some(pointer) = pointer {
        let distance = (cell.x - pointer.x).hypot(cell.y - pointer.y);
        energy = energy.max((1.0 - distance / 0.15) * if breach { 0.95 } else { 0.72 });
    }
    for ripple in ripples {
        energy = energy.max(ripple.energy(cell));
    }
    let (hot, warm) = if breach { (0.52, 0.28) } else { (0.68, 0.36) };
    if energy > hot {
        Some(0)
    } else if energy > warm {
        Some(1)
    } else if energy > 0.08 {
        Some(2)
    } else {
        None
    }
}

struct Bloom {
    center: Point<Pixels>,
    radius: Pixels,
    core: Pixels,
}

impl Bloom {
    fn new(bounds: Bounds<Pixels>, mode: HexMode) -> Self {
        let (x, y, r, core) = match mode {
            HexMode::Operation => (0.5, 0.43, 0.24, 4.),
            HexMode::Breach => (0.44, 0.49, 0.38, 8.),
            HexMode::Spread => (0., 0., 0., 0.),
        };
        Self {
            center: bounds.origin + point(bounds.size.width * x, bounds.size.height * y),
            radius: bounds.size.width * r,
            core: px(core),
        }
    }

    fn strength(&self, position: Point<Pixels>) -> f32 {
        if self.radius <= self.core {
            return 0.;
        }
        let delta = position - self.center;
        let distance = f32::from(delta.x).hypot(f32::from(delta.y));
        ((f32::from(self.radius) - distance) / f32::from(self.radius - self.core)).clamp(0., 1.)
    }
}

fn paint_backdrop(bounds: Bounds<Pixels>, palette: HexPalette, bloom: &Bloom, window: &mut Window) {
    use gpui::{fill, linear_color_stop, linear_gradient, size};
    let [top, middle, bottom] = palette.background;
    let split = bounds.top() + bounds.size.height * 0.42;
    for (y, end, from, to) in [
        (bounds.top(), split, top, middle),
        (split, bounds.bottom(), middle, bottom),
    ] {
        window.paint_quad(fill(
            Bounds::new(point(bounds.left(), y), size(bounds.size.width, end - y)),
            linear_gradient(
                180.0,
                linear_color_stop(from, 0.0),
                linear_color_stop(to, 1.0),
            ),
        ));
    }
    if bloom.radius > bloom.core {
        for step in 1..=32 {
            let radius = bloom.core + (bloom.radius - bloom.core) * (step as f32 / 32.);
            let disc = Bounds::centered_at(bloom.center, size(radius * 2.0, radius * 2.0));
            window.paint_quad(fill(disc, tint(palette.bloom, 1.0 / 32.0)).corner_radii(radius));
        }
    }
}

fn add_bloom(mut color: Rgba, bloom: Rgba, amount: f32) -> Rgba {
    let weight = amount * bloom.a;
    color.r = (color.r + bloom.r * weight).min(1.);
    color.g = (color.g + bloom.g * weight).min(1.);
    color.b = (color.b + bloom.b * weight).min(1.);
    color
}

fn wire_color([blue, cyan, teal, green]: [Rgba; 4], y: f32) -> Rgba {
    let y = y.clamp(0.0, 1.0);
    if y < 0.32 {
        mix(cyan, blue, y / 0.32)
    } else if y < 0.68 {
        mix(teal, cyan, (y - 0.32) / 0.36)
    } else {
        mix(green, teal, (y - 0.68) / 0.32)
    }
}

fn paint_field(
    bounds: Bounds<Pixels>,
    palette: HexPalette,
    field: &mut Field,
    settings: &HexSettings,
    now: Instant,
    window: &mut Window,
) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let mouse = window.mouse_position();
    let interactive = settings.interactive && !settings.reduce_motion;
    let active = interactive && window.is_window_hovered() && bounds.contains(&mouse);
    // Observe movement behind the controls without intercepting their events.
    // Include the first move outside the field to clear the previous glow.
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
        if interactive
            && phase == DispatchPhase::Capture
            && (active || bounds.contains(&event.position))
        {
            window.refresh();
        }
    });
    let normalize = |position: Point<Pixels>| {
        let local = position - bounds.origin;
        point(f32::from(local.x) / width, f32::from(local.y) / height)
    };
    let pointer = active.then(|| normalize(mouse));
    let seconds = if settings.reduce_motion {
        0.
    } else {
        now.duration_since(field.start).as_secs_f32()
    };
    let ripples: Vec<_> = field
        .clicks
        .iter()
        .map(|&(position, start)| Ripple {
            origin: normalize(position),
            age: now.duration_since(start).div_duration_f32(RIPPLE_DURATION),
        })
        .collect();
    let spread = settings.mode == HexMode::Spread;
    let cols = if spread {
        (width / 10.).round().clamp(26., 64.)
    } else {
        (width / 20.).round().clamp(14., 24.)
    } as usize;
    let pitch = width / cols as f32;
    let radius = pitch / 3.0_f32.sqrt();
    let rows = (height / (1.5 * radius)).ceil() as usize + 2;
    if spread {
        field.spread.prepare(
            cols,
            rows,
            1.5 * radius / height,
            modes::spread_progress(seconds, settings),
        );
    }
    let bloom = Bloom::new(bounds, settings.mode);
    paint_backdrop(bounds, palette, &bloom, window);
    // Group cells by heat and bloom strength to avoid a separate draw per cell.
    let mut embers = palette.cells.map(|_| [const { None::<PathBuilder> }; 9]);
    for row in 0..rows {
        let y = (row as f32 * 1.5 + if spread { 0. } else { 0.4 }) * radius;
        let mut grid = PathBuilder::stroke(px(palette.wire_width));
        for col in -1..=cols as i32 {
            let x = (col as f32 + (row % 2) as f32 * 0.5) * pitch;
            let vertex =
                |dx: f32, dy: f32| bounds.origin + point(px(x + dx * pitch), px(y + dy * radius));
            let vertices = [
                vertex(-0.5, -0.5),
                vertex(0.0, -1.0),
                vertex(0.5, -0.5),
                vertex(0.5, 0.5),
                vertex(0.0, 1.0),
                vertex(-0.5, 0.5),
            ];
            // Adjacent cells supply the other three sides of each hexagon.
            grid.move_to(vertices[0]);
            for &v in &vertices[1..4] {
                grid.line_to(v);
            }
            let level = if spread {
                field.spread.level(row, col, seconds, settings.intensity)
            } else {
                glow_level(
                    point(x / width, y / height),
                    pointer,
                    &ripples,
                    seconds,
                    settings,
                )
            };
            if let Some(level) = level {
                let center = vertex(0.0, 0.0);
                let bucket = (bloom.strength(center) * 8.).round() as usize;
                let fill = embers[level][bucket].get_or_insert_with(PathBuilder::fill);
                let inset = if spread { 0.9 } else { 0.92 };
                let vertices = vertices.map(|v| center + (v - center) * inset);
                fill.move_to(vertices[0]);
                for &v in &vertices[1..] {
                    fill.line_to(v);
                }
                fill.close();
            }
        }
        if let Ok(path) = grid.build() {
            paint_wire(path, bounds, palette, 1., window);
        }
    }
    for (buckets, color) in embers.into_iter().zip(palette.cells) {
        for (bucket, cells) in buckets.into_iter().enumerate() {
            if let Some(Ok(path)) = cells.map(PathBuilder::build) {
                window.paint_path(path, add_bloom(color, palette.bloom, bucket as f32 / 8.));
            }
        }
    }
    if !spread {
        paint_rulers(bounds, palette, window);
    }
    paint_grille(bounds, palette.grille, window);
}

fn paint_wire(
    path: gpui::Path<Pixels>,
    bounds: Bounds<Pixels>,
    palette: HexPalette,
    alpha: f32,
    window: &mut Window,
) {
    let stop = |y: Pixels, fraction| {
        let t = f32::from(y - bounds.top()) / f32::from(bounds.size.height);
        let mut color = wire_color(palette.wire, t);
        if alpha != 1. {
            color.a = alpha;
        }
        gpui::linear_color_stop(color, fraction)
    };
    let gradient = gpui::linear_gradient(
        180.,
        stop(path.bounds.top(), 0.),
        stop(path.bounds.bottom(), 1.),
    );
    window.paint_path(path, gradient);
}

fn paint_rulers(bounds: Bounds<Pixels>, palette: HexPalette, window: &mut Window) {
    let mut ruler = PathBuilder::stroke(px(palette.ruler_width));
    let inset = (bounds.size.width * 0.026).round() + px(0.5);
    for (x, direction) in [(bounds.left() + inset, 1.), (bounds.right() - inset, -1.)] {
        ruler.move_to(point(x, bounds.top()));
        ruler.line_to(point(x, bounds.bottom()));
        let mut y = bounds.top() + px(6.);
        let mut tick = 0;
        while y < bounds.bottom() - px(4.) {
            let len = if tick % 5 == 0 { 9. } else { 4.5 };
            ruler.move_to(point(x, y));
            ruler.line_to(point(x + px(direction * len), y));
            y += px(9.);
            tick += 1;
        }
    }
    if let Ok(path) = ruler.build() {
        paint_wire(path, bounds, palette, palette.ruler_alpha, window);
    }
}

fn paint_grille(bounds: Bounds<Pixels>, [columns, rows]: [f32; 2], window: &mut Window) {
    if columns + rows == 0. {
        return;
    }
    // Batch each axis separately so intersections receive both layers of shading.
    let mut vertical = PathBuilder::stroke(px(1.0));
    let mut x = bounds.left() + px(0.5);
    while x < bounds.right() {
        vertical.move_to(point(x, bounds.top()));
        vertical.line_to(point(x, bounds.bottom()));
        x += px(3.0);
    }
    let mut horizontal = PathBuilder::stroke(px(1.0));
    let mut y = bounds.top() + px(0.5);
    while y < bounds.bottom() {
        horizontal.move_to(point(bounds.left(), y));
        horizontal.line_to(point(bounds.right(), y));
        y += px(3.0);
    }
    for (lines, opacity) in [(vertical, columns), (horizontal, rows)] {
        if let Ok(path) = lines.build() {
            window.paint_path(path, gpui::black().opacity(opacity));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::test_support::Fixture;
    use gpui::{size, TestAppContext, VisualTestContext};

    fn glow_level(
        cell: Point<f32>,
        pointer: Option<Point<f32>>,
        ripples: &[Ripple],
        seconds: f32,
    ) -> Option<usize> {
        super::glow_level(cell, pointer, ripples, seconds, &HexSettings::default())
    }

    #[test]
    fn stripes_travel_one_repeat_per_second() {
        let pitch = 28.;
        assert_eq!(stripe_offset(Duration::ZERO, pitch), px(0.0));
        assert_eq!(stripe_offset(Duration::from_millis(500), pitch), px(14.));
        assert_eq!(stripe_offset(Duration::from_secs(1), pitch), px(0.0));
    }

    #[test]
    fn glow_follows_pointer_and_preserves_idle_cluster() {
        let glow_level = |cell, pointer| glow_level(cell, pointer, &[], 0.0);
        let cell = point(0.2, 0.3);
        assert_eq!(glow_level(cell, None), None);
        assert_eq!(glow_level(cell, Some(cell)), Some(0));
        assert_eq!(glow_level(cell, Some(point(0.3, 0.3))), Some(2));
        assert_eq!(glow_level(cell, Some(point(0.36, 0.3))), None);
        let center = point(0.5, 0.43);
        assert_eq!(glow_level(center, Some(center)), Some(0));
        assert_eq!(glow_level(center, Some(cell)), glow_level(center, None));
    }

    #[test]
    fn pulse_expands_and_contracts_around_a_lit_core() {
        let edge = point(0.612, 0.43);
        let peak =
            (std::f32::consts::TAU + std::f32::consts::FRAC_PI_2 - edge.x * 6.0 - edge.y * 5.0)
                / 2.6;
        let period = std::f32::consts::TAU / 2.6;
        assert_eq!(glow_level(edge, None, &[], peak), Some(2));
        assert_eq!(glow_level(edge, None, &[], peak + period / 2.0), None);
        assert_eq!(glow_level(edge, None, &[], peak + period), Some(2));
        assert_eq!(
            glow_level(point(0.5, 0.43), None, &[], peak + period / 2.0),
            Some(0)
        );
    }

    #[test]
    fn ripple_expands_fades_and_preserves_hover() {
        let glow_level =
            |cell, pointer, ripples: &[Ripple]| glow_level(cell, pointer, ripples, 0.0);
        let origin = point(0.2, 0.2);
        let ring = point(0.41, 0.2);
        let wave = |age| Ripple { origin, age };
        assert_eq!(glow_level(origin, None, &[wave(0.0)]), Some(0));
        assert_eq!(glow_level(ring, None, &[wave(0.0)]), None);
        assert_eq!(glow_level(origin, None, &[wave(0.5)]), None);
        assert_eq!(glow_level(ring, None, &[wave(0.5)]), Some(1));
        assert_eq!(glow_level(ring, Some(ring), &[wave(0.5)]), Some(0));
        assert_eq!(glow_level(ring, None, &[wave(0.5), wave(0.0)]), Some(1));
        assert_eq!(glow_level(point(0.62, 0.2), None, &[wave(1.0)]), None);
    }

    #[gpui::test]
    async fn appearance_saves_the_field_controls(cx: &mut TestAppContext) {
        use crate::views::{preferences::Section, Tab};
        let fixture = Fixture::new(&["pack"]);
        let (window, root) = fixture.open_sized(cx, size(px(1100.), px(2000.)), |v| {
            v.data.settings.theme_preset = "evangelion".into();
            v.rebuild_theme();
            v.tab = Tab::Settings;
            v.preferences_ui.section = Section::Appearance;
            v.preferences_ui.installations = Some(Vec::new());
        });
        for selector in [
            "hex-mode:Breach",
            "hex-intensity:1",
            "hex-labels",
            "hex-motion",
            "hex-mode:Spread",
            "hex-style:Mono",
            "hex-bands:Top",
            "hex-frame",
            "hex-interactive",
            "hex-curve:Ease out",
            "hex-duration:-1",
            "hex-loop",
        ] {
            Fixture::click(cx, window, selector);
        }
        fixture
            .until(cx, &root, |v| {
                !v.settings_saving && v.settings_save_pending.is_none()
            })
            .await;
        let saved = fixture
            .rt
            .block_on(industrialis_backend::settings::load_launcher_settings(
                &fixture.paths,
            ))
            .unwrap();
        assert_eq!(
            saved.hex_field,
            HexSettings {
                mode: HexMode::Spread,
                intensity: 75,
                labels: true,
                reduce_motion: true,
                style: industrialis_core::launcher_settings::HexStyle::Mono,
                frame: false,
                bands: HexBands::Top,
                interactive: false,
                spread_seconds: 7,
                spread_curve: industrialis_core::launcher_settings::SpreadCurve::EaseOut,
                spread_loop: false,
                ..HexSettings::default()
            }
        );
        fixture.cleanup();
    }

    #[test]
    fn spread_advances_then_resets_and_reduced_motion_holds() {
        let mut settings = HexSettings {
            mode: HexMode::Spread,
            ..HexSettings::default()
        };
        let mut spread = Spread::default();
        let mut count = |time, settings: &HexSettings| {
            spread.prepare(64, 40, 0.026, modes::spread_progress(time, settings));
            (0..39)
                .map(|row| {
                    (0..64)
                        .filter(|&col| spread.level(row, col, time, 74).is_some())
                        .count()
                })
                .sum::<usize>()
        };
        let seed = count(0., &settings);
        let middle = count(4., &settings);
        let full = count(8., &settings);
        assert!(seed < middle && middle < full);
        assert_eq!(full, 39 * 64);
        assert_eq!(count(9.6, &settings), seed);
        settings.spread_loop = false;
        assert_eq!(count(9.6, &settings), full);
        settings.reduce_motion = true;
        assert_eq!(count(4., &settings), middle);
    }

    #[test]
    fn spread_curves_share_endpoints_and_differ_midway() {
        use industrialis_core::launcher_settings::SpreadCurve::*;
        let at = |curve, seconds| {
            let settings = HexSettings {
                spread_curve: curve,
                spread_seconds: 6,
                ..HexSettings::default()
            };
            modes::spread_progress(seconds, &settings)
        };
        for curve in [Linear, Exponential, Logistic, EaseOut] {
            assert!(at(curve, 0.).abs() < 1e-5);
            assert!((at(curve, 6.) - 1.).abs() < 1e-5);
        }
        assert!(at(Exponential, 3.) < at(Linear, 3.));
        assert!(at(EaseOut, 3.) > at(Linear, 3.));
        assert!((at(Logistic, 3.) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn plate_text_falls_back_for_blank_lines() {
        let mut settings = HexSettings::default();
        assert_eq!(
            plate_text(&settings),
            ["KESTREL-04", "SHIELD HOLDING", "LOAD AT 74% OF LIMIT"]
        );
        settings.title = " quota holding ".into();
        assert_eq!(plate_text(&settings)[1], "QUOTA HOLDING");
    }
    #[gpui::test]
    async fn field_fits_the_existing_workspace(cx: &mut TestAppContext) {
        for (width, height) in [(800., 600.), (1100., 750.)] {
            let fixture = Fixture::new(&["pack"]);
            let (window, root) = fixture.open_sized(cx, size(px(width), px(height)), |_| {});
            cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            let original = {
                let mut visual = VisualTestContext::from_window(window.into(), cx);
                assert!(visual.debug_bounds("hex-field").is_none());
                visual.debug_bounds("instance-workspace").unwrap()
            };
            root.update(cx, |v, cx| {
                v.theme = ActiveTheme::from_settings("dark", "evangelion", &[]);
                cx.notify();
            });
            cx.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            assert_eq!(visual.debug_bounds("hex-field"), Some(original));
            let top = visual.debug_bounds("hex-top").unwrap();
            let bottom = visual.debug_bounds("hex-bottom").unwrap();
            let library = visual.debug_bounds("instance-library").unwrap();
            assert_eq!(top.top(), original.top());
            assert_eq!(top.bottom(), library.top());
            assert_eq!(bottom.top(), library.bottom());
            assert_eq!(bottom.bottom(), original.bottom());
            assert_eq!(top.size.width, original.size.width);
            assert_eq!(bottom.size.width, original.size.width);
            Fixture::click(cx, window, "instance-tile:pack");
            assert!(root.read_with(cx, |v, _| v.selected_id.as_deref() == Some("pack")));
            fixture.cleanup();
        }
    }
}
