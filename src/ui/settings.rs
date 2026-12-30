//! The settings panel.
//!
//! A port of the original's `PrecisionSettings`, row for row and sentence for sentence. The copy is
//! kept verbatim rather than rewritten, because it is the part of the product that had the most
//! care spent on it: nearly every description says what a setting COSTS or what it is answering
//! rather than what it does, and that is not a property that survives paraphrasing.
//!
//! The structure is the original's too. Rows are a function of the configuration, evaluated each
//! frame, so a row that only exists while a switch above it is on is an `if` rather than a
//! subscription — and a description that changes with the value it describes (the three the
//! targeting row has, one per combination of mode and wedges) is a `match`.

use crate::config::{self, *};
use crate::gfx::painter::Rect;
use crate::gfx::palette as pal;
use crate::gfx::text::{Align, Family, Style};
use crate::input::trigger;
use crate::ui::widgets::{self as w, ButtonKind, Choice};
use crate::ui::{Cursor, Frame};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

/// Which page is on screen.
///
/// The order is the original's nav order, which is not alphabetical and not a hierarchy: it is
/// roughly how often a page is opened, with Workspaces first because that is what people come here
/// to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Workspaces,
    Activation,
    Sound,
}

impl Section {
    #[cfg(test)]
    pub const ALL: [Section; 3] = [Section::Workspaces, Section::Activation, Section::Sound];

    /// The key this section's name and caption live under.
    ///
    /// The same keys the Electron build uses, so the two panels say the same thing in the same
    /// language. `trigger` is its name for what this build calls Activation -- renaming it here
    /// would mean regenerating the table against keys that do not exist in the file it comes from.
    fn key(self) -> &'static str {
        match self {
            Section::Workspaces => "workspaces",
            Section::Activation => "trigger",
            Section::Sound => "sound",
        }
    }

    pub fn label(self, language: &str) -> &'static str {
        crate::i18n::settings_text(self.key(), language)
    }

    pub fn caption(self, language: &str) -> &'static str {
        crate::i18n::settings_text(&format!("{}Desc", self.key()), language)
    }

    #[cfg(test)]
    pub fn glyph(self) -> &'static str {
        match self {
            Section::Workspaces => "Layers",
            Section::Activation => "Mouse",
            Section::Sound => "Volume2",
        }
    }
}

/// The two tabs across the top of the window.
///
/// Workspaces is the grid of wheels; Settings is every other control on one scrolling page.
/// The search box belongs to Settings only and appears beside the tabs on that tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Workspaces,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 2] = [Tab::Workspaces, Tab::Settings];

    pub fn label(self, language: &str) -> &'static str {
        crate::i18n::settings_text(
            match self {
                Tab::Workspaces => "workspaces",
                Tab::Settings => "settings",
            },
            language,
        )
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Tab::Workspaces => "Layers",
            Tab::Settings => "Settings",
        }
    }
}

/// What the panel wants the host to do.
#[derive(Debug, Default)]
pub struct Request {
    /// Re-arm the triggers, because a binding or a switch changed.
    pub rearm: bool,
    /// Put the login entry in or take it out.
    pub set_autostart: Option<bool>,
    /// Open a URL in the user's browser.
    pub open_url: Option<String>,
    /// Record a new global shortcut or mouse button.
    pub record: Option<Recording>,
    /// Restore the shipped configuration.
    pub reset: bool,
    pub export: bool,
    pub import: bool,
    /// Play this note once, so a sound can be heard before it is chosen.
    pub preview_sound: Option<String>,
    /// Go and ask the release feed what the newest version is.
    pub check_updates: bool,
    /// Install the downloaded update now: quit, and let the installer start the new version.
    pub install_update: bool,
    /// Store this icon out of this library, and put it on the target the picker is open for.
    pub take_library_icon: Option<(std::path::PathBuf, u32)>,
    /// Open the system's file dialog and put the chosen picture on this target.
    ///
    /// The host runs it, not the panel: the dialog is modal and blocks the message loop, and this
    /// is decided in the middle of a frame.
    pub pick_icon: Option<super::workspace::IconTarget>,
    /// Open the system's folder or file dialog and put the chosen path in the add panel's draft.
    ///
    /// The host runs it for the same reason it runs the icon dialog: it is modal, it holds the
    /// message loop, and this is decided in the middle of a frame.
    pub pick_path: Option<super::workspace::PickPath>,
    /// Re-read this shortcut's icon from its program or page, replacing the picture it has now.
    pub fix_icon: Option<String>,
}

/// Where the updater has got to. One state for the panel and the tray, so the two never disagree.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateState {
    Checking,
    UpToDate,
    /// Found and on its way down. `percent` is `None` until the size is known.
    Downloading { version: String, percent: Option<u8> },
    /// Downloaded and verified; only a restart is missing. FINAL: nothing moves the row back from
    /// here, because the one button that matters would go with it.
    Ready { version: String },
    /// Asked and could not be answered — no network, a rate limit, a feed that moved.
    Unreachable,
    /// Found, but the download failed or did not match the feed.
    Failed { version: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recording {
    /// The one trigger that opens the wheel: any keyboard key or any mouse button. The mouse half
    /// is heard by the hook and the keyboard half by the settings window's own key events.
    Trigger,
    /// The global shortcut of the workspace at this index. A recording of its own rather than
    /// `recording_key`, because it is a SYSTEM-wide combination: the host has to let go of every
    /// registered shortcut while it lasts, exactly as it does for the trigger's.
    WorkspaceShortcut(usize),
}

pub struct SettingsUi {
    /// Kept for the settings page a caller asked for; the visible page is `tab`.
    pub section: Section,
    /// Which top tab is on screen.
    pub tab: Tab,
    /// A recording in progress, so the row can say so and the hooks can be told.
    pub recording: Option<Recording>,
    /// The index of the workspace being edited, if any.
    pub editing_workspace: Option<usize>,
    /// Whether the shortcut dock's own list editor is open.
    pub editing_dock: bool,
    /// How tall the open editor's contents were last frame, so the dialog can be that tall.
    ///
    /// A dialog is sized by what is in it, and what is in it is only known once it has been
    /// drawn. Zero means "not measured yet", which opens it at its full height.
    pub editor_height: f32,
    /// How tall the open shortcut's card was last frame.
    ///
    /// The card's plate has to be painted BEFORE the fields inside it, and its height is only
    /// known after they have been laid out. One row is open at a time, so one number — and it is
    /// cleared whenever a different row opens, so a tall card's height is never worn by a short one.
    pub item_card_h: f32,
    /// What was dropped on the window, and WHERE, waiting for the page that knows what to do
    /// with it.
    ///
    /// Set by `app.rs` from the drop target and taken by the Shortcuts list. It arrives at a frame
    /// rather than at a handler because this panel has none: every answer it gives is a function
    /// of the state at the top of a frame, and a drop is one more piece of that state.
    ///
    /// The point travels WITH the payload because by the time a frame reads this the hover is
    /// over — `drag` is already `None` — and where the hand let go is the only thing that can say
    /// which section was being dropped on.
    pub dropped: Option<(crate::sys::dropped::Payload, (f32, f32))>,
    /// A folder or file dialog the add panel asked for, waiting to be handed to the host.
    ///
    /// On the state rather than straight onto the request because the panel that raises it is
    /// several frames deep in a list and does not hold one.
    pub pick_path: Option<super::workspace::PickPath>,
    /// An action that destroys something asks twice. This is which one is waiting.
    pub confirming: Option<String>,
    /// Which workspace is waiting for a key. Separate from `recording` because this one is read
    /// from the settings window's own keyboard and never arms the global hook.
    pub recording_key: Option<usize>,
    /// The kind of shortcut the add bar is offering, if any.
    pub add_mode: Option<super::workspace::AddMode>,
    /// The half-written shortcut.
    pub draft: super::workspace::Draft,
    /// Which shortcut's row is expanded, BY ID: the list reorders underneath it.
    pub editing_item: Option<String>,
    /// Whose icon the picker is open for.
    pub icon_picker: Option<super::workspace::IconTarget>,
    /// The term narrowing the glyph list.
    pub icon_search: String,
    /// First row shown in the icon search grid, in rows.
    pub icon_search_scroll: u32,
    /// Set by the host when the configured shortcut could not be registered.
    pub shortcut_taken: bool,
    /// Set by the host: the ids of workspaces whose own shortcut another program holds.
    pub workspace_shortcuts_taken: Vec<String>,
    /// A program or library the picker is showing the icons of, and how many it holds.
    pub icon_library: Option<(std::path::PathBuf, u32)>,
    /// How far down that grid has been scrolled, in rows.
    pub icon_library_row: u32,
    /// Whether the dock's own shortcut list is the page being shown.
    /// The open workspace, as the text the code view is editing.
    ///
    /// `Some` IS the code view — there is no separate flag, because a flag and a buffer can
    /// disagree and the only state either could describe is "there is text being edited". It
    /// carries the id of the workspace it came out of and `workspace::editor` drops it when that
    /// is no longer the one on screen.
    pub code: Option<super::code::Buffer>,
    /// What the last update check found. `None` is "nobody has asked".
    pub update_state: Option<UpdateState>,
    /// The slice the try-wheel last played a note for.
    ///
    /// `None` is "the pointer is not on it", which is a state of its own: leaving and coming back
    /// should sound like arriving, and a frame that merely redraws should sound like nothing.
    pub try_highlight: Option<Option<usize>>,
    /// What the sidebar's search field is narrowing the panel to.
    pub search: String,
    /// Folder, file and command drafts waiting to be added together. Each row can be edited
    /// before the Add button commits the whole batch.
    pub queued: Vec<super::workspace::Draft>,
    /// The shortcut under the pointer in the workspace ring editor.
    pub wheel_hover: Option<String>,
    /// A shortcut being dragged around the workspace ring editor.
    pub wheel_drag: Option<super::workspace::WheelDrag>,
    /// A workspace card being dragged onto another card to nest it.
    pub card_drag: Option<CardDrag>,
    /// A dropped card on its way into the workspace it was dropped on.
    pub card_drop: Option<CardDropAnim>,
}

/// A workspace card held down on the Workspaces grid.
#[derive(Debug, Clone)]
pub struct CardDrag {
    pub id: String,
    pub start: (f32, f32),
    /// Where the card sat when it was picked up, so the floating card keeps the grab point.
    pub from: Rect,
    pub moved: bool,
}

/// A dropped workspace card flying from where it was let go into the card it was dropped on.
/// The move is stored to the configuration when the flight ends.
#[derive(Debug, Clone)]
pub struct CardDropAnim {
    pub id: String,
    /// The workspace it is going inside, or `None` for the top-level heading.
    pub parent: Option<String>,
    pub from: Rect,
    pub to: Rect,
    pub started: std::time::Instant,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            section: Section::Workspaces,
            tab: Tab::Workspaces,
            recording: None,
            editing_workspace: None,
            editing_dock: false,
            editor_height: 0.0,
            dropped: None,
            pick_path: None,
            item_card_h: 0.0,
            confirming: None,
            recording_key: None,
            add_mode: None,
            draft: super::workspace::Draft::default(),
            editing_item: None,
            icon_picker: None,
            icon_search: String::new(),
            icon_search_scroll: 0,
            shortcut_taken: false,
            workspace_shortcuts_taken: Vec::new(),
            icon_library: None,
            icon_library_row: 0,
            code: None,
            update_state: None,
            try_highlight: None,
            search: String::new(),
            queued: Vec::new(),
            wheel_hover: None,
            wheel_drag: None,
            card_drag: None,
            card_drop: None,
        }
    }
}

impl SettingsUi {
    /// Go to the tab that owns `section`. With one Settings page, Activation and Sound both
    /// land on Settings.
    pub fn go(&mut self, section: Section) {
        self.section = section;
        self.tab = match section {
            Section::Workspaces => Tab::Workspaces,
            _ => Tab::Settings,
        };
    }
}

/// The content's own padding: the original's `.zs-scroll`.
const CONTENT_PAD_X: f32 = 35.2;
const CONTENT_PAD_TOP: f32 = 24.0;
/// The scroll bar's track, which the column is held clear of whether or not one is showing.
///
/// Reserved unconditionally because the alternative is a column that shifts sideways by nine
/// pixels the moment a page grows past the window, which is visible as a jump every time a
/// disclosure opens.
const SCROLLBAR_W: f32 = 9.0;

