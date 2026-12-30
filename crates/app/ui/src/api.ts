// Typed wrappers around the Rust commands in `crates/app/src/commands.rs`.
// The argument and result types come from `./bindings`, which ts-rs
// generates from the Rust structs (`cargo test` regenerates them).

import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { batch, createSignal } from 'solid-js';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open, save } from '@tauri-apps/plugin-dialog';

import type { BookDetails } from './bindings/BookDetails';
import type { CoverColor } from './bindings/CoverColor';
import type { Facets } from './bindings/Facets';
import type { FacetValue } from './bindings/FacetValue';
import type { MergeReport } from './bindings/MergeReport';
import type { TagSplit } from './bindings/TagSplit';
import type { ValueField } from './bindings/ValueField';
import type { CustomDetail } from './bindings/CustomDetail';
import type { FormatCount } from './bindings/FormatCount';
import type { LibraryStats } from './bindings/LibraryStats';
import type { CustomField } from './bindings/CustomField';
import type { FieldKind } from './bindings/FieldKind';
import type { FieldValue } from './bindings/FieldValue';
import type { NewField } from './bindings/NewField';
import type { ConversionInfo } from './bindings/ConversionInfo';
import type { ConvertReport } from './bindings/ConvertReport';
import type { CoverPreview } from './bindings/CoverPreview';
import type { DeviceHit } from './bindings/DeviceHit';
import type { DeviceInfo } from './bindings/DeviceInfo';
import type { DeviceKind } from './bindings/DeviceKind';
import type { MatchedBy } from './bindings/MatchedBy';
import type { CollectionsReport } from './bindings/CollectionsReport';
import type { ThumbnailReport } from './bindings/ThumbnailReport';
import type { DeleteReport } from './bindings/DeleteReport';
import type { SeriesLine } from './bindings/SeriesLine';
import type { Shelf } from './bindings/Shelf';
import type { ShelfSource } from './bindings/ShelfSource';
import type { ShelvesMade } from './bindings/ShelvesMade';
import type { ThemeAddon } from './bindings/ThemeAddon';
import type { ThemeAddons } from './bindings/ThemeAddons';
import type { MergeOutcome } from './bindings/MergeOutcome';
import type { RemoveReport } from './bindings/RemoveReport';
import type { SendReport } from './bindings/SendReport';
import type { Installed as InstalledPlugin } from './bindings/Installed';
import type { NativePlugin } from './bindings/NativePlugin';
import type { NativeCapability } from './bindings/NativeCapability';
import type { NativeTrigger } from './bindings/NativeTrigger';
import type { NativeKind } from './bindings/NativeKind';
import type { NativeMenuItem } from './bindings/NativeMenuItem';
import type { NativeActionDone } from './bindings/NativeActionDone';
import type { NativeQuestion } from './bindings/NativeQuestion';
import type { PluginKind } from './bindings/PluginKind';
import type { PluginsStatus } from './bindings/PluginsStatus';
import type { PluginMenus } from './bindings/PluginMenus';
import type { PluginMenu } from './bindings/PluginMenu';
import type { MenuItem as PluginMenuItem } from './bindings/MenuItem';
import type { PluginDone } from './bindings/PluginDone';
import type { PluginMessage } from './bindings/PluginMessage';
import type { PluginAsk } from './bindings/PluginAsk';
import type { PluginOpenBook } from './bindings/PluginOpenBook';
import type { PluginJob } from './bindings/PluginJob';
import type { Configured as PluginConfigured } from './bindings/Configured';
import type { Hooks as PluginHooks } from './bindings/Hooks';
import type { PluginHostStatus } from './bindings/PluginHostStatus';
import type { HostChoice as PluginHostChoice } from './bindings/HostChoice';
import type { CalibreInstall } from './bindings/CalibreInstall';
import type { InstallProgress } from './bindings/InstallProgress';
import type { ApplyReport } from './bindings/ApplyReport';
import type { ServerStatus } from './bindings/ServerStatus';
import type { BackgroundStatus } from './bindings/BackgroundStatus';
import type { UpdateInfo } from './bindings/UpdateInfo';
import type { UpdateProgress } from './bindings/UpdateProgress';
import type { UpdateStatus } from './bindings/UpdateStatus';
import type { TransferProgress } from './bindings/TransferProgress';
import type { Lookup } from './bindings/Lookup';
import type { Match as MetadataMatch } from './bindings/Match';
import type { MatchKind } from './bindings/MatchKind';
import type { SearchResult } from './bindings/SearchResult';
import type { SourceId } from './bindings/SourceId';
import type { SourceRecord } from './bindings/SourceRecord';
import type { SourceStatus } from './bindings/SourceStatus';
import type { AddReport } from './bindings/AddReport';
import type { DropScan } from './bindings/DropScan';
import type { ComicRecord } from './bindings/ComicRecord';
import type { OpenedComic } from './bindings/OpenedComic';
import type { ReadingState } from './bindings/ReadingState';
import type { BookReading } from './bindings/BookReading';
import type { LoggedBook } from './bindings/LoggedBook';
import type { Highlight } from './bindings/Highlight';
import type { LogImport } from './bindings/LogImport';
import type { ReadingLogData } from './bindings/ReadingLogData';
import type { Reader } from './bindings/Reader';
import type { ReadStatus } from './bindings/ReadStatus';
import type { Session as ReadingSession } from './bindings/Session';
import type { BookRow } from './bindings/BookRow';
import type { AuthorSort } from './bindings/AuthorSort';
import type { BookEdit } from './bindings/BookEdit';
import type { BulkEdit } from './bindings/BulkEdit';
import type { BulkReport } from './bindings/BulkReport';
import type { BulkValues } from './bindings/BulkValues';
import type { Shared } from './bindings/Shared';
import type { CacheInfo } from './bindings/CacheInfo';
import type { EditOutcome } from './bindings/EditOutcome';
import type { FileMetadataStatus } from './bindings/FileMetadataStatus';
import type { NameLists } from './bindings/NameLists';
import type { TidyPreview } from './bindings/TidyPreview';
import type { TidyReport } from './bindings/TidyReport';
import type { WritebackPreview } from './bindings/WritebackPreview';
import type { WriteReport } from './bindings/WriteReport';
import type { ImportProgress } from './bindings/ImportProgress';
import type { ImportReport } from './bindings/ImportReport';
import type { LibraryKind } from './bindings/LibraryKind';
import type { LibraryInfo } from './bindings/LibraryInfo';
import type { SortDir } from './bindings/SortDir';
import type { SortKey } from './bindings/SortKey';

