//! Home's node map (the Grid skin): Home in the middle, the drives around it, each favorite on
//! the drive or folder that holds it, and the folders, files and programs the user added, each on
//! the node it was added from.
//!
//! This file is the map itself: what is on it, what hangs off what, and where each node sits.
//! `map_view.rs` draws it. Drives and favorites are never saved here: they come from the sidebar
//! each time, so the map follows them. Settings keep only what the user added and where they
//! dragged a node to ([`HomeMap`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// What the user did to the map, as settings keep it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct HomeMap {
    /// The nodes added with "Add to map", oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) nodes: Vec<Added>,
    /// Where a dragged node was left, by its key ([`node_key`]), from Home at `[0, 0]`. A node
    /// without one is placed by [`build`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) spots: BTreeMap<String, [f32; 2]>,
    /// The links the user drew between two nodes, beside the ones that say what hangs off what:
    /// each by the two places it joins, Home's being the empty path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) links: Vec<[PathBuf; 2]>,
}

/// A node the user added.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Added {
    pub(crate) path: PathBuf,
    /// The node it was added from; `None` is Home.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent: Option<PathBuf>,
    /// A folder; otherwise a file or a program.
    #[serde(default)]
    pub(crate) folder: bool,
}

impl HomeMap {
    /// The added node of `path`.
    pub(crate) fn added(&self, path: &Path) -> Option<&Added> {
        self.nodes
            .iter()
            .find(|n| arke_core::path::same(&n.path, path))
    }

    /// Adds `path` under `parent` (`None`: Home). `false` when it is on the map already.
    pub(crate) fn add(&mut self, path: PathBuf, parent: Option<PathBuf>, folder: bool) -> bool {
        if self.added(&path).is_some() {
            return false;
        }
        self.nodes.push(Added {
            path,
            parent,
            folder,
        });
        true
    }

    /// Takes the added node of `path` off the map, with where it was left and its links. What
    /// hung off it goes to the node that holds it, or to Home ([`build`]).
    pub(crate) fn remove(&mut self, path: &Path) {
        self.nodes.retain(|n| !arke_core::path::same(&n.path, path));
        self.spots.remove(&node_key(path));
        let key = place_key(path);
        self.links
            .retain(|link| link.iter().all(|end| place_key(end) != key));
    }

    /// Where the link between `a` and `b` is kept, whichever way round it was drawn.
    fn link_at(&self, a: &Path, b: &Path) -> Option<usize> {
        let (a, b) = (place_key(a), place_key(b));
        self.links.iter().position(|[one, other]| {
            let (one, other) = (place_key(one), place_key(other));
            (one == a && other == b) || (one == b && other == a)
        })
    }

    /// Links the nodes of `a` and `b` (Home's is the empty path). `false` when they are linked
    /// already, or are the same node.
    pub(crate) fn link(&mut self, a: &Path, b: &Path) -> bool {
        if place_key(a) == place_key(b) || self.link_at(a, b).is_some() {
            return false;
        }
        self.links.push([a.to_path_buf(), b.to_path_buf()]);
        true
    }

    /// Takes the link between `a` and `b` away.
    pub(crate) fn unlink(&mut self, a: &Path, b: &Path) {
        if let Some(at) = self.link_at(a, b) {
            self.links.remove(at);
        }
    }

    /// The places the node of `path` is linked to, in the order the links were drawn.
    pub(crate) fn linked(&self, path: &Path) -> Vec<PathBuf> {
        let key = place_key(path);
        self.links
            .iter()
            .filter_map(|[one, other]| {
                if place_key(one) == key {
                    Some(other.clone())
                } else if place_key(other) == key {
                    Some(one.clone())
                } else {
                    None
                }
            })
            .collect()
    }
}

/// What a node is, which decides its shape and color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Home,
    Drive,
    Folder,
    File,
    Program,
    /// The Recycle Bin, while it is not pinned to the sidebar.
    Bin,
}

/// The key of Home's own node.
pub(crate) const HOME_KEY: &str = "home";
/// The key of the Recycle Bin's node.
pub(crate) const BIN_KEY: &str = "recycle";

/// What a node of `path` is known by: in [`HomeMap::spots`], and as the picked card.
pub(crate) fn node_key(path: &Path) -> String {
    arke_core::path::key(path)
}

/// The key of the node a link names by `path`: Home's for the empty path.
pub(crate) fn place_key(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        HOME_KEY.to_owned()
    } else {
        node_key(path)
    }
}

