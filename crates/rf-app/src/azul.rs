//! What Explorador Azul adds to rustyfiles: "Mover a…" (favourite and last used folders, with a search), the "Enviar" menu, Home's
//! search strip and its recent downloads. The texts are Spanish only: this fork has one user and one language.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::*;
use rf_ui::input::{InputEvent, InputState};
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, tokens::icon, v_flex};
use rf_win::fileops::Transfer;
use rf_win::known::KnownFolder;

use crate::fluent_menu::{Item, MenuIcon};
use crate::folder_view::FolderView;
use crate::prompt::{Body, Button, Kind};
use crate::theme::{self, Palette};

/// Told when a move is done, to read the list again.
pub(crate) type Done = Rc<dyn Fn(&mut App)>;

/// How many last used folders are kept, and how many rows the dialog lists.
const RECENT_KEPT: usize = 6;
const ROWS: usize = 10;

/// The blocks of Home in their default order. A saved order (`Settings::home_order`) may leave some out: they follow at the end.
pub(crate) const HOME_BLOCKS: [&str; 8] = ["search", "quick", "downloads", "drives", "devices", "network", "recent", "tags"];

pub(crate) fn home_order(saved: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::with_capacity(HOME_BLOCKS.len());
    for k in saved.iter().filter_map(|s| HOME_BLOCKS.into_iter().find(|b| b == s)).chain(HOME_BLOCKS) {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

fn name_of(p: &Path) -> String {
    rf_win::localized::label_if_known(p).map_or_else(|| rf_core::history::display_name(p), |l| l.to_string())
}

// ---------------------------------------------------------------- Mover a…

/// Moves `sources` into `dest` through the Status Center (progress, the same-name question, Undo) and remembers the folder.
fn move_into(sources: Vec<PathBuf>, dest: PathBuf, done: Done, cx: &mut App) {
    let asked = dest.clone();
    let there = cx.background_executor().spawn(async move { asked.is_dir() });
    cx.spawn(async move |cx| {
        let there = there.await;
        cx.update(|cx| {
            if !there {
                if let Some(w) = cx.active_window().or_else(|| crate::workspace::browser_windows(cx).first().copied()) {
                    let text = format!("No se movió nada. Esta carpeta ya no existe o no está disponible:\n{}", dest.display());
                    let _ = w.update(cx, |_, window, cx| crate::prompt::notice("No se encontró la carpeta", text, window, cx));
                }
                return;
            }
            let used = dest.clone();
            crate::settings::update(cx, |s| {
                s.move_recent.retain(|p| *p != used);
                s.move_recent.insert(0, used);
                s.move_recent.truncate(RECENT_KEPT);
            });
            crate::status_center::transfer_then(cx, Transfer::Move, sources, dest, move |_, cx| done(cx));
        });
    })
    .detach();
}

/// Windows' folder dialog, then the move.
fn pick_and_move(sources: Vec<PathBuf>, done: Done, cx: &mut App) {
    let (tx, rx) = futures::channel::oneshot::channel::<Option<PathBuf>>();
    rf_win::sta::run(move |owner| {
        let _ = tx.send(rf_win::dialogs::pick(owner, "Mover a…", rf_win::dialogs::Pick::Folder));
    });
    cx.spawn(async move |cx| {
        let Ok(Some(dest)) = rx.await else { return };
        cx.update(|cx| move_into(sources, dest, done, cx));
    })
    .detach();
}

/// Whether `dest` can take `sources`: not where they already are, and not one of them or a folder inside one.
fn can_take(sources: &[PathBuf], dest: &Path) -> bool {
    !sources.iter().any(|s| dest.starts_with(s)) && !sources.iter().all(|s| s.parent() == Some(dest))
}

struct MoveTo {
    input: Entity<InputState>,
    sources: Vec<PathBuf>,
    /// The user's own folders and the ones visited, read once when the dialog opens.
    known: Vec<PathBuf>,
    visited: Vec<PathBuf>,
    selected: usize,
    done: Done,
    _sub: Subscription,
}

impl MoveTo {
    fn new(sources: Vec<PathBuf>, done: Done, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar una carpeta"));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.selected = 0;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some((_, dest)) = this.rows(cx).into_iter().nth(this.selected) {
                    this.choose(dest, window, cx);
                }
            }
            _ => {}
        });
        let known = [KnownFolder::Documents, KnownFolder::Desktop, KnownFolder::Pictures, KnownFolder::Videos, KnownFolder::Music, KnownFolder::Downloads]
            .into_iter()
            .filter_map(|k| k.path())
            .collect();
        let visited = crate::folder_history::snapshot().into_iter().map(|v| v.path).collect();
        Self { input, sources, known, visited, selected: 0, done, _sub: sub }
    }

    /// The folders offered, each with the heading it stands under.
    fn rows(&self, cx: &App) -> Vec<(&'static str, PathBuf)> {
        let s = cx.global::<crate::settings::Settings>();
        let q = rf_core::entry::fold_case(self.input.read(cx).value().trim());
        let mut groups: Vec<(&'static str, &[PathBuf])> = vec![("Favoritas", s.move_favorites.as_slice()), ("Últimas usadas", s.move_recent.as_slice()), ("Tus carpetas", self.known.as_slice())];
        if !q.is_empty() {
            groups.push(("Visitadas", self.visited.as_slice()));
        }
        let mut out: Vec<(&'static str, PathBuf)> = Vec::new();
        for (head, list) in groups {
            for p in list {
                if out.len() >= ROWS {
                    return out;
                }
                let hit = q.is_empty() || rf_core::entry::fold_case(&name_of(p)).contains(&q) || rf_core::entry::fold_case(&p.to_string_lossy()).contains(&q);
                if hit && can_take(&self.sources, p) && !out.iter().any(|(_, o)| o == p) {
                    out.push((head, p.clone()));
                }
            }
        }
        out
    }

    fn choose(&mut self, dest: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let (sources, done) = (self.sources.clone(), self.done.clone());
        crate::prompt::close(window, cx);
        cx.defer(move |cx| move_into(sources, dest, done, cx));
    }
}

impl Render for MoveTo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let rows = self.rows(cx);
        let n = rows.len();
        let selected = self.selected.min(n.saturating_sub(1));
        let favorites = cx.global::<crate::settings::Settings>().move_favorites.clone();
        let mut list = v_flex().gap_0p5();
        let mut last = "";
        for (i, (head, path)) in rows.into_iter().enumerate() {
            if head != last {
                last = head;
                list = list.child(div().pt_2().pb_1().text_xs().text_color(p.text_secondary).child(head));
            }
            let fav = favorites.contains(&path);
            let (go, star) = (path.clone(), path.clone());
            list = list.child(
                h_flex()
                    .id(("move-row", i))
                    .h(px(40.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if i == selected { p.accent } else { transparent_black() })
                    .when(i == selected, |d| d.bg(p.selection))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(Icon::new(L::Folder).size(icon::MD).text_color(p.accent))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name_of(&path)))
                            .child(div().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(path.to_string_lossy().into_owned())),
                    )
                    .child(
                        div()
                            .id(("move-star", i))
                            .px_2()
                            .py_1()
                            .flex_shrink_0()
                            .rounded(theme::RADIUS_SM)
                            .text_xs()
                            .text_color(if fav { p.accent } else { p.text_secondary })
                            .hover(|s| s.bg(p.pressed))
                            .child(if fav { "Quitar favorita" } else { "Hacer favorita" })
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                let star = star.clone();
                                crate::settings::update(cx, |s| {
                                    if fav {
                                        s.move_favorites.retain(|f| *f != star);
                                    } else {
                                        s.move_favorites.push(star);
                                    }
                                });
                                cx.notify();
                            })),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(go.clone(), window, cx))),
            );
        }
        v_flex()
            .gap_2()
            .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                match ev.keystroke.key.as_str() {
                    "down" if n > 0 => this.selected = (selected + 1) % n,
                    "up" if n > 0 => this.selected = (selected + n - 1) % n,
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(crate::text_menu::palette_input(&self.input, &p, L::Search))
            .when(n == 0, |d| d.child(div().py_3().text_sm().text_color(p.text_secondary).child("Ninguna carpeta coincide. Usa «Elegir otra carpeta…».")))
            .child(list)
    }
}

