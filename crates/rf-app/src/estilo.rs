//! "Mi estilo": Explorador Azul's short panel for how it looks. Every choice is a setting rustyfiles already has, applied at once.
//! Beside a choice that costs memory stands what was MEASURED on the user's laptop, never an estimate.

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use gpui::*;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, tokens::icon, v_flex};

use crate::azul::home_order;
use crate::prompt::{Body, Button, Kind, segmented};
use crate::settings::{self, AnimPref, BackdropPref, FolderAnimPref, RendererPref, Settings, ThemePref};
use crate::theme::{self, Palette};

// ---------------------------------------------------------------- over the theme's colours

/// The accent colour the user chose (`NO_ACCENT`: the theme's own), and whether something is meant to be seen behind the surfaces.
const NO_ACCENT: u32 = u32::MAX;
static ACCENT: AtomicU32 = AtomicU32::new(NO_ACCENT);
static SEE_THROUGH: AtomicBool = AtomicBool::new(false);
static PICTURE: AtomicBool = AtomicBool::new(false);

/// Taken from the settings whenever they are applied.
pub(crate) fn set(s: &Settings) {
    ACCENT.store(rf_win::accent::parse_hex(&s.accent_color).unwrap_or(NO_ACCENT), Ordering::Relaxed);
    SEE_THROUGH.store(s.backdrop != BackdropPref::Solid, Ordering::Relaxed);
    PICTURE.store(s.background_image.is_some(), Ordering::Relaxed);
}

/// The theme folder's colours are opaque and have an accent of their own: the user's accent goes over it, and the surfaces let the
/// picture or the desktop through when one was asked for.
pub(crate) fn apply(p: &mut Palette) {
    let accent = ACCENT.load(Ordering::Relaxed);
    if accent != NO_ACCENT {
        let c: Hsla = rgb(accent).into();
        p.accent = c;
        p.selection_border = c;
        p.selection = Hsla { a: if p.dark { 0.22 } else { 0.15 }, ..c };
        // (black or white, whichever reads better on it)
        let [_, r, g, b] = accent.to_be_bytes().map(f32::from);
        p.accent_text = if (0.299 * r + 0.587 * g + 0.114 * b) > 140. { black() } else { white() };
    }
    let (clear, picture) = (SEE_THROUGH.load(Ordering::Relaxed), PICTURE.load(Ordering::Relaxed));
    if clear || picture {
        if clear {
            p.window_bg.a = p.window_bg.a.min(0.8);
        }
        p.titlebar_bg = transparent_black();
        p.sidebar_bg = transparent_black();
        for surface in [&mut p.content_bg, &mut p.bar_bg] {
            surface.a = surface.a.min(0.45);
        }
        p.tile_bg.a = p.tile_bg.a.min(0.7);
    }
}

// ---------------------------------------------------------------- the choices

const MODES: [&str; 3] = ["Ligero", "Equilibrado", "Visual"];

/// What a background took in the light mode: memory, and the processor while scrolling (up to 32 % with the solid one).
fn back_cost(back: usize) -> &'static str {
    match back {
        1 => "Medido en modo Ligero: hasta 38 MB, y hasta 64 % del procesador al desplazarte.",
        _ => "Medido en modo Ligero: hasta 43 MB, y hasta 68 % del procesador al desplazarte.",
    }
}

/// What each mode took on the user's laptop, the most of every measurement (`mediciones.md`), or that nobody measured it.
fn mode_cost(mode: usize) -> (&'static str, bool) {
    match mode {
        0 => ("Medido en tu laptop: hasta 29 MB de memoria.", false),
        1 => ("Animaciones suaves. Medido en tu laptop: hasta 40 MB de memoria.", false),
        _ => ("Usa la tarjeta gráfica. Medido en tu laptop: hasta 65 MB. Supera tu límite de 60 MB.", true),
    }
}

fn mode_of(s: &Settings) -> usize {
    match (s.renderer, s.animations) {
        (RendererPref::Cpu, AnimPref::Off) => 0,
        (RendererPref::Cpu, _) => 1,
        _ => 2,
    }
}

