//! The window: a toolbar (search, Grid / Table), the library view, the
//! details panel and a status line with the timings this trial is for.

use std::path::PathBuf;
use std::time::Instant;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::component::table::{DataTable, TableEvent, TableState};
use gpui::component::{ActiveTheme as _, h_flex, v_flex};
use gpui::*;
use magnitide_catalog::{BookId, Query};

use crate::library::{self, Kind, Loaded};
use crate::table::BookTable;

pub const DETAILS_W: f32 = 380.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Grid,
    Table,
}

pub struct Ready {
    pub lib: Loaded,
    pub table: Entity<TableState<BookTable>>,
    pub grid_scroll: UniformListScrollHandle,
    search: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

pub struct Shell {
    path: PathBuf,
    pub ready: Option<Ready>,
    error: Option<String>,
    pub selected: Option<BookId>,
    mode: Mode,
    status: SharedString,
}

impl Shell {
    pub fn new(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let load_path = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let repeat = std::env::var("MAGNITIDE_TRIAL_REPEAT").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
            let loaded = cx.background_spawn(async move { library::load(&load_path, repeat) }).await;
            this.update_in(cx, |this, window, cx| this.loaded(loaded, window, cx))
        })
        .detach_and_log_err(cx);

        Self { path, ready: None, error: None, selected: None, mode: Mode::Grid, status: "Opening…".into() }
    }

    fn loaded(&mut self, loaded: anyhow::Result<Loaded>, window: &mut Window, cx: &mut Context<Self>) {
        let lib = match loaded {
            Ok(lib) => lib,
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                cx.notify();
                return;
            }
        };
        let books = lib.catalog.books.len();
        let opened = lib.took;

        let t = Instant::now();
        let catalog = lib.catalog.clone();
        let table = cx.new(|cx| TableState::new(BookTable::new(catalog), window, cx).col_movable(false));
        let first_sort = t.elapsed();

        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search: author:le guin tag:sf #pages:300"));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    let text = state.read(cx).value().to_string();
                    this.search(&text, cx);
                }
            }),
            cx.subscribe_in(&table, window, |this, table, event: &TableEvent, _, cx| {
                if let TableEvent::SelectRow(ix) = event
                    && let Some(&id) = table.read(cx).delegate().rows.get(*ix)
                {
                    this.select(id, false, cx);
                }
            }),
        ];

        let kind = match lib.kind {
            Kind::Magnitide => "Magnitide library",
            Kind::Calibre => "calibre library, read-only",
        };
        eprintln!("opened {} ({books} books) in {opened:?}; first sort {first_sort:?}", lib.root.display());
        self.status = format!(
            "{} ({kind}) · {books} books · opened in {} ms · sorted in {} ms",
            lib.name,
            opened.as_millis(),
            first_sort.as_millis()
        )
        .into();
        self.ready = Some(Ready {
            lib,
            table,
            grid_scroll: UniformListScrollHandle::new(),
            search,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn search(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(ready) = &self.ready else { return };
        let query = match text.trim() {
            "" => None,
            q => match Query::parse(q) {
                Ok(q) => Some(q),
                Err(e) => {
                    self.status = format!("Search: {e}").into();
                    cx.notify();
                    return;
                }
            },
        };
        let t = Instant::now();
        let shown = ready.table.update(cx, |table, cx| {
            table.delegate_mut().filter(query.as_ref());
            table.refresh(cx);
            table.delegate().rows.len()
        });
        self.status =
            format!("{shown} of {} books · search {} ms", ready.lib.catalog.books.len(), t.elapsed().as_millis())
                .into();
        cx.notify();
    }

    /// Select a book. From the grid, the table's selection follows, so
    /// switching views keeps it.
    pub fn select(&mut self, id: BookId, sync_table: bool, cx: &mut Context<Self>) {
        self.selected = Some(id);
        if sync_table && let Some(ready) = &self.ready {
            ready.table.update(cx, |table, cx| {
                if let Some(ix) = table.delegate().rows.iter().position(|&r| r == id) {
                    table.set_selected_row(ix, cx);
                }
            });
        }
        cx.notify();
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mode_button = |id: &'static str, label: &'static str, mode: Mode, current: Mode| {
            let b = Button::new(id).label(label).on_click(cx.listener(move |this, _, _, cx| {
                this.mode = mode;
                cx.notify();
            }));
            if mode == current { b.primary() } else { b.ghost() }
        };
        h_flex()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().flex_1().children(self.ready.as_ref().map(|r| Input::new(&r.search))))
            .child(mode_button("grid", "Grid", Mode::Grid, self.mode))
            .child(mode_button("table", "Table", Mode::Table, self.mode))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, fg, muted, border, accent) =
            (theme.background, theme.foreground, theme.muted_foreground, theme.border, theme.accent);

        let body = if let Some(error) = &self.error {
            div().p_4().child(format!("Couldn't open {}: {error}", self.path.display())).into_any_element()
        } else if let Some(ready) = &self.ready {
            let view = match self.mode {
                Mode::Grid => self.render_grid(window, cx),
                Mode::Table => DataTable::new(&ready.table).into_any_element(),
            };
            h_flex()
                .flex_1()
                .min_h_0()
                .child(div().flex_1().min_w_0().h_full().child(view))
                .child(self.render_details(cx))
                .into_any_element()
        } else {
            div().p_4().text_color(muted).child(format!("Opening {}…", self.path.display())).into_any_element()
        };

        v_flex()
            .id("shell")
            .size_full()
            .bg(bg)
            .text_color(fg)
            // Drag and drop of files reaches the app; the trial only reports it.
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(accent))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.status =
                    format!("Dropped {} file(s): adding books isn't part of this trial", paths.paths().len()).into();
                cx.notify();
            }))
            .child(self.render_toolbar(cx))
            .child(body)
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .text_color(muted)
                    .border_t_1()
                    .border_color(border)
                    .child(self.status.clone()),
            )
    }
}