export type {
  CoverColor,
  Facets,
  FacetValue,
  MergeReport,
  TagSplit,
  ValueField,
  FormatCount,
  LibraryStats,
  CustomDetail,
  CustomField,
  FieldKind,
  FieldValue,
  NewField,
  AddReport,
  DropScan,
  ComicRecord,
  OpenedComic,
  ReadingState,
  BookReading,
  LoggedBook,
  Highlight,
  LogImport,
  ReadingLogData,
  Reader,
  ReadStatus,
  ReadingSession,
  ApplyReport,
  InstalledPlugin,
  NativePlugin,
  NativeCapability,
  NativeTrigger,
  NativeKind,
  NativeMenuItem,
  NativeActionDone,
  NativeQuestion,
  PluginAsk,
  PluginOpenBook,
  PluginJob,
  PluginConfigured,
  PluginHooks,
  PluginDone,
  PluginKind,
  PluginMenu,
  PluginMenuItem,
  PluginMenus,
  PluginMessage,
  PluginsStatus,
  PluginHostStatus,
  PluginHostChoice,
  CalibreInstall,
  InstallProgress,
  ServerStatus,
  BackgroundStatus,
  UpdateInfo,
  UpdateProgress,
  UpdateStatus,
  AuthorSort,
  BookDetails,
  BookEdit,
  BulkEdit,
  BulkReport,
  BulkValues,
  ConversionInfo,
  ConvertReport,
  CoverPreview,
  DeviceHit,
  DeviceInfo,
  DeviceKind,
  Lookup,
  MatchedBy,
  CollectionsReport,
  DeleteReport,
  SeriesLine,
  Shelf,
  ShelfSource,
  ShelvesMade,
  ThemeAddon,
  ThumbnailReport,
  ThemeAddons,
  MergeOutcome,
  RemoveReport,
  SendReport,
  Shared,
  MatchKind,
  MetadataMatch,
  SearchResult,
  SourceId,
  SourceRecord,
  SourceStatus,
  EditOutcome,
  BookRow,
  FileMetadataStatus,
  CacheInfo,
  ImportProgress,
  ImportReport,
  LibraryInfo,
  LibraryKind,
  NameLists,
  SortDir,
  SortKey,
  TidyPreview,
  TidyReport,
  TransferProgress,
  WritebackPreview,
  WriteReport,
};
export type { FormatInfo } from './bindings/FormatInfo';