pub fn draw(
    f: &mut Frame,
    state: &mut SettingsUi,
    config: &mut UiConfig,
    version: &str,
) -> Request {
    let mut request = Request::default();
    // Decided once, for the whole surface. A panel where half the rows had worked out which way
    // the language reads and half had not would be worse than either answer.
    f.rtl = crate::i18n::is_rtl(&config.language);
    // An open dropdown is a modal: the click that lands in its list must not also land on the row
    // the list is covering. Lifted again by `w::menu_layer`, once the list has been drawn.
    f.blocked = f.ui.list_open();
    let window = f.bounds;

    f.p.fill_rect(window, f.theme.bg);

    let bar_h = f.px(crate::win::settings::TITLEBAR_H);
    let bar = Rect::new(window.left, window.top, window.right, window.top + bar_h);
    titlebar(f, bar);

    // The tabs and the settings search share the titlebar with the window buttons, sitting to
    // the left of close, maximise and minimise. While a dialog is open the bar is under the
    // scrim and must not react: a press there closes the dialog through the scrim, not change
    // the page underneath it.
    let modal_open = state.editing_workspace.is_some() || state.editing_dock;
    let was_blocked = f.blocked;
    f.blocked = f.blocked || modal_open;
    bar_controls(f, state, config, bar, version);
    f.blocked = was_blocked;

    let content = Rect::new(window.left, bar.bottom, window.right, window.bottom);
    f.p.fill_rect(content, f.theme.surface);

    // The column: the content's own padding, with the scroll bar's track held clear on the right.
    // Not centred and not capped — the original lets the column grow with the window, and a row
    // that stopped following the frame would read as a panel that had failed to resize.
    let left = content.left + f.px(CONTENT_PAD_X);
    let inner_w = (content.width() - f.px(CONTENT_PAD_X * 2.0 + SCROLLBAR_W)).max(f.px(240.0));

    // The search narrows Settings wherever it is used, even if it was typed while Workspaces was
    // selected. Each tab and the results keep their own scroll offset.
    let term = state.search.trim().to_lowercase();
    let scroll_id = if !term.is_empty() {
        "content:results".to_string()
    } else {
        format!("content:{:?}", state.tab)
    };
    let offset = f.ui.scroll_of(&scroll_id);

    // The scroller, clipped to the viewport it scrolls inside.
    //
    // The clip is what makes the offset safe. A page is laid out from `content.top - offset`, so
    // every row above the viewport is at a real negative position with the titlebar drawn over
    // that ground already — and the window buttons are painted after the column, so the leak came
    // out as rows sliding across a titlebar that had apparently turned transparent.
    let saved_bounds = f.bounds;
    let saved_y = f.y;
    f.bounds = Rect::new(left, content.top, left + inner_w, content.bottom);
    f.y = content.top + f.px(CONTENT_PAD_TOP) - offset;
    f.clip_to(content);

    let start_y = f.y;

    // A term in the search field replaces the Settings page with what matched it.
    if !term.is_empty() {
        results(f, state, config, &mut request, &term);

        let content_h = f.y - start_y + f.px(CONTENT_PAD_TOP + 24.0);
        f.unclip();
        f.bounds = saved_bounds;
        f.y = saved_y;
        scroll_and_furniture(f, config, content, &scroll_id, offset, content_h, &mut request);
        return request;
    }

    // What is under an open dialog is drawn, and inert. `blocked` is what the rows already read to
    // tell "not under the pointer" from "not available", so the page needs no idea a dialog exists.
    let editing_workspace = state
        .editing_workspace
        .filter(|&index| index < config.workspaces.len());
    let editing_dock = state.editing_dock;
    let covered = (state.tab == Tab::Workspaces && editing_workspace.is_some())
        || (state.tab == Tab::Settings && editing_dock);
    let was_blocked = f.blocked;
    f.blocked |= covered;

    match state.tab {
        Tab::Workspaces => {
            state.editing_workspace = editing_workspace;
            page_head(
                f,
                Section::Workspaces.label(&config.language),
                Section::Workspaces.caption(&config.language),
            );
            workspaces(f, state, config);
        }
        Tab::Settings => {
            let language = config.language.clone();
            settings_sections(f, state, config, &mut request, &language);
        }
    }
    f.blocked = was_blocked;
    let content_h = f.y - start_y + f.px(CONTENT_PAD_TOP + 24.0);

    // The dialog, over whichever page it belongs to. Drawn from here rather than from inside the
    // page so that the page's own height is already settled: the editor steps out of the scrolling
    // column entirely, and a sheet that had added to the column's height would scroll the grid
    // behind it by its own length.
    if let Some(index) = editing_workspace {
        if !super::workspace::editor(f, state, config, index, &mut request) {
            state.editing_workspace = None;
        }
    } else if editing_dock {
        if !super::workspace::dock_editor(f, state, config, &mut request) {
            state.editing_dock = false;
        }
    }
    // Handed over once, by the one place that holds both the state and the request. The panel that
    // asked for it is several frames of layout away from either.
    request.pick_path = state.pick_path.take();

    f.unclip();
    f.bounds = saved_bounds;
    f.y = saved_y;
    scroll_and_furniture(f, config, content, &scroll_id, offset, content_h, &mut request);

    request
}

/// The scroll bar, the toast and the welcome card: everything that sits over a page rather than
/// on it, and that every page — the results among them — finishes with.
fn scroll_and_furniture(
    f: &mut Frame,
    config: &mut UiConfig,
    content: Rect,
    scroll_id: &str,
    offset: f32,
    content_h: f32,
    request: &mut Request,
) {
    let viewport_h = content.height();
    let max_offset = (content_h - viewport_h).max(0.0);
    // A page under a dialog keeps its offset and loses its controls. Without this the wheel turned
    // over the dialog's own list would move both, and the page's scroll bar — drawn after the
    // dialog, because the toast and the dropdowns have to be — would be a stripe across it.
    if max_offset > 0.0 && !f.modal {
        if let Some(wheel) = f.take_scroll(content) {
            // Three rows a notch, which is what every list in Windows does.
            let next = (offset - wheel * f.px(54.0)).clamp(0.0, max_offset);
            f.ui.set_scroll(scroll_id, next);
            f.want_frame();
        }
        scrollbar(f, content, offset, content_h, viewport_h);
    } else if offset != 0.0 {
        f.ui.set_scroll(scroll_id, 0.0);
    }

    if let Some((text, progress)) = f.ui.current_toast() {
        toast(f, content, &text.to_string(), progress);
    }

    // The open dropdown's list, over the page, the scroll bar and the toast alike. A sound list
    // hands back the note its hover just previewed.
    w::menu_layer(f);
    if let Some(sound) = f.preview_sound.take() {
        request.preview_sound = Some(sound);
    }

    // The welcome card, over whatever the panel is showing. Last, so it covers the nav as well:
    // a modal that leaves the sidebar clickable is a modal that can be navigated out from under.
    if config.has_seen_onboarding != Some(true) && super::firstrun::draw(f, config) {
        config.has_seen_onboarding = Some(true);
        f.mark_dirty();
    }
}

/// Every Settings row, with only the ones that match the term left standing.
///
/// Running the rows themselves is what makes this cheap to be right about: there is no second
/// list of setting names that could fall out of step with the controls. A row answers to its
/// group's and page's names as well as its own words, and rows behind a switch that is off are
/// run too, so turning the System dock off does not hide its clock switch from search.
fn results(
    f: &mut Frame,
    state: &mut SettingsUi,
    config: &mut UiConfig,
    request: &mut Request,
    term: &str,
) {
    // The head is drawn last, over the room kept for it here: its sentence says how many rows
    // matched, and that is only known once every page has been run.
    let head_top = f.y;
    f.y += page_head_height(f);

    let before = f.y;
    let language = config.language.clone();
    f.filter = Some(term.to_string());
    f.filter_hits = 0;
    settings_sections(f, state, config, request, &language);
    f.filter = None;
    f.filter_page.clear();
    // A heading whose rows were all filtered out never got drawn. Dropped rather than flushed:
    // it would otherwise appear at the bottom of the results with nothing under it.
    let _ = f.take_group();

    let after = f.y;
    f.y = head_top;
    let caption = match f.filter_hits {
        0 => format!("Settings matching \u{201c}{term}\u{201d}."),
        1 => format!("1 setting matches \u{201c}{term}\u{201d}."),
        n => format!("{n} settings match \u{201c}{term}\u{201d}."),
    };
    page_head(f, "Results", &caption);
    f.y = after;

    if f.y <= before {
        let style = w::body_style(f.scale, f.rtl);
        let message = "Nothing here answers to that. Try a word from the setting itself.";
        let (_, th) = f.p.measure(message, &style);
        f.p.text(
            message,
            Rect::new(f.bounds.left, f.y, f.bounds.right, f.y + th),
            &style,
            f.theme.text_3,
        );
        f.y += th;
    }
}

// ─── Chrome ─────────────────────────────────────────────────────────────────

/// A page's name and the sentence under it.
///
/// Every section opens with one. It is the only thing on the page that says where you are once the
/// nav has been collapsed to its icons, which is why it is not merely decoration.
fn page_head(f: &mut Frame, title: &str, caption: &str) {
    // Both blocks are given the line box the original's CSS gives them, with the ink centred in
    // it, rather than the height DirectWrite measures. Everything below a page head is positioned
    // off its total, so a font whose metrics differ by a pixel would otherwise move the whole page.
    let title_style = w::page_title_style(f.scale, f.rtl);
    let title_h = f.px(PAGE_TITLE_H);
    let (_, title_ink) = f.p.measure(title, &title_style);
    f.p.text(
        title,
        Rect::new(f.bounds.left, f.y + (title_h - title_ink) / 2.0, f.bounds.right, f.y + title_h),
        &title_style,
        f.theme.text,
    );
    f.y += title_h + f.px(4.0);

    let caption_style = w::page_caption_style(f.scale, f.rtl);
    let caption_h = f.px(PAGE_CAPTION_H);
    let (_, caption_ink) = f.p.measure(caption, &caption_style);
    f.p.text(
        caption,
        Rect::new(f.bounds.left, f.y + (caption_h - caption_ink) / 2.0, f.bounds.right, f.y + caption_h),
        &caption_style,
        f.theme.text_2,
    );
    f.y += caption_h + f.px(20.0);
}

const PAGE_TITLE_H: f32 = 21.0 * 1.15;
const PAGE_CAPTION_H: f32 = 12.5 * 1.45;

/// How much of the column `page_head` takes, for a page that has to draw its head afterwards.
fn page_head_height(f: &Frame) -> f32 {
    f.px(PAGE_TITLE_H + 4.0 + PAGE_CAPTION_H + 20.0)
}

fn titlebar(f: &mut Frame, bar: Rect) {
    // The bar merges into the surface, like a native Windows window. The tabs and the search
    // field share it with the caption buttons, on its left side.
    f.p.fill_rect(bar, f.theme.sunken);
    f.p.fill_rect(
        Rect::new(bar.left, bar.bottom - f.px(1.0), bar.right, bar.bottom),
        f.theme.line,
    );
}

/// Where every drawn button in the bar is, so `WM_NCHITTEST` can keep the caption off them.
pub fn caption_buttons(bar: Rect, scale: f32) -> [Rect; 3] {
    let w = 46.0 * scale;
    [
        Rect::new(bar.right - w * 3.0, bar.top, bar.right - w * 2.0, bar.bottom),
        Rect::new(bar.right - w * 2.0, bar.top, bar.right - w, bar.bottom),
        Rect::new(bar.right - w, bar.top, bar.right, bar.bottom),
    ]
}

/// The window buttons. Returns which was pressed: 0 minimise, 1 maximise, 2 close.
pub fn window_buttons(f: &mut Frame, bar: Rect, maximized: bool) -> Option<usize> {
    let all = caption_buttons(bar, f.scale);
    let rects = &all[..];
    let mut pressed = None;
    for (index, rect) in rects.iter().enumerate() {
        let hovered = f.hovered(*rect);
        if f.clicked(&format!("caption:{index}"), *rect) {
            pressed = Some(index);
        }
        if hovered {
            // Windows does not animate the highlight on these buttons — it lights up and goes out
            // at once. A transition here reads as an app effect rather than a system window.
            let fill = if index == 2 {
                pal::CLOSE_HOVER
            } else {
                w::alpha(f.theme.text, 0.08)
            };
            f.p.fill_rect(*rect, fill);
        }
        let colour = if hovered && index == 2 {
            pal::rgb(pal::WHITE)
        } else if hovered {
            f.theme.text
        } else {
            f.theme.text_3
        };
        // The same three Lucide glyphs the original uses, rather than hand-drawn lines: the
        // maximise one is a set of corner brackets and not a square, and a square in its place is
        // the single most recognisable way in which this bar used to look like a different app's.
        let (cx, cy) = rect.center();
        let glyph = match index {
            0 => "Minus",
            1 if maximized => "Minimize",
            1 => "Maximize",
            _ => "X",
        };
        f.p.glyph(glyph, (cx, cy), f.px(13.0), colour, 1.6);
    }
    pressed
}

/// The tabs and the Settings search box, drawn in the titlebar to the left of the caption
/// buttons. Search is visible on both tabs and always narrows Settings.
fn bar_controls(
    f: &mut Frame,
    state: &mut SettingsUi,
    config: &mut UiConfig,
    bar: Rect,
    _version: &str,
) {
    let pad = f.px(10.0);
    let control_h = f.px(28.0);
    let top = bar.top + (bar.height() - control_h) / 2.0;
    let style = w::nav_style(f.scale, f.rtl);
    let right_limit = caption_buttons(bar, f.scale)[0].left - f.px(8.0);
    let mut x = bar.left + pad;

    for tab in Tab::ALL {
        let label = tab.label(&config.language);
        let tw = f.p.measure(label, &style).0;
        let width = tw + f.px(12.0 + 14.0 + 6.0 + 12.0);
        let rect = Rect::new(x, top, x + width, top + control_h);
        x = rect.right + f.px(4.0);
        let selected = state.tab == tab;
        let hovered = f.hovered(rect);
        if hovered {
            f.set_cursor(Cursor::Hand);
        }
        if f.clicked(&format!("tab:{:?}", tab), rect) && !selected {
            state.go(match tab {
                Tab::Workspaces => Section::Workspaces,
                Tab::Settings => Section::Activation,
            });
            state.confirming = None;
            state.card_drag = None;
            state.card_drop = None;
            f.ui.close_menu();
            if tab == Tab::Workspaces {
                state.search.clear();
                if f.ui.is_focused("search") {
                    f.ui.blur();
                }
            }
            f.want_frame();
        }
        let selected = state.tab == tab;
        if selected {
            f.p.fill_round_rect(rect, f.px(7.0), f.theme.raised);
            f.p.stroke_round_rect(rect.inflate(-0.5), f.px(7.0), f.theme.line, 1.0);
        } else if hovered {
            f.p.fill_round_rect(rect, f.px(7.0), f.theme.hover);
        }
        let colour = if selected || hovered { f.theme.text } else { f.theme.text_2 };
        let icon_colour = if selected { f.theme.text } else if hovered { f.theme.text_2 } else { f.theme.text_3 };
        f.p.glyph(tab.glyph(), (rect.left + f.px(19.0), rect.center().1), f.px(14.0), icon_colour, 1.9);
        let (_, th) = f.p.measure(label, &style);
        f.p.text(
            label,
            Rect::new(rect.left + f.px(32.0), rect.center().1 - th / 2.0, rect.right, rect.bottom),
            &style,
            colour,
        );
    }

    // The settings search is always visible, directly after the tabs and before the window
    // buttons. It is a short field rather than a full-width one.
    let left = x + f.px(6.0);
    let right = (left + f.px(210.0)).min(right_limit);
    if right - left >= f.px(120.0) {
        let field = Rect::new(left, top, right, top + control_h);
        if f.hovered(field) && f.input.pressed && state.tab != Tab::Settings {
            state.go(Section::Activation);
            state.confirming = None;
            state.card_drag = None;
            state.card_drop = None;
            f.ui.close_menu();
        }
        if let Some(next) = search_field(f, state, field) {
            let had = !state.search.trim().is_empty();
            let has = !next.trim().is_empty();
            state.search = next;
            if !had && has {
                state.go(Section::Activation);
                state.confirming = None;
                state.card_drag = None;
                state.card_drop = None;
                f.ui.close_menu();
            }
            f.want_frame();
        }
    }
}