/// The "Mover a…" dialog for `sources`.
pub(crate) fn show_move(sources: Vec<PathBuf>, done: Done, window: &mut Window, cx: &mut App) {
    if sources.is_empty() {
        return;
    }
    let what = match sources.as_slice() {
        [one] => format!("«{}»", rf_core::history::display_name(one)),
        many => format!("{} elementos", many.len()),
    };
    let (body_sources, body_done) = (sources.clone(), done.clone());
    let body: crate::prompt::MakeBody = Box::new(move |_submit, window, cx| {
        let view = cx.new(|cx| MoveTo::new(body_sources, body_done, window, cx));
        let input = view.read(cx).input.clone();
        let keys = input.clone();
        Body {
            view: view.into(),
            has_keys: Rc::new(move |window: &Window, cx: &App| keys.read(cx).focus_handle(cx).is_focused(window)),
            enter: Rc::new(move |_first: bool, window: &mut Window, cx: &mut App| {
                let handle = input.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }),
        }
    });
    let other = Button::new("Elegir otra carpeta…", Kind::Normal, move |_, _, cx| {
        pick_and_move(sources.clone(), done.clone(), cx);
        Ok(())
    });
    crate::prompt::show_form("Mover a…", Some(format!("Elige a dónde mover {what}. Puedes deshacerlo con Ctrl+Z.")), body, vec![other, Button::cancel()], window, cx);
}