fn set_mode(s: &mut Settings, mode: usize) {
    s.renderer = if mode == 2 { RendererPref::Auto } else { RendererPref::Cpu };
    s.animations = if mode == 0 { AnimPref::Off } else { AnimPref::On };
    s.folder_animations = if mode == 2 { FolderAnimPref::Auto } else { FolderAnimPref::Off };
    s.smooth_scroll = mode != 0;
}

/// Everything of this panel as Explorador Azul comes.
fn reset(s: &mut Settings) {
    set_mode(s, 0);
    s.theme = ThemePref::System;
    s.theme_folder = "Explorador Azul".into();
    s.accent_color.clear();
    s.backdrop = BackdropPref::Solid;
    s.background_image = None;
    s.text_percent = 100;
    s.compact_items = false;
    s.home_hidden = vec!["network".into()];
    s.home_order.clear();
}

const COLORS: [(&str, u32); 6] = [("Azul", 0), ("Turquesa", 0x2DB5A3), ("Verde", 0x4CAF6A), ("Violeta", 0x9A7BEA), ("Rosa", 0xE0709C), ("Naranja", 0xE8883A)];

fn block_name(key: &str) -> &'static str {
    match key {
        "search" => "Buscador",
        "quick" => "Acceso rápido",
        "downloads" => "Descargas recientes",
        "drives" => "Discos",
        "devices" => "Teléfonos y cámaras",
        "network" => "Red",
        "recent" => "Archivos recientes",
        _ => "Etiquetas",
    }
}

// ---------------------------------------------------------------- the background picture

/// Asks for a picture and keeps a copy of it no bigger than the screen (`side`: its longer side in pixels), so that a photo of a
/// camera is not held in memory whole. The user's own file is only read.
fn pick_picture(side: u32, cx: &mut App) {
    let (tx, rx) = futures::channel::oneshot::channel::<Option<std::path::PathBuf>>();
    rf_win::sta::run(move |owner| {
        let filters = [("Imágenes", "*.jpg;*.jpeg;*.png;*.webp")];
        let _ = tx.send(rf_win::dialogs::pick(owner, "Imagen de fondo", rf_win::dialogs::Pick::File { filters: &filters }));
    });
    cx.spawn(async move |cx| {
        let Ok(Some(from)) = rx.await else { return };
        let made = cx.background_executor().spawn(async move { reduced_copy(&from, side) }).await;
        cx.update(|cx| match made {
            Ok(path) => settings::update(cx, |s| s.background_image = Some(path)),
            Err(e) => {
                log::warn!("background picture: {e:#}");
                if let Some(w) = crate::workspace::browser_windows(cx).first().copied() {
                    let _ = w.update(cx, |_, window, cx| crate::prompt::notice("No se pudo usar la imagen", "Prueba con otra imagen JPG, PNG o WebP.".into(), window, cx));
                }
            }
        });
    })
    .detach();
}

fn reduced_copy(from: &std::path::Path, side: u32) -> anyhow::Result<std::path::PathBuf> {
    let dir = settings::app_dir().ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    let picture = image::ImageReader::open(from)?.with_guessed_format()?.decode()?;
    let picture = if picture.width().max(picture.height()) > side { picture.thumbnail(side, side) } else { picture };
    // (a name of its own each time: the picture drawn before is remembered by its path)
    let to = dir.join(format!("fondo-{}.jpg", crate::places::now_ms_pub()));
    picture.to_rgb8().save(&to)?;
    // the copies made before are ours and no longer shown
    for old in std::fs::read_dir(&dir)?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if name.starts_with("fondo-") && name.ends_with(".jpg") && old.path() != to {
            let _ = std::fs::remove_file(old.path());
        }
    }
    Ok(to)
}

// ---------------------------------------------------------------- the panel

struct Style {
    focus: FocusHandle,
    _settings: Subscription,
}

