//! Draws Home's node map (`map.rs`) in the Grid skin, where it takes the place of the favorite
//! and drive cards: small squares joined by straight links, the name beside each. A click opens
//! a node, a right click opens its menu (with "Add to map" in it), and a node dragged stays where
//! it is left. The route from Home to the node under the pointer or the keyboard is drawn in
//! ink.
//!
//! The nodes are the page's cards to the keyboard and to screen readers (`key_spot`), so the
//! arrow keys, Enter and Shift+F10 work on them as on the cards.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, Div, DragMoveEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, PathBuilder, Pixels, Point, SharedString, Stateful, Window, canvas, div, point,
    prelude::*, px, relative,
};
use rust_i18n::t;

use arke_core::format::format_size;

use super::map::{self, BIN_KEY, Fit, HOME_KEY, Kind, Node, Seed};
use super::{
    CardName, HomeEvent, HomePage, KeySpot, MenuOf, Open, Section, Spot, drive_card_space,
};
use crate::a11y::A11yExt as _;
use crate::settings::{SettingsStore, SidebarSection};
use crate::theme;

/// A drive this full is marked as worth a look.
const NEARLY_FULL: f32 = 0.9;

/// A node being dragged to another spot of the map.
#[derive(Clone)]
pub(super) struct DraggedNode {
    key: String,
}

/// The drag of a node, while it lasts.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct MapDrag {
    key: String,
    /// Where the node is now, on the map.
    at: (f32, f32),
    /// How the map was shown when the drag began: it is not fitted again until the node is let
    /// go, so the other nodes hold still under the pointer.
    fit: Fit,
}

/// How tall the map is, in a window tall enough for it.
fn map_h() -> Pixels {
    theme::scaled_px(420.)
}

/// How tall a node's row is: its mark is in the middle of it.
fn node_h() -> Pixels {
    theme::scaled_px(20.)
}

/// The room kept around the nodes and their names; a drive has a line below its name.
fn room() -> map::Room {
    let scale = f32::from(theme::scaled_px(1.));
    (28. * scale, 28. * scale, 24. * scale, 36. * scale)
}

/// How big a node's mark is.
fn mark_size(kind: Kind) -> Pixels {
    theme::scaled_px(match kind {
        Kind::Home => 13.,
        Kind::Drive => 11.,
        Kind::Folder | Kind::Program | Kind::Bin => 7.,
        Kind::File => 5.,
    })
}

/// A square of `size` in `color`.
fn square(size: Pixels, color: gpui::Rgba) -> gpui::Div {
    div().flex_none().w(size).h(size).bg(color)
}

/// A node's mark. Places are squares in the accent, a drive's the largest; a file is a small
/// grey square; a program is a square in brackets, in the color of an answer; the Recycle Bin is
/// hollow; Home is a square of nine. On the route they are drawn in ink.
fn mark(kind: Kind, lit: bool) -> AnyElement {
    let size = mark_size(kind);
    let ink = theme::text();
    let place = if lit { ink } else { theme::signal() };
    match kind {
        Kind::Home => {
            let dot = theme::scaled_px(3.);
            div()
                .flex_none()
                .w(size)
                .h(size)
                .flex()
                .flex_wrap()
                .gap(theme::s_2())
                .children((0..9).map(|_| square(dot, ink)))
                .into_any_element()
        }
        Kind::Drive | Kind::Folder => square(size, place).into_any_element(),
        Kind::File => square(size, if lit { ink } else { theme::text_subtle() }).into_any_element(),
        Kind::Program => {
            let bracket = |text: &'static str| {
                div()
                    .flex_none()
                    .font_family(theme::mono_font())
                    .text_size(theme::fs_11())
                    .text_color(theme::diff_unique())
                    .child(text)
            };
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(theme::s_2())
                .child(bracket("["))
                .child(square(size, theme::diff_unique()))
                .child(bracket("]"))
                .into_any_element()
        }
        Kind::Bin => div()
            .flex_none()
            .w(size)
            .h(size)
            .border_1()
            .border_color(if lit { ink } else { theme::text_muted() })
            .into_any_element(),
    }
}

/// How wide a node's mark is with what is drawn around it (a program's brackets).
fn mark_w(kind: Kind) -> Pixels {
    match kind {
        Kind::Program => mark_size(kind) + theme::scaled_px(20.),
        _ => mark_size(kind),
    }
}