// ---------------------------------------------------------------- Enviar

/// The "Enviar" menu for files on the disk: only ways that were seen working on Windows 10.
pub(crate) fn send_items(paths: Vec<PathBuf>) -> Vec<Item> {
    let (copy, share, zip) = (paths.clone(), paths.clone(), paths);
    vec![
        Item::action("Copiar para pegar en un chat", MenuIcon::Lucide(L::Copy), move |_, cx| {
            let paths = copy.clone();
            crate::cut_marks::cutting(None);
            cx.refresh_windows();
            rf_win::sta::run_clipboard(move |owner| {
                if let Err(e) = rf_win::clipboard::set_files(owner, &paths, Transfer::Copy) {
                    log::warn!("clipboard: {e:#}");
                }
            });
        }),
        Item::action("Compartir con Windows…", MenuIcon::Lucide(L::Share2), move |window, cx| {
            crate::share::open(crate::look::window::hwnd_of(window), share.clone(), cx)
        }),
        Item::action("Comprimir en un ZIP", MenuIcon::Lucide(L::FileArchive), move |_, cx| crate::ctx_menu::compress(cx, zip.clone(), rf_archive::Format::Zip)),
    ]
}

// ---------------------------------------------------------------- Home

/// The kinds of the search strip: what is shown, and the word the search understands.
const KINDS: [(&str, &str); 3] = [("Documentos", "kind:document"), ("Videos", "kind:video"), ("Imágenes", "kind:picture")];

/// The search text for what was typed and the filters. The date word is Windows' own for a Spanish system. Pure.
fn query_of(text: &str, kind: Option<usize>, since: Option<&str>) -> String {
    let mut words = vec![text.trim().to_string()];
    words.extend(kind.map(|k| KINDS[k].1.to_string()));
    words.extend(since.map(|d| format!("fechademodificación:>={d}")));
    words.retain(|w| !w.is_empty());
    words.join(" ")
}

/// Monday of this week, as a Spanish Windows writes a date.
fn monday() -> String {
    use chrono::Datelike as _;
    let today = chrono::Local::now().date_naive();
    (today - chrono::Duration::days(i64::from(today.weekday().num_days_from_monday()))).format("%d/%m/%Y").to_string()
}

/// Home's big search box with its filters.
pub(crate) struct HomeSearch {
    pub(crate) input: Entity<InputState>,
    kind: Option<usize>,
    week: bool,
    folder: WeakEntity<FolderView>,
    _sub: Subscription,
}

impl HomeSearch {
    pub(crate) fn new(folder: WeakEntity<FolderView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Buscar en tus archivos"));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.run(cx);
            }
        });
        Self { input, kind: None, week: false, folder, _sub: sub }
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        let since = self.week.then(monday);
        let query = query_of(&self.input.read(cx).value(), self.kind, since.as_deref());
        let Some(root) = KnownFolder::Profile.path().filter(|_| !query.is_empty()) else { return };
        let folder = self.folder.clone();
        cx.defer(move |cx| {
            let _ = folder.update(cx, |v, cx| v.navigate(rf_core::Location::Search { root, query }, cx));
        });
    }
}

impl Render for HomeSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        // (a filter that is on also has a check mark: not told by its colour alone)
        let chip = |id: &'static str, label: &'static str, on: bool| {
            h_flex()
                .id(id)
                .px_3()
                .py_1()
                .gap_1()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(if on { p.accent } else { p.border })
                .when(on, |d| d.bg(p.selection).child(Icon::new(L::Check).size(icon::SM).text_color(p.accent)))
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .child(label)
        };
        const IDS: [&str; 3] = ["home-kind-doc", "home-kind-video", "home-kind-image"];
        let mut chips = h_flex().gap_2().flex_wrap().items_center();
        for (i, (label, _)) in KINDS.into_iter().enumerate() {
            chips = chips.child(chip(IDS[i], label, self.kind == Some(i)).on_click(cx.listener(move |this, _, _, cx| {
                this.kind = (this.kind != Some(i)).then_some(i);
                cx.notify();
            })));
        }
        chips = chips.child(chip("home-week", "Esta semana", self.week).on_click(cx.listener(|this, _, _, cx| {
            this.week = !this.week;
            cx.notify();
        })));
        v_flex()
            .max_w(px(900.))
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(crate::text_menu::palette_input(&self.input, &p, L::Search)))
                    .child(crate::settings_view::button("home-search-go", &p, "Buscar", {
                        let me = cx.entity().downgrade();
                        move |_, cx| {
                            let _ = me.update(cx, |v, cx| v.run(cx));
                        }
                    }))
                    .child(crate::settings_view::button("home-style", &p, "Mi estilo", crate::estilo::show)),
            )
            .child(chips)
    }
}

