//! The list view: Kit's `DataTable` over the catalog. The delegate owns the
//! display order (the search's matches, sorted in Rust as in the Tauri app),
//! and the cover grid reads the same order, so both views agree.

use std::sync::Arc;

use gpui::component::table::{Column, ColumnSort, TableDelegate, TableState};
use gpui::*;
use magnitide_catalog::{Book, BookId, Catalog, Query, SortDir, SortKey, format_number, sort_books};

struct Col {
    key: &'static str,
    name: &'static str,
    width: f32,
    sort: Option<SortKey>,
}

const COLUMNS: &[Col] = &[
    Col { key: "title", name: "Title", width: 320., sort: Some(SortKey::Title) },
    Col { key: "authors", name: "Authors", width: 220., sort: Some(SortKey::Author) },
    Col { key: "series", name: "Series", width: 220., sort: Some(SortKey::Series) },
    Col { key: "rating", name: "Rating", width: 90., sort: Some(SortKey::Rating) },
    Col { key: "tags", name: "Tags", width: 220., sort: None },
    Col { key: "publisher", name: "Publisher", width: 170., sort: Some(SortKey::Publisher) },
    Col { key: "published", name: "Published", width: 100., sort: Some(SortKey::Published) },
    Col { key: "added", name: "Added", width: 110., sort: Some(SortKey::Added) },
    Col { key: "size", name: "Size", width: 90., sort: Some(SortKey::Size) },
];

pub struct BookTable {
    catalog: Arc<Catalog>,
    /// The books shown, in display order.
    pub rows: Vec<BookId>,
    columns: Vec<Column>,
    /// The header's sort, or title A→Z when it has none.
    sort: Option<(SortKey, SortDir)>,
}

impl BookTable {
    pub fn new(catalog: Arc<Catalog>) -> Self {
        let columns = COLUMNS
            .iter()
            .map(|c| {
                let col = Column::new(c.key, c.name).width(px(c.width));
                if c.sort.is_some() { col.sortable() } else { col }
            })
            .collect();
        let mut table = Self { rows: Vec::new(), catalog, columns, sort: None };
        table.filter(None);
        table
    }

    /// Show the books `query` matches (all of them for `None`), in the current sort.
    pub fn filter(&mut self, query: Option<&Query>) {
        self.rows = self.catalog.books.iter().filter(|b| query.is_none_or(|q| q.matches(b))).map(|b| b.id).collect();
        self.apply_sort();
    }

    fn apply_sort(&mut self) {
        let (key, dir) = self.sort.unwrap_or((SortKey::Title, SortDir::Asc));
        let catalog = self.catalog.clone();
        let mut books: Vec<&Book> = self.rows.iter().filter_map(|&id| catalog.get(id)).collect();
        sort_books(&mut books, key, dir);
        self.rows = books.iter().map(|b| b.id).collect();
    }

    pub fn book(&self, row_ix: usize) -> Option<&Book> {
        self.catalog.get(*self.rows.get(row_ix)?)
    }

    fn cell_text(&self, row_ix: usize, col_ix: usize) -> String {
        let Some(b) = self.book(row_ix) else { return String::new() };
        match COLUMNS[col_ix].key {
            "title" => b.title.clone(),
            "authors" => b.authors.join(" & "),
            "series" => series_line(b).unwrap_or_default(),
            "rating" => b.stars().map(stars).unwrap_or_default(),
            "tags" => b.tags.join(", "),
            "publisher" => b.publisher.clone().unwrap_or_default(),
            "published" => b.pubdate.map(|d| d.format("%Y").to_string()).unwrap_or_default(),
            "added" => b.timestamp.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(),
            "size" => b.formats.iter().map(|f| f.size).max().map(file_size).unwrap_or_default(),
            _ => String::new(),
        }
    }
}

impl TableDelegate for BookTable {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn perform_sort(&mut self, col_ix: usize, sort: ColumnSort, _: &mut Window, _: &mut Context<TableState<Self>>) {
        self.sort = COLUMNS[col_ix].sort.and_then(|key| match sort {
            ColumnSort::Ascending => Some((key, SortDir::Asc)),
            ColumnSort::Descending => Some((key, SortDir::Desc)),
            ColumnSort::Default => None,
        });
        self.apply_sort();
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div().truncate().child(self.cell_text(row_ix, col_ix))
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        Some(self.cell_text(row_ix, col_ix).into())
    }
}

/// "The Expanse [3]", "Collected Stories [1–3]".
pub fn series_line(b: &Book) -> Option<String> {
    let name = b.series.as_ref()?;
    Some(format!("{name} [{}]", format_number(b.series_index, b.series_end)))
}

pub fn stars(n: f32) -> String {
    let whole = n.floor() as usize;
    let half = if n.fract() >= 0.5 { "½" } else { "" };
    format!("{}{half}", "★".repeat(whole))
}

pub fn file_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} B"),
    }
}