/// The links the user drew, as pairs of the nodes they join: those whose two ends are both on
/// the map and don't hang off each other, which is a link already.
pub(crate) fn cross_links(nodes: &[Node], links: &[[PathBuf; 2]]) -> Vec<(usize, usize)> {
    let at = |path: &Path| {
        let key = place_key(path);
        nodes.iter().position(|n| n.seed.key == key)
    };
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for [one, other] in links {
        let (Some(a), Some(b)) = (at(one), at(other)) else {
            continue;
        };
        let pair = (a.min(b), a.max(b));
        let hangs = nodes[a].parent == Some(b) || nodes[b].parent == Some(a);
        if a != b && !hangs && !pairs.contains(&pair) {
            pairs.push(pair);
        }
    }
    pairs
}

/// Whether a file added to the map is a program (drawn in brackets) or a plain file, by its
/// extension.
pub(crate) fn file_kind(path: &Path) -> Kind {
    const RUNS: [&str; 8] = ["exe", "lnk", "bat", "cmd", "com", "msi", "ps1", "url"];
    let runs = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RUNS.iter().any(|r| e.eq_ignore_ascii_case(r)));
    if runs { Kind::Program } else { Kind::File }
}

/// Something to put on the map.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Seed {
    /// [`node_key`] of its path, or [`BIN_KEY`].
    pub(crate) key: String,
    /// `None`: Home, the Recycle Bin.
    pub(crate) path: Option<PathBuf>,
    pub(crate) label: String,
    /// A second, dimmer line: a drive's free space.
    pub(crate) detail: Option<String>,
    pub(crate) kind: Kind,
    /// The node the user added it from, for an added node that wasn't added from Home.
    pub(crate) from: Option<PathBuf>,
    /// A drive that is nearly full.
    pub(crate) alert: bool,
    /// Added by the user: it can be taken off the map.
    pub(crate) added: bool,
}

impl Seed {
    pub(crate) fn new(path: &Path, label: impl Into<String>, kind: Kind) -> Self {
        Self {
            key: node_key(path),
            path: Some(path.to_path_buf()),
            label: label.into(),
            detail: None,
            kind,
            from: None,
            alert: false,
            added: false,
        }
    }
}

/// A node of the map.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    pub(crate) seed: Seed,
    /// The node it hangs off; `None` for Home only.
    pub(crate) parent: Option<usize>,
    /// Where it sits, from Home at `(0, 0)`, x to the right and y down.
    pub(crate) at: (f32, f32),
    /// Its name is to the left of its mark: it sits to the left of the node it hangs off, so
    /// the link to it comes in from the right.
    pub(crate) name_left: bool,
    /// How much room its name takes beside its mark (an estimate: the text isn't measured).
    pub(crate) name_w: f32,
}

/// How much wider than tall the map is laid out: the names run beside the nodes, so two nodes
/// side by side need more room than two above each other.
const STRETCH: f32 = 1.7;
/// How far a drive sits from Home (vertically; `STRETCH` times that sideways).
const HUB: f32 = 118.;
/// How far any other node sits from the node it hangs off.
const BRANCH: f32 = 76.;
/// The directions tried around a node.
const STEPS: usize = 24;
/// A direction is roomy enough when its spot is this far (in branch lengths) from every other
/// node and name; otherwise a longer branch is tried.
const ROOMY: f32 = 0.55;
/// Where the first node around Home goes: up and to the right.
const START: f32 = -std::f32::consts::FRAC_PI_6;
/// How wide a letter of a name is taken to be, and the gap between a mark and its name.
const GLYPH: f32 = 6.7;
const NAME_GAP: f32 = 16.;
/// A name is kept clear of by points along it, this far apart, a little below its mark's middle
/// (a drive's second line is below its name).
const NAME_STEP: f32 = 22.;
const NAME_DROP: f32 = 5.;

