//! The status bar's word that OneDrive is closed, while a folder of it is open.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::*;
use rf_ui::{Icon, IconName as L, h_flex, tokens::icon};

use crate::theme::{self, Palette};

struct Asked {
    dir: PathBuf,
    at: Instant,
    closed: Option<PathBuf>,
}

/// What was found for the folder asked about last.
static LAST: Mutex<Option<Asked>> = Mutex::new(None);
/// The same folder is asked about again after this long, and only when the bar is drawn anyway.
const AGAIN: Duration = Duration::from_secs(20);

/// The OneDrive program when it is closed and `dir` is in its folder, as far as is known; asked off this thread.
fn closed_here<V: 'static>(dir: &Path, cx: &mut Context<V>) -> Option<PathBuf> {
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    let (before, fresh) = match last.as_ref().filter(|a| a.dir == dir) {
        Some(a) => (a.closed.clone(), a.at.elapsed() < AGAIN),
        None => (None, false),
    };
    if fresh {
        return before;
    }
    *last = Some(Asked { dir: dir.to_path_buf(), at: Instant::now(), closed: before.clone() });
    drop(last);
    let (asked, was) = (dir.to_path_buf(), before.clone());
    cx.spawn(async move |this, cx| {
        let look = asked.clone();
        let now = cx.background_executor().spawn(async move { rf_win::onedrive::closed_for(&look) }).await;
        if now == was {
            return;
        }
        if let Some(a) = LAST.lock().unwrap_or_else(|p| p.into_inner()).as_mut().filter(|a| a.dir == asked) {
            a.closed = now;
        }
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
    before
}

pub(crate) fn closed_note<V: 'static>(dir: &Path, p: &Palette, cx: &mut Context<V>) -> Option<AnyElement> {
    let exe = closed_here(dir, cx)?;
    Some(
        h_flex()
            .id("onedrive-closed")
            .h(px(22.))
            .px_2()
            .gap_1()
            .items_center()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.danger)
            .text_color(p.text)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(Icon::new(L::TriangleAlert).size(icon::XS).text_color(p.danger))
            .child("OneDrive está cerrado: lo nuevo no se sube")
            .on_click(move |_, window, cx| ask_open(exe.clone(), window, cx))
            .into_any_element(),
    )
}

/// Opening it moves files both ways, so that is said first.
fn ask_open(exe: PathBuf, window: &mut Window, cx: &mut App) {
    crate::prompt::show(
        "¿Abrir OneDrive?",
        Some(
            "Subirá lo que está pendiente en esta PC y traerá los cambios hechos en tus otros equipos, también lo que allí se eliminó. Si lleva mucho \
             tiempo cerrado, puede tardar y usar bastante internet."
                .into(),
        ),
        None,
        vec![
            crate::prompt::Button::new("Abrir OneDrive", crate::prompt::Kind::Normal, move |_, _, cx| {
                if let Some(a) = LAST.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
                    a.closed = None;
                    a.at = Instant::now();
                }
                let exe = exe.clone();
                cx.background_executor()
                    .spawn(async move {
                        if let Err(e) = std::process::Command::new(&exe).arg("/background").spawn() {
                            log::warn!("OneDrive did not start: {e}");
                        }
                    })
                    .detach();
                Ok(())
            }),
            crate::prompt::Button::new(crate::t!("İptal"), crate::prompt::Kind::Primary, |_, _, _| Ok(())),
        ],
        window,
        cx,
    );
}