impl Render for Style {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let s = cx.global::<Settings>().clone();
        let labels = |l: &[&'static str]| -> Vec<SharedString> { l.iter().map(|t| SharedString::from(*t)).collect() };
        let row = |title: &'static str, control: AnyElement| {
            v_flex().gap_1().child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(title)).child(control)
        };
        let note = |text: &'static str, warn: bool| {
            h_flex()
                .gap_1()
                .items_center()
                .text_xs()
                .text_color(if warn { p.danger } else { p.text_secondary })
                .when(warn, |d| d.child(Icon::new(L::TriangleAlert).size(icon::SM)))
                .child(div().min_w_0().child(text))
        };

        let mode = mode_of(&s);
        let (cost, over) = mode_cost(mode);
        let mode_row = row(
            "Modo",
            v_flex()
                .gap_1()
                .child(segmented("st-mode", &labels(&MODES), mode, &p, |i, _, cx| settings::update(cx, |s| set_mode(s, i))))
                .child(note(cost, over))
                .into_any_element(),
        );

        let back = if s.background_image.is_some() { 2 } else { usize::from(s.backdrop != BackdropPref::Solid) };
        let opacities = [0.1f32, 0.2, 0.35, 0.5];
        let opacity = opacities.iter().position(|o| (o - s.background_opacity).abs() < 0.04).unwrap_or(usize::MAX);
        let back_row = row(
            "Fondo",
            v_flex()
                .gap_1()
                .child(segmented("st-back", &labels(&["Sólido", "Transparente", "Mi imagen"]), back, &p, |i, window, cx| {
                    if i == 2 {
                        let side = window.display(cx).map_or(1366., |d| f32::from(d.bounds().size.width.max(d.bounds().size.height))) * window.scale_factor();
                        return pick_picture(side as u32, cx);
                    }
                    settings::update(cx, |s| {
                        s.background_image = None;
                        s.backdrop = if i == 1 { BackdropPref::Acrylic } else { BackdropPref::Solid };
                    });
                }))
                .when(back == 2, |d| {
                    d.child(segmented("st-opacity", &labels(&["Muy suave", "Suave", "Media", "Fuerte"]), opacity, &p, move |i, _, cx| {
                        settings::update(cx, |s| s.background_opacity = opacities[i])
                    }))
                })
                .when(back != 0, |d| d.child(note(back_cost(back), false)))
                .into_any_element(),
        );

        let current = rf_win::accent::parse_hex(&s.accent_color);
        let mut colors = h_flex().gap_2().flex_wrap();
        for (i, (name, c)) in COLORS.into_iter().enumerate() {
            let on = if c == 0 { current.is_none() } else { current == Some(c) };
            colors = colors.child(
                h_flex()
                    .id(("st-color", i))
                    .h(px(28.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.text } else { p.border })
                    .text_xs()
                    .text_color(p.text)
                    .cursor_pointer()
                    .hover(|d| d.bg(p.hover))
                    .child(div().size(px(14.)).rounded_full().bg(rgb(if c != 0 { c } else if p.dark { 0x4CC2FF } else { 0x0067A8 })))
                    .child(name)
                    .when(on, |d| d.child(Icon::new(L::Check).size(icon::SM)))
                    .on_click(move |_, _, cx| settings::update(cx, |s| s.accent_color = if c == 0 { String::new() } else { rf_win::accent::to_hex(c) })),
            );
        }

        let themes = [ThemePref::System, ThemePref::Light, ThemePref::Dark];
        let theme_row = row(
            "Tema",
            segmented("st-theme", &labels(&["Como Windows", "Claro", "Oscuro"]), themes.iter().position(|t| *t == s.theme).unwrap_or(usize::MAX), &p, move |i, _, cx| {
                settings::update(cx, |s| s.theme = themes[i])
            })
            .into_any_element(),
        );
        let sizes = [93u16, 100, 112, 125];
        let text_row = row(
            "Tamaño del texto",
            segmented("st-text", &labels(&["Pequeño", "Normal", "Grande", "Muy grande"]), sizes.iter().position(|t| *t == s.text_percent).unwrap_or(usize::MAX), &p, move |i, _, cx| {
                settings::update(cx, |s| s.text_percent = sizes[i])
            })
            .into_any_element(),
        );
        let density_row = row(
            "Densidad",
            segmented("st-density", &labels(&["Cómoda", "Compacta"]), usize::from(s.compact_items), &p, |i, _, cx| settings::update(cx, |s| s.compact_items = i == 1)).into_any_element(),
        );

        let order = home_order(&s.home_order);
        let mut blocks = v_flex().gap_0p5();
        for (i, key) in order.iter().copied().enumerate() {
            let on = !s.home_hidden.iter().any(|h| h == key);
            let step = |id: &'static str, symbol: L, to: Option<usize>| {
                let order = order.clone();
                div()
                    .id((id, i))
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::RADIUS_SM)
                    .child(Icon::new(symbol).size(icon::SM).text_color(if to.is_some() { p.text } else { p.text_tertiary }))
                    .when_some(to, |d, to| {
                        d.cursor_pointer().hover(|s| s.bg(p.hover)).on_click(move |_, _, cx| {
                            let mut next: Vec<String> = order.iter().map(|k| k.to_string()).collect();
                            next.swap(i, to);
                            settings::update(cx, |s| s.home_order = next);
                        })
                    })
            };
            blocks = blocks.child(
                h_flex()
                    .h(px(32.))
                    .gap_2()
                    .items_center()
                    .child(crate::settings_view::switch(("st-block", i), &p, on, move |_, cx| {
                        settings::update(cx, |s| {
                            s.home_hidden.retain(|h| h != key);
                            if on {
                                s.home_hidden.push(key.to_string());
                            }
                        })
                    }))
                    .child(div().flex_1().text_sm().text_color(p.text).child(block_name(key)))
                    .child(step("st-up", L::ArrowUp, i.checked_sub(1)))
                    .child(step("st-down", L::ArrowDown, Some(i + 1).filter(|n| *n < order.len()))),
            );
        }

        div()
            .id("mi-estilo")
            .track_focus(&self.focus)
            .max_h(px(470.))
            .overflow_y_scroll()
            .pr_2()
            .child(
                v_flex()
                    .gap_4()
                    .child(mode_row)
                    .child(back_row)
                    .child(row("Color", colors.into_any_element()))
                    .child(theme_row)
                    .child(text_row)
                    .child(density_row)
                    .child(row("Bloques de Inicio", blocks.into_any_element())),
            )
    }
}