/// The map of `seeds` (drives first, then favorites, then what the user added): Home first, then
/// each seed once, hung off the node the user added it from, else the nearest drive or folder
/// that holds it, else Home. A node in `spots` sits where it was left (from the middle of the
/// map's area), Home included, which is in the middle otherwise; the others are placed,
/// nearest to Home first, a branch away from their node in the emptiest direction, clear of the
/// other nodes and of their names, so a node added later doesn't move the ones before it. A
/// name goes on the side away from the node its node hangs off.
pub(crate) fn build(seeds: &[Seed], spots: &BTreeMap<String, [f32; 2]>) -> Vec<Node> {
    let home = Seed {
        key: HOME_KEY.to_owned(),
        path: None,
        label: String::new(),
        detail: None,
        kind: Kind::Home,
        from: None,
        alert: false,
        added: false,
    };
    let mut nodes = vec![Node {
        seed: home,
        parent: None,
        at: (0., 0.),
        name_left: false,
        name_w: 0.,
    }];
    for seed in seeds {
        if nodes.iter().all(|n| n.seed.key != seed.key) {
            nodes.push(Node {
                seed: seed.clone(),
                parent: Some(0),
                at: (0., 0.),
                name_left: false,
                name_w: 0.,
            });
        }
    }
    let parents: Vec<usize> = (1..nodes.len()).map(|ix| parent_of(&nodes, ix)).collect();
    for (node, parent) in nodes.iter_mut().skip(1).zip(parents) {
        node.parent = Some(parent);
    }
    // Added nodes named as each other's parent would hang off nothing: the first goes to Home.
    for ix in 1..nodes.len() {
        if depth(&nodes, ix).is_none() {
            nodes[ix].parent = Some(0);
        }
    }
    place(&mut nodes, spots);
    // The first time the map is shown, nothing has a place yet: the map as a whole is in the
    // middle of its area. The view saves Home's place then, and Home keeps it from there on.
    if spots.is_empty() {
        let (low, high) = sideways(&nodes, 1.);
        let (top, bottom) = upright(&nodes);
        let middle = (f32::midpoint(low, high), f32::midpoint(top, bottom));
        for node in &mut nodes {
            node.at = (node.at.0 - middle.0, node.at.1 - middle.1);
        }
    }
    nodes
}

/// The node `ix` hangs off.
fn parent_of(nodes: &[Node], ix: usize) -> usize {
    let seed = &nodes[ix].seed;
    if let Some(from) = &seed.from {
        let key = node_key(from);
        if let Some(at) = nodes
            .iter()
            .position(|n| n.seed.key == key && n.seed.key != seed.key)
        {
            return at;
        }
    }
    if seed.path.is_none() {
        return 0;
    }
    nodes
        .iter()
        .enumerate()
        .filter(|(at, n)| {
            *at != ix
                // A drive or a favorite stays on the sidebar's own places, so what the user adds
                // never moves it.
                && (seed.added || !n.seed.added)
                && matches!(n.seed.kind, Kind::Drive | Kind::Folder)
                && n.seed.path.is_some()
                && arke_core::path::key_within(&seed.key, &n.seed.key)
        })
        .max_by_key(|(_, n)| n.seed.key.len())
        .map_or(0, |(at, _)| at)
}

/// How many links `ix` is from Home; `None` when its parents never get there.
fn depth(nodes: &[Node], ix: usize) -> Option<usize> {
    let mut at = ix;
    for steps in 0..=nodes.len() {
        match nodes[at].parent {
            None => return Some(steps),
            Some(parent) => at = parent,
        }
    }
    None
}

/// The nodes from Home down to `ix`, both included: the route drawn in ink.
pub(crate) fn route(nodes: &[Node], ix: usize) -> Vec<usize> {
    let mut route = vec![ix];
    let mut at = ix;
    while let Some(parent) = nodes.get(at).and_then(|n| n.parent) {
        if route.len() > nodes.len() {
            break;
        }
        route.push(parent);
        at = parent;
    }
    route.reverse();
    route
}