/// The settings search box. Returns the new term whenever it changed.
fn search_field(f: &mut Frame, state: &mut SettingsUi, at: Rect) -> Option<String> {
    let hovered = f.hovered(at);
    if hovered {
        f.set_cursor(Cursor::Text);
    }
    let focused = f.ui.is_focused("search");
    f.p.fill_round_rect(at, f.px(7.0), f.theme.surface);
    f.p.stroke_round_rect(
        at.inflate(-0.5),
        f.px(7.0),
        if focused { f.theme.focus } else { f.theme.line },
        1.0,
    );

    f.p.glyph("Search", (at.left + f.px(15.0), at.center().1), f.px(13.0), f.theme.text_3, 1.7);
    let text_at = Rect::new(at.left + f.px(28.0), at.top, at.right - f.px(8.0), at.bottom);
    w::text_field_bare(f, "search", text_at, &state.search, "Search in settings...")
}

pub(crate) fn scrollbar(f: &mut Frame, area: Rect, offset: f32, content_h: f32, viewport_h: f32) {
    let track_w = f.px(9.0);
    let track = Rect::new(area.right - track_w, area.top, area.right, area.bottom);
    let ratio = (viewport_h / content_h).clamp(0.05, 1.0);
    let thumb_h = (track.height() * ratio).max(f.px(28.0));
    let span = track.height() - thumb_h;
    let t = if content_h > viewport_h {
        offset / (content_h - viewport_h)
    } else {
        0.0
    };
    let top = track.top + span * t.clamp(0.0, 1.0);
    f.p.fill_round_rect(
        Rect::new(track.left + f.px(2.0), top, track.right - f.px(2.0), top + thumb_h),
        f.px(3.0),
        w::alpha(f.theme.text, 0.15),
    );
}

fn toast(f: &mut Frame, area: Rect, text: &str, progress: f32) {
    // It rises on the way in and fades on the way out; in between it just sits there.
    let fade = (progress * 8.0).min(1.0) * ((1.0 - progress) * 8.0).min(1.0);
    let style = Style::new(Family::Ui, 12.0 * f.scale, 450, Align::Center);
    let (tw, th) = f.p.measure(text, &style);
    let pad = f.px(16.0);
    let rect = Rect::centred(
        area.center().0,
        area.bottom - f.px(40.0),
        tw + pad * 2.0,
        th + f.px(18.0),
    );
    w::shadow_panel(f, rect);
    f.p.fill_round_rect(rect, f.px(pal::R_PANEL), w::alpha(f.theme.bg, fade));
    f.p.text(
        text,
        Rect::new(rect.left, rect.center().1 - th / 2.0, rect.right, rect.bottom),
        &style,
        w::alpha(f.theme.text, fade),
    );
    f.want_frame();
}

// ─── Settings page ──────────────────────────────────────────────────────────

/// Every setting on the one Settings page, or the matching rows when a search is active.
fn settings_sections(
    f: &mut Frame,
    state: &mut SettingsUi,
    config: &mut UiConfig,
    request: &mut Request,
    language: &str,
) {
    if f.filtering() {
        f.filter_page = Section::Activation.label(language).to_string();
    }
    activation(f, state, config, request);
    if f.filtering() {
        f.filter_page = crate::i18n::settings_text("settings", language).to_string();
    }
    f.gap(28.0);
    hands_free(f, config);
    f.gap(28.0);
    workspace_peek(f, config);
    f.gap(28.0);
    wheel_options(f, config);
    f.gap(28.0);
    docks(f, state, config);
    f.gap(28.0);
    sound(f, state, config, request);
}

// ─── Activation ─────────────────────────────────────────────────────────────

/// The trigger the config currently opens the wheel with: the recorded binding when there is one,
/// otherwise whatever the older split fields say (the mouse trigger first, then the keyboard
/// shortcut), so a profile written before the any-key recorder still reads back correctly.
fn current_trigger(config: &UiConfig) -> Option<String> {
    if let Some(binding) = config.trigger_binding.as_deref() {
        if trigger::parse_binding(binding).is_some() {
            return Some(binding.to_string());
        }
    }
    if config.enable_mouse_trigger {
        let binding = trigger::resolve(config.mouse_trigger_button.as_deref());
        return Some(trigger::format(&binding));
    }
    if config.keyboard_trigger_on() && !config.global_shortcut.trim().is_empty() {
        let key = trigger::parse_key(&config.global_shortcut)?;
        return Some(trigger::format_binding(&key));
    }
    None
}

fn activation(f: &mut Frame, state: &mut SettingsUi, config: &mut UiConfig, request: &mut Request) {
    w::group(f, "Trigger");

    let recording = state.recording == Some(Recording::Trigger);
    let current = current_trigger(config);
    let description = if recording {
        "Press any key, mouse button or the scroll wheel click. Escape cancels, Backspace clears."
    } else {
        "Press any key, mouse button or the scroll wheel click to open the wheel."
    };
    let r = w::row(f, "Trigger", description, 190.0);
    let label = if recording {
        "Press a key or button\u{2026}".to_string()
    } else {
        trigger::binding_label(current.as_deref())
    };
    if w::button(
        f,
        "trigger",
        r.control,
        &label,
        if recording {
            ButtonKind::Primary
        } else {
            ButtonKind::Normal
        },
        true,
    ) {
        state.recording = if recording {
            None
        } else {
            Some(Recording::Trigger)
        };
        request.record = state.recording;
    }

    if recording {
        // The settings window has the keyboard while it is in front, so a key arrives as an
        // ordinary message. A mouse button arrives from the hook as `MSG_RECORD_MOUSE`.
        match read_trigger_key(f.input) {
            Recorded::Nothing => {}
            Recorded::Cancelled => {
                state.recording = None;
                request.record = None;
            }
            Recorded::Cleared => {
                state.recording = None;
                request.record = None;
                config.trigger_binding = None;
                request.rearm = true;
                f.mark_dirty();
            }
            Recorded::Invalid => {
                state.recording = None;
                request.record = None;
                f.ui.toast("That key cannot be used as the trigger");
            }
            Recorded::Key(binding) => {
                state.recording = None;
                request.record = None;
                config.trigger_binding = Some(binding);
                request.rearm = true;
                f.mark_dirty();
            }
        }
        f.want_frame();
    }

    f.gap(28.0);
    w::group(f, "Position");

    let placement_decides = matches!(config.placement(), RadialPlacement::Cursor);
    let monitor = config.monitor_choice();
    // The consequence, not the mechanism. Nobody opens this panel wanting to know which display
    // object is asked for — they want to know which screen the thing they are about to launch will
    // be sitting on.
    let description = if placement_decides {
        "The wheel opens under the pointer, so it is already on the screen the pointer is on \u{2014} this choice has nothing left to decide."
    } else if matches!(monitor, RadialMonitor::Cursor) {
        "The wheel opens on the screen the pointer is already on, so what you launch lands where you are working."
    } else {
        "The wheel always opens on the main screen, wherever the pointer happens to be."
    };
    let r = w::row(f, "Monitor", description, 190.0);
    let current = if matches!(monitor, RadialMonitor::Cursor) {
        "cursor"
    } else {
        "primary"
    };
    if let Some(value) = w::segmented(
        f,
        "radialMonitor",
        r.control,
        &[("primary", "Main screen"), ("cursor", "Follow pointer")],
        current,
        !placement_decides,
    ) {
        config.radial_monitor = Some(if value == "cursor" {
            RadialMonitor::Cursor
        } else {
            RadialMonitor::Primary
        });
        f.mark_dirty();
    }
}

// ─── Hands-free ─────────────────────────────────────────────────────────────

fn hands_free(f: &mut Frame, config: &mut UiConfig) {
    w::group(f, "Hands-free");

    let dwell_on = config.direction_mode();
    let r = w::row(
        f,
        "Launch without clicking",
        "Hides the pointer and picks by direction \u{2014} move toward a target and it opens by itself. Escape closes the wheel without opening anything.",
        40.0,
    );
    if w::switch(f, "instant", r.control, dwell_on, true) {
        config.radial_instant_activate = Some(if dwell_on {
            InstantActivate::Off
        } else {
            InstantActivate::Dwell
        });
        f.mark_dirty();
    }
    if dwell_on || f.filtering() {
        let r = w::row(
            f,
            "Direction sensitivity",
            "How far your hand must travel before that direction is chosen. High picks on the smallest movement.",
            200.0,
        );
        let current = match config.sensitivity() {
            Sensitivity::Low => "low",
            Sensitivity::Medium => "medium",
            Sensitivity::High => "high",
        };
        if let Some(value) = w::segmented(
            f,
            "instantSensitivity",
            r.control,
            &[("low", "Low"), ("medium", "Medium"), ("high", "High")],
            current,
            true,
        ) {
            config.radial_instant_sensitivity = Some(match value.as_str() {
                "low" => Sensitivity::Low,
                "high" => Sensitivity::High,
                _ => Sensitivity::Medium,
            });
            f.mark_dirty();
        }

        let dwell = config.dwell_ms();
        if let Some(value) = w::slider_row(
            f,
            "dwellMs",
            "Hover time",
            "How long a target must stay aimed before it opens. Drag to zero and the direction opens the moment it commits.",
            dwell,
            config::defaults::DWELL_MS_MIN,
            config::defaults::DWELL_MS_MAX,
            50.0,
            false,
            None,
            &|v| {
                if v.round() == 0.0 {
                    "Instant".into()
                } else {
                    format!("{} ms", v.round())
                }
            },
            true,
        ) {
            config.radial_instant_dwell_ms = Some(value);
            f.mark_dirty();
        }
    }
}

// ─── Workspace peek ─────────────────────────────────────────────────────────

fn workspace_peek(f: &mut Frame, config: &mut UiConfig) {
    w::group(f, "Workspace peek");

    // The stored switch and the effective one are separate: by direction the peek cannot work,
    // so the control shows off and refuses a press without erasing what the user had saved.
    let direction = config.direction_mode();
    let peek_on = config.radial_workspace_peek == Some(true);
    let r = w::row(
        f,
        "Peek inside a workspace",
        if direction {
            "Resting on a workspace fans its shortcuts out around it, to run one without entering it. Unavailable while \u{201c}Launch without clicking\u{201d} is on: that gesture hides the pointer, so there is nothing to push outward with."
        } else {
            "Resting on a workspace fans its shortcuts out around it. Aim at one to run it without ever entering the workspace; come back to the middle to cancel."
        },
        40.0,
    );
    if w::switch(f, "workspacePeek", r.control, peek_on && !direction, !direction) {
        config.radial_workspace_peek = Some(!peek_on);
        f.mark_dirty();
    }
    if (peek_on && !direction) || f.filtering() {
        let r = w::row(
            f,
            "Where the shortcuts appear",
            "Fan puts them in an arc out past the workspace, in the direction it already sits in. Ring draws the workspace\u{2019}s own wheel around the whole picker \u{2014} more room, but no longer one direction.",
            150.0,
        );
        let current = match config.peek_style() {
            PeekStyle::Fan => "fan",
            PeekStyle::Ring => "ring",
        };
        if let Some(value) = w::segmented(
            f,
            "peekStyle",
            r.control,
            &[("fan", "Fan"), ("ring", "Ring")],
            current,
            true,
        ) {
            config.radial_workspace_peek_style = Some(if value == "ring" {
                PeekStyle::Ring
            } else {
                PeekStyle::Fan
            });
            f.mark_dirty();
        }

        let delay = config.peek_delay_ms();
        if let Some(value) = w::slider_row(
            f,
            "peekDelayMs",
            "Rest before it opens",
            "How long the aim has to hold on a workspace. It is what stops crossing the picker opening every workspace on the way.",
            delay,
            config::defaults::PEEK_DELAY_MS_MIN,
            config::defaults::PEEK_DELAY_MS_MAX,
            10.0,
            false,
            None,
            &|v| {
                if v.round() == 0.0 {
                    "No rest".into()
                } else {
                    format!("{} ms", v.round())
                }
            },
            true,
        ) {
            config.radial_workspace_peek_delay_ms = Some(value);
            f.mark_dirty();
        }
    }
}