export const api = {
  /** Open `path`, or calibre's current/default library when `path` is null. */
  openLibrary: (path: string | null) => invoke<LibraryInfo>('open_library', { path }),
  /** Close the open library, leaving none open. */
  closeLibrary: () => invoke<void>('close_library'),
  /** Create an empty Magnitide library in `path` (then open it). */
  createLibrary: (path: string) => invoke<void>('create_library', { path }),
  /** What kind of library `path` is; null if it isn't one. */
  libraryKindAt: (path: string) => invoke<LibraryKind | null>('library_kind_at', { path }),

  /** Books matching `query` (calibre-style search subset), in `sort` order. */
  /** With `field` (a custom field's key), sorted by that instead of `sort`. */
  listBooks: (query: string, sort: SortKey, dir: SortDir, field: string | null) =>
    invoke<BookRow[]>('list_books', { query, sort, dir, field }),

  /** The open library's custom fields, in order (calibre libraries' too). */
  customFields: () => invoke<CustomField[]>('custom_fields'),
  addCustomField: (field: NewField) => invoke<CustomField>('add_custom_field', { field }),
  /** Rename a field; for a choice field, also set its choices. */
  updateCustomField: (id: number, name: string, choices: string[] | null) =>
    invoke<CustomField>('update_custom_field', { id, name, choices }),
  /** Delete a field and every book's value for it. */
  deleteCustomField: (id: number) => invoke<void>('delete_custom_field', { id }),
  /** Make the comic fields (issue, volume, artists, …) if the library hasn't got them. */
  ensureComicFields: () => invoke<CustomField[]>('ensure_comic_fields'),
  /** Whether CBR comics added to the open library are repacked as CBZ. */
  convertCbrOnAdd: () => invoke<boolean>('convert_cbr_on_add'),
  setConvertCbrOnAdd: (on: boolean) => invoke<void>('set_convert_cbr_on_add', { on }),
  /** The program that reads RAR archives (most CBRs) here: "bsdtar", "7-Zip" or "unrar"; null if none. */
  rarTool: () => invoke<string | null>('rar_tool'),

  bookDetails: (id: number) => invoke<BookDetails>('book_details', { id }),

  /** These books' list rows, in the order asked. */
  bookRows: (ids: number[]) => invoke<BookRow[]>('book_rows', { ids }),

  /** Opens in the system's default app; resolves to the format that was opened. */
  openBook: (id: number, format: string | null = null) => invoke<string>('open_book', { id, format }),

  /** Show the book in the file manager with its most readable file selected. */
  revealBook: (id: number) => invoke<void>('reveal_book', { id }),

  showLibraryFolder: () => invoke<void>('show_library_folder'),

  /** Size of the cover thumbnail cache (all libraries). */
  thumbnailCacheInfo: () => invoke<CacheInfo>('thumbnail_cache_info'),

  clearThumbnailCache: () => invoke<void>('clear_thumbnail_cache'),

  /** These books' cover colours and thumbnail sizes (books without a readable cover are left out). Ask for what's on screen, in chunks. */
  coverColors: (ids: number[]) => invoke<CoverColor[]>('cover_colors', { ids }),

  /** Totals for the sidebar (authors, series, formats, the files' size), from the catalog as it is now. */
  libraryStats: () => invoke<LibraryStats>('library_stats'),

  /** The library's values by kind (authors, tags, …) with how many books have each, most common first. */
  facets: () => invoke<Facets>('facets'),

  /** How many books lack each detail every book should have, by search field (`-field:` finds them), the most lacked first. */
  missing: () => invoke<FacetValue[]>('missing'),

  /** Every book with any of the `from` names gets `to` instead (tags, series, publishers, identifier schemes). */
  mergeValues: (field: ValueField, from: string[], to: string) =>
    invoke<MergeReport>('merge_values', { field, from, to }),

  /** Each tag in `splits` becomes its parts on every book that has it. */
  splitTags: (splits: TagSplit[]) => invoke<MergeReport>('split_tags', { splits }),

  /** Take these names off every book. */
  removeValues: (field: ValueField, names: string[]) => invoke<MergeReport>('remove_values', { field, names }),

  /**
   * Import the open calibre library into a Magnitide library at `dest`
   * (created if new; a repeat import adds only new books). Progress arrives
   * via onImportProgress.
   */
  importCalibreLibrary: (dest: string) => invoke<ImportReport>('import_calibre_library', { dest }),

  /** Rename the open Magnitide library; resolves to the saved name. */
  renameLibrary: (name: string) => invoke<string>('rename_library', { name }),

  /**
   * Add book files and folders to the open Magnitide library (calibre libraries
   * refuse). Progress arrives via onAddProgress; the library is reloaded after.
   * `skipDocuments` leaves out TXT, HTML, RTF, DOCX and ODT files; folders in
   * `exclude` are left out.
   */
  addBooks: (paths: string[], options: { skipDocuments?: boolean; exclude?: string[] } = {}) =>
    invoke<AddReport>('add_books', { paths, ...options }),

  /** Open a book's comic (CBZ, else CB7, else CBR) in the viewer; a RAR or 7z is unpacked first. */
  openComic: (id: number) => invoke<OpenedComic>('open_comic', { id }),
  /** Close the viewer's comic. */
  closeComic: () => invoke<void>('close_comic'),
  /** The reader is at `page` of `pages`: the book's being read, or at the last page, read. */
  saveReadingProgress: (id: number, page: number, pages: number) =>
    invoke<ReadingState | null>('save_reading_progress', { id, page, pages }),
  /** The reading state of every book that has one (the app's reader, synced e-reader positions). */
  readingStates: () => invoke<BookReading[]>('reading_states'),
  /** The reading log (sessions e-readers recorded), its books matched to the open library's. */
  readingLog: (reader?: number) => invoke<ReadingLogData>('reading_log', { reader: reader ?? null }),
  /** Read KOReader's statistics file, Kobalt's database or Kobo's into the reading log (yours, or `reader`'s). */
  importReadingStatistics: (path: string, reader?: number) =>
    invoke<LogImport>('import_reading_statistics', { path, reader: reader ?? null }),
  /** Say a logged book was finished at `at` (seconds since the epoch), whatever its e-reader says; null takes it back. */
  sayFinished: (document: number, at: number | null) => invoke<void>('say_finished', { document, at }),
  /** The passages marked in a reader's logged books (yours, or `reader`'s), each book's in the order they come in it. */
  highlights: (reader?: number) => invoke<Highlight[]>('highlights', { reader: reader ?? null }),
  /** Everyone the log keeps reading for: you first, then the readers added in Settings › Library Server. */
  readers: () => invoke<Reader[]>('readers'),
  /** Keep the reading of whoever signs in to the library server as `name` apart from yours. Returns every reader. */
  addReader: (name: string) => invoke<Reader[]>('add_reader', { name }),
  /** Forget a reader and their reading log. Returns the readers left. */
  removeReader: (reader: number) => invoke<Reader[]>('remove_reader', { reader }),
  /** A reader's own record: statistics.sqlite3 (KOReader), kobalt.sqlite or KoboReader.sqlite; null when cancelled. */
  async chooseStatisticsFile(): Promise<string | null> {
    const picked = await open({
      title: 'Choose statistics.sqlite3 (KOReader), kobalt.sqlite or KoboReader.sqlite',
      multiple: false,
      filters: [{ name: 'Reading statistics', extensions: ['sqlite3', 'sqlite', 'db'] }],
    });
    return typeof picked === 'string' ? picked : null;
  },

  /** What adding these files and folders would find, before anything is copied. */
  scanDrop: (paths: string[]) => invoke<DropScan>('scan_drop', { paths }),

  /**
   * Import the calibre library at `path` into the open Magnitide library,
   * with its tags, series, ratings and custom columns. Progress arrives via
   * onImportProgress.
   */
  importCalibreIntoLibrary: (path: string) => invoke<ImportReport>('import_calibre_into_library', { path }),

  /** Pick book files to add; empty when cancelled. */
  async chooseBookFiles(): Promise<string[]> {
    const picked = await open({
      title: 'Add books',
      multiple: true,
      filters: [{ name: 'Books', extensions: BOOK_EXTENSIONS }],
    });
    return Array.isArray(picked) ? picked : picked ? [picked] : [];
  },

  /** A book's editable fields (Magnitide libraries only). */
  bookEdit: (id: number) => invoke<BookEdit>('book_edit', { id }),

  /** What these books have in common, for the bulk editor. */
  bulkValues: (ids: number[]) => invoke<BulkValues>('bulk_values', { ids }),
  /** What "Fill from a book" would set: `source`'s values wherever the others lack them. Saves nothing. */
  bulkFill: (ids: number[], source: number) => invoke<BulkEdit>('bulk_fill', { ids, source }),

  /** Apply one change to several books, in this order (series numbering). Progress via onBulkProgress. */
  bulkEdit: (ids: number[], change: BulkEdit) => invoke<BulkReport>('bulk_edit', { ids, change }),

  /** How these authors sort: saved sort names, or the automatic ones for new authors. */
  authorSorts: (names: string[]) => invoke<AuthorSort[]>('author_sorts', { names }),

  /** Save an edit; renames the book's folder and files if its title or first author changed. */
  saveBookEdit: (id: number, edit: BookEdit) => invoke<EditOutcome>('save_book_edit', { id, edit }),

  /** Replace a book's cover with an image file. */
  setCoverFromFile: (id: number, path: string) => invoke<void>('set_cover_from_file', { id, path }),

  removeCover: (id: number) => invoke<void>('remove_cover', { id }),

  /** The open library's shelves (none for calibre libraries). */
  listShelves: () => invoke<Shelf[]>('list_shelves'),

  /** A shelf per series or per author with at least `minBooks` books; existing shelves of the same name get the books. */
  makeShelves: (source: ShelfSource, minBooks: number) => invoke<ShelvesMade>('make_shelves', { source, minBooks }),
  createShelf: (name: string) => invoke<Shelf>('create_shelf', { name }),
  renameShelf: (id: number, name: string) => invoke<void>('rename_shelf', { id, name }),
  deleteShelf: (id: number) => invoke<void>('delete_shelf', { id }),
  /** Put books on a shelf; how many weren't on it already. */
  addToShelf: (id: number, bookIds: number[]) => invoke<number>('add_to_shelf', { id, bookIds }),
  /** Take books off a shelf; how many were on it. */
  removeFromShelf: (id: number, bookIds: number[]) => invoke<number>('remove_from_shelf', { id, bookIds }),

  /** Write the library's shelves to a connected Kobo (its own app and KOReader). */
  syncDeviceShelves: (id: string) => invoke<CollectionsReport>('sync_device_shelves', { id }),

  /** Put back the cover thumbnails missing from a Kindle, for the open library's books on it. */
  restoreKindleCovers: (id: string) => invoke<ThumbnailReport>('restore_kindle_covers', { id }),

  /** Delete books; their folders go to the Trash. */
  deleteBooks: (ids: number[]) => invoke<DeleteReport>('delete_books', { ids }),

  /** Remove one format from a book; its file goes to the Trash. */
  removeFormat: (id: number, format: string) => invoke<void>('remove_format', { id, format }),

  /** How many books "Tidy file names" would rename (changes nothing). */
  tidyPreview: () => invoke<TidyPreview>('tidy_preview'),

  /** Rename books whose folder or file names don't match their metadata. */
  tidyFileNames: () => invoke<TidyReport>('tidy_file_names'),

  /** Whether a book's files hold its current metadata; null for calibre libraries. */
  fileMetadataStatus: (id: number) => invoke<FileMetadataStatus | null>('file_metadata_status', { id }),

  /** Write a book's metadata into its EPUB (with the cover) and CBZ (as ComicInfo.xml) files, only those that differ. */
  writeMetadataToFiles: (id: number) => invoke<WriteReport>('write_metadata_to_files', { id }),

  /** How many books "Write metadata to files" would rewrite (changes nothing). */
  writebackPreview: () => invoke<WritebackPreview>('writeback_preview'),

  /** Write every book's metadata into its EPUB and CBZ files that differ from the library. */
  writeAllMetadata: () => invoke<WriteReport>('write_all_metadata'),

  /** Metadata sources and whether each will be asked. */
  metadataSources: () => invoke<SourceStatus[]>('metadata_sources'),

  /** Turn a source on or off; `apiKey` replaces its key ("" clears it, null leaves it). */
  setMetadataSource: (id: SourceId, enabled: boolean, apiKey: string | null = null) =>
    invoke<SourceStatus[]>('set_metadata_source', { id, enabled, apiKey }),

  /** Search the active metadata sources (network). Descriptions come back sanitized. */
  findMetadata: (lookup: Lookup) => invoke<SearchResult>('find_metadata', { lookup }),

  /** Fetch the rest of a record (Open Library descriptions). */
  metadataDetails: (record: SourceRecord) => invoke<SourceRecord>('metadata_details', { record }),

  /** Download a source's cover for display; show it with `remoteCoverUrl(key)`. */
  coverPreview: (url: string) => invoke<CoverPreview>('cover_preview', { url }),

  /** Use a source's cover for a book (applies now). */
  setCoverFromUrl: (id: number, url: string) => invoke<void>('set_cover_from_url', { id, url }),

  /** Connected e-readers and which books of the open library are on them. */
  listDevices: () => invoke<DeviceInfo[]>('list_devices'),

  /** Scan a device again (after books were added or removed on it). */
  rescanDevice: (id: string) => invoke<void>('rescan_device', { id }),

  /** Eject (unmount) a device so it can be unplugged. */
  ejectDevice: (id: string) => invoke<void>('eject_device', { id }),

  /**
   * Copy books to a device (best format for it; EPUBs carry the library's metadata). Formats converted on the way are
   * added to a Magnitide library's books too. Progress via onTransferProgress.
   */
  sendToDevice: (id: string, bookIds: number[], format: string | null = null) =>
    invoke<SendReport>('send_to_device', { id, bookIds, format }),

  /** Delete books' files (and KOReader's notes for them) from a device. */
  removeFromDevice: (id: string, bookIds: number[]) => invoke<RemoveReport>('remove_from_device', { id, bookIds }),

  /** Copy device files into the library: unmatched ones as new books, matched ones as formats their book lacks. */
  importFromDevice: (id: string, paths: string[]) => invoke<AddReport>('import_from_device', { id, paths }),

  /** What can convert here (calibre's ebook-convert, if installed). */
  conversionInfo: () => invoke<ConversionInfo>('conversion_info'),

  /** Formats at least one of these books can be converted to. */
  convertTargets: (bookIds: number[]) => invoke<string[]>('convert_targets', { bookIds }),

  /** Convert books to `to`, adding it to each as a new format. Progress via onConvertProgress. */
  convertBooks: (bookIds: number[], to: string) => invoke<ConvertReport>('convert_books', { bookIds, to }),

  /** Merge book `other` into `keep` (formats, missing cover, tags, identifiers), removing `other`. */
  mergeBooks: (keep: number, other: number) => invoke<MergeOutcome>('merge_books', { keep, other }),

  /** The library server (Settings › Library Server). */
  serverStatus: () => invoke<ServerStatus>('server_status'),

  /** Turn the server on or off, or change its port; `password` replaces it ("" removes it, null leaves it). */
  setServer: (enabled: boolean, port: number, password: string | null = null) =>
    invoke<ServerStatus>('set_server', { enabled, port, password }),

  /** Serving with the window closed, and starting at login (Settings › Library Server). */
  backgroundStatus: () => invoke<BackgroundStatus>('background_status'),

  setKeepServing: (on: boolean) => invoke<BackgroundStatus>('set_keep_serving', { on }),

  setStartAtLogin: (on: boolean) => invoke<BackgroundStatus>('set_start_at_login', { on }),

  /** Whether this copy can update itself, and whether it looks for updates by itself (Settings › About). */
  updateStatus: () => invoke<UpdateStatus>('update_status'),

  setAutoUpdate: (on: boolean) => invoke<UpdateStatus>('set_auto_update', { on }),

  /** A newer version, or null when this is the latest. */
  checkForUpdate: () => invoke<UpdateInfo | null>('check_for_update'),

  /** Download and install what the last check found, then restart into it (progress: onUpdateProgress). */
  installUpdate: () => invoke<void>('install_update'),

  /** A version's release notes, in the browser. */
  openReleaseNotes: (version: string) => invoke<void>('open_release_notes', { version }),

  /** Open a device in the file manager. */
  revealDevice: (id: string) => invoke<void>('reveal_device', { id }),

  /** Names already in the library (authors, tags, series, publishers), for autocomplete. */
  nameLists: () => invoke<NameLists>('name_lists'),

  /** Pick an image for a cover; null when cancelled. */
  async chooseImageFile(): Promise<string | null> {
    const picked = await open({
      title: 'Choose a cover image',
      multiple: false,
      filters: [{ name: 'Images', extensions: ['jpg', 'jpeg', 'png', 'webp', 'gif'] }],
    });
    return typeof picked === 'string' ? picked : null;
  },

  /** Theme add-ons in the themes folder, and files that couldn't be used. */
  themeAddons: () => invoke<ThemeAddons>('theme_addons'),

  /** Check a theme file and copy it into the themes folder. */
  addThemeFile: (path: string) => invoke<ThemeAddons>('add_theme_file', { path }),

  openThemesFolder: () => invoke<void>('open_themes_folder'),

  /** calibre plugins: where they run, each host's state, and the plugins installed. */
  pluginsStatus: () => invoke<PluginsStatus>('plugins_status'),

  /** Where plugins run, with Estuary checked by running it (a missing system library shows here). */
  estuaryStatus: () => invoke<PluginHostStatus>('estuary_status'),

  /** Download and install Estuary; `onPluginHostProgress` reports meanwhile. */
  installEstuary: () => invoke<PluginHostStatus>('install_estuary'),

  /** Install Estuary from its published archive, downloaded by hand (checked by its hash). */
  installEstuaryFromFile: (path: string) => invoke<PluginHostStatus>('install_estuary_from_file', { path }),

  async chooseEstuaryArchive(): Promise<string | null> {
    const picked = await open({
      title: 'Choose the Estuary archive',
      multiple: false,
      filters: [{ name: 'Estuary archive', extensions: ['zst'] }],
    });
    return typeof picked === 'string' ? picked : null;
  },

  cancelPluginHostInstall: () => invoke<void>('cancel_plugin_host_install'),

  /** Remove Estuary (plugins and their settings are kept). */
  removeEstuary: () => invoke<PluginHostStatus>('remove_estuary'),

  /** Install a Magnitide plugin (a .mgp package), or update one already installed. */
  installNativePlugin: (path: string) => invoke<NativePlugin>('install_native_plugin', { path }),

  removeNativePlugin: (name: string) => invoke<NativePlugin[]>('remove_native_plugin', { name }),

  setNativePluginEnabled: (name: string, enabled: boolean) =>
    invoke<NativePlugin[]>('set_native_plugin_enabled', { name, enabled }),

  /** What a Magnitide plugin logged in its recent calls, oldest first. */
  nativePluginLog: (name: string) => invoke<string[]>('native_plugin_log', { name }),

  /** The Magnitide library actions that are on, with their menus (nothing runs for this). */
  nativeActions: () => invoke<NativePlugin[]>('native_actions'),

  /**
   * Run a Magnitide library action's menu item on these books. Resolves when
   * it's done; `onPluginMessage` reports its progress meanwhile.
   */
  runNativeAction: (plugin: string, item: string, selection: number[]) =>
    invoke<NativeActionDone>('run_native_action', { plugin, item, selection }),

  /** Answer a library action's question (`onPluginQuestion`): a choice, text, rows picked, or none when dismissed. */
  answerNativeQuestion: (token: number, choice: number | null, text: string | null, picked: number[] | null) =>
    invoke<void>('answer_native_question', { token, choice, text, picked }),

  /** Take back a folder the user gave a Magnitide plugin to read. */
  revokeNativePluginFolder: (name: string, folder: string) =>
    invoke<NativePlugin[]>('revoke_native_plugin_folder', { name, folder }),

  /** The names a Magnitide plugin has kept settings under. */
  nativePluginSettings: (name: string) => invoke<string[]>('native_plugin_settings', { name }),

  clearNativePluginSettings: (name: string) => invoke<void>('clear_native_plugin_settings', { name }),

  /** Delete the secrets a Magnitide plugin keeps in the keychain. */
  clearNativePluginSecrets: (name: string) => invoke<NativePlugin[]>('clear_native_plugin_secrets', { name }),

  async chooseNativePlugin(): Promise<string | null> {
    const picked = await open({
      title: 'Choose a Magnitide plugin',
      multiple: false,
      filters: [{ name: 'Magnitide plugins', extensions: ['mgp'] }],
    });
    return typeof picked === 'string' ? picked : null;
  },

  /** Install a calibre plugin zip, or update one already installed. */
  installPlugin: (path: string) => invoke<InstalledPlugin>('install_plugin', { path }),

  removePlugin: (name: string) => invoke<InstalledPlugin[]>('remove_plugin', { name }),

  setPluginEnabled: (name: string, enabled: boolean) =>
    invoke<InstalledPlugin[]>('set_plugin_enabled', { name, enabled }),

  /** The names of the GUI plugins that are on (doesn't start a host). */
  guiPluginNames: () => invoke<string[]>('gui_plugin_names'),

  /** The GUI plugins' menus for the open library (starts the host if needed). */
  pluginMenus: () => invoke<PluginMenus>('plugin_menus'),

  /**
   * Run a GUI plugin's menu item (or, with an empty path, its toolbar button) on
   * these books. Resolves once it has started; `onPluginDone` follows.
   */
  runPlugin: (plugin: string, path: number[], texts: string[], selection: number[], search = '') =>
    invoke<void>('run_plugin', { plugin, path, texts, selection, search }),

  /**
   * Magnitide's editor closed, its delete, Find Metadata or conversion
   * finished, for a plugin waiting on it (`onPluginAsk`).
   */
  pluginAnswer: (token: number, kind: string, ids: number[]) => invoke<void>('plugin_answer', { token, kind, ids }),

  /** Open a plugin's own settings (its dialog, in the host) and wait for it to close. */
  configurePlugin: (name: string) => invoke<PluginConfigured>('configure_plugin', { name }),

  /** Where plugins run: an installed calibre, a downloaded one, Estuary, or whichever is there. */
  setPluginHost: (choice: PluginHostChoice) => invoke<PluginHostStatus>('set_plugin_host', { choice }),

  /** Download calibre's own build as a plugin host; `onPluginHostProgress` reports meanwhile. */
  installPluginCalibre: () => invoke<PluginHostStatus>('install_plugin_calibre'),

  /** Remove the calibre Magnitide downloaded. */
  removePluginCalibre: () => invoke<PluginHostStatus>('remove_plugin_calibre'),

  /** What books are converted to when a plugin asks (calibre's output format). */
  setPluginOutputFormat: (format: string) => invoke<void>('set_plugin_output_format', { format }),

  /** The plugin host's recent output (what plugins printed, tracebacks). */
  pluginLog: () => invoke<string[]>('plugin_log'),

  async choosePluginZip(): Promise<string | null> {
    const picked = await open({
      title: 'Choose a calibre plugin',
      multiple: false,
      filters: [{ name: 'calibre plugins', extensions: ['zip'] }],
    });
    return typeof picked === 'string' ? picked : null;
  },

  async chooseThemeFile(): Promise<string | null> {
    const picked = await open({
      title: 'Choose a theme file',
      multiple: false,
      filters: [{ name: 'Theme files', extensions: ['json'] }],
    });
    return typeof picked === 'string' ? picked : null;
  },

  /** Where to create a new Magnitide library; null when cancelled. */
  chooseNewLibraryLocation: (suggestedName: string) =>
    save({ title: 'Create a Magnitide library', defaultPath: suggestedName }),

  /** Native folder picker; null when cancelled. */
  async chooseLibraryFolder(): Promise<string | null> {
    const picked = await open({
      directory: true,
      multiple: false,
      title: 'Choose a Magnitide or calibre library folder',
    });
    return typeof picked === 'string' ? picked : null;
  },
};