fn far(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// How much room a node's name takes beside its mark: the longer of its two lines. Home's mark
/// stands alone.
fn name_width(seed: &Seed) -> f32 {
    if seed.kind == Kind::Home {
        return 0.;
    }
    let letters = |text: &str| u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
    let longest = letters(&seed.label).max(seed.detail.as_deref().map_or(0, letters));
    f32::from(longest.max(4)).mul_add(GLYPH, NAME_GAP)
}

/// Points along the name of a node at `at`, which runs `reach` to its left or right.
fn name_points(at: (f32, f32), reach: f32, left: bool) -> Vec<(f32, f32)> {
    let side = if left { -1. } else { 1. };
    let mut points = Vec::new();
    let mut along = NAME_STEP;
    while along < reach + NAME_STEP {
        points.push((along.min(reach).mul_add(side, at.0), at.1 + NAME_DROP));
        along += NAME_STEP;
    }
    points
}

/// Sets where every node sits and which side its name is on. Worked out in a space where the
/// map is as tall as wide, then stretched sideways.
fn place(nodes: &mut [Node], spots: &BTreeMap<String, [f32; 2]>) {
    let mut placed: Vec<Option<(f32, f32)>> = nodes
        .iter()
        .map(|n| {
            spots
                .get(&n.seed.key)
                .filter(|at| at[0].is_finite() && at[1].is_finite())
                .map(|at| (at[0] / STRETCH, at[1]))
                .or_else(|| (n.seed.kind == Kind::Home).then_some((0., 0.)))
        })
        .collect();
    // A name is on the side away from the node its node hangs off. A node left somewhere whose
    // own node is yet to be placed goes by Home for now.
    for ix in 0..nodes.len() {
        let parent = nodes[ix]
            .parent
            .and_then(|parent| placed[parent])
            .unwrap_or((0., 0.));
        nodes[ix].name_w = name_width(&nodes[ix].seed);
        nodes[ix].name_left = placed[ix].is_some_and(|at| at.0 < parent.0);
    }
    // Nearest to Home first, so the drives are spread around it before anything hangs off them;
    // what the user added after the drives and favorites, which it then never moves.
    let mut order: Vec<usize> = (1..nodes.len()).collect();
    order.sort_by_key(|&ix| {
        (
            nodes[ix].seed.added,
            depth(nodes, ix).unwrap_or(usize::MAX),
            ix,
        )
    });
    for ix in order {
        if placed[ix].is_some() {
            continue;
        }
        let parent = nodes[ix].parent.unwrap_or(0);
        let from = placed[parent].unwrap_or((0., 0.));
        // Away from the node the parent hangs off, when it has one.
        let outward = nodes[parent]
            .parent
            .and_then(|grand| placed[grand])
            .filter(|&grand| far(grand, from) > 1.)
            .map(|grand| (from.1 - grand.1).atan2(from.0 - grand.0));
        // What is there already: the other nodes, and every name.
        let marks: Vec<(f32, f32)> = placed.iter().flatten().copied().collect();
        let mut taken: Vec<(f32, f32)> = placed
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != parent)
            .filter_map(|(_, at)| *at)
            .collect();
        for (node, at) in nodes.iter().zip(&placed) {
            if let Some(at) = at {
                taken.extend(name_points(*at, node.name_w / STRETCH, node.name_left));
            }
        }
        let branch = Branch {
            from,
            outward,
            len: if parent == 0 { HUB } else { BRANCH },
            name: nodes[ix].name_w / STRETCH,
        };
        let spot = emptiest(&taken, &marks, &branch);
        placed[ix] = Some(spot);
        nodes[ix].name_left = spot.0 < from.0;
    }
    for ix in 0..nodes.len() {
        let at = placed[ix].unwrap_or((0., 0.));
        let parent = nodes[ix].parent.and_then(|parent| placed[parent]);
        // Where it was left, to the digit: it is saved from there again.
        nodes[ix].at = spots
            .get(&nodes[ix].seed.key)
            .filter(|left| left[0].is_finite() && left[1].is_finite())
            .map_or((at.0 * STRETCH, at.1), |left| (left[0], left[1]));
        nodes[ix].name_left = parent.is_some_and(|parent| at.0 < parent.0);
    }
}

/// A node to place: where the node it hangs off is, which way leads away from that node's own
/// parent, how long a branch is and how far the new node's name runs.
struct Branch {
    from: (f32, f32),
    outward: Option<f32>,
    len: f32,
    name: f32,
}

/// The spot a branch away from its node that is farthest from everything `taken` (the nodes
/// placed so far other than the parent, which every such spot is as far from, and the names),
/// with its own name clear of every mark in `marks`; leaning outward when two are as empty.
/// When none is roomy, the branch is made longer.
fn emptiest(taken: &[(f32, f32)], marks: &[(f32, f32)], branch: &Branch) -> (f32, f32) {
    let &Branch {
        from,
        outward,
        len,
        name,
    } = branch;
    let first = outward.unwrap_or(START);
    let mut best = (from.0 + len * first.cos(), from.1 + len * first.sin());
    for ring in 0..3_u8 {
        let reach = len * f32::from(ring).mul_add(0.6, 1.);
        let mut best_score = f32::MIN;
        let mut best_clear = 0.;
        for step in 0..STEPS {
            #[expect(clippy::cast_precision_loss, reason = "a step of 24")]
            let turn = step as f32 * std::f32::consts::TAU / STEPS as f32;
            let spot = (
                from.0 + reach * (first + turn).cos(),
                from.1 + reach * (first + turn).sin(),
            );
            let own_name = name_points(spot, name, spot.0 < from.0);
            let clear = taken
                .iter()
                .map(|&at| far(at, spot))
                .chain(
                    own_name
                        .iter()
                        .flat_map(|&point| marks.iter().map(move |&mark| far(mark, point))),
                )
                .fold(f32::MAX, f32::min);
            let pull = if outward.is_some() {
                len * 0.15 * turn.cos()
            } else {
                0.
            };
            let score = clear.min(len * 4.) + pull;
            if score > best_score {
                (best_score, best_clear, best) = (score, clear, spot);
            }
        }
        if best_clear >= len * ROOMY {
            break;
        }
    }
    best
}