impl FolderView {
    /// Home's search strip, made when Home is first drawn with the cursor in it, and let go when the tab shows something else.
    pub(crate) fn keep_home_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = matches!(self.location(), rf_core::Location::Home)
            && !self.picking
            && !cx.global::<crate::settings::Settings>().home_hidden.iter().any(|k| k == "search");
        if !wanted {
            self.home_search = None;
            return;
        }
        if self.home_search.is_some() {
            return;
        }
        let me = cx.entity().downgrade();
        self.home_search = Some(cx.new(|cx| HomeSearch::new(me, window, cx)));
        // (on the next frame: a box that is not drawn yet cannot take the keyboard; and only from the list, never from another box)
        cx.on_next_frame(window, |this, window, cx| {
            let free = window.focused(cx).is_none_or(|f| f == this.focus_handle(cx));
            if let Some(s) = this.home_search.clone().filter(|_| free) {
                let handle = s.read(cx).input.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
        });
    }

    pub(crate) fn typing_in_home_search(&self, window: &Window, cx: &App) -> bool {
        self.home_search.as_ref().is_some_and(|s| s.read(cx).input.read(cx).focus_handle(cx).is_focused(window))
    }

    fn reread_when_done(&self, cx: &mut Context<Self>) -> Done {
        let me = cx.entity().downgrade();
        Rc::new(move |cx| {
            let _ = me.update(cx, |v, cx| v.refresh(cx));
        })
    }

    /// The command bar's "Mover a…".
    pub(crate) fn move_to_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let done = self.reread_when_done(cx);
        show_move(self.selection_paths(), done, window, cx);
    }

    /// The last files that came into Downloads, each with its three commands.
    pub(crate) fn home_downloads(&mut self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let files = crate::places::last_downloads();
        if files.is_empty() {
            return None;
        }
        let command = |id: ElementId, label: &'static str| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .flex_shrink_0()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.border)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .child(label)
        };
        let mut list = v_flex().max_w(px(900.)).gap_1();
        for (i, f) in files.into_iter().enumerate() {
            let ext = f.name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
            let (open, mv, send) = (f.target.clone(), f.target.clone(), f.target.clone());
            let detail = format!("{} · {}", f.size.map(rf_core::format::size).unwrap_or_default(), rf_core::format::datetime(f.used_ms));
            list = list.child(
                h_flex()
                    .id(("home-dl", i))
                    .min_h(px(40.))
                    .px_2()
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .hover(|s| s.bg(p.hover))
                    .child(Icon::new(crate::icons::icon_for(crate::icons::category_for_ext(&ext))).size(icon::MD).text_color(p.accent))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().overflow_hidden().text_ellipsis().whitespace_nowrap().child(f.name))
                            .child(div().text_xs().text_color(p.text_secondary).whitespace_nowrap().child(detail)),
                    )
                    .child(command(("home-dl-open", i).into(), "Abrir").on_click(cx.listener(move |_, _, _, cx| crate::folder_view::open_in_background(open.clone(), cx))))
                    .child(command(("home-dl-move", i).into(), "Mover a…").on_click(cx.listener(move |this, _, window, cx| {
                        let done = this.reread_when_done(cx);
                        show_move(vec![mv.clone()], done, window, cx);
                    })))
                    .child(command(("home-dl-send", i).into(), "Enviar").on_click(cx.listener(move |_, ev: &ClickEvent, window, cx| {
                        crate::fluent_menu::show(crate::fluent_menu::Menu { quick: Vec::new(), items: send_items(vec![send.clone()]) }, ev.position(), window, cx);
                    }))),
            );
        }
        Some(list.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{HOME_BLOCKS, can_take, home_order, query_of};
    use std::path::{Path, PathBuf};

    #[test]
    fn a_saved_order_comes_first_and_nothing_is_lost() {
        assert_eq!(home_order(&[]), HOME_BLOCKS);
        let order = home_order(&["recent".into(), "nope".into(), "recent".into(), "search".into()]);
        assert_eq!(order[..2], ["recent", "search"]);
        assert_eq!(order.len(), HOME_BLOCKS.len());
    }

    #[test]
    fn a_folder_is_not_offered_to_what_is_in_it_or_holds_it() {
        let s = [PathBuf::from(r"C:\a\b")];
        assert!(!can_take(&s, Path::new(r"C:\a")) && !can_take(&s, Path::new(r"C:\a\b")) && !can_take(&s, Path::new(r"C:\a\b\c")));
        assert!(can_take(&s, Path::new(r"C:\d")));
    }

    #[test]
    fn the_filters_join_the_text() {
        assert_eq!(query_of(" informe ", Some(0), Some("21/12/2026")), "informe kind:document fechademodificación:>=21/12/2026");
        assert_eq!(query_of("  ", None, None), "");
    }
}