export type CoverSize = 'thumb' | 'full';

let coverBase: string | undefined;

// Bumped when a cover changes, so the webview fetches it again instead of
// showing its cached copy. The Rust protocol ignores the query string.
const [coverVersions, setCoverVersions] = createSignal<ReadonlyMap<number, number>>(new Map());
export { coverVersions };

// Book ids are only unique within a library, so the open library's key is part
// of every cover URL: otherwise, after switching libraries (e.g. calibre → its
// import), the webview shows the previous library's cached cover for each id.
const [coverLibrary, setCoverLibrary] = createSignal('');

/** Call when a library is opened, with its `LibraryInfo.cacheKey`. */
export function coverLibraryChanged(cacheKey: string): void {
  batch(() => {
    setCoverLibrary(cacheKey);
    setCoverVersions(new Map());
  });
}

/** Mark a book's cover as changed (its images reload everywhere). */
export function coverChanged(id: number): void {
  setCoverVersions((m) => new Map(m).set(id, (m.get(id) ?? 0) + 1));
}

/** URL for the Rust `cover://` protocol (its form differs per platform). Reactive. */
let pageBase: string | undefined;

/** Page `n` (from 0) of the comic open in the viewer; `opening` tells one opening from another. */
export function pageUrl(id: number, n: number, opening: number): string {
  pageBase ??= convertFileSrc('', 'page');
  return `${pageBase}${id}/${n}?o=${opening}`;
}