/// The name of a file or folder the user added: a program without its extension.
fn added_label(path: &std::path::Path, kind: Kind) -> String {
    let name = match kind {
        Kind::Program => path.file_stem(),
        _ => path.file_name(),
    };
    name.map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

impl HomePage {
    /// What the map shows: the drives (and the Recycle Bin while it is off the sidebar), the
    /// favorites unless the sidebar hides them, and what the user added.
    fn map_seeds(&self, cx: &mut Context<Self>) -> Vec<Seed> {
        let settings = &SettingsStore::global(cx).read(cx).settings;
        let network_hidden = settings.is_hidden(SidebarSection::Network);
        let mut seeds = Vec::new();
        for place in self.places.iter() {
            let Some(space) = drive_card_space(place, network_hidden) else {
                continue;
            };
            let mut seed = Seed::new(&place.path, place.label.clone(), Kind::Drive);
            if let Some((free, total)) = space {
                seed.detail = Some(
                    t!(
                        "home.space",
                        free = format_size(free),
                        total = format_size(total)
                    )
                    .into_owned(),
                );
                #[expect(clippy::cast_precision_loss, reason = "a fraction of the drive")]
                let used = 1. - free as f32 / total.max(1) as f32;
                seed.alert = total > 0 && used > NEARLY_FULL;
            }
            seeds.push(seed);
        }
        if !settings.recycle_pinned {
            seeds.push(Seed {
                key: BIN_KEY.to_owned(),
                path: None,
                label: t!("recycle.title").into_owned(),
                detail: None,
                kind: Kind::Bin,
                from: None,
                alert: false,
                added: false,
            });
        }
        if !settings.is_hidden(SidebarSection::Favorites) {
            for (path, label, _) in &self.favorites {
                seeds.push(Seed::new(path, label.clone(), Kind::Folder));
            }
        }
        for node in &settings.home_map.nodes {
            let kind = if node.folder {
                Kind::Folder
            } else {
                map::file_kind(&node.path)
            };
            seeds.push(Seed {
                from: node.parent.clone(),
                added: true,
                ..Seed::new(&node.path, added_label(&node.path, kind), kind)
            });
        }
        seeds
    }

    /// The line under the page's name: how many drives, and the room on them.
    fn map_summary(&self, cx: &mut Context<Self>) -> String {
        let network_hidden = SettingsStore::global(cx)
            .read(cx)
            .settings
            .is_hidden(SidebarSection::Network);
        let spaces: Vec<Option<(u64, u64)>> = self
            .places
            .iter()
            .filter_map(|p| drive_card_space(p, network_hidden))
            .collect();
        let (free, total) = spaces
            .iter()
            .flatten()
            .fold((0_u64, 0_u64), |(f, t), (free, total)| {
                (f.saturating_add(*free), t.saturating_add(*total))
            });
        let drives = format!("{} {}", t!("home.drives"), spaces.len());
        if total == 0 {
            return drives;
        }
        let space = t!(
            "home.space",
            free = format_size(free),
            total = format_size(total)
        );
        format!("{drives} · {space}")
    }

    /// The page's name, a little larger than anything else on it, over the summary line with
    /// its red square.
    fn map_title(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .pt(theme::s_16())
            .flex()
            .flex_col()
            .gap(theme::s_6())
            .child(
                div()
                    .text_size(theme::fs_20())
                    .text_color(theme::text())
                    .child(t!("sidebar.this_pc").into_owned()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(square(theme::scaled_px(5.), theme::danger()))
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .map(theme::type_label)
                            .child(theme::label(self.map_summary(cx))),
                    ),
            )
    }

    /// The key of the node the route is drawn to: the one under the pointer, else the picked
    /// one.
    fn map_lit(&self) -> Option<&str> {
        self.map_hover.as_deref().or(self.selected_card.as_deref())
    }

    /// "Link to…" in the menu of the node of `path` (Home's is the empty path): the next node
    /// clicked is linked to it. A click beside the nodes, or Esc, gives it up.
    pub(crate) fn map_link_from(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.map_linking = Some(path);
        self.map_pointer = None;
        cx.notify();
    }

    /// Gives up the link being made. Returns whether there was one.
    fn map_link_cancel(&mut self, cx: &mut Context<Self>) -> bool {
        self.map_pointer = None;
        let was = self.map_linking.take().is_some();
        if was {
            cx.notify();
        }
        was
    }

    /// Esc on the page: the link being made is given up; otherwise the key goes on.
    pub(super) fn home_cancel(
        &mut self,
        _: &super::HomeCancel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.map_link_cancel(cx) {
            cx.propagate();
        }
    }

    /// A node dragged over the map, Home included: it follows the pointer, inside the map's room.
    fn map_drag_move(&mut self, e: &DragMoveEvent<DraggedNode>, cx: &mut Context<Self>) {
        let key = e.drag(cx).key.clone();
        let fit = match &self.map_drag {
            Some(drag) if drag.key == key => drag.fit,
            _ => self.map_fit,
        };
        let middle = e.bounds.center();
        let pointer = (
            f32::from(e.event.position.x - middle.x),
            f32::from(e.event.position.y - middle.y),
        );
        // Its name stays inside the map too, on the side it is on there: away from the node it
        // hangs off.
        let name = self
            .map_nodes
            .iter()
            .find(|n| n.seed.key == key)
            .map_or((0., 0.), |node| {
                let parent = node.parent.and_then(|parent| self.map_nodes.get(parent));
                match parent {
                    Some(parent) if pointer.0 < fit.show(parent.at).0 => (node.name_w, 0.),
                    _ => (0., node.name_w),
                }
            });
        let shown = map::inside(
            pointer,
            name,
            f32::from(e.bounds.size.width),
            f32::from(e.bounds.size.height),
            room(),
        );
        let drag = MapDrag {
            key,
            at: fit.map(shown),
            fit,
        };
        if self.map_drag.as_ref() != Some(&drag) {
            self.map_drag = Some(drag);
            cx.notify();
        }
    }

    /// The dragged node was let go: where it is now is kept.
    fn map_drop(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.map_drag.take() else {
            return;
        };
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |s| {
                    s.home_map.spots.insert(drag.key, [drag.at.0, drag.at.1]);
                },
                cx,
            );
        });
        cx.notify();
    }

    /// What a click (or Enter) on a node does: a folder opens in a new tab, in front, so Home
    /// stays as it is in its own.
    fn node_open(node: &Node) -> Open {
        match (&node.seed.path, node.seed.kind) {
            (_, Kind::Bin) => Open::Event(HomeEvent::OpenRecycleInNewTab),
            (Some(path), Kind::Drive | Kind::Folder) => Open::Event(HomeEvent::OpenInNewTab {
                path: path.clone(),
                activate: true,
            }),
            (Some(path), Kind::File | Kind::Program) => Open::File(path.clone()),
            _ => Open::Nothing,
        }
    }

    /// What a node shows: its mark, with its name beside it (the rename box while a favorite or
    /// a drive is being renamed, as on its card) and a drive's free space under that. The name
    /// is on the side away from the node this one hangs off; Home's mark stands alone.
    fn node_face(&self, node: &Node, label: SharedString, lit: bool) -> Vec<gpui::Div> {
        let seed = &node.seed;
        let mark = div()
            .flex_none()
            .h(node_h())
            .flex()
            .items_center()
            .child(mark(seed.kind, lit));
        if seed.kind == Kind::Home {
            return vec![mark];
        }
        let editing =
            seed.path
                .as_deref()
                .and_then(|path| match self.card_name(path, String::new()) {
                    CardName::Editing(input) => Some(input),
                    CardName::Text(_) => None,
                });
        let name = match editing {
            Some(input) => div()
                .h(node_h())
                .w(theme::scaled_px(180.))
                .flex()
                .items_center()
                .child(crate::place_names::rename_box(input)),
            None => div()
                .h(node_h())
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_color(if lit {
                    theme::text()
                } else {
                    theme::text_muted()
                })
                .child(label),
        };
        let detail = seed.detail.clone().map(|detail| {
            div()
                .flex()
                .items_center()
                .gap(theme::s_6())
                .whitespace_nowrap()
                .text_color(theme::text_subtle())
                .when(seed.alert, |d| {
                    d.child(square(theme::scaled_px(5.), theme::danger()))
                })
                .child(detail)
        });
        let text = div()
            .flex()
            .flex_col()
            .when(node.name_left, gpui::Styled::items_end)
            .font_family(theme::mono_font())
            .text_size(theme::fs_11())
            .child(name)
            .children(detail);
        if node.name_left {
            vec![text, mark]
        } else {
            vec![mark, text]
        }
    }

    /// What the pointer does on a node: over it, the route to it is lit; a click picks and opens
    /// it (a folder in a new tab: in front, or behind with Ctrl or the middle button). While a
    /// link is being made, the click ends it on this node instead; `place` is what a link names
    /// the node by, `None` for one that takes no links.
    fn node_pointer(
        el: Stateful<Div>,
        key: &str,
        open: &Open,
        place: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let folder = match open {
            Open::Event(HomeEvent::OpenInNewTab { path, .. }) => Some(path.clone()),
            _ => None,
        };
        let (hover_key, click_key) = (key.to_owned(), key.to_owned());
        let (click_open, click_folder) = (open.clone(), folder.clone());
        el.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.map_hover = Some(hover_key.clone());
            } else if this.map_hover.as_deref() == Some(hover_key.as_str()) {
                this.map_hover = None;
            }
            cx.notify();
        }))
        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
            if let Some(from) = this.map_linking.take() {
                this.map_pointer = None;
                if let Some(to) = place.clone() {
                    SettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(
                            |s| {
                                s.home_map.link(&from, &to);
                            },
                            cx,
                        );
                    });
                }
                cx.notify();
                return;
            }
            this.selected_card = Some(click_key.clone());
            this.selected_recent = None;
            cx.notify();
            match (&click_folder, &click_open) {
                (Some(path), _) if e.modifiers().control => {
                    cx.emit(HomeEvent::OpenInNewTab {
                        path: path.clone(),
                        activate: e.modifiers().shift,
                    });
                }
                (_, Open::Event(event)) => cx.emit(event.clone()),
                (_, Open::File(path)) => this.open_file(path.clone(), cx),
                (_, Open::Nothing) => {}
            }
        }))
        .when_some(folder, |el, path| {
            el.on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    cx.emit(HomeEvent::OpenInNewTab {
                        path: path.clone(),
                        activate: e.modifiers.control,
                    });
                }),
            )
        })
    }

    /// One node, drawn so that the middle of its mark is at `shown` (from the map's middle).
    fn map_node(
        &self,
        ix: usize,
        node: &Node,
        shown: (f32, f32),
        lit: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let seed = &node.seed;
        let (kind, key) = (seed.kind, seed.key.clone());
        let label: SharedString = match kind {
            Kind::Home => t!("home.title").into_owned().into(),
            _ => seed.label.clone().into(),
        };
        let open = Self::node_open(node);
        // Home's menu only adds to the map; the Recycle Bin has none.
        let menu: Option<PathBuf> = match kind {
            Kind::Home => Some(PathBuf::new()),
            Kind::Bin => None,
            _ => seed.path.clone(),
        };
        let pad = theme::s_6();
        let body = div()
            .id(("home-node", ix))
            .debug_selector(|| format!("home-node-{label}"))
            .a11y_lazy(gpui::Role::Button, || {
                crate::a11y::item_label(&label, &[seed.detail.as_deref().unwrap_or_default()])
            })
            .px(pad)
            .flex()
            .items_start()
            .gap(theme::s_8())
            .cursor_pointer()
            .children(self.node_face(node, label, lit));
        let body = Self::node_pointer(body, &key, &open, menu.clone(), cx)
            .when_some(menu.clone(), |el, path| {
                el.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                        cx.emit(HomeEvent::Menu {
                            of: MenuOf::Node,
                            path: path.clone(),
                            position: e.position,
                            by_key: false,
                        });
                    }),
                )
            })
            // Nothing follows the pointer but the node itself, which is drawn where it is.
            .on_drag(DraggedNode { key: key.clone() }, |_, _, _, cx| {
                cx.new(|_| gpui::Empty)
            });
        let body = self.key_spot(
            body,
            || {
                KeySpot::new(
                    Spot::Card(key),
                    Section::Map,
                    open,
                    menu.map(|path| (MenuOf::Node, path)),
                )
            },
            cx,
        );
        // The middle of the mark is at `shown`, whichever side the name is on.
        let edge = pad + mark_w(kind) / 2.;
        div()
            .absolute()
            .map(|d| {
                if node.name_left {
                    d.right(-(px(shown.0) + edge))
                } else {
                    d.left(px(shown.0) - edge)
                }
            })
            .top(px(shown.1) - node_h() / 2.)
            .child(body)
            .into_any_element()
    }

    /// The links of the map as `fit` shows `nodes`: from each node's parent to it, the route to
    /// the lit node in ink; the ones the user drew, dashed, in ink at the lit node's; and the
    /// link being made, from where its node is drawn to the pointer. With them, the nodes on
    /// the lit route.
    fn map_links(
        &self,
        nodes: &[Node],
        fit: Fit,
        cx: &mut Context<Self>,
    ) -> (Vec<Link>, Option<Band>, Vec<usize>) {
        // While a link is being made, the node it starts on is the lit one.
        let linking = self.map_linking.as_deref().map(map::place_key);
        let lit_ix = linking
            .as_deref()
            .or_else(|| self.map_lit())
            .and_then(|key| nodes.iter().position(|n| n.seed.key == key));
        let lit: Vec<usize> = lit_ix.map_or_default(|ix| map::route(nodes, ix));
        let mut links = links(nodes, fit, &lit);
        let drawn = &SettingsStore::global(cx).read(cx).settings.home_map.links;
        links.extend(
            map::cross_links(nodes, drawn)
                .into_iter()
                .filter_map(|(a, b)| {
                    let lit = lit_ix.is_some_and(|ix| ix == a || ix == b);
                    Link::between(&nodes[a], &nodes[b], fit, lit, true)
                }),
        );
        let band = linking
            .and(lit_ix)
            .zip(self.map_pointer)
            .map(|(ix, pointer)| (fit.show(nodes[ix].at), pointer));
        (links, band, lit)
    }

    /// The map section of the page: the page's name, the map's heading, then the nodes and
    /// their links.
    pub(super) fn render_map(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        // A drag that ended anywhere (on the map, off it, with Esc) leaves the node where it is.
        if self.map_drag.is_some() && !cx.has_active_drag() {
            self.map_drop(cx);
        }
        let seeds = self.map_seeds(cx);
        let mut spots = SettingsStore::global(cx)
            .read(cx)
            .settings
            .home_map
            .spots
            .clone();
        let home_kept = spots.contains_key(HOME_KEY);
        if let Some(drag) = &self.map_drag {
            spots.insert(drag.key.clone(), [drag.at.0, drag.at.1]);
        }
        let nodes = map::build(&seeds, &spots);
        // The first time the map is shown, Home's place is kept: from then on it is only moved
        // by dragging it, whatever else is dragged, added or plugged in.
        if !home_kept && self.map_drag.is_none() {
            let at = nodes[0].at;
            cx.defer(move |cx| {
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(
                        |s| {
                            let spots = &mut s.home_map.spots;
                            spots.entry(HOME_KEY.to_owned()).or_insert([at.0, at.1]);
                        },
                        cx,
                    );
                });
            });
        }
        let (w, h) = self.map_area.get();
        let fit = match &self.map_drag {
            Some(drag) => drag.fit,
            None => map::fit(&nodes, w, h, room()),
        };
        self.map_fit = fit;
        // The node under the pointer is gone from the map: nothing is lit by it.
        if let Some(hover) = &self.map_hover
            && nodes.iter().all(|n| n.seed.key != *hover)
        {
            self.map_hover = None;
        }
        let (links, band, lit) = self.map_links(&nodes, fit, cx);
        let children: Vec<AnyElement> = nodes
            .iter()
            .enumerate()
            .map(|(ix, node)| self.map_node(ix, node, fit.show(node.at), lit.contains(&ix), cx))
            .collect();
        self.map_nodes = nodes;
        // The page's name and the map's heading keep their height; the map gives way when the
        // window is short, and its nodes are fitted into what is left.
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(self.map_title(cx).flex_none())
            .child(div().flex_none().child(Self::section(t!("home.map"))))
            .child(
                div()
                    .id("home-map")
                    .debug_selector(|| "home-map".to_owned())
                    .relative()
                    .w_full()
                    .h(map_h())
                    .min_h_0()
                    .on_drag_move(cx.listener(
                        |this, e: &DragMoveEvent<DraggedNode>, _: &mut Window, cx| {
                            this.map_drag_move(e, cx);
                        },
                    ))
                    .on_drop(cx.listener(|this, _: &DraggedNode, _, cx| this.map_drop(cx)))
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if this.map_linking.is_some() {
                            this.map_pointer = Some(e.position);
                            cx.notify();
                        }
                    }))
                    // A click beside the nodes gives up the link being made (a node's own click
                    // comes first, and has ended it by now).
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.map_link_cancel(cx);
                    }))
                    .child(links_canvas(
                        links,
                        band,
                        Rc::clone(&self.map_area),
                        cx.entity_id(),
                    ))
                    .child(
                        div()
                            .absolute()
                            .left(relative(0.5))
                            .top(relative(0.5))
                            .children(children),
                    ),
            )
    }
}

