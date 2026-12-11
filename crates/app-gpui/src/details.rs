//! The details panel, written with gpui-rsx to see how markup from the Solid
//! UI carries over. The description is the book's HTML, sanitized as the app
//! does, drawn by Kit's `TextView`.

use gpui::component::ActiveTheme as _;
use gpui::*;
use gpui::base::text::TextView;
use gpui_rsx::rsx;
use magnitide_catalog::Book;

use crate::shell::{DETAILS_W, Shell};
use crate::table::{file_size, series_line, stars};

impl Shell {
    pub fn render_details(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let book = self.ready.as_ref().zip(self.selected).and_then(|(r, id)| r.lib.catalog.get(id).map(|b| (r, b)));

        let Some((ready, book)) = book else {
            return rsx! {
                <div class="h-full p-4 flex-none" w={px(DETAILS_W)} border_l_1 border_color={border} text_color={muted}>
                    {"Select a book to see its details."}
                </div>
            }
            .into_any_element();
        };

        let cover = book.cover_path(&ready.lib.root).map(|path| {
            rsx! {
                <div class="w-full h-[360px] rounded-lg overflow-hidden flex-none">
                    {img(path).size_full().object_fit(ObjectFit::Contain)}
                </div>
            }
        });
        let description = book
            .comments
            .as_deref()
            .map(|html| TextView::html(("description", book.id as u64), magnitide_core::html::sanitize(html)).selectable(true));

        rsx! {
            <div id="details" class="h-full flex-none flex flex-col gap-3 p-4" w={px(DETAILS_W)}
                border_l_1 border_color={border} overflow_y_scroll>
                {...cover}
                <div class="text-lg font-semibold">{book.title.clone()}</div>
                <div text_color={muted}>{book.authors.join(" & ")}</div>
                {for (label, value) in fields(book) {
                    <div class="flex gap-2 text-sm">
                        <div class="w-[84px] flex-none" text_color={muted}>{label}</div>
                        <div class="flex-1 min-w-0">{value}</div>
                    </div>
                }}
                {...description}
            </div>
        }
        .into_any_element()
    }
}

/// The label-value lines under the title, leaving out the empty ones.
fn fields(b: &Book) -> Vec<(&'static str, String)> {
    let formats = b.formats.iter().map(|f| format!("{} ({})", f.format, file_size(f.size))).collect::<Vec<_>>().join(", ");
    [
        ("Series", series_line(b).unwrap_or_default()),
        ("Rating", b.stars().map(stars).unwrap_or_default()),
        ("Tags", b.tags.join(", ")),
        ("Publisher", b.publisher.clone().unwrap_or_default()),
        ("Published", b.pubdate.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()),
        ("Languages", b.languages.join(", ")),
        ("Formats", formats),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .collect()
}