export function coverUrl(size: CoverSize, id: number): string {
  coverBase ??= convertFileSrc('', 'cover');
  const v = coverVersions().get(id);
  return `${coverBase}${size}/${id}?l=${encodeURIComponent(coverLibrary())}${v ? `&v=${v}` : ''}`;
}

/** A downloaded source cover (see `api.coverPreview`), via the Rust `cover://` protocol. */
export function remoteCoverUrl(key: string): string {
  coverBase ??= convertFileSrc('', 'cover');
  return `${coverBase}remote/${key}`;
}

/** Commands reject with the Rust error string; anything else is unexpected. */
export function errorMessage(err: unknown): string {
  return typeof err === 'string' ? err : err instanceof Error ? err.message : String(err);
}

/** The platform's file manager, for labels like "Show in Finder". */
export const fileManagerName = /Mac/.test(navigator.userAgent)
  ? 'Finder'
  : /Windows/.test(navigator.userAgent)
    ? 'File Explorer'
    : 'Files';

/** Where deleted files go on this platform. */
export const trashName = /Windows/.test(navigator.userAgent) ? 'Recycle Bin' : 'Trash';

/**
 * The macOS menu bar's "Settings… ⌘," item. Event name matches
 * `OPEN_SETTINGS_EVENT` in `crates/app/src/menu.rs`.
 */