/// Opens the panel.
pub(crate) fn show(window: &mut Window, cx: &mut App) {
    let body: crate::prompt::MakeBody = Box::new(move |_submit, _, cx| {
        let view = cx.new(|cx| Style { focus: cx.focus_handle(), _settings: cx.observe_global::<Settings>(|_, cx| cx.notify()) });
        let focus = view.read(cx).focus.clone();
        Body {
            view: view.into(),
            has_keys: Rc::new(|_, _| false),
            enter: Rc::new(move |_, window, cx| window.focus(&focus, cx)),
        }
    });
    let defaults = Button::new("Restablecer", Kind::Normal, |_, _, cx| {
        settings::update(cx, reset);
        Ok(())
    });
    let done = Button::new("Listo", Kind::Primary, |_, _, _| Ok(()));
    crate::prompt::show_form("Mi estilo", Some("Los cambios se aplican al momento.".into()), body, vec![done, defaults], window, cx);
}

#[cfg(test)]
mod tests {
    use super::{mode_of, reset, set_mode};
    use crate::settings::Settings;

    #[test]
    fn each_mode_is_told_from_its_settings_and_the_reset_is_the_light_one() {
        let mut s = Settings::default();
        for mode in 0..3 {
            set_mode(&mut s, mode);
            assert_eq!(mode_of(&s), mode);
        }
        reset(&mut s);
        assert_eq!(mode_of(&s), 0);
    }
}