/// How the map is shown in its area: how much closer together the nodes are, and how far what
/// is shown is from where it is on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fit {
    pub(crate) scale: f32,
    pub(crate) shift: (f32, f32),
}

impl Default for Fit {
    fn default() -> Self {
        Self {
            scale: 1.,
            shift: (0., 0.),
        }
    }
}

impl Fit {
    /// Where a node at `at` is drawn, from the area's middle.
    pub(crate) fn show(self, at: (f32, f32)) -> (f32, f32) {
        (
            at.0.mul_add(self.scale, self.shift.0),
            at.1.mul_add(self.scale, self.shift.1),
        )
    }

    /// The map position drawn at `shown` (from the area's middle): where a dragged node is.
    pub(crate) fn map(self, shown: (f32, f32)) -> (f32, f32) {
        (
            (shown.0 - self.shift.0) / self.scale,
            (shown.1 - self.shift.1) / self.scale,
        )
    }
}

/// The room kept free around the nodes and their names in their area: left, right, top, bottom.
pub(crate) type Room = (f32, f32, f32, f32);

/// From where to where the nodes and their names reach sideways with the nodes `scale` apart:
/// the names stay the size they are.
fn sideways(nodes: &[Node], scale: f32) -> (f32, f32) {
    nodes
        .iter()
        .fold((f32::MAX, f32::MIN), |(low, high): (f32, f32), n| {
            let at = n.at.0 * scale;
            let (left, right) = if n.name_left {
                (n.name_w, 0.)
            } else {
                (0., n.name_w)
            };
            (low.min(at - left), high.max(at + right))
        })
}

/// From where to where the nodes reach up and down.
fn upright(nodes: &[Node]) -> (f32, f32) {
    nodes
        .iter()
        .fold((f32::MAX, f32::MIN), |(top, bottom): (f32, f32), n| {
            (top.min(n.at.1), bottom.max(n.at.1))
        })
}

/// How far `at` may be from the middle of an area of `w` by `h` and still be inside `room`:
/// `at` brought inside it. `name` is the room a name takes on the left and on the right.
pub(crate) fn inside(at: (f32, f32), name: (f32, f32), w: f32, h: f32, room: Room) -> (f32, f32) {
    let (left, right, top, bottom) = room;
    let low_x = left + name.0 - w / 2.;
    let low_y = top - h / 2.;
    (
        at.0.clamp(low_x, (w / 2. - right - name.1).max(low_x)),
        at.1.clamp(low_y, (h / 2. - bottom).max(low_y)),
    )
}