export function onOpenSettings(handler: () => void): Promise<UnlistenFn> {
  return listen('open-settings', handler);
}

/** View › Zoom In / Zoom Out / Actual Size in the macOS menu bar. Matches `ZOOM_EVENT` in menu.rs. */
/** A GUI plugin finished; its changes (if any) are in the library. */
export function onPluginDone(handler: (d: PluginDone) => void): Promise<UnlistenFn> {
  return listen<PluginDone>('plugin-done', (e) => handler(e.payload));
}

/** A GUI plugin's status message, or an error in it. */
export function onPluginMessage(handler: (m: PluginMessage) => void): Promise<UnlistenFn> {
  return listen<PluginMessage>('plugin-message', (e) => handler(e.payload));
}

/** A GUI plugin called calibre's Edit Metadata or Remove Books, and waits for Magnitide's. */
export function onPluginAsk(handler: (a: PluginAsk) => void): Promise<UnlistenFn> {
  return listen<PluginAsk>('plugin-ask', (e) => handler(e.payload));
}

/** A GUI plugin selected books. */
export function onPluginSelect(handler: (ids: number[]) => void): Promise<UnlistenFn> {
  return listen<number[]>('plugin-select', (e) => handler(e.payload));
}

/** A GUI plugin searched the library (calibre's search box). */
export function onPluginSearch(handler: (text: string) => void): Promise<UnlistenFn> {
  return listen<string>('plugin-search', (e) => handler(e.payload));
}

