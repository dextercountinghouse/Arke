//! Home's node map (`home/map.rs`), from the window's side: the menu of a node, the dialog that
//! picks what "Add to map" adds, and taking an added node off again.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, Window};
use rust_i18n::t;

use super::Workspace;
use super::sidebar::{MenuFor, SidebarAction, SidebarRow, file_menu};
use crate::settings::SettingsStore;

impl Workspace {
    /// The menu of a node of Home's map: what the node has anywhere else (a drive's, a
    /// favorite's, a folder's or a file's menu), then what the map adds: a folder, or a file or
    /// program, hung off this node; a link to another node, and each link it has to take away;
    /// and for a node the user added, taking it off the map. Home's own node (an empty `path`)
    /// has the map's rows only.
    pub(super) fn map_menu(&self, path: &Path, cx: &mut Context<Self>) -> Vec<SidebarRow> {
        let from = (!path.as_os_str().is_empty()).then(|| path.to_path_buf());
        let (added, favorite, linked) = {
            let settings = &SettingsStore::global(cx).read(cx).settings;
            let places = &self.active_view().read(cx).places;
            (
                settings.home_map.added(path).cloned(),
                settings.tiles(places).iter().any(|p| p == path),
                settings.home_map.linked(path),
            )
        };
        let mut items = match (&from, &added) {
            (None, _) => Vec::new(),
            (Some(_), Some(node)) if !node.folder => {
                let settings = &SettingsStore::global(cx).read(cx).settings;
                let mut items = file_menu(path, false, settings);
                // That row is for Home's recent files.
                items.retain(|(_, action)| !matches!(action, SidebarAction::RemoveRecent(_)));
                items
            }
            (Some(_), _) if favorite => self.folder_menu(path, MenuFor::HomeFavorite, cx),
            (Some(_), _) => self.tree_menu(path, 0, cx),
        };
        items.push((
            t!("home.map_add_folder").into_owned().into(),
            SidebarAction::MapAdd {
                from: from.clone(),
                folders: true,
            },
        ));
        items.push((
            t!("home.map_add_file").into_owned().into(),
            SidebarAction::MapAdd {
                from,
                folders: false,
            },
        ));
        // Its links to other nodes: one more, and each one there is to take away.
        items.push((
            t!("home.map_link").into_owned().into(),
            SidebarAction::MapLink(path.to_path_buf()),
        ));
        for other in linked {
            let name = if other.as_os_str().is_empty() {
                t!("home.title").into_owned()
            } else {
                arke_core::path::leaf_name(&other).unwrap_or_else(|| other.display().to_string())
            };
            items.push((
                t!("home.map_unlink", name = name).into_owned().into(),
                SidebarAction::MapUnlink(path.to_path_buf(), other),
            ));
        }
        if added.is_some() {
            items.push((
                t!("home.map_remove").into_owned().into(),
                SidebarAction::MapRemove(path.to_path_buf()),
            ));
        }
        items
    }

    /// "Link to…" on a node of the map: the Home page this tab shows links it to the next node
    /// clicked there.
    pub(super) fn map_link(&self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(home) = self.home_page_here() {
            home.update(cx, |home, cx| home.map_link_from(path, cx));
        }
    }

    /// "Unlink from …" on a node of the map.
    pub(super) fn map_unlink(a: &Path, b: &Path, cx: &mut Context<Self>) {
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|s| s.home_map.unlink(a, b), cx);
        });
    }

    /// "Add folder to map…" or "Add file or program to map…" on the node `from` (`None`: Home):
    /// the Windows dialog (in its own process, owned by this window) on a background thread;
    /// what is chosen there becomes a node hung off `from`.
    pub(super) fn map_add(
        &self,
        from: Option<PathBuf>,
        folders: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // The dialog opens in the node's folder: the folder itself, or the one a file is in.
        let is_file = from.as_deref().is_some_and(|from| {
            let settings = &SettingsStore::global(cx).read(cx).settings;
            settings.home_map.added(from).is_some_and(|n| !n.folder)
        });
        let folder = match &from {
            Some(file) if is_file => file.parent().map(Path::to_path_buf),
            other => other.clone(),
        };
        let request = crate::shell::PickRequest {
            title: if folders {
                t!("home.map_pick_folder").into_owned()
            } else {
                t!("home.map_pick_file").into_owned()
            },
            filter_name: t!("home.map_pick_filter").into_owned(),
            patterns: "*.*".to_owned(),
            folder,
            folders,
        };
        let shell = Arc::clone(&self.services.shell);
        let owner = crate::explorer::Explorer::owner_from(window);
        let (tx, rx) = flume::bounded(1);
        crate::explorer::spawn_thread("pick-map-node", move || {
            // Whether it is a folder is asked here, off the UI thread.
            let picked = shell
                .pick_file(&request, owner)
                .map(|path| path.map(|path| (path.is_dir(), path)));
            let _ = tx.send(picked);
        });
        cx.spawn(async move |_, cx| match rx.recv_async().await {
            Ok(Ok(Some((is_folder, path)))) => {
                cx.update(|cx| {
                    SettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(
                            |s| {
                                s.home_map.add(path, from, is_folder);
                            },
                            cx,
                        );
                    });
                });
            }
            Ok(Err(err)) => log::warn!("file dialog failed: {err}"),
            _ => {}
        })
        .detach();
    }

    /// "Remove from map" on a node the user added.
    pub(super) fn map_remove(path: &Path, cx: &mut Context<Self>) {
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|s| s.home_map.remove(path), cx);
        });
    }
}
