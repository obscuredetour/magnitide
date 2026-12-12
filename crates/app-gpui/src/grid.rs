//! The cover grid: rows of covers in a `uniform_list`, so only the rows on
//! screen are laid out. Covers are drawn straight from each book's
//! `cover.jpg` through GPUI's image cache, with no thumbnails yet: one of the
//! things this trial measures is whether that's fast enough.

use std::ops::Range;

use gpui::component::ActiveTheme as _;
use gpui::*;
use magnitide_catalog::BookId;

use crate::shell::{DETAILS_W, Shell};

const CELL_W: f32 = 140.;
const COVER_H: f32 = 210.;
const GAP: f32 = 20.;
const ROW_H: f32 = COVER_H + 64.;
const PAD: f32 = 20.;

impl Shell {
    pub fn render_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(ready) = &self.ready else { return div().into_any_element() };
        let width = f32::from(window.viewport_size().width) - DETAILS_W - 2. * PAD;
        let per_row = ((width + GAP) / (CELL_W + GAP)).floor().max(1.) as usize;
        let count = ready.table.read(cx).delegate().rows.len().div_ceil(per_row);

        uniform_list(
            "covers",
            count,
            cx.processor(move |this: &mut Self, range: Range<usize>, _window, cx| {
                range.map(|row| this.render_cover_row(row, per_row, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&ready.grid_scroll)
        .size_full()
        .into_any_element()
    }

    fn render_cover_row(&self, row: usize, per_row: usize, cx: &mut Context<Self>) -> Div {
        let ready = self.ready.as_ref().expect("grid drawn only when loaded");
        let ids: Vec<BookId> = {
            let rows = &ready.table.read(cx).delegate().rows;
            rows.iter().skip(row * per_row).take(per_row).copied().collect()
        };
        let theme = cx.theme();
        let (muted, primary, surface) = (theme.muted_foreground, theme.primary, theme.muted);

        let cells = ids.into_iter().filter_map(|id| {
            let book = ready.lib.catalog.get(id)?;
            let selected = self.selected == Some(id);
            let title: SharedString = book.title.clone().into();
            let placeholder = {
                let title = title.clone();
                move || {
                    div()
                        .size_full()
                        .p_3()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .text_color(muted)
                        .bg(surface)
                        .child(title.clone())
                        .into_any_element()
                }
            };
            let cover = match book.cover_path(&ready.lib.root) {
                Some(path) => {
                    img(path).size_full().object_fit(ObjectFit::Cover).with_fallback(placeholder).into_any_element()
                }
                None => placeholder(),
            };
            Some(
                div()
                    .id(("cover", id as u64))
                    .w(px(CELL_W))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.select(id, true, cx)))
                    .child(
                        div()
                            .w(px(CELL_W))
                            .h(px(COVER_H))
                            .rounded_md()
                            .overflow_hidden()
                            .border_2()
                            .border_color(if selected { primary } else { transparent_black() })
                            .child(cover),
                    )
                    .child(div().text_sm().truncate().child(title))
                    .child(div().text_xs().text_color(muted).truncate().child(book.authors.join(" & "))),
            )
        });

        div().h(px(ROW_H)).px(px(PAD)).pt(px(GAP)).flex().gap(px(GAP)).children(cells)
    }
}