// ─── Wheel options ──────────────────────────────────────────────────────────

fn wheel_options(f: &mut Frame, config: &mut UiConfig) {
    w::group(f, "Persistent names");

    let labels_enabled = config.show_labels;
    let r = w::row(f, "File names", "Keep filename always shown", 40.0);
    if w::switch(
        f,
        "labels",
        r.control,
        config.always_show_app_labels,
        labels_enabled,
    ) {
        config.always_show_app_labels = !config.always_show_app_labels;
        f.mark_dirty();
    }

    let on = config.show_pill();
    let r = w::row(
        f,
        "Workspace name",
        "Keep workspace name always on",
        40.0,
    );
    if w::switch(f, "workspacePill", r.control, on, true) {
        config.show_workspace_pill = Some(!on);
        f.mark_dirty();
    }
}

// ─── Docks ──────────────────────────────────────────────────────────────────

fn docks(f: &mut Frame, state: &mut SettingsUi, config: &mut UiConfig) {
    w::group(f, "Shortcut dock");

    let mut dock = config.shortcut_dock_cfg();
    let r = w::row(
        f,
        "Shortcut dock",
        "Your own icons, in a corner of the open wheel.",
        40.0,
    );
    if w::switch(f, "shortcutDock", r.control, dock.enabled, true) {
        dock.enabled = !dock.enabled;
        config.shortcut_dock = Some(dock.clone());
        f.mark_dirty();
    }
    if dock.enabled || f.filtering() {
        let count = dock.items.len();
        let summary = match count {
            0 => "Nothing in it yet.".to_string(),
            1 => "One shortcut.".to_string(),
            n => format!("{n} shortcuts."),
        };
        let r = w::row(f, "Icons", &summary, 130.0);
        let label = if count == 0 { "Add icons" } else { "Edit" };
        if w::button(f, "shortcutDock-items", r.control, label, ButtonKind::Quiet, true) {
            state.editing_dock = true;
            state.add_mode = None;
            state.editing_item = None;
            state.search.clear();
            if f.ui.is_focused("search") {
                f.ui.blur();
            }
        }

        let r = w::row(
            f,
            "Where it sits",
            "Pick the corner or edge on the screen below. The wheel opens over the whole screen while a dock is on \u{2014} everything but the taskbar \u{2014} so the corner is a real one.",
            170.0,
        );
        if let Some(value) = dock_position_select(f, "shortcutDock-position", r.control, dock.position) {
            dock.position = value;
            config.shortcut_dock = Some(dock.clone());
            f.mark_dirty();
        }

        if let Some(value) = w::slider_row(
            f,
            "shortcutDock-size",
            "Icon size",
            "How big each icon is drawn.",
            dock.icon_size as f32,
            config::defaults::SHORTCUT_DOCK_ICON_MIN as f32,
            config::defaults::SHORTCUT_DOCK_ICON_MAX as f32,
            1.0,
            false,
            None,
            &|v| format!("{} px", v.round()),
            true,
        ) {
            dock.icon_size = value as i32;
            config.shortcut_dock = Some(dock.clone());
            f.mark_dirty();
        }

        if let Some(value) = w::slider_row(
            f,
            "shortcutDock-gap",
            "Spacing",
            "The gap between neighbouring icons.",
            dock.gap as f32,
            config::defaults::DOCK_GAP_MIN as f32,
            config::defaults::DOCK_GAP_MAX as f32,
            1.0,
            false,
            None,
            &|v| format!("{} px", v.round()),
            true,
        ) {
            dock.gap = value as i32;
            config.shortcut_dock = Some(dock.clone());
            f.mark_dirty();
        }

        let r = w::row(
            f,
            "Names under the icons",
            "Off by default: a strip of eight names is a menu, and the wheel is already that.",
            40.0,
        );
        if w::switch(f, "shortcutDock-labels", r.control, dock.show_labels, true) {
            dock.show_labels = !dock.show_labels;
            config.shortcut_dock = Some(dock);
            f.mark_dirty();
        }
    }

    f.gap(28.0);
    w::group(f, "System dock");

    let mut status = config.status_dock_cfg();
    let r = w::row(
        f,
        "System dock",
        "Time, battery, network and volume, read live, beside the open wheel. The volume slider and the mute button work from here.",
        40.0,
    );
    if w::switch(f, "statusDock", r.control, status.enabled, true) {
        status.enabled = !status.enabled;
        config.status_dock = Some(status.clone());
        f.mark_dirty();
    }
    if status.enabled || f.filtering() {
        let r = w::row(f, "Where it sits", "Pick the corner or edge on the screen below.", 170.0);
        if let Some(value) = dock_position_select(f, "statusDock-position", r.control, status.position) {
            status.position = value;
            config.status_dock = Some(status.clone());
            f.mark_dirty();
        }

        if let Some(value) = w::slider_row(
            f,
            "statusDock-size",
            "Icon size",
            "How big the glyphs are drawn. The readouts beside them are set to match.",
            status.icon_size as f32,
            config::defaults::STATUS_DOCK_ICON_MIN as f32,
            config::defaults::STATUS_DOCK_ICON_MAX as f32,
            1.0,
            false,
            None,
            &|v| format!("{} px", v.round()),
            true,
        ) {
            status.icon_size = value as i32;
            config.status_dock = Some(status.clone());
            f.mark_dirty();
        }

        if let Some(value) = w::slider_row(
            f,
            "statusDock-gap",
            "Spacing",
            "The gap between neighbouring readouts.",
            status.gap as f32,
            0.0,
            48.0,
            1.0,
            false,
            None,
            &|v| format!("{} px", v.round()),
            true,
        ) {
            status.gap = value as i32;
            config.status_dock = Some(status.clone());
            f.mark_dirty();
        }

        for (id, title, description, get) in [
            (
                "statusDock-volume",
                "Volume",
                "Output level, with a slider you can drag. Click the glyph to mute.",
                0usize,
            ),
            (
                "statusDock-network",
                "Network",
                "Wi-Fi signal, or a wired connection. Click it for the Windows network panel.",
                1,
            ),
            (
                "statusDock-battery",
                "Battery",
                "Charge level, and whether it is on the charger. Nothing is drawn on a machine with no battery.",
                2,
            ),
            (
                "statusDock-clock",
                "Clock",
                "The time, with the date under it.",
                3,
            ),
        ] {
            let on = match get {
                0 => status.show_volume,
                1 => status.show_network,
                2 => status.show_battery,
                _ => status.show_clock,
            };
            let r = w::row(f, title, description, 40.0);
            if w::switch(f, id, r.control, on, true) {
                match get {
                    0 => status.show_volume = !on,
                    1 => status.show_network = !on,
                    2 => status.show_battery = !on,
                    _ => status.show_clock = !on,
                }
                config.status_dock = Some(status.clone());
                f.mark_dirty();
            }
        }
    }
}

fn dock_position_select(
    f: &mut Frame,
    id: &str,
    at: Rect,
    current: HudPosition,
) -> Option<HudPosition> {
    let choices: Vec<Choice> = [
        ("top-left", "Top left"),
        ("top-center", "Top center"),
        ("top-right", "Top right"),
        ("bottom-left", "Bottom left"),
        ("bottom-center", "Bottom center"),
        ("bottom-right", "Bottom right"),
    ]
    .iter()
    .map(|(v, l)| Choice::new(v, l))
    .collect();
    let current_value = hud_value(current);
    w::select(f, id, at, &choices, current_value, true);
    w::select_popup(f, id, &choices, current_value).and_then(|value| hud_from(&value))
}

fn hud_value(position: HudPosition) -> &'static str {
    match position {
        HudPosition::TopLeft => "top-left",
        HudPosition::TopCenter => "top-center",
        HudPosition::TopRight => "top-right",
        HudPosition::BottomLeft => "bottom-left",
        HudPosition::BottomCenter => "bottom-center",
        HudPosition::BottomRight => "bottom-right",
    }
}

fn hud_from(value: &str) -> Option<HudPosition> {
    Some(match value {
        "top-left" => HudPosition::TopLeft,
        "top-center" => HudPosition::TopCenter,
        "top-right" => HudPosition::TopRight,
        "bottom-left" => HudPosition::BottomLeft,
        "bottom-center" => HudPosition::BottomCenter,
        "bottom-right" => HudPosition::BottomRight,
        _ => return None,
    })
}

// ─── Sound ──────────────────────────────────────────────────────────────────

fn sound(f: &mut Frame, state: &mut SettingsUi, config: &mut UiConfig, request: &mut Request) {
    let heading = crate::i18n::settings_text("sound", &config.language);
    w::group(f, heading);

    let sounds_on = config.sounds_on();
    let r = w::row(
        f,
        "Sound effects",
        "Short bass notes as the wheel opens and as you move between items.",
        40.0,
    );
    if w::switch(f, "sounds", r.control, sounds_on, true) {
        config.radial_sounds = Some(!sounds_on);
        f.mark_dirty();
    }
    // The rows under the switch are still settings while it is off, and a search lists them.
    if !sounds_on && !f.filtering() {
        return;
    }

    // Straight under the switch, because turning sound on is a request to hear it. The rows below
    // tune what it plays; this is where you find out what tuning them did.
    if !f.filtering() {
        try_wheel(f, state, config, request);
    }

    let open_on = config.radial_open_sound != Some(false);
    let r = w::row(
        f,
        "When the wheel opens",
        "One note as the wheel blooms open, and again when you aim back at the center.",
        40.0,
    );
    if w::switch(f, "openSound", r.control, open_on, true) {
        config.radial_open_sound = Some(!open_on);
        f.mark_dirty();
    }
    if open_on || f.filtering() {
        let current = config
            .radial_open_sound_id
            .clone()
            .unwrap_or_else(|| "sub-tick".into());
        let r = w::row(
            f,
            "Opening sound",
            "Press play beside a name to hear it before choosing.",
            160.0,
        );
        let choices = sound_choices();
        w::select(f, "openSoundId", r.control, &choices, &current, true);
        if let Some(value) = w::select_popup(f, "openSoundId", &choices, &current) {
            request.preview_sound = Some(value.clone());
            config.radial_open_sound_id = Some(value);
            f.mark_dirty();
        }
    }

    let hover_on = config.radial_hover_sound != Some(false);
    let r = w::row(
        f,
        "When moving between items",
        "A note each time the highlight moves to a different item.",
        40.0,
    );
    if w::switch(f, "hoverSound", r.control, hover_on, true) {
        config.radial_hover_sound = Some(!hover_on);
        f.mark_dirty();
    }
    if hover_on || f.filtering() {
        let current = config
            .radial_hover_sound_id
            .clone()
            .unwrap_or_else(|| "thump".into());
        let r = w::row(
            f,
            "Hover sound",
            "Press play beside a name to hear it before choosing.",
            160.0,
        );
        let choices = sound_choices();
        w::select(f, "hoverSoundId", r.control, &choices, &current, true);
        if let Some(value) = w::select_popup(f, "hoverSoundId", &choices, &current) {
            request.preview_sound = Some(value.clone());
            config.radial_hover_sound_id = Some(value);
            f.mark_dirty();
        }
    }

    let volume = config.radial_sound_volume.unwrap_or(100.0);
    if let Some(value) = w::slider_row(
        f,
        "soundVolume",
        "Volume",
        "How loud both sounds play. Windows volume still applies on top.",
        volume,
        0.0,
        100.0,
        10.0,
        true,
        Some("%"),
        &|v| format!("{}%", v.round()),
        true,
    ) {
        config.radial_sound_volume = Some(value);
        request.preview_sound = config.radial_hover_sound_id.clone();
        f.mark_dirty();
    }
}

/// A note's name, for the sentence that says which two you are about to hear.
fn sound_name(id: &str) -> &'static str {
    crate::sys::sound::CATALOGUE
        .iter()
        .find(|(value, _)| *value == id)
        .map(|(_, name)| *name)
        .unwrap_or("none")
}

fn sound_choices() -> Vec<Choice> {
    crate::sys::sound::CATALOGUE
        .iter()
        .map(|(id, name)| Choice::sounding(id, name))
        .collect()
}

// ─── Workspaces ─────────────────────────────────────────────────────────────

