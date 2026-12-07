//! Sidebar and Tags section custom context menus.

use super::same;
use crate::app::ctxmenu_ctl::CustomAction;
use crate::app::extras_ctl::PIN_CMD;
use crate::app::sidebar;
use crate::app::App;
use crate::popup_menu::{CustomEntry, CustomItem};
use luna_core::path;
use windows::core::Result;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ScreenToClient;

const UNPIN: u32 = 1;
const MOVE_UP: u32 = 2;
const MOVE_DOWN: u32 = 3;
const NEW_TAB: u32 = 4;
const EMPTY_BIN: u32 = 5;
const OPEN_LINK: u32 = 6;
const EDIT_TAG: u32 = 7;
const DELETE_TAG: u32 = 8;
const NEW_TAG: u32 = 9;
const MAP_DRIVE: u32 = 10;
const REMOVE_LIST: u32 = 11;

impl App {
    /// Right-click on a sidebar item: pinned reorder/unpin, Recycle Bin empty, or open in tab.
    pub(in crate::app) fn sidebar_menu(&mut self, item: usize, at: POINT) -> Result<()> {
        let Some(side_item) = self.side_items.get(item).cloned() else {
            return Ok(());
        };
        let Some(path) = side_item.path.clone() else {
            return Ok(());
        };
        let (items, action): (Vec<CustomEntry>, CustomAction) = match side_item.kind {
            sidebar::ItemKind::RecycleBin => (
                vec![
                    Some(CustomItem::action(NEW_TAB, "Open in new tab", "\u{E8A7}")),
                    None,
                    Some(CustomItem::danger(
                        EMPTY_BIN,
                        "Empty Recycle Bin",
                        "\u{E74D}",
                    )),
                ],
                CustomAction::SidebarRecycle { path },
            ),
            sidebar::ItemKind::Network => (
                vec![
                    Some(CustomItem::action(OPEN_LINK, "Open", "\u{E8E5}")),
                    Some(CustomItem::action(NEW_TAB, "Open in new tab", "\u{E8A7}")),
                    None,
                    Some(CustomItem::action(
                        MAP_DRIVE,
                        "Map network drive\u{2026}",
                        "\u{E8CE}",
                    )),
                ],
                CustomAction::SidebarNetwork,
            ),
            sidebar::ItemKind::Home => (
                vec![Some(CustomItem::action(
                    NEW_TAB,
                    "Open in new tab",
                    "\u{E8A7}",
                ))],
                CustomAction::SidebarHome { path },
            ),
            sidebar::ItemKind::Tag(ref tag_id, _) => {
                let mut client = at;
                // SAFETY: Converting screen coordinates of context menu to local client pixels.
                let _ = unsafe { ScreenToClient(self.hwnd, &raw mut client) };
                (
                    vec![
                        Some(CustomItem::action(NEW_TAB, "Open in new tab", "\u{E8A7}")),
                        None,
                        Some(CustomItem::action(EDIT_TAG, "Edit tag\u{2026}", "\u{E70F}")),
                        Some(CustomItem::danger(DELETE_TAG, "Delete tag", "\u{E74D}")),
                    ],
                    CustomAction::SidebarTag {
                        path,
                        tag_id: tag_id.clone(),
                        client_y: client.y as f32,
                    },
                )
            }
            sidebar::ItemKind::Favorite { .. } => {
                let mut rows = Vec::new();
                if !side_item.missing {
                    rows.push(Some(CustomItem::action(
                        NEW_TAB,
                        "Open in new tab",
                        "\u{E8A7}",
                    )));
                    rows.push(None);
                }
                rows.push(Some(CustomItem::danger(
                    REMOVE_LIST,
                    if side_item.missing {
                        "Remove from list"
                    } else {
                        "Remove from Favorites"
                    },
                    "\u{E74D}",
                )));
                (rows, CustomAction::SidebarFavorite { path })
            }
            _ => match self.prefs.pins.iter().position(|p| same(p, &path)) {
                None => (
                    vec![
                        Some(CustomItem::action(NEW_TAB, "Open in new tab", "\u{E8A7}")),
                        Some(CustomItem::action(PIN_CMD, "Pin to sidebar", "\u{E718}")),
                    ],
                    CustomAction::SidebarFolder { path },
                ),
                Some(pos) => {
                    let n = self.prefs.pins.len();
                    let mut rows = Vec::new();
                    if !side_item.missing {
                        rows.push(Some(CustomItem::action(
                            NEW_TAB,
                            "Open in new tab",
                            "\u{E8A7}",
                        )));
                        rows.push(None);
                        rows.push(Some(
                            CustomItem::action(MOVE_UP, "Move up", "\u{E74A}")
                                .with_enabled(pos > 0),
                        ));
                        rows.push(Some(
                            CustomItem::action(MOVE_DOWN, "Move down", "\u{E74B}")
                                .with_enabled(pos + 1 < n),
                        ));
                        rows.push(None);
                    }
                    rows.push(Some(CustomItem::action(
                        UNPIN,
                        if side_item.missing {
                            "Remove from list"
                        } else {
                            "Unpin from sidebar"
                        },
                        "\u{E77A}",
                    )));
                    (rows, CustomAction::SidebarPin { path, pos })
                }
            },
        };
        self.open_custom_menu(at, items, action)
    }

