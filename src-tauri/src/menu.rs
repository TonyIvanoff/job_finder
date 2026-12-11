//! The app menu (spec §11.5) and the tray menu, in the interface language;
//! rebuilt when the language changes. The layout is a pure description
//! ([`menu_spec`]) checked by tests; [`build_menu`] turns it into Tauri menus.

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{AppHandle, Runtime};

/// One entry of a submenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Our item: id, i18n key, accelerator.
    Item(&'static str, &'static str, Option<&'static str>),
    /// An item with a fixed label (language names).
    Fixed(&'static str, &'static str),
    /// A system item.
    System(SystemItem),
    /// A separator.
    Separator,
}

/// System menu items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemItem {
    /// About.
    About,
    /// Hide (⌘H).
    Hide,
    /// Undo.
    Undo,
    /// Redo.
    Redo,
    /// Cut.
    Cut,
    /// Copy.
    Copy,
    /// Paste.
    Paste,
    /// Select all.
    SelectAll,
}

/// The menu: (title i18n key, entries).
pub fn menu_spec() -> Vec<(&'static str, Vec<Entry>)> {
    use Entry::{Fixed, Item, Separator, System};
    vec![
        (
            "menu.app",
            vec![
                System(SystemItem::About),
                Separator,
                Item("settings", "menu.settings", Some("CmdOrCtrl+,")),
                Separator,
                System(SystemItem::Hide),
                Item("quit", "menu.quit", Some("CmdOrCtrl+Q")),
            ],
        ),
        (
            "menu.edit",
            vec![
                System(SystemItem::Undo),
                System(SystemItem::Redo),
                Separator,
                System(SystemItem::Cut),
                System(SystemItem::Copy),
                System(SystemItem::Paste),
                System(SystemItem::SelectAll),
            ],
        ),
        (
            "menu.scan",
            vec![
                Item("scan_now", "menu.scan_now", Some("CmdOrCtrl+S")),
                Item("add_portal", "menu.add_portal", Some("CmdOrCtrl+P")),
                Item("daily_scan", "menu.daily_scan", None),
            ],
        ),
        (
            "menu.view",
            vec![
                Item("view_results", "menu.results", Some("CmdOrCtrl+1")),
                Item("view_history", "menu.history", Some("CmdOrCtrl+2")),
                Item("view_scans", "menu.scans", Some("CmdOrCtrl+3")),
                Item("view_sources", "menu.sources", Some("CmdOrCtrl+4")),
                Item("view_settings", "menu.settings_tab", Some("CmdOrCtrl+5")),
                Item("view_profile", "menu.profile", Some("CmdOrCtrl+6")),
                Item("view_favourites", "menu.favourites", Some("CmdOrCtrl+7")),
                Item("view_archive", "menu.archive", Some("CmdOrCtrl+8")),
                Separator,
                Item("refresh", "menu.refresh", Some("CmdOrCtrl+R")),
                Item("reload", "menu.reload", Some("CmdOrCtrl+Shift+R")),
            ],
        ),
        (
            "menu.language",
            vec![
                Fixed("lang_en", "English"),
                Fixed("lang_lt", "Lietuvių"),
                Fixed("lang_ru", "Русский"),
            ],
        ),
        (
            "menu.files",
            vec![
                Item("open_data_folder", "menu.open_data_folder", None),
                Item("open_report", "menu.open_report", None),
                Item("open_config", "menu.open_config", None),
            ],
        ),
    ]
}

impl SystemItem {
    /// The i18n key of its label: the system's own labels follow the OS
    /// language, so every item is named in the interface language.
    pub fn key(self) -> &'static str {
        match self {
            Self::About => "menu.about",
            Self::Hide => "menu.hide",
            Self::Undo => "menu.undo",
            Self::Redo => "menu.redo",
            Self::Cut => "menu.cut",
            Self::Copy => "menu.copy",
            Self::Paste => "menu.paste",
            Self::SelectAll => "menu.select_all",
        }
    }
}

/// The tray menu: id and i18n key.
pub const TRAY_ITEMS: [(&str, &str); 3] = [
    ("scan_now", "menu.scan_now"),
    ("show", "menu.show"),
    ("quit", "menu.quit"),
];

/// Translate a key in `lang`.
fn tr(lang: &str, key: &str) -> String {
    jf_engine::i18n::t(lang, key, &[])
}

/// Build the app menu in `lang`.
pub fn build_menu<R: Runtime>(app: &AppHandle<R>, lang: &str) -> tauri::Result<Menu<R>> {
    let mut menu = MenuBuilder::new(app);
    for (title, entries) in menu_spec() {
        let mut sub = SubmenuBuilder::new(app, tr(lang, title));
        for e in entries {
            sub = match e {
                Entry::Item(id, key, accel) => {
                    let mut item = MenuItemBuilder::with_id(id, tr(lang, key));
                    if let Some(a) = accel {
                        item = item.accelerator(a);
                    }
                    sub.item(&item.build(app)?)
                }
                Entry::Fixed(id, label) => sub.item(&MenuItemBuilder::with_id(id, label).build(app)?),
                Entry::Separator => sub.separator(),
                Entry::System(s) => {
                    let label = tr(lang, s.key());
                    let text = Some(label.as_str());
                    sub.item(&match s {
                        SystemItem::About => PredefinedMenuItem::about(app, text, None)?,
                        SystemItem::Hide => PredefinedMenuItem::hide(app, text)?,
                        SystemItem::Undo => PredefinedMenuItem::undo(app, text)?,
                        SystemItem::Redo => PredefinedMenuItem::redo(app, text)?,
                        SystemItem::Cut => PredefinedMenuItem::cut(app, text)?,
                        SystemItem::Copy => PredefinedMenuItem::copy(app, text)?,
                        SystemItem::Paste => PredefinedMenuItem::paste(app, text)?,
                        SystemItem::SelectAll => PredefinedMenuItem::select_all(app, text)?,
                    })
                }
            };
        }
        menu = menu.item(&sub.build()?);
    }
    menu.build()
}

/// Build the tray menu in `lang`.
pub fn build_tray_menu<R: Runtime>(app: &AppHandle<R>, lang: &str) -> tauri::Result<Menu<R>> {
    let mut menu = MenuBuilder::new(app);
    for (id, key) in TRAY_ITEMS {
        menu = menu.item(&MenuItemBuilder::with_id(id, tr(lang, key)).build(app)?);
    }
    menu.build()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_accelerators_and_labels() {
        let spec = menu_spec();
        let mut ids = HashSet::new();
        let mut accels = HashSet::new();
        let mut keys: Vec<&str> = spec.iter().map(|(t, _)| *t).collect();
        keys.extend(TRAY_ITEMS.iter().map(|(_, k)| *k));
        keys.push("menu.show");
        for (_, entries) in &spec {
            for e in entries {
                match e {
                    Entry::Item(id, key, accel) => {
                        assert!(ids.insert(*id), "duplicate id {id}");
                        keys.push(key);
                        if let Some(a) = accel {
                            assert!(accels.insert(*a), "duplicate shortcut {a}");
                        }
                    }
                    Entry::Fixed(id, _) => assert!(ids.insert(*id)),
                    Entry::System(s) => keys.push(s.key()),
                    Entry::Separator => {}
                }
            }
        }
        for lang in jf_engine::i18n::LANGUAGES {
            let table = jf_engine::i18n::table(lang).unwrap();
            for key in &keys {
                let mut v = &table;
                for part in key.split('.') {
                    v = &v[part];
                }
                assert!(v.as_str().is_some_and(|s| !s.is_empty()), "{lang}: missing {key}");
            }
        }
    }
}