/// The workspaces page: one card per context, laid out as a grid.
///
/// A card rather than a row, because what distinguishes two workspaces is their SHAPE — how many
/// shortcuts, arranged how — and a row can only say that in words. The thumbnail puts the same
/// arrangement the launcher draws on the card, so picking the right one is recognition rather
/// than reading.
fn workspaces(f: &mut Frame, state: &mut SettingsUi, config: &mut UiConfig) {
    // Finish a drop that has reached its target: the move is written now, so the card grid
    // settles into its nested place on this frame.
    let mut drop_finished = false;
    if let Some(drop) = state.card_drop.as_ref() {
        if drop.started.elapsed().as_millis() >= CARD_DROP_MS as u128 {
            drop_finished = true;
        }
    }
    if drop_finished {
        if let Some(drop) = state.card_drop.take() {
            let parent_name = drop
                .parent
                .as_deref()
                .and_then(|id| config.workspaces.iter().find(|w| w.id == id))
                .map(|w| w.name.clone());
            if let Some(name) = set_workspace_parent(config, &drop.id, drop.parent.clone()) {
                f.ui.toast(match parent_name {
                    Some(inside) => format!("Moved {name} inside {inside}"),
                    None => format!("Moved {name} to the top level"),
                });
                f.mark_dirty();
            }
        }
        f.want_frame();
    }
    let animating_drop = state.card_drop.is_some();

    // A card drag that has moved past a few pixels is a nest gesture, not a click. The capture is
    // released at that moment so letting go over another card never opens the card underneath.
    if let Some(drag) = state.card_drag.as_mut() {
        if f.input.down && !drag.moved {
            let dx = f.input.pointer.0 - drag.start.0;
            let dy = f.input.pointer.1 - drag.start.1;
            if dx * dx + dy * dy > f.px(7.0) * f.px(7.0) {
                drag.moved = true;
                f.ui.clear_active();
                f.want_frame();
            }
        }
    }
    let dragging = state
        .card_drag
        .as_ref()
        .filter(|drag| drag.moved && !animating_drop)
        .map(|drag| drag.id.clone());

    // The label on its own: no rule under it. A rule here would cut the heading off from the
    // grid it introduces, and the cards already have outlines of their own.
    let heading = crate::i18n::settings_text("yourWorkspaces", &config.language);
    let group_style = w::group_style(f.scale, f.rtl);
    let (_, heading_h) = f.p.measure(heading, &group_style);
    let heading_rect = Rect::new(
        f.bounds.left - f.px(8.0),
        f.y - f.px(6.0),
        f.bounds.right + f.px(8.0),
        f.y + heading_h + f.px(8.0),
    );
    let over_heading = dragging.is_some()
        && f.input.pointer.1 >= heading_rect.top - f.px(4.0)
        && f.input.pointer.1 <= heading_rect.bottom + f.px(8.0);
    if over_heading {
        f.p.fill_round_rect(heading_rect, f.px(8.0), f.theme.hover);
        f.p.stroke_round_rect(heading_rect.inflate(-0.5), f.px(8.0), f.theme.line_strong, 1.0);
    }
    let heading_text = if dragging.is_some() {
        format!("{heading}  \u{00b7}  Drop here to move out")
    } else {
        heading.to_string()
    };
    f.p.text(
        &heading_text,
        Rect::new(f.bounds.left, f.y, f.bounds.right, f.y + heading_h),
        &group_style,
        if over_heading { f.theme.text } else { f.theme.text_2 },
    );
    f.y += heading_h + f.px(8.0);
    f.gap(8.0);

    // `repeat(auto-fill, minmax(148px, 1fr))`, worked out the way the browser does: as many
    // columns of at least 148 as fit, then every one widened to share the remainder.
    let gap = f.px(8.0);
    let min_col = f.px(148.0);
    let columns = (((f.bounds.width() + gap) / (min_col + gap)).floor() as usize).max(1);
    let card_w = (f.bounds.width() - gap * (columns - 1) as f32) / columns as f32;

    // The grid draws top-level workspaces in order, each followed at once by the workspaces
    // nested inside it. A child therefore sits next to its parent, with a line joining the two.
    let order = workspace_order(config);
    let count = order.len();
    let total = count + 1; // the cards, and the one that makes another
    let card_h = f.px(161.0);
    let new_card_h = f.px(132.0);

    let mut open: Option<usize> = None;
    let mut delete: Option<usize> = None;
    // By id, never by index: the grid reorders and shortens underneath a pending question, and a
    // confirmation that followed a POSITION would end up pointed at a different workspace.
    let mut ask: Option<String> = None;
    let mut cancel = false;

    let mut slots: Vec<CardSlot> = Vec::with_capacity(count);
    let mut rects_by_id: Vec<(String, Rect)> = Vec::with_capacity(count);
    let mut new_at = Rect::new(0.0, 0.0, 0.0, 0.0);
    for slot_index in 0..total {
        let column = slot_index % columns;
        // A row is as tall as the tallest card on it, which is what a grid does and what keeps
        // the "new" card flush with the real ones whenever it shares their row.
        let row_height = |row_start: usize| if row_start < count { card_h } else { new_card_h };
        if column == 0 && slot_index > 0 {
            f.y += row_height(slot_index - columns) + gap;
        }
        let left = f.bounds.left + (card_w + gap) * column as f32;
        let at = Rect::new(left, f.y, left + card_w, f.y + row_height(slot_index - column));
        if slot_index == count {
            new_at = at;
        } else {
            let (index, parent) = order[slot_index];
            rects_by_id.push((config.workspaces[index].id.clone(), at));
            slots.push(CardSlot { index, parent, at });
        }
    }
    // The last row's own height, which the loop only adds when another row follows it.
    let last_row_starts_at = (total - 1) / columns * columns;
    f.y += if last_row_starts_at < count { card_h } else { new_card_h };
    f.gap(8.0);

    let pointer = f.input.pointer;
    let mut drop_target: Option<(String, Rect)> = None;
    if let Some(dragged) = dragging.as_deref() {
        for slot in &slots {
            let ws = &config.workspaces[slot.index];
            let key = format!("ws:{}", ws.id);
            if ws.id == dragged || state.confirming.as_deref() == Some(key.as_str()) {
                continue;
            }
            if slot.at.contains(pointer.0, pointer.1) && can_nest(config, dragged, &ws.id) {
                drop_target = Some((ws.id.clone(), slot.at));
                break;
            }
        }
    }

    // Lines run behind the cards, from a parent's edge into the child card it contains.
    let link = w::alpha(f.theme.solid, 0.7);
    for slot in &slots {
        if let Some(parent_index) = slot.parent {
            if let Some(parent) = slots.iter().find(|s| s.index == parent_index) {
                workspace_link(f, parent.at, slot.at, link);
            }
        }
    }

    let locked = dragging.is_some() || animating_drop;
    for slot in &slots {
        let index = slot.index;
        let at = slot.at;
        let ws_id = config.workspaces[index].id.clone();
        let key = format!("ws:{ws_id}");
        let confirming = state.confirming.as_deref() == Some(key.as_str());
        let drop_hint = drop_target.as_ref().is_some_and(|(id, _)| id == &ws_id);
        let is_dragged = dragging.as_deref() == Some(ws_id.as_str());
        if is_dragged {
            // The slot the card came from stays visible as an empty outline while it is lifted.
            let radius = f.px(pal::R_CONTROL);
            f.p.fill_round_rect(at, radius, w::alpha(f.theme.sunken, 0.5));
            dashed_round_rect(f, at.inflate(-0.5), radius, f.theme.line_strong);
            continue;
        }

        // Pressing a card starts a potential drag. The delete corner and a confirmation card
        // keep their own press.
        if state.card_drag.is_none()
            && state.card_drop.is_none()
            && state.confirming.is_none()
            && !confirming
            && !locked
            && f.input.pressed
            && f.hovered(at)
            && !f.hovered(workspace_card_delete(f, at))
        {
            state.card_drag = Some(CardDrag {
                id: ws_id.clone(),
                start: pointer,
                from: at,
                moved: false,
            });
        }

        match workspace_card(f, config, at, index, confirming, drop_hint, locked) {
            Some(CardHit::Open) => open = Some(index),
            Some(CardHit::AskDelete) => ask = Some(key),
            Some(CardHit::ConfirmDelete) => delete = Some(index),
            Some(CardHit::CancelDelete) => cancel = true,
            None => {}
        }
    }
    new_workspace_card(f, config, new_at, locked);

    if let Some(key) = ask {
        state.confirming = Some(key);
    }
    if cancel {
        state.confirming = None;
    }
    if let Some(index) = open {
        state.editing_workspace = Some(index);
        state.confirming = None;
        state.card_drag = None;
        state.card_drop = None;
    }

    // Let go of a dragged card on another workspace to place it inside that workspace. Letting
    // go over the heading moves it back out to the top level. A drag that never moved is a click
    // and was already handled by the card above. The card flies into the target first; the move
    // is written when the flight ends.
    if f.input.released {
        if let Some(drag) = state.card_drag.clone() {
            if drag.moved {
                let float = floating_card_rect(f, &drag, pointer);
                if let Some((target_id, target_at)) = drop_target.clone() {
                    let already = config
                        .workspaces
                        .iter()
                        .find(|w| w.id == drag.id)
                        .and_then(|w| w.parent_id.clone())
                        .as_deref()
                        == Some(target_id.as_str());
                    if !already {
                        state.card_drop = Some(CardDropAnim {
                            id: drag.id.clone(),
                            parent: Some(target_id),
                            from: float,
                            to: target_at,
                            started: std::time::Instant::now(),
                        });
                        f.want_frame();
                    }
                } else if over_heading {
                    let already_top = config
                        .workspaces
                        .iter()
                        .find(|w| w.id == drag.id)
                        .is_some_and(|w| w.parent_id.is_none());
                    if !already_top {
                        state.card_drop = Some(CardDropAnim {
                            id: drag.id.clone(),
                            parent: None,
                            from: float,
                            to: heading_rect,
                            started: std::time::Instant::now(),
                        });
                        f.want_frame();
                    }
                }
                state.card_drag = None;
                f.ui.clear_active();
                f.want_frame();
            }
        }
    }
    if f.input.released {
        if state.card_drag.as_ref().is_some_and(|drag| !drag.moved) {
            state.card_drag = None;
        }
    }

    if let Some(index) = delete {
        if config.workspaces.len() > 1 {
            let gone = config.workspaces.remove(index);
            config.active_workspace_index = active_after_delete(
                config.active_workspace_index,
                index,
                config.workspaces.len(),
            );
            // The positional digits follow the list, so a delete renumbers everything below it.
            for (at, ws) in config.workspaces.iter_mut().enumerate() {
                ws.hotkey = if at < 9 { at as u32 + 1 } else { 0 };
            }
            forget_default(config, &gone.id);
            unnest_children(config, &gone.id);
            state.card_drag = None;
            state.card_drop = None;
            // The same shape as the editor's "Removed <shortcut>": the panel says what it did
            // and names the thing, so an accidental confirmation is recognisable at a glance.
            f.ui.toast(format!("Deleted {}", gone.name));
            f.mark_dirty();
        } else {
            f.ui.toast("The last workspace cannot be deleted");
        }
        state.confirming = None;
    }

    // The dragged card, lifted above the grid and following the pointer.
    if let Some(drag) = state.card_drag.clone().filter(|drag| drag.moved) {
        if let Some(index) = config.workspaces.iter().position(|ws| ws.id == drag.id) {
            let float = floating_card_rect(f, &drag, pointer);
            paint_floating_card(f, config, index, float, 1.0);
            f.set_cursor(Cursor::Hand);
        }
    }

    // A dropped card flying into its target, shrinking and fading as it goes. The target keeps a
    // ring for as long as the flight lasts.
    if let Some(anim) = state.card_drop.clone() {
        let p = (anim.started.elapsed().as_secs_f32() * 1000.0 / CARD_DROP_MS).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - p).powi(3);
        if let Some(index) = config.workspaces.iter().position(|ws| ws.id == anim.id) {
            let (from_cx, from_cy) = anim.from.center();
            let (to_cx, to_cy) = anim.to.center();
            let cx = from_cx + (to_cx - from_cx) * eased;
            let cy = from_cy + (to_cy - from_cy) * eased;
            let scale = 1.0 - 0.20 * eased;
            let at = Rect::centred(cx, cy, anim.from.width() * scale, anim.from.height() * scale);
            let fade = (1.0 - eased).clamp(0.0, 1.0).max(0.10);
            paint_floating_card(f, config, index, at, fade);
        }
        if let Some(parent_id) = anim.parent.as_deref() {
            if let Some((_, rect)) = rects_by_id.iter().find(|(id, _)| id == parent_id) {
                let glow = (1.0 - p).clamp(0.0, 1.0);
                f.p.stroke_round_rect(
                    rect.inflate(f.px(2.0)),
                    f.px(pal::R_CONTROL + 2.0),
                    w::alpha(f.theme.solid, 0.85 * glow),
                    2.0,
                );
            }
        }
        f.want_frame();
    }
}

/// How long a dropped workspace card takes to fly into the card it was dropped on.
const CARD_DROP_MS: f32 = 280.0;
/// How far the dragged card grows on every side while it is lifted off the grid, in DIPs.
const CARD_LIFT: f32 = 4.0;

/// One card placed on the Workspaces grid, with the workspace it is drawn inside of.
struct CardSlot {
    index: usize,
    parent: Option<usize>,
    at: Rect,
}

/// The order the Workspaces page draws cards in: every top-level workspace, followed at once by
/// everything nested inside it. Each entry is `(config index, parent config index)`, so a child
/// always sits beside its parent on the grid.
fn workspace_order(config: &UiConfig) -> Vec<(usize, Option<usize>)> {
    let n = config.workspaces.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots: Vec<usize> = Vec::new();
    for (index, ws) in config.workspaces.iter().enumerate() {
        let parent = ws
            .parent_id
            .as_deref()
            .and_then(|id| config.workspaces.iter().position(|other| other.id == id));
        match parent {
            Some(parent) if parent != index => children[parent].push(index),
            _ => roots.push(index),
        }
    }
    fn visit(
        index: usize,
        parent: Option<usize>,
        children: &[Vec<usize>],
        visited: &mut [bool],
        order: &mut Vec<(usize, Option<usize>)>,
    ) {
        if visited[index] {
            return;
        }
        visited[index] = true;
        order.push((index, parent));
        for &child in &children[index] {
            visit(child, Some(index), children, visited, order);
        }
    }
    let mut visited = vec![false; n];
    let mut order = Vec::with_capacity(n);
    for &root in &roots {
        visit(root, None, &children, &mut visited, &mut order);
    }
    // A hand-edited config could hold a loop; anything not reached from a root is still drawn,
    // at the top level, rather than hidden forever.
    for index in 0..n {
        if !visited[index] {
            visit(index, None, &children, &mut visited, &mut order);
        }
    }
    order
}