/// Fits the map into an area of `w` by `h`. Home is drawn where it is on the map (inside the
/// area at least) and never moves for another node's sake; when a node or its name would be
/// outside what `room` leaves, the nodes are all brought closer to Home (never spread out).
pub(crate) fn fit(nodes: &[Node], w: f32, h: f32, room: Room) -> Fit {
    let (left, right, top, bottom) = room;
    let home = nodes.first().map_or((0., 0.), |n| n.at);
    let shown = inside(home, (0., 0.), w, h, room);
    // The room from Home to each edge.
    let to_left = shown.0 + w / 2. - left;
    let to_right = w / 2. - right - shown.0;
    let to_top = shown.1 + h / 2. - top;
    let to_bottom = h / 2. - bottom - shown.1;
    let mut scale: f32 = 1.;
    for node in nodes.iter().skip(1) {
        let (dx, dy) = (node.at.0 - home.0, node.at.1 - home.1);
        let (name_l, name_r) = if node.name_left {
            (node.name_w, 0.)
        } else {
            (0., node.name_w)
        };
        if dx > 0. {
            scale = scale.min((to_right - name_r) / dx);
        } else if dx < 0. {
            scale = scale.min((to_left - name_l) / -dx);
        }
        if dy > 0. {
            scale = scale.min(to_bottom / dy);
        } else if dy < 0. {
            scale = scale.min(to_top / -dy);
        }
    }
    let scale = scale.clamp(0.05, 1.);
    Fit {
        scale,
        shift: (
            home.0.mul_add(-scale, shown.0),
            home.1.mul_add(-scale, shown.1),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path on drive `drive`: its root for an empty `rest`.
    fn on(drive: char, rest: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("{drive}:\\{rest}"))
        } else {
            PathBuf::from(format!("/{drive}/{rest}").replace('\\', "/"))
        }
    }

    fn drive(letter: char) -> Seed {
        Seed::new(&on(letter, ""), format!("{letter}:"), Kind::Drive)
    }

    fn folder(letter: char, rest: &str) -> Seed {
        Seed::new(&on(letter, rest), rest, Kind::Folder)
    }

    fn added(letter: char, rest: &str, from: Option<PathBuf>, kind: Kind) -> Seed {
        Seed {
            from,
            added: true,
            ..Seed::new(&on(letter, rest), rest, kind)
        }
    }

    fn parent_label(nodes: &[Node], label: &str) -> String {
        let node = nodes.iter().find(|n| n.seed.label == label).unwrap();
        nodes[node.parent.unwrap()].seed.label.clone()
    }

    fn no_spots() -> BTreeMap<String, [f32; 2]> {
        BTreeMap::new()
    }

    #[test]
    fn home_is_first_and_everything_hangs_off_what_holds_it() {
        let seeds = [
            drive('C'),
            drive('D'),
            folder('C', r"Users\me\Desktop"),
            folder('C', r"Users\me\Desktop\Reports"),
            folder('D', "Photos"),
            folder('E', "Elsewhere"),
        ];
        let nodes = build(&seeds, &no_spots());
        assert_eq!(nodes[0].seed.kind, Kind::Home);
        assert_eq!(nodes[0].parent, None);
        assert_eq!(nodes.len(), 7);
        assert_eq!(parent_label(&nodes, "C:"), "");
        assert_eq!(parent_label(&nodes, "D:"), "");
        assert_eq!(parent_label(&nodes, r"Users\me\Desktop"), "C:");
        // The nearest folder that holds it, not the drive.
        assert_eq!(
            parent_label(&nodes, r"Users\me\Desktop\Reports"),
            r"Users\me\Desktop"
        );
        assert_eq!(parent_label(&nodes, "Photos"), "D:");
        // Its drive isn't on the map: off Home.
        assert_eq!(parent_label(&nodes, "Elsewhere"), "");
    }

    #[test]
    fn an_added_node_hangs_off_the_node_it_was_added_from() {
        let desktop = on('C', "Desktop");
        let seeds = [
            drive('C'),
            drive('D'),
            folder('C', "Desktop"),
            added('D', "tool.exe", Some(desktop), Kind::Program),
            added('C', "notes.txt", None, Kind::File),
            // The node it was added from has since gone: off what holds it.
            added('D', "old.txt", Some(on('C', "Gone")), Kind::File),
        ];
        let nodes = build(&seeds, &no_spots());
        assert_eq!(parent_label(&nodes, "tool.exe"), "Desktop");
        assert_eq!(parent_label(&nodes, "notes.txt"), "C:");
        assert_eq!(parent_label(&nodes, "old.txt"), "D:");
        // A file never holds another node by its path.
        let file = added('C', "Desktop", None, Kind::File);
        let nodes = build(&[file, folder('C', r"Desktop\x")], &no_spots());
        assert_eq!(parent_label(&nodes, r"Desktop\x"), "");
    }

    #[test]
    fn the_same_place_is_on_the_map_once_and_loops_go_to_home() {
        let a = on('C', "a");
        let b = on('C', "b.txt");
        let seeds = [
            drive('C'),
            folder('C', "a"),
            // Added, and a favorite already.
            added('C', "a", None, Kind::Folder),
            added('C', "b.txt", Some(on('C', "c.txt")), Kind::File),
            added('C', "c.txt", Some(b), Kind::File),
        ];
        let nodes = build(&seeds, &no_spots());
        assert_eq!(
            nodes.iter().filter(|n| n.seed.key == node_key(&a)).count(),
            1
        );
        // Each was added from the other: the first goes to Home, and the second stays on it.
        assert_eq!(parent_label(&nodes, "b.txt"), "");
        assert_eq!(parent_label(&nodes, "c.txt"), "b.txt");
        assert_eq!(route(&nodes, 0), [0]);
    }

    #[test]
    fn the_route_runs_from_home_down_to_the_node() {
        let seeds = [
            drive('C'),
            folder('C', "Desktop"),
            folder('C', r"Desktop\Reports"),
        ];
        let nodes = build(&seeds, &no_spots());
        assert_eq!(route(&nodes, 3), [0, 1, 2, 3]);
        assert_eq!(route(&nodes, 1), [0, 1]);
    }

    #[test]
    fn nodes_are_spread_out_and_a_dragged_one_stays_where_it_was_left() {
        let mut seeds = vec![drive('C'), drive('D'), drive('E')];
        for name in [
            "Desktop",
            "Downloads",
            "Documents",
            "Pictures",
            "Music",
            "Videos",
        ] {
            seeds.push(folder('C', name));
        }
        for n in 0..9 {
            seeds.push(folder('D', &format!("f{n}")));
        }
        let mut spots = no_spots();
        spots.insert(node_key(&on('C', "Music")), [300., -40.]);
        let nodes = build(&seeds, &spots);
        let music = nodes.iter().find(|n| n.seed.label == "Music").unwrap();
        assert_eq!(music.at, (300., -40.));
        for (a, one) in nodes.iter().enumerate() {
            for other in &nodes[a + 1..] {
                // As tall as wide, as it is laid out.
                let apart = far(
                    (one.at.0 / STRETCH, one.at.1),
                    (other.at.0 / STRETCH, other.at.1),
                );
                assert!(
                    apart > 18.,
                    "{} and {} are {apart} apart",
                    one.seed.label,
                    other.seed.label
                );
            }
        }
    }

    #[test]
    fn a_node_added_later_moves_nothing_and_takes_the_empty_side() {
        // Home has its place, in the middle here, as it has once the map was shown.
        let mut home = no_spots();
        home.insert(HOME_KEY.to_owned(), [0., 0.]);
        let before = [drive('C'), folder('C', "Desktop"), folder('C', "Downloads")];
        let old = build(&before, &home);
        let mut after = before.to_vec();
        after.push(added('C', "tool.exe", Some(on('C', "")), Kind::Program));
        // Added from Home: nearer to it than the favorites, and still placed after them.
        after.push(added('F', "far.txt", None, Kind::File));
        let new = build(&after, &home);
        assert_eq!(&new[..old.len()], &old[..]);
        // Two drives sit either side of Home.
        let two = build(&[drive('C'), drive('D')], &home);
        assert!(two[1].at.0 * two[2].at.0 < 0.);
        // A drive's first folder keeps clear of Home and of the drive's name, which is to the
        // right of a drive that is to the right of Home.
        let one = build(&[drive('C'), folder('C', "Desktop")], &home);
        let (c, desktop) = (one[1].at, one[2].at);
        assert!(c.0 > 0. && !one[1].name_left);
        assert!(far(desktop, (0., 0.)) > BRANCH);
        assert!(desktop.0 < c.0 || (desktop.1 - c.1).abs() > 20.);
        // A name is on the side away from the node its node hangs off, also for a dragged one.
        assert!(two.iter().skip(1).all(|n| n.name_left == (n.at.0 < 0.)));
        let mut spots = no_spots();
        spots.insert(node_key(&on('C', "Desktop")), [-400., 10.]);
        let dragged = build(&[drive('C'), folder('C', "Desktop")], &spots);
        assert!(dragged[2].name_left && !dragged[1].name_left);
    }

    #[test]
    fn the_map_is_fitted_into_its_area_around_home() {
        let mut seeds = vec![drive('C'), drive('D'), drive('E'), drive('F')];
        for n in 0..8 {
            seeds.push(folder('C', &format!("c{n}")));
            seeds.push(folder('E', &format!("e{n}")));
        }
        let room = (20., 20., 20., 20.);
        // Home was left away from the middle.
        let mut spots = no_spots();
        spots.insert(HOME_KEY.to_owned(), [-60., 30.]);
        let nodes = build(&seeds, &spots);
        assert_eq!(nodes[0].at, (-60., 30.));
        for (w, h) in [(1200., 440.), (700., 300.)] {
            let fit = fit(&nodes, w, h, room);
            assert!(fit.scale <= 1. && fit.scale > 0.);
            assert!(
                far(fit.show(nodes[0].at), (-60., 30.)) < 0.5,
                "Home is where it is"
            );
            for node in &nodes {
                let (x, y) = fit.show(node.at);
                let (low, high) = if node.name_left {
                    (x - node.name_w, x)
                } else {
                    (x, x + node.name_w)
                };
                assert!(
                    low >= -w / 2. + room.0 - 0.5 && high <= w / 2. - room.1 + 0.5,
                    "{}: {low}..{high} in {w}",
                    node.seed.label
                );
                assert!(
                    y >= -h / 2. + room.2 - 0.5 && y <= h / 2. - room.3 + 0.5,
                    "{y} in {h}"
                );
                let back = fit.map((x, y));
                assert!(far(back, node.at) < 0.5);
            }
        }
        // Room to spare: drawn where it is on the map.
        let small = build(&[drive('C')], &spots);
        assert_eq!(fit(&small, 1200., 440., room), Fit::default());
        // An area Home's place is outside of: Home is brought inside it.
        let (x, y) = fit(&small, 100., 80., room).show(small[0].at);
        assert!(x >= -30.5 && y <= 20.5, "{x}, {y}");
    }

    #[test]
    fn home_keeps_its_place_whatever_else_is_dragged() {
        let seeds = [drive('C'), drive('D'), folder('C', "Desktop")];
        let room = (20., 20., 20., 20.);
        // Nothing dragged yet: the map as a whole is in the middle of its area.
        let fresh = build(&seeds, &no_spots());
        let (low, high) = sideways(&fresh, 1.);
        let (top, bottom) = upright(&fresh);
        assert!((low + high).abs() < 0.5 && (top + bottom).abs() < 0.5);
        // The first drag saves Home's place with the dragged node's; from then on Home is drawn
        // there wherever another node is left, and whatever hangs off Home goes with Home.
        let mut spots = no_spots();
        spots.insert(HOME_KEY.to_owned(), [fresh[0].at.0, fresh[0].at.1]);
        let home = fit(&build(&seeds, &spots), 900., 420., room).show(fresh[0].at);
        for at in [[380., -150.], [-400., 170.], [0., 0.]] {
            spots.insert(node_key(&on('C', "Desktop")), at);
            let nodes = build(&seeds, &spots);
            assert_eq!(nodes[0].at, fresh[0].at);
            assert!(far(fit(&nodes, 900., 420., room).show(nodes[0].at), home) < 0.01);
        }
        // Home dragged: what was left somewhere stays there, and what wasn't goes with Home.
        let moved = [fresh[0].at.0 + 50., fresh[0].at.1];
        let before = build(&seeds, &spots);
        spots.insert(HOME_KEY.to_owned(), moved);
        assert_eq!(build(&seeds, &spots)[3].at, before[3].at);
        let mut only_home = no_spots();
        only_home.insert(HOME_KEY.to_owned(), [fresh[0].at.0, fresh[0].at.1]);
        let before = build(&seeds, &only_home);
        only_home.insert(HOME_KEY.to_owned(), moved);
        let after = build(&seeds, &only_home);
        for (was, now) in before.iter().zip(&after) {
            assert!(
                far((was.at.0 + 50., was.at.1), now.at) < 0.01,
                "{}",
                now.seed.label
            );
        }
        // Kept inside the area, with room for a name on either side.
        assert_eq!(
            inside((900., -900.), (0., 100.), 800., 400., room),
            (280., -180.)
        );
        assert_eq!(
            inside((-900., 900.), (100., 0.), 800., 400., room),
            (-280., 180.)
        );
    }

    #[test]
    fn added_nodes_are_kept_once_and_removed_with_their_spot() {
        let mut map = HomeMap::default();
        let tool = on('C', "tool.exe");
        assert!(map.add(tool.clone(), None, false));
        assert!(!map.add(tool.clone(), Some(on('C', "")), false));
        map.spots.insert(node_key(&tool), [10., 20.]);
        assert!(map.added(&tool).is_some());
        let text = serde_json::to_string(&map).unwrap();
        assert_eq!(serde_json::from_str::<HomeMap>(&text).unwrap(), map);
        // An older file has none of it.
        assert_eq!(
            serde_json::from_str::<HomeMap>("{}").unwrap(),
            HomeMap::default()
        );
        // A link is kept once, whichever way round it is drawn, and never to the node itself;
        // Home's end is the empty path.
        let (home, memo) = (PathBuf::new(), on('C', "notes.txt"));
        assert!(map.link(&tool, &memo));
        assert!(!map.link(&memo, &tool) && !map.link(&tool, &tool));
        assert!(map.link(&home, &tool));
        assert_eq!(map.linked(&tool), [memo.clone(), home.clone()]);
        assert_eq!(map.linked(&home), std::slice::from_ref(&tool));
        let text = serde_json::to_string(&map).unwrap();
        assert_eq!(serde_json::from_str::<HomeMap>(&text).unwrap(), map);
        // Drawn between the nodes on the map that don't hang off each other.
        let seeds = [
            drive('C'),
            added('C', "tool.exe", None, Kind::Program),
            added('C', "notes.txt", None, Kind::File),
        ];
        let nodes = build(&seeds, &no_spots());
        map.link(&on('C', ""), &tool);
        map.link(&on('D', "gone"), &tool);
        assert_eq!(cross_links(&nodes, &map.links), [(2, 3), (0, 2)]);
        map.unlink(&memo, &tool);
        assert_eq!(map.linked(&tool), [home, on('C', ""), on('D', "gone")]);
        // Its links go with a node taken off the map.
        map.remove(&tool);
        assert_eq!(map, HomeMap::default());
        assert_eq!(file_kind(&tool), Kind::Program);
        assert_eq!(file_kind(&on('C', "notes.txt")), Kind::File);
        assert_eq!(file_kind(&on('C', "Shortcut.LNK")), Kind::Program);
    }
}