    /// Context menu on the Tags section heading: allows creating a new custom tag.
    pub(in crate::app) fn tags_section_menu(&mut self, at: POINT) -> Result<()> {
        let mut client = at;
        // SAFETY: Converting context-menu screen point to client coordinates for tag editor placement.
        let _ = unsafe { ScreenToClient(self.hwnd, &raw mut client) };
        let items = vec![Some(CustomItem::action(
            NEW_TAG,
            "New tag\u{2026}",
            "\u{E710}",
        ))];
        self.open_custom_menu(
            at,
            items,
            CustomAction::TagsHeading {
                client_y: client.y as f32,
            },
        )
    }

    /// Dispatches a selected command from a sidebar or Tags custom menu.
    pub(in crate::app) fn on_sidebar_custom_menu(
        &mut self,
        action: CustomAction,
        id: u32,
    ) -> Result<()> {
        match action {
            CustomAction::SidebarRecycle { path } => match id {
                NEW_TAB => self.new_tab(path, true)?,
                EMPTY_BIN => self.empty_recycle_bin(),
                _ => {}
            },
            CustomAction::SidebarNetwork => match id {
                OPEN_LINK => self.navigate(crate::recycle::NETWORK_SHELL.to_owned(), true),
                NEW_TAB => self.new_tab(crate::recycle::NETWORK_SHELL.to_owned(), true)?,
                MAP_DRIVE => self.map_network_drive(),
                _ => {}
            },
            CustomAction::SidebarHome { path } => {
                if id == NEW_TAB {
                    self.new_tab(path, true)?;
                }
            }
            CustomAction::SidebarTag {
                path,
                tag_id,
                client_y,
            } => match id {
                NEW_TAB => self.new_tab(path, true)?,
                EDIT_TAG => {
                    let ax = self.scene.sidebar_w as f32 + 8.0 * self.scene.scale;
                    return self.open_tag_editor(ax, client_y, &tag_id);
                }
                DELETE_TAG => return self.delete_tag(&tag_id),
                _ => {}
            },
            CustomAction::SidebarFolder { path } => match id {
                NEW_TAB => self.new_tab(path, true)?,
                PIN_CMD => self.toggle_pin(&path),
                _ => {}
            },
            CustomAction::SidebarPin { path, pos } => {
                let mut pins = self.prefs.pins.clone();
                match id {
                    NEW_TAB => self.new_tab(path, true)?,
                    UNPIN if pos < pins.len() => {
                        pins.remove(pos);
                        self.save_pins(pins);
                    }
                    MOVE_UP if pos > 0 && pos < pins.len() => {
                        pins.swap(pos, pos - 1);
                        self.save_pins(pins);
                    }
                    MOVE_DOWN if pos + 1 < pins.len() => {
                        pins.swap(pos, pos + 1);
                        self.save_pins(pins);
                    }
                    _ => {}
                }
            }
            CustomAction::TagsHeading { client_y } => {
                if id == NEW_TAG {
                    let ax = self.scene.sidebar_w as f32 + 8.0 * self.scene.scale;
                    return self.open_tag_creator(ax, client_y, Vec::new());
                }
            }
            CustomAction::SidebarFavorite { path } => match id {
                NEW_TAB => {
                    let parent = path::parent(&path).unwrap_or(path);
                    self.new_tab(parent, true)?;
                }
                REMOVE_LIST => self.remove_from_pins_or_favs(&path),
                _ => {}
            },
            CustomAction::Columns | CustomAction::SearchScope => {}
        }
        Ok(())
    }
}