/// Whether `dragged_id` may be put inside `parent_id` without making a loop.
fn can_nest(config: &UiConfig, dragged_id: &str, parent_id: &str) -> bool {
    if parent_id == dragged_id
        || !config.workspaces.iter().any(|w| w.id == dragged_id)
        || !config.workspaces.iter().any(|w| w.id == parent_id)
    {
        return false;
    }
    // Walk up from the proposed parent. Meeting the dragged workspace means it is already an
    // ancestor of the card being dropped on, so the move would close a loop.
    let mut cursor = Some(parent_id.to_string());
    let mut guard = 0;
    while let Some(id) = cursor.take() {
        guard += 1;
        if guard > config.workspaces.len() + 1 {
            return false;
        }
        if id == dragged_id {
            return false;
        }
        cursor = config
            .workspaces
            .iter()
            .find(|w| w.id == id)
            .and_then(|w| w.parent_id.clone());
    }
    true
}

/// Put `dragged` inside `parent`, refusing a parent that would make a loop (itself, or one of its
/// own children). Returns the dragged workspace's name when the move happened.
pub(crate) fn set_workspace_parent(
    config: &mut UiConfig,
    dragged_id: &str,
    parent: Option<String>,
) -> Option<String> {
    let dragged = config.workspaces.iter().find(|w| w.id == dragged_id)?.name.clone();
    if let Some(parent_id) = parent.as_deref() {
        if !can_nest(config, dragged_id, parent_id) {
            return None;
        }
    }
    let ws = config.workspaces.iter_mut().find(|w| w.id == dragged_id)?;
    if ws.parent_id == parent {
        return None;
    }
    ws.parent_id = parent;
    Some(dragged)
}

/// The line joining a parent workspace card to a workspace nested inside it. Cards beside each
/// other get a bar across the gutter; a child on the next row gets an elbow through the row gap.
fn workspace_link(
    f: &mut Frame,
    parent: Rect,
    child: Rect,
    colour: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
) {
    let width = f.px(1.5);
    let dot = f.px(2.5);
    let (pcx, pcy) = parent.center();
    let (ccx, ccy) = child.center();
    if (child.top - parent.top).abs() < 1.0 {
        f.p.line((parent.right, pcy), (child.left, ccy), colour, width);
        f.p.fill_circle((parent.right, pcy), dot, colour);
        f.p.fill_circle((child.left, ccy), dot, colour);
    } else {
        let mid = parent.bottom + (child.top - parent.bottom) / 2.0;
        f.p.line((pcx, parent.bottom), (pcx, mid), colour, width);
        if (pcx - ccx).abs() > 0.5 {
            f.p.line((pcx, mid), (ccx, mid), colour, width);
        }
        f.p.line((ccx, mid), (ccx, child.top), colour, width);
        f.p.fill_circle((ccx, child.top), dot, colour);
    }
}

/// Where a lifted card sits under the pointer: the card's own size plus the lift, centred where
/// the grab point would put it.
fn floating_card_rect(f: &Frame, drag: &CardDrag, pointer: (f32, f32)) -> Rect {
    let (from_cx, from_cy) = drag.from.center();
    let cx = pointer.0 - (drag.start.0 - from_cx);
    let cy = pointer.1 - (drag.start.1 - from_cy);
    Rect::centred(
        cx,
        cy,
        drag.from.width() + f.px(CARD_LIFT * 2.0),
        drag.from.height() + f.px(CARD_LIFT * 2.0),
    )
}

/// A workspace card drawn above the grid, lifted on a shadow. Used for the card under the pointer
/// while dragging and for the card flying into its new parent after a drop.
fn paint_floating_card(f: &mut Frame, config: &UiConfig, index: usize, at: Rect, opacity: f32) {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let workspace = &config.workspaces[index];
    let radius = f.px(pal::R_CONTROL);

    // A soft shadow, wider and deeper than a resting control's, so the card reads as off the page.
    for step in 1..=4 {
        let spread = f.px(step as f32 * 3.0);
        f.p.fill_round_rect(
            at.inflate(spread).offset(0.0, f.px(5.0 + step as f32 * 1.5)),
            radius + spread,
            pal::rgba(pal::BLACK, 0.11 / step as f32 * opacity),
        );
    }
    f.p.fill_round_rect(at, radius, w::alpha(f.theme.raised, opacity));
    f.p.stroke_round_rect(
        at.inflate(-0.75),
        radius,
        w::alpha(f.theme.solid, opacity),
        1.5,
    );

    let side = f.px(92.0);
    let stage = Rect::new(
        at.center().0 - side / 2.0,
        at.top + f.px(13.0),
        at.center().0 + side / 2.0,
        at.top + f.px(13.0) + side,
    );
    workspace_thumb(f, workspace, stage, opacity);

    let name_style = w::name_style(f.scale, f.rtl);
    let chip_style = w::chip_style(f.scale, f.rtl).align(Align::Center);
    let chip = workspace.apps.len().to_string();
    let (name_w, name_h) = f.p.measure(&workspace.name, &name_style);
    let (chip_text_w, chip_text_h) = f.p.measure(&chip, &chip_style);
    let chip_w = (chip_text_w + f.px(10.0)).max(f.px(17.0));
    let chip_h = f.px(17.0);
    let head_w = name_w + f.px(6.0) + chip_w;
    let head_top = stage.bottom + f.px(8.0);
    let head_left = at.center().0 - head_w / 2.0;
    f.p.text(
        &workspace.name,
        Rect::new(head_left, head_top, head_left + name_w, head_top + name_h),
        &name_style,
        w::alpha(f.theme.text, opacity),
    );
    let chip_at = Rect::new(
        head_left + name_w + f.px(6.0),
        head_top + (name_h - chip_h) / 2.0,
        head_left + name_w + f.px(6.0) + chip_w,
        head_top + (name_h + chip_h) / 2.0,
    );
    f.p.stroke_round_rect(
        chip_at.inflate(-0.5),
        f.px(pal::R_CHIP),
        w::alpha(f.theme.line, opacity),
        1.0,
    );
    f.p.text(
        &chip,
        Rect::new(
            chip_at.left,
            chip_at.center().1 - chip_text_h / 2.0,
            chip_at.right,
            chip_at.bottom,
        ),
        &chip_style,
        w::alpha(f.theme.text_2, opacity),
    );
}

/// A workspace taken out of the list leaves its children at the top level rather than pointing at
/// an id that no longer exists.
pub(crate) fn unnest_children(config: &mut UiConfig, gone_id: &str) {
    for ws in config.workspaces.iter_mut() {
        if ws.parent_id.as_deref() == Some(gone_id) {
            ws.parent_id = None;
        }
    }
}

/// The corner where a workspace card's delete cross sits.
fn workspace_card_delete(f: &Frame, at: Rect) -> Rect {
    Rect::new(
        at.right - f.px(30.0),
        at.top + f.px(6.0),
        at.right - f.px(6.0),
        at.top + f.px(30.0),
    )
}

/// A deleted workspace cannot be the one the wheel opens into.
///
/// An id that names nothing already reads as the picker, so this is tidiness rather than a fix —
/// but a stale id would come back to life the day a workspace happened to be given it again.
pub(crate) fn forget_default(config: &mut UiConfig, id: &str) {
    if config.default_workspace_id.as_deref() == Some(id) {
        config.default_workspace_id = None;
    }
}

enum CardHit {
    Open,
    /// The cross was pressed. Nothing has been deleted — the card turns round and asks.
    AskDelete,
    ConfirmDelete,
    CancelDelete,
}

/// One workspace's card, or the question it asks before it is thrown away.
fn workspace_card(
    f: &mut Frame,
    config: &UiConfig,
    at: Rect,
    index: usize,
    confirming: bool,
    drop_hint: bool,
    locked: bool,
) -> Option<CardHit> {
    let workspace = &config.workspaces[index];
    let current = config.active_workspace_index == index;
    let radius = f.px(pal::R_CONTROL);

    // Deleting a workspace takes every shortcut in it and cannot be undone, so it asks twice —
    // the same rule "Restore defaults" follows, and for the same reason. The question takes over
    // the card rather than opening a dialog: the thing being destroyed is the thing you are
    // looking at, and a modal would cover it up at the moment you want to check which one it is.
    if confirming {
        f.p.fill_round_rect(at, radius, f.theme.sunken);
        f.p.stroke_round_rect(at.inflate(-0.5), radius, w::alpha(pal::DANGER, 0.45), 1.0);

        let title_style = w::name_style(f.scale, f.rtl).align(Align::Center);
        let count = workspace.apps.len();
        let detail = match count {
            0 => "It has no shortcuts.".to_string(),
            1 => "Its one shortcut goes with it.".to_string(),
            n => format!("Its {n} shortcuts go with it."),
        };
        let pad = f.px(12.0);
        let text_w = at.width() - pad * 2.0;
        let (_, title_h) = f.p.measure(&workspace.name, &title_style);
        let detail_h = w::wrapped_height_of(f, &detail, text_w);

        let buttons_h = f.px(pal::CONTROL_SM_H);
        let block_h = title_h + f.px(2.0) + detail_h;
        let top = at.top + (at.height() - buttons_h - f.px(12.0) - block_h) / 2.0;
        f.p.text(
            &workspace.name,
            Rect::new(at.left + pad, top, at.right - pad, top + title_h),
            &title_style,
            f.theme.text,
        );
        w::draw_wrapped_at(
            f,
            &detail,
            Rect::new(at.left + pad, top + title_h + f.px(2.0), at.right - pad, at.bottom),
            f.theme.text_2,
        );

        let buttons_top = top + block_h + f.px(12.0);
        let half = (at.width() - pad * 2.0) / 2.0 - f.px(4.0);
        let cancel = Rect::new(at.left + pad, buttons_top, at.left + pad + half, buttons_top + buttons_h);
        let confirm = Rect::new(at.right - pad - half, buttons_top, at.right - pad, buttons_top + buttons_h);
        if w::button_at(f, &format!("ws-keep:{index}"), cancel, "Keep", ButtonKind::Quiet, true) {
            return Some(CardHit::CancelDelete);
        }
        if w::button_at(f, &format!("ws-drop:{index}"), confirm, "Delete", ButtonKind::Danger, true) {
            return Some(CardHit::ConfirmDelete);
        }
        // Nothing else on the card is offered the press. Asking for it here would take the
        // capture back off whichever button is mid-press, and neither Keep nor Delete would
        // ever complete — the card is inert behind its own question by not asking at all.
        return None;
    }

    let hovered = f.hovered(at) && !locked;
    if hovered || drop_hint {
        f.set_cursor(Cursor::Hand);
    }
    let inside = workspace
        .parent_id
        .as_deref()
        .filter(|id| *id != workspace.id)
        .and_then(|id| config.workspaces.iter().find(|w| w.id == id))
        .map(|w| w.name.clone());
    f.p.fill_round_rect(at, radius, f.theme.sunken);
    // The current workspace is outlined in the theme's solid, which is the only full-contrast
    // line on the page — and the only thing that has to be found at a glance among six
    // near-identical cards. A nested card takes a quieter tint of the same colour, plus a rail on
    // its left edge, so the hierarchy reads before the "Inside" caption is read.
    let border = if drop_hint || current {
        f.theme.solid
    } else if hovered {
        f.theme.line_strong
    } else if inside.is_some() {
        w::alpha(f.theme.solid, 0.55)
    } else {
        f.theme.line
    };
    f.p.stroke_round_rect(at.inflate(-0.5), radius, border, 1.0);
    if inside.is_some() && !drop_hint {
        f.p.fill_round_rect(
            Rect::new(at.left + f.px(5.0), at.top + f.px(14.0), at.left + f.px(8.0), at.bottom - f.px(14.0)),
            f.px(1.5),
            w::alpha(f.theme.solid, 0.7),
        );
    }

    // The cross appears with the pointer. Six of them sitting on the grid at rest would make a
    // page of workspaces look like a page of things about to be thrown away.
    let delete_at = workspace_card_delete(f, at);
    let delete_hovered = hovered && f.hovered(delete_at);
    if hovered {
        if delete_hovered {
            f.p.fill_round_rect(delete_at, f.px(pal::R_CHIP), f.theme.hover);
        }
        f.p.glyph(
            "X",
            delete_at.center(),
            f.px(13.0),
            if delete_hovered { f.theme.text } else { f.theme.text_3 },
            1.6,
        );
    }

    // The thumbnail, 92 square, under the card's own top padding.
    let side = f.px(92.0);
    let stage = Rect::new(
        at.center().0 - side / 2.0,
        at.top + f.px(13.0),
        at.center().0 + side / 2.0,
        at.top + f.px(13.0) + side,
    );
    workspace_thumb(f, workspace, stage, 1.0);

    // The name, with the count beside it.
    let name_style = w::name_style(f.scale, f.rtl);
    let chip_style = w::chip_style(f.scale, f.rtl).align(Align::Center);
    let chip = workspace.apps.len().to_string();
    let (name_w, name_h) = f.p.measure(&workspace.name, &name_style);
    let (chip_text_w, chip_text_h) = f.p.measure(&chip, &chip_style);
    let chip_w = (chip_text_w + f.px(10.0)).max(f.px(17.0));
    let chip_h = f.px(17.0);
    let head_w = name_w + f.px(6.0) + chip_w;
    let head_top = stage.bottom + f.px(8.0);
    let head_left = at.center().0 - head_w / 2.0;
    f.p.text(
        &workspace.name,
        Rect::new(head_left, head_top, head_left + name_w, head_top + name_h),
        &name_style,
        f.theme.text,
    );
    let chip_at = Rect::new(
        head_left + name_w + f.px(6.0),
        head_top + (name_h - chip_h) / 2.0,
        head_left + name_w + f.px(6.0) + chip_w,
        head_top + (name_h + chip_h) / 2.0,
    );
    f.p.stroke_round_rect(chip_at.inflate(-0.5), f.px(pal::R_CHIP), f.theme.line, 1.0);
    f.p.text(
        &chip,
        Rect::new(
            chip_at.left,
            chip_at.center().1 - chip_text_h / 2.0,
            chip_at.right,
            chip_at.bottom,
        ),
        &chip_style,
        f.theme.text_2,
    );

    if current || inside.is_some() {
        let style = w::small_style(f.scale, f.rtl).align(Align::Center);
        let mut label = String::new();
        if current {
            label.push_str(crate::i18n::settings_text("current", &config.language));
        }
        if let Some(parent) = inside {
            if !label.is_empty() {
                label.push_str(" \u{00b7} ");
            }
            let short: String = if parent.chars().count() > 14 {
                format!("{}…", parent.chars().take(13).collect::<String>())
            } else {
                parent
            };
            label.push_str(&format!("Inside {short}"));
        }
        let (_, th) = f.p.measure(&label, &style);
        let top = head_top + name_h + f.px(2.0);
        f.p.text(&label, Rect::new(at.left + f.px(4.0), top, at.right - f.px(4.0), top + th), &style, f.theme.text_2);
    }

    if drop_hint {
        f.p.fill_round_rect(at.inflate(-1.0), radius, w::alpha(f.theme.surface, 0.86));
        f.p.stroke_round_rect(at.inflate(-1.0), radius, f.theme.solid, 2.0);
        let style = w::chip_style(f.scale, f.rtl).align(Align::Center);
        let (_, th) = f.p.measure("Place inside", &style);
        f.p.text(
            "Place inside",
            Rect::new(at.left, at.center().1 - th / 2.0, at.right, at.bottom),
            &style,
            f.theme.text,
        );
    }

    if locked || drop_hint {
        return None;
    }

    // The cross sits INSIDE the card, so only one of the two may be offered the press.
    //
    // Asking both and filtering the answer does not work: `clicked` takes the pointer capture on
    // the press, so the card — asked second — would take it off the cross, and the release would
    // then find neither of them active. The cross would do nothing at all, which is precisely
    // what it did. The card is therefore not asked while the pointer is on the cross.
    if hovered && f.clicked(&format!("ws-del:{index}"), delete_at) {
        return Some(CardHit::AskDelete);
    }
    if !delete_hovered && f.clicked(&format!("ws-card:{index}"), at) {
        return Some(CardHit::Open);
    }
    None
}