/// A link of the map as it is drawn, from the map's middle, short of both marks.
struct Link {
    from: (f32, f32),
    to: (f32, f32),
    /// Drawn in ink: on the route from Home to the lit node, or a link of the lit node's.
    lit: bool,
    /// One the user drew between two nodes, not one that says what hangs off what.
    dashed: bool,
}

impl Link {
    /// The link from node `a` to node `b` as `fit` shows them; `None` when their marks touch.
    fn between(a: &Node, b: &Node, fit: Fit, lit: bool, dashed: bool) -> Option<Self> {
        let (from, to) = (fit.show(a.at), fit.show(b.at));
        let reach = (to.0 - from.0).hypot(to.1 - from.1);
        let gap = |kind: Kind| f32::from(mark_w(kind)) / 2. + f32::from(theme::s_6());
        let (start, end) = (gap(a.seed.kind), reach - gap(b.seed.kind));
        if end <= start {
            return None;
        }
        let along = |d: f32| {
            (
                from.0 + (to.0 - from.0) * d / reach,
                from.1 + (to.1 - from.1) * d / reach,
            )
        };
        Some(Self {
            from: along(start),
            to: along(end),
            lit,
            dashed,
        })
    }
}

/// The links from each node's parent to it as `fit` shows them; `lit` is the route in ink.
fn links(nodes: &[Node], fit: Fit, lit: &[usize]) -> Vec<Link> {
    nodes
        .iter()
        .enumerate()
        .filter_map(|(ix, node)| {
            let parent = &nodes[node.parent?];
            Link::between(parent, node, fit, lit.contains(&ix), false)
        })
        .collect()
}