/** A GUI plugin opened a book (calibre's View). */
export function onPluginOpenBook(handler: (b: PluginOpenBook) => void): Promise<UnlistenFn> {
  return listen<PluginOpenBook>('plugin-open-book', (e) => handler(e.payload));
}

/** A Magnitide library action is asking the user something; it waits for `answerNativeQuestion`. */
export function onPluginQuestion(handler: (q: NativeQuestion) => void): Promise<UnlistenFn> {
  return listen<NativeQuestion>('plugin-question', (e) => handler(e.payload));
}

/** A job a GUI plugin started in the host: started, progressed or done. */
export function onPluginJob(handler: (j: PluginJob) => void): Promise<UnlistenFn> {
  return listen<PluginJob>('plugin-job', (e) => handler(e.payload));
}

/** A host's install (Estuary's or calibre's), as it goes. Matches `PLUGIN_HOST_PROGRESS_EVENT` in plugins.rs. */
export function onPluginHostProgress(handler: (p: InstallProgress) => void): Promise<UnlistenFn> {
  return listen<InstallProgress>('plugin-host-progress', (e) => handler(e.payload));
}

/** The errors the backend gives when plugins are used with no host to run them (the plugins crate's constants). */
export const ESTUARY_MISSING = "Estuary isn't installed. Install it in Settings › Plugins.";
export const CALIBRE_MISSING =
  'No installed calibre was found. Install calibre, or choose Estuary in Settings › Plugins.';