/// Where the active workspace ends up when the one at `removed` is deleted.
///
/// The active workspace is held by POSITION, and every workspace below a deleted one shifts up by
/// one — so clamping the index to the new length is not enough. Left alone, deleting anything
/// above the current workspace makes the launcher quietly open onto its neighbour, which is the
/// kind of thing nobody notices until a shortcut they press does the wrong thing.
///
/// Its own function because it is arithmetic that is easy to get subtly wrong, and this way it
/// has a test that needs no device context.
pub(crate) fn active_after_delete(active: usize, removed: usize, remaining: usize) -> usize {
    if remaining == 0 {
        return 0;
    }
    let moved = if active > removed {
        active - 1
    } else if active == removed {
        // The one being used is gone. The first position is the only one always there, and it is
        // where a fresh profile starts.
        0
    } else {
        active
    };
    if moved >= remaining {
        0
    } else {
        moved
    }
}

/// The wheel, drawn at thumbnail size: a dashed orbit, the hub, and one slot per shortcut.
///
/// Not the real renderer. At 92px the tiles are 18px and every detail the wheel is made of —
/// shadows, the double outline, the label plate — lands inside a pixel or two, so drawing them
/// costs a dozen calls to produce grey mud. What survives at this size is the ARRANGEMENT, and
/// that is all this draws.
fn workspace_thumb(f: &mut Frame, workspace: &Workspace, stage: Rect, fade: f32) {
    // A paused workspace's thumbnail sits at .4, as the original's does; a live one shows its
    // icons at full strength, so they look like the apps they open. The orbit and the hub stay at
    // .4 either way: they are the diagram, and at full strength the hub is the loudest thing on
    // the card when the icons are what tell one workspace from another. `fade` dims the whole
    // thumbnail with a card that is flying or fading away.
    let opacity = (if workspace.enabled { 1.0 } else { 0.4 }) * fade.clamp(0.0, 1.0);
    const DIAGRAM: f32 = 0.4;
    // SCALES the colour's own alpha. `w::alpha` replaces it, which turned the theme's 7% line into
    // a 40% one and boxed every icon in grey.
    let dim = |colour: D2D1_COLOR_F| w::alpha(colour, colour.a * opacity);
    let tint = config::parse_hex_rgb(workspace.color.as_deref()).unwrap_or(0x3B_82_F6);
    let (cx, cy) = stage.center();
    let ring = f.px(34.0);

    // The dashed orbit, as chords. At this radius the difference from arcs is under a pixel.
    const DASHES: usize = 36;
    for step in (0..DASHES).step_by(2) {
        let a0 = step as f32 / DASHES as f32 * std::f32::consts::TAU;
        let a1 = (step as f32 + 1.0) / DASHES as f32 * std::f32::consts::TAU;
        f.p.line(
            (cx + a0.cos() * ring, cy + a0.sin() * ring),
            (cx + a1.cos() * ring, cy + a1.sin() * ring),
            pal::rgba(tint, 0.267 * DIAGRAM * opacity),
            f.px(1.0),
        );
    }

    f.p.fill_circle((cx, cy), f.px(8.0), pal::rgba(tint, DIAGRAM * opacity));

    let items = workspace.apps.len();
    if items == 0 {
        let style = w::chip_style(f.scale, f.rtl).align(Align::Center);
        let (_, th) = f.p.measure("empty", &style);
        f.p.text(
            "empty",
            Rect::new(stage.left, stage.bottom - f.px(4.0) - th, stage.right, stage.bottom),
            &style,
            w::alpha(f.theme.text_2, f.theme.text_2.a * DIAGRAM * opacity),
        );
        return;
    }

    // Twelve o'clock and clockwise, which is where the wheel puts its first item.
    let slot = f.px(18.0);
    for (at, app) in workspace.apps.iter().enumerate() {
        let angle = at as f32 / items as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let (sx, sy) = (cx + angle.cos() * ring, cy + angle.sin() * ring);
        let box_at = Rect::centred(sx, sy, slot, slot);
        f.p.fill_round_rect(box_at, f.px(5.0), dim(f.theme.surface));
        f.p.stroke_round_rect(box_at.inflate(-0.5), f.px(5.0), dim(f.theme.line), 1.0);
        // The shortcut's own picture where there is one, as the wheel would draw it. Six cards
        // of identical grey glyphs say nothing about which workspace is which, which is the only
        // question this thumbnail exists to answer.
        let art = app
            .custom_icon_url
            .as_deref()
            .and_then(|reference| f.icons.and_then(|icons| icons.bitmap(reference)));
        match art {
            Some(bitmap) => f.p.bitmap_rounded_fine(
                Rect::centred(sx, sy, slot * 0.88, slot * 0.88),
                &bitmap,
                opacity,
                f.px(4.0),
            ),
            None => {
                let glyph = if app.icon_name.is_empty() {
                    crate::gfx::lucide::FALLBACK
                } else {
                    app.icon_name.as_str()
                };
                f.p.glyph(glyph, (sx, sy), f.px(10.0), dim(f.theme.text_2), 1.6);
            }
        }
    }
}

/// The card that makes another workspace.
fn new_workspace_card(f: &mut Frame, config: &mut UiConfig, at: Rect, locked: bool) {
    let radius = f.px(pal::R_CONTROL);
    let hovered = !locked && f.hovered(at);
    if hovered {
        f.set_cursor(Cursor::Hand);
    }
    f.p.fill_round_rect(at, radius, f.theme.sunken);
    // Dashed, the way an empty slot is drawn everywhere: the outline of something that is not
    // there yet, rather than the outline of something that is.
    let line = if hovered { f.theme.line_strong } else { f.theme.line };
    dashed_round_rect(f, at.inflate(-0.5), radius, line);

    let label = crate::i18n::settings_text("newWorkspace", &config.language);
    let style = w::nav_style(f.scale, f.rtl).align(Align::Center);
    let (_, th) = f.p.measure(label, &style);
    let colour = if hovered { f.theme.text } else { f.theme.text_2 };
    f.p.glyph("Plus", (at.center().0, at.center().1 - f.px(12.0)), f.px(18.0), colour, 1.6);
    let top = at.center().1 + f.px(6.0);
    f.p.text(label, Rect::new(at.left, top, at.right, top + th), &style, colour);

    if !locked && f.clicked("new-space", at) {
        let index = config.workspaces.len();
        config.workspaces.push(Workspace {
            id: format!("workspace-{}", now_millis()),
            name: format!("Workspace {}", index + 1),
            hotkey: if index < 9 { index as u32 + 1 } else { 0 },
            enabled: true,
            picker_icon_name: Some("Layers".into()),
            ..Workspace::default()
        });
        f.mark_dirty();
    }
}