/// The link being made: from where its node is drawn (from the map's middle) to the pointer in
/// the window.
type Band = ((f32, f32), Point<Pixels>);

/// A line of the map, dashed for a link the user drew.
fn stroke(dashed: bool) -> PathBuilder {
    let line = PathBuilder::stroke(theme::scaled_px(1.));
    if dashed {
        line.dash_array(&[theme::scaled_px(4.), theme::scaled_px(4.)])
    } else {
        line
    }
}

/// Paints the links over the whole map, and `band`, the link being made (from where its node is
/// drawn to the pointer in the window). Notes how big the map is drawn in `area`: the page is
/// drawn again when that changed, since the nodes are fitted to it.
fn links_canvas(
    links: Vec<Link>,
    band: Option<Band>,
    area: Rc<Cell<(f32, f32)>>,
    page: gpui::EntityId,
) -> impl IntoElement {
    let (quiet, ink) = (theme::line_strong(), theme::text());
    canvas(
        move |bounds, window, _| {
            let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let (w, h) = area.get();
            if (w - size.0).abs() > 0.5 || (h - size.1).abs() > 0.5 {
                area.set(size);
                window.on_next_frame(move |_, cx| cx.notify(page));
            }
        },
        move |bounds, (), window, _| {
            let middle = bounds.center();
            // The quiet links first, the ones in ink over them.
            for pass in [false, true] {
                for link in links.iter().filter(|link| link.lit == pass) {
                    let mut line = stroke(link.dashed);
                    line.move_to(middle + point(px(link.from.0), px(link.from.1)));
                    line.line_to(middle + point(px(link.to.0), px(link.to.1)));
                    if let Ok(line) = line.build() {
                        window.paint_path(line, if link.lit { ink } else { quiet });
                    }
                }
            }
            if let Some((from, pointer)) = band {
                let mut line = stroke(true);
                line.move_to(middle + point(px(from.0), px(from.1)));
                line.line_to(pointer);
                if let Ok(line) = line.build() {
                    window.paint_path(line, ink);
                }
            }
        },
    )
    .absolute()
    .size_full()
}