export const ESTUARY_OR_CALIBRE_MISSING =
  'calibre plugins need a calibre, or Estuary, which runs them without one. Install either in Settings › Plugins.';

/** Whether an error means there's nothing to run plugins in (Settings › Plugins sorts it out). */
export function isHostMissing(err: unknown): boolean {
  const m = errorMessage(err);
  return m === ESTUARY_MISSING || m === CALIBRE_MISSING || m === ESTUARY_OR_CALIBRE_MISSING;
}

/** An update's download and install, as it goes. Matches `UPDATE_PROGRESS_EVENT` in updates.rs. */
export function onUpdateProgress(handler: (p: UpdateProgress) => void): Promise<UnlistenFn> {
  return listen<UpdateProgress>('update-progress', (e) => handler(e.payload));
}

export function onZoomMenu(handler: (action: 'in' | 'out' | 'reset') => void): Promise<UnlistenFn> {
  return listen<'in' | 'out' | 'reset'>('zoom', (e) => handler(e.payload));
}

/** An e-reader was connected or disconnected (or rescanned). Matches `DEVICES_CHANGED_EVENT` in devices.rs. */
export function onDevicesChanged(handler: () => void): Promise<UnlistenFn> {
  return listen('devices-changed', handler);
}

/** A reader synced positions that moved these books on. Matches `READING_CHANGED_EVENT` in reading.rs. */
export function onReadingChanged(handler: (moved: BookReading[]) => void): Promise<UnlistenFn> {
  return listen<BookReading[]>('reading-changed', (e) => handler(e.payload));
}

/**
 * The reading log changed: it gained reading (`gained`), or only what's said
 * of a book did, as that it's finished. Matches `READING_LOG_CHANGED_EVENT`
 * in reading_log.rs.
 */
export function onReadingLogChanged(handler: (gained: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>('reading-log-changed', (e) => handler(e.payload === true));
}

/** Saving several books. Event name matches `BULK_PROGRESS_EVENT` in commands.rs. */
export function onBulkProgress(handler: (p: ImportProgress) => void): Promise<UnlistenFn> {
  return listen<ImportProgress>('bulk-progress', (e) => handler(e.payload));
}

/** Converting books. Event name matches `CONVERT_PROGRESS_EVENT` in commands.rs. */
export function onConvertProgress(handler: (p: ImportProgress) => void): Promise<UnlistenFn> {
  return listen<ImportProgress>('convert-progress', (e) => handler(e.payload));
}

/** Copying books to a device (converting first where needed). Event name matches `TRANSFER_PROGRESS_EVENT` in devices.rs. */
export function onTransferProgress(handler: (p: TransferProgress) => void): Promise<UnlistenFn> {
  return listen<TransferProgress>('transfer-progress', (e) => handler(e.payload));
}

/** Import progress. Event name matches `IMPORT_PROGRESS_EVENT` in `crates/app/src/commands.rs`. */
export function onImportProgress(handler: (p: ImportProgress) => void): Promise<UnlistenFn> {
  return listen<ImportProgress>('import-progress', (e) => handler(e.payload));
}

/**
 * Book file extensions for the file picker. Mirrors `BOOK_EXTENSIONS` in
 * `crates/core/src/import/files.rs` (the backend decides; this only filters
 * the picker).
 */
export const BOOK_EXTENSIONS = [
  'epub',
  'kepub',
  'mobi',
  'azw',
  'azw3',
  'azw4',
  'kfx',
  'pdf',
  'cbz',
  'cbr',
  'cb7',
  'fb2',
  'fbz',
  'djvu',
  'txt',
  'rtf',
  'docx',
  'odt',
  'html',
  'htm',
  'lit',
  'pdb',
  'prc',
  'chm',
];

/** Progress while adding books. Event name matches `ADD_PROGRESS_EVENT` in `crates/app/src/commands.rs`. */
export function onAddProgress(handler: (p: ImportProgress) => void): Promise<UnlistenFn> {
  return listen<ImportProgress>('add-progress', (e) => handler(e.payload));
}

export type DragDrop =
  { type: 'enter'; paths: string[] } | { type: 'over' } | { type: 'drop'; paths: string[] } | { type: 'leave' };

/** Files dragged over / dropped onto the window (native paths, from Tauri). */
export function onDragDrop(handler: (e: DragDrop) => void): Promise<UnlistenFn> {
  return getCurrentWebview().onDragDropEvent((e) => handler(e.payload as DragDrop));
}