/// A dashed outline around a rounded rectangle, drawn as segments along its perimeter.
///
/// Direct2D can stroke with a dash pattern, but it wants a stroke-style object per pattern and
/// the painter hands out none. Two dozen short lines cost less than plumbing one through for the
/// single shape on one page that wants it.
pub(super) fn dashed_round_rect(f: &mut Frame, rect: Rect, radius: f32, colour: D2D1_COLOR_F) {
    let dash = f.px(5.0);
    let step = dash + f.px(4.0);
    let width = f.px(1.0);
    let run = |from: (f32, f32), to: (f32, f32)| {
        let span = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
        if span <= 0.0 {
            return;
        }
        let (ux, uy) = ((to.0 - from.0) / span, (to.1 - from.1) / span);
        let mut travelled = 0.0;
        while travelled < span {
            let end = (travelled + dash).min(span);
            f.p.line(
                (from.0 + ux * travelled, from.1 + uy * travelled),
                (from.0 + ux * end, from.1 + uy * end),
                colour,
                width,
            );
            travelled += step;
        }
    };
    run((rect.left + radius, rect.top), (rect.right - radius, rect.top));
    run((rect.right, rect.top + radius), (rect.right, rect.bottom - radius));
    run((rect.right - radius, rect.bottom), (rect.left + radius, rect.bottom));
    run((rect.left, rect.bottom - radius), (rect.left, rect.top + radius));
    // The corners, as short chords: without them the outline reads as four detached lines.
    for (ccx, ccy, from) in [
        (rect.left + radius, rect.top + radius, std::f32::consts::PI),
        (rect.right - radius, rect.top + radius, -std::f32::consts::FRAC_PI_2),
        (rect.right - radius, rect.bottom - radius, 0.0),
        (rect.left + radius, rect.bottom - radius, std::f32::consts::FRAC_PI_2),
    ] {
        const STEPS: usize = 4;
        for s in 0..STEPS {
            let a0 = from + (s as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
            let a1 = from + ((s + 1) as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
            f.p.line(
                (ccx + a0.cos() * radius, ccy + a0.sin() * radius),
                (ccx + a1.cos() * radius, ccy + a1.sin() * radius),
                colour,
                width,
            );
        }
    }
}

/// What one frame of input made of a recording in progress.
pub(crate) enum Recorded {
    Nothing,
    Cancelled,
    /// Backspace or Delete on its own: drop the recorded binding and go back to the split fields.
    Cleared,
    /// A key this build cannot name — a media key, a browser key — refused rather than stored.
    Invalid,
    /// The canonical stored binding, `key:F8` or `key:Ctrl+Alt+K`.
    Key(String),
}

/// Turn a frame's keystrokes into a trigger binding.
///
/// Modifier keys are skipped rather than recorded: somebody pressing `Ctrl+Alt+K` presses Ctrl
/// first, and a recorder that took the first key event would store `Ctrl` and stop listening.
/// A bare key is accepted: the low-level keyboard hook swallows it only while it is armed.
pub(crate) fn read_trigger_key(input: &crate::ui::Input) -> Recorded {
    use windows::Win32::UI::Input::KeyboardAndMouse as k;
    for &vk in &input.keys {
        if vk == k::VK_ESCAPE.0 {
            return Recorded::Cancelled;
        }
        let is_modifier = matches!(
            vk,
            v if v == k::VK_CONTROL.0
                || v == k::VK_LCONTROL.0
                || v == k::VK_RCONTROL.0
                || v == k::VK_MENU.0
                || v == k::VK_LMENU.0
                || v == k::VK_RMENU.0
                || v == k::VK_SHIFT.0
                || v == k::VK_LSHIFT.0
                || v == k::VK_RSHIFT.0
                || v == k::VK_LWIN.0
                || v == k::VK_RWIN.0
        );
        if is_modifier {
            continue;
        }
        if (vk == k::VK_BACK.0 || vk == k::VK_DELETE.0)
            && !(input.ctrl || input.alt || input.shift || input.win)
        {
            return Recorded::Cleared;
        }
        let mut parts: Vec<&str> = Vec::with_capacity(4);
        // The order `format_binding` writes, so a recorded binding and a round-tripped one are the
        // same string and the button does not appear to change by itself.
        if input.ctrl {
            parts.push("Ctrl");
        }
        if input.alt {
            parts.push("Alt");
        }
        if input.shift {
            parts.push("Shift");
        }
        if input.win {
            parts.push("Super");
        }
        let name = crate::input::hotkey::key_name(vk);
        let accelerator = if parts.is_empty() {
            name
        } else {
            format!("{}+{}", parts.join("+"), name)
        };
        // Parsed back before it is accepted: a key this build cannot name formats to something
        // `parse_key` does not recognise, and storing it would be storing a trigger that never fires.
        return match trigger::parse_key(&accelerator) {
            Some(binding) => Recorded::Key(trigger::format_binding(&binding)),
            None => Recorded::Invalid,
        };
    }
    Recorded::Nothing
}

/// A wheel to sweep a pointer across, so the notes can be heard the way the real one plays them.
///
/// It is NOT a small copy of the wheel. What it shares is only what decides a note: the aim, the
/// hub's cancel zone, and which sound answers which. The geometry is its own, sized to the box,
/// because the thing being judged here is how often a note comes on a sweep across YOUR number of
/// shortcuts -- and that is a property of the count, not of the radius.
fn try_wheel(
    f: &mut Frame,
    state: &mut SettingsUi,
    config: &mut UiConfig,
    request: &mut Request,
) {
    let count = config
        .active_workspace()
        .map(|w| w.apps.len())
        .filter(|n| *n > 0)
        .unwrap_or(6)
        .min(16);

    // The heading and the sentence sit ABOVE the stage, on the page, as any other row's text
    // would. Inside it they were a caption floating over the wheel's own backdrop.
    let (_, title_h) = f.p.measure("Try it", &w::title_style(f.scale, f.rtl));
    f.p.text(
        "Try it",
        Rect::new(f.bounds.left, f.y, f.bounds.right, f.y + title_h),
        &w::title_style(f.scale, f.rtl),
        f.theme.text,
    );
    f.y += title_h + f.px(3.0);
    // The sentence names the notes that are actually selected. "The notes the wheel plays" is
    // true of any setting; this tells you which two you are about to hear.
    let hover_name = sound_name(
        config
            .radial_hover_sound_id
            .as_deref()
            .unwrap_or("thump"),
    );
    let open_name = sound_name(
        config
            .radial_open_sound_id
            .as_deref()
            .unwrap_or("sub-tick"),
    );
    let sentence = format!(
        "Move around the wheel: items play {hover_name}, and aiming back at the center plays {open_name}."
    );
    let text_h = w::draw_wrapped_at(
        f,
        &sentence,
        Rect::new(f.bounds.left, f.y, f.bounds.right, f.y + f.px(60.0)),
        f.theme.text_2,
    );
    f.y += text_h + f.px(12.0);

    // The stage: the full column, and the wheel's own backdrop rather than the panel's.
    let height = f.px(252.0);
    let box_at = Rect::new(f.bounds.left, f.y, f.bounds.right, f.y + height);
    f.y += height;
    let radius = f.px(pal::R_CONTROL);
    let glow = f.p.radial_brush(
        box_at.center(),
        (box_at.width().powi(2) + box_at.height().powi(2)).sqrt() / 2.0 * 0.72,
        &[
            crate::gfx::painter::Stop { offset: 0.0, color: pal::TRY_STAGE_CENTRE },
            crate::gfx::painter::Stop { offset: 1.0, color: pal::TRY_STAGE_EDGE },
        ],
    );
    match glow {
        Some(brush) => f.p.fill_round_rect_with(box_at, radius, &brush),
        None => f.p.fill_round_rect(box_at, radius, pal::TRY_STAGE_EDGE),
    }
    f.p.stroke_round_rect(box_at.inflate(-0.5), radius, f.theme.line, 1.0);

    let centre = (box_at.center().0, box_at.center().1);
    let ring = f.px(80.0);
    let tile = f.px(44.0);
    let hub = f.px(44.0);
    // The wheel's own cancel zone: the hub's BOX at the scale it takes when lit, not its circle.
    let dead = (hub / 2.0) * 1.06 * std::f32::consts::SQRT_2 + f.px(4.0);

    let pointer = f.input.pointer;
    let inside = !f.blocked
        && !f.input.pointer_outside
        && box_at.contains(pointer.0, pointer.1);
    let delta = (pointer.0 - centre.0, pointer.1 - centre.1);
    let distance = (delta.0 * delta.0 + delta.1 * delta.1).sqrt();
    let highlight = if !inside {
        None
    } else if distance <= dead {
        // The hub. `None` here means "the centre", which answers with the opening note.
        Some(None)
    } else {
        crate::wheel::sectors::index_for_delta(delta.0, delta.1, count).map(Some)
    };

    // A note on a CHANGE, never per frame.
    if highlight != state.try_highlight {
        if let Some(target) = highlight {
            let id = match target {
                // Aiming back at the centre is the opening note, as on the real wheel.
                None => config
                    .radial_open_sound_id
                    .clone()
                    .unwrap_or_else(|| "sub-tick".into()),
                Some(_) => config
                    .radial_hover_sound_id
                    .clone()
                    .unwrap_or_else(|| "thump".into()),
            };
            let wanted = match target {
                None => config.radial_open_sound != Some(false),
                Some(_) => config.radial_hover_sound != Some(false),
            };
            if wanted {
                request.preview_sound = Some(id);
            }
        }
        state.try_highlight = highlight;
        f.want_frame();
    }

    // The ring. The tiles are the wheel's own — its plate, its border, its inset highlight —
    // rather than the panel's raised surface, because what this box is for is hearing the wheel
    // and a row of settings-coloured squares is not the wheel.
    let glyphs: Vec<&str> = config
        .active_workspace()
        .map(|workspace| {
            workspace
                .apps
                .iter()
                .map(|app| {
                    if app.icon_name.is_empty() {
                        crate::gfx::lucide::FALLBACK
                    } else {
                        app.icon_name.as_str()
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    for index in 0..count {
        let deg = crate::wheel::sectors::centre_deg(index, count);
        let (x, y) = crate::wheel::sectors::polar_point(0.0, ring, deg);
        let at = Rect::centred(centre.0 + x, centre.1 + y, tile, tile);
        let lit = highlight == Some(Some(index));
        // The wheel's own plate, border and corner radius, from the wheel's own functions. A
        // second set of numbers here is a second wheel that drifts from the first, silently.
        let corner = f.px(pal::tile_radius(44.0));
        f.p.fill_round_rect(at, corner, pal::tile_plate(config.backdrop_opacity));
        f.p.stroke_round_rect(
            at.inflate(-0.5),
            corner,
            if lit { pal::rgba(pal::WHITE, 0.70) } else { pal::tile_border(config.backdrop_opacity) },
            1.0,
        );
        f.p.glyph(
            glyphs.get(index).copied().unwrap_or(crate::gfx::lucide::FALLBACK),
            at.center(),
            f.px(16.0),
            pal::rgba(pal::WHITE, if lit { 1.0 } else { 0.78 }),
            1.7,
        );
    }

    // The hub, which is lit when the aim is the centre. Empty, as the wheel's is: a speaker drawn
    // in it would be the one thing in the picture that the real wheel never shows.
    let hub_lit = highlight == Some(None);
    f.p.fill_circle(centre, hub / 2.0, pal::HUB_FILL);
    f.p.stroke_circle(
        centre,
        hub / 2.0,
        if hub_lit { pal::rgba(pal::WHITE, 0.75) } else { pal::HUB_RING },
        f.px(pal::HUB_RING_WIDTH),
    );

    if inside {
        f.set_cursor(Cursor::Hand);
    }
}

pub fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(keys: &[u16], ctrl: bool, alt: bool, shift: bool, win: bool) -> crate::ui::Input {
        crate::ui::Input {
            keys: keys.to_vec(),
            ctrl,
            alt,
            shift,
            win,
            ..Default::default()
        }
    }

    #[test]
    fn a_modifier_on_its_own_is_not_a_shortcut() {
        use windows::Win32::UI::Input::KeyboardAndMouse as k;
        // Somebody pressing Ctrl+Alt+K presses Ctrl FIRST. A recorder that took the first key
        // event would store `Ctrl` and stop listening before the shortcut was finished.
        let input = pressed(&[k::VK_CONTROL.0], true, false, false, false);
        assert!(matches!(read_trigger_key(&input), Recorded::Nothing));
        let input = pressed(&[k::VK_LMENU.0], false, true, false, false);
        assert!(matches!(read_trigger_key(&input), Recorded::Nothing));
    }

    #[test]
    fn escape_cancels() {
        let input = pressed(&[0x1B], false, false, false, false);
        assert!(matches!(read_trigger_key(&input), Recorded::Cancelled));
    }

    #[test]
    fn a_bare_key_is_accepted() {
        // Any key can open the wheel: the low-level hook swallows it only while it is armed.
        let input = pressed(&[b'Z' as u16], false, false, false, false);
        let Recorded::Key(binding) = read_trigger_key(&input) else {
            panic!("not recorded");
        };
        assert_eq!(binding, "key:Z");
        let parsed = crate::input::trigger::parse_binding(&binding).expect("parses");
        assert!(parsed.is_mouse() == false);
    }

    #[test]
    fn a_function_key_and_a_mouse_button_round_trip() {
        let input = pressed(&[0x77 /* F8 */], false, false, false, false);
        let Recorded::Key(binding) = read_trigger_key(&input) else {
            panic!("not recorded");
        };
        assert_eq!(binding, "key:F8");
        let parsed = crate::input::trigger::parse_binding(&binding).expect("parses");
        assert_eq!(crate::input::trigger::format_binding(&parsed), binding);
        // A scroll wheel click is the mouse's middle button, in the same binding grammar.
        let parsed = crate::input::trigger::parse_binding("middle").expect("parses");
        assert!(parsed.is_mouse());
        assert_eq!(crate::input::trigger::format_binding(&parsed), "middle");
    }

    #[test]
    fn a_combination_is_written_the_way_it_is_read_back() {
        use windows::Win32::UI::Input::KeyboardAndMouse as k;
        let input = pressed(&[k::VK_CONTROL.0, b'K' as u16], true, true, false, false);
        let Recorded::Key(binding) = read_trigger_key(&input) else {
            panic!("not recorded");
        };
        assert_eq!(binding, "key:Ctrl+Alt+K");
        // The round trip is the point: a recorded binding that formats differently from the one
        // `parse_binding` produces makes the button appear to change by itself on the next launch.
        let parsed = crate::input::trigger::parse_binding(&binding).expect("parses");
        assert_eq!(crate::input::trigger::format_binding(&parsed), binding);
    }

    #[test]
    fn backspace_clears_the_recorded_trigger() {
        let input = pressed(&[0x08], false, false, false, false);
        assert!(matches!(read_trigger_key(&input), Recorded::Cleared));
    }

    #[test]
    fn the_shipped_shortcut_reads_as_a_key_binding() {
        let input = pressed(&[b'Z' as u16], false, true, false, false);
        let Recorded::Key(binding) = read_trigger_key(&input) else {
            panic!("not recorded");
        };
        assert_eq!(binding, "key:Alt+Z");
        assert_eq!(binding, format!("key:{}", crate::config::defaults::ui_config().global_shortcut));
    }

    #[test]
    fn every_section_has_its_own_glyph_and_caption() {
        // A duplicate glyph in the nav is two rows that look like the same page.
        let mut glyphs: Vec<&str> = Section::ALL.iter().map(|s| s.glyph()).collect();
        glyphs.sort_unstable();
        let before = glyphs.len();
        glyphs.dedup();
        assert_eq!(glyphs.len(), before);
        for section in Section::ALL {
            assert!(crate::gfx::lucide::exists(section.glyph()), "{:?}", section);
            // Every section has a name and a caption in every language the panel offers.
            for language in crate::i18n::LANGUAGES {
                assert!(
                    !section.label(language.code).is_empty(),
                    "{section:?} has no name in {}",
                    language.code
                );
                assert!(
                    !section.caption(language.code).is_empty(),
                    "{section:?} has no caption in {}",
                    language.code
                );
            }
        }
    }

    #[test]
    fn deleting_a_workspace_keeps_the_active_one() {
        // Six workspaces, the fifth in use. Deleting the second leaves five, and the one in use
        // is now fourth -- not fifth, which is what a bare clamp would have left behind.
        assert_eq!(active_after_delete(4, 1, 5), 3);
        // Deleting below it changes nothing.
        assert_eq!(active_after_delete(1, 4, 5), 1);
        // Deleting the one in use falls back to the first, which always exists.
        assert_eq!(active_after_delete(4, 4, 5), 0);
        // The last one in use, with the last one deleted.
        assert_eq!(active_after_delete(5, 5, 5), 0);
        // An index already past the end comes back in range rather than pointing at nothing.
        assert_eq!(active_after_delete(9, 0, 3), 0);
        // Nothing left to point at.
        assert_eq!(active_after_delete(2, 0, 0), 0);
    }

    #[test]
    fn the_top_tabs_are_workspaces_then_settings() {
        assert_eq!(Tab::ALL, [Tab::Workspaces, Tab::Settings]);
        for tab in Tab::ALL {
            assert!(crate::gfx::lucide::exists(tab.glyph()), "{:?}", tab);
            for language in crate::i18n::LANGUAGES {
                assert!(!tab.label(language.code).is_empty());
            }
        }
        // Opening a section from elsewhere picks the tab that owns it.
        let mut ui = SettingsUi::default();
        ui.go(Section::Activation);
        assert_eq!(ui.tab, Tab::Settings);
        ui.go(Section::Workspaces);
        assert_eq!(ui.tab, Tab::Workspaces);
    }
}
