//! Shows a player how the connections to the others are, and marks moments in the log.

mod table;

use crate as calyx_engine;
use crate::component::{
    component, ComponentEventContext, ComponentHud, ComponentReadContext, ComponentUpdate,
    HookTarget,
};
use crate::input::Input;
use crate::logging;
use crate::net::{
    ComponentNetworkTransform, LinkState, NetMessage, Network, NetworkIdRange, Relay,
};
use crate::resource::Resources;
use crate::scene::{GameObject, Scene};
use crate::ui::{
    column, grid, text, AlignItems, EdgeInsets, Element, PointerEvents, UiColor, UiContext, UiFont,
    UiLength, UiRect,
};
use crate::utils::TypeUuid;
use renet::ClientId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
pub use table::Remark;
use table::{Numbers, PeerNumbers, SessionNumbers, COLUMNS};

/// The actions of a project's action map that open and close the view, and mark the moment.
const SHOWS: &str = "show_network";
const MARKS: &str = "mark_moment";

/// Seconds between two looks at the numbers, so that they can be read.
const LOOKS: f32 = 0.5;
/// Seconds between two reports of the host, and how long one counts.
const REPORTS: f32 = 1.0;
const REPORT_COUNTS: f32 = 3.0;
/// Seconds that a peer stays in the table after it left.
const GONE_SHOWS: f32 = 10.0;
/// Seconds for which the player reads that the moment is marked, and those after which it
/// can mark another one.
const MARKED_SHOWS: f32 = 2.0;
const MARKS_APART: f32 = 1.0;

/// How a client is, as the host sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Report {
    link: LinkState,
    remark: Option<Remark>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TypeUuid)]
#[uuid = "5b0f6c1e-93d7-4a28-8f41-d6c27ae0b935"]
enum ViewMessage {
    /// Whether a client wants to know from the host how the other clients are.
    Watches(bool),
    /// How they are.
    Others(Vec<(ClientId, Report)>),
}

impl NetMessage for ViewMessage {
    fn relay(&self) -> Relay {
        match self {
            Self::Watches(_) => Relay::ToHost,
            Self::Others(_) => Relay::ToAll,
        }
    }
}

/// Shows a table over the game with a row for each other peer of the session: how the
/// connection to it is, how late it is shown, and what the game says about it. What is past
/// a limit of the [log](LinkState) is marked. It belongs once into a scene, and the
/// project's action map needs the actions `show_network` and `mark_moment`.
///
/// A client is connected to the host only. While its view is open, the host tells it once
/// a second how the others are.
///
/// Marking a moment writes all these numbers into the player's own log, so that it can be
/// found again. The other peers do not hear of it. It works while the view is closed too.
#[component(uuid = "ffe3a7d0-6b94-4c1f-9e52-08b7d4f1c6a9", hooks(Update, Hud))]
#[derive(Clone, Default)]
#[reflect_attr(name = "Network View")]
#[serde(default)]
pub struct ComponentNetworkView {
    /// What the column is called that the game fills with [`Self::remark`]. Without a name
    /// there is none.
    pub remarks: String,
    #[serde(skip)]
    #[reflect_skip]
    state: ViewState,
}

#[derive(Clone, Debug, Default)]
struct ViewState {
    is_open: bool,
    /// Whether the game asked for a mark.
    asks_mark: bool,
    /// See [`ComponentNetworkView::marks`].
    marks: u32,
    /// How much longer the player reads of its mark, in seconds.
    marked: f32,
    /// How long until it looks at the numbers again.
    waits: f32,
    numbers: Numbers,
    /// Those who left.
    gone: Vec<Gone>,
    /// What the game says about the peers.
    peers: HashMap<ClientId, Peer>,
    /// The session whose host knows whether this client watches, and what it knows.
    told: Option<(Option<u32>, bool)>,
    /// What the host said last, and how much longer that counts.
    reports: HashMap<ClientId, Report>,
    reports_count: f32,
    /// The clients that watch, on the host, and how long until they get a report.
    watchers: BTreeSet<ClientId>,
    report_waits: f32,
}

/// A peer that has left.
#[derive(Clone, Debug)]
struct Gone {
    peer: PeerNumbers,
    /// How much longer it is shown, in seconds.
    left: f32,
    /// The highest number of a peer until it left. Whoever comes later has a higher one.
    newest: NetworkIdRange,
}

#[derive(Clone, Debug, Default)]
struct Peer {
    name: Option<String>,
    object: Option<GameObject>,
    remark: Option<Remark>,
}

impl ComponentNetworkView {
    /// Opens or closes it, as the action `show_network` does.
    pub fn show(&mut self, is_open: bool) {
        self.state.show(is_open);
    }

    pub fn is_open(&self) -> bool {
        self.state.is_open
    }

    /// Marks the moment, as the action `mark_moment` does.
    pub fn mark(&mut self) {
        self.state.asks_mark = true;
    }

    /// How many moments this player marked so far. When it grows, a game can write what else
    /// it knows into the log.
    pub fn marks(&self) -> u32 {
        self.state.marks
    }

    /// Says what the view calls a peer, and which object it moves here: one with a
    /// [`ComponentNetworkTransform`], which knows how late it is shown. The name does not go
    /// into the log.
    pub fn introduce(&mut self, peer: ClientId, name: impl Into<String>, object: GameObject) {
        let peer = self.state.peers.entry(peer).or_default();
        (peer.name, peer.object) = (Some(name.into()), Some(object));
    }

    /// Says something about a peer in the game's own column. What the host says about a
    /// client is in the views of the others too.
    pub fn remark(&mut self, peer: ClientId, remark: Remark) {
        self.state.peers.entry(peer).or_default().remark = Some(remark);
    }

    /// What it shows, a line for each row, or nothing while it is closed.
    pub fn shown(&self) -> Vec<Vec<String>> {
        self.state.shown(&self.remarks)
    }

    /// Whether the host tells the client `peer` how the others are.
    pub fn is_watched_by(&self, peer: ClientId) -> bool {
        self.state.watchers.contains(&peer)
    }
}

impl ViewState {
    fn show(&mut self, is_open: bool) {
        self.is_open = is_open;
        // It has something to show at once.
        self.waits = 0.0;
    }

    /// Forgets the session, as this peer is in none.
    fn leave(&mut self) {
        *self = Self {
            is_open: self.is_open,
            asks_mark: self.asks_mark,
            marks: self.marks,
            marked: self.marked,
            waits: self.waits,
            numbers: std::mem::take(&mut self.numbers),
            ..Self::default()
        };
    }

    /// Sends and takes in what the peers tell each other about their connections.
    fn talk(&mut self, passed: f32, network: &mut Network) {
        for (sender, message) in network.receive::<ViewMessage>() {
            match message {
                ViewMessage::Watches(true) => {
                    self.watchers.insert(sender);
                    self.report_waits = 0.0;
                }
                ViewMessage::Watches(false) => {
                    self.watchers.remove(&sender);
                }
                ViewMessage::Others(reports) => {
                    self.reports = reports.into_iter().collect();
                    self.reports_count = REPORT_COUNTS;
                }
            }
        }
        let peers = network.peers();
        self.watchers.retain(|peer| peers.contains(peer));
        if network.is_host() {
            self.report_waits -= passed;
            if self.report_waits <= 0.0 && !self.watchers.is_empty() {
                self.report_waits = REPORTS;
                self.report(&peers, network);
            }
            return;
        }
        self.reports_count -= passed;
        if self.reports_count <= 0.0 {
            self.reports.clear();
        }
        let tells = (network.session(), self.is_open);
        let is_news = self.told.map_or(self.is_open, |told| told != tells);
        if is_news && network.send(ViewMessage::Watches(self.is_open)) {
            self.told = Some(tells);
        }
    }

    /// Tells those who watch how the other clients are.
    fn report(&self, peers: &[ClientId], network: &mut Network) {
        let report = |&peer: &ClientId| {
            let remark = self.peers.get(&peer).and_then(|it| it.remark.clone());
            Some((
                peer,
                Report {
                    link: network.link(peer)?,
                    remark,
                },
            ))
        };
        let all: Vec<_> = peers.iter().filter_map(report).collect();
        for &watcher in &self.watchers {
            let others = all.iter().filter(|(peer, _)| *peer != watcher);
            let others: Vec<_> = others.cloned().collect();
            if !others.is_empty() {
                network.send_via(Relay::ToPeer(watcher), ViewMessage::Others(others));
            }
        }
    }

    /// Looks at how everybody is.
    fn look(&mut self, network: &Network, scene: &Scene) {
        let is_host = network.is_host();
        let session = network.local_id().map(|_| SessionNumbers {
            is_host,
            is_over_steam: match is_host {
                true => network.host_addr().is_none(),
                false => network.lobby().is_some(),
            },
            number: network.session(),
            // It stays in the session until the game leaves it.
            is_over: !is_host && !network.is_connected(),
        });
        let peers = match session {
            Some(_) => network.peers(),
            None => Vec::new(),
        };
        self.peers.retain(|peer, _| peers.contains(peer));
        let mut numbers: Vec<_> = peers
            .into_iter()
            .map(|peer| self.numbers_of(peer, network, scene))
            .collect();
        numbers.sort_by_key(|peer| peer.number);
        let before = std::mem::take(&mut self.numbers);
        if before.session.map(|it| it.number) != session.map(|it| it.number) {
            self.gone.clear();
        } else {
            let is_here =
                |before: &PeerNumbers| numbers.iter().any(|it| it.number == before.number);
            let newest = before.peers.iter().map(|it| it.number).max();
            let newest = newest.unwrap_or_default();
            let left = before.peers.into_iter();
            let left = left.filter(|before| !before.is_gone && !is_here(before));
            self.gone.extend(left.map(|before| Gone {
                peer: PeerNumbers {
                    is_gone: true,
                    ..before
                },
                left: GONE_SHOWS,
                newest,
            }));
        }
        // Two peers can have the same name, so only one that came since is the same again.
        self.gone.retain(|gone| {
            let mut since = numbers.iter().filter(|it| it.number > gone.newest);
            !since.any(|it| it.name == gone.peer.name)
        });
        numbers.extend(self.gone.iter().map(|gone| gone.peer.clone()));
        self.numbers = Numbers {
            session,
            peers: numbers,
        };
    }

    fn numbers_of(&self, peer: ClientId, network: &Network, scene: &Scene) -> PeerNumbers {
        let number = network.number_of(peer).unwrap_or_default();
        let known = self.peers.get(&peer);
        let own = network.link(peer);
        let report = self.reports.get(&peer);
        // A client's packets come over the host.
        let way = match (own, report) {
            (Some(link), _) => Some(link.ping),
            (None, Some(report)) => {
                let host = network.host_id().and_then(|host| network.link(host));
                host.map(|host| host.ping + report.link.ping)
            }
            (None, None) => None,
        };
        let object = known.and_then(|it| it.object);
        let behind = object.and_then(|object| {
            let behind = |place: &ComponentNetworkTransform| place.behind();
            scene.read_component(object, behind).flatten()
        });
        let name = known.and_then(|it| it.name.clone());
        let remark = known.and_then(|it| it.remark.clone());
        PeerNumbers {
            number,
            name: name.unwrap_or_else(|| format!("Player {number}")),
            link: own.or(report.map(|it| it.link)),
            is_host: network.host_id() == Some(peer),
            is_from_host: own.is_none() && report.is_some(),
            behind: behind.zip(way).map(|(behind, way)| behind + way / 2.0),
            remark: remark.or_else(|| report.and_then(|it| it.remark.clone())),
            is_gone: false,
        }
    }

    /// Writes all numbers into the log, as the player marked the moment.
    fn write_down(&mut self, remarks: &str, network: &Network, scene: &Scene) {
        self.marks += 1;
        self.look(network, scene);
        log::info!("Marked by the player");
        for line in self.numbers.lines(remarks) {
            log::info!("{line}");
        }
    }

    fn shown(&self, remarks: &str) -> Vec<Vec<String>> {
        if !self.is_open {
            return Vec::new();
        }
        let titles = COLUMNS.map(|(title, _)| title).into_iter();
        let titles = titles.chain(Some(remarks).filter(|it| !it.is_empty()));
        let titles: Vec<_> = titles.map(String::from).collect();
        let count = titles.len();
        let peers = self.numbers.peers.iter().map(|peer| {
            let cells = peer.cells().into_iter().take(count);
            cells.map(|cell| cell.shown()).collect()
        });
        let table = [titles].into_iter().chain(peers);
        let above = self.above().into_iter().map(|line| vec![line]);
        match self.numbers.peers.is_empty() {
            true => above.collect(),
            false => above.chain(table).collect(),
        }
    }

    /// What stands above the table, or in its place.
    fn above(&self) -> Vec<String> {
        let log = logging::log_file().and_then(|log| log.file_name());
        let log = log.map(|log| format!("Log: {}", log.to_string_lossy()));
        let instead = self.numbers.instead().map(String::from);
        [self.numbers.title()]
            .into_iter()
            .chain(log)
            .chain(instead)
            .collect()
    }
}

impl ComponentUpdate for ComponentNetworkView {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        let taken = this.write(scene, |it| {
            (std::mem::take(&mut it.state), it.remarks.clone())
        });
        let Some((mut state, remarks)) = taken else {
            return;
        };
        let Resources { network, time, .. } = resources;
        let passed = time.static_delta_time();
        let marks = input.action(MARKS).just_pressed();
        // The keys of both can be the same but for a modifier.
        if input.action(SHOWS).just_pressed() && !marks {
            state.show(!state.is_open);
        }
        if network.local_id().is_some() {
            state.talk(passed, network);
        } else {
            state.leave();
        }
        state.marked = (state.marked - passed).max(0.0);
        let asked = std::mem::take(&mut state.asks_mark) || marks;
        if asked && state.marked <= MARKED_SHOWS - MARKS_APART {
            state.marked = MARKED_SHOWS;
            state.write_down(&remarks, network, scene);
        }
        state.gone.retain_mut(|gone| {
            gone.left -= passed;
            gone.left > 0.0
        });
        state.waits -= passed;
        if state.waits <= 0.0 {
            state.waits = LOOKS;
            state.look(network, scene);
        }
        this.write(scene, |it| it.state = state);
    }
}

/// What is bad.
const ALARM: UiColor = UiColor::rgba(255, 178, 74, 255);
/// How wide the game's own column is for a font size of 1, how far the columns are apart,
/// and how much room there is around them.
const REMARK_WIDTH: f32 = 5.6;
const COLUMN_GAP: f32 = 0.8;
const PADDING: f32 = 0.9;

/// How large the text is in a view of this size: it can be read, and the table fits.
fn font_size(viewport: UiRect) -> f32 {
    let columns = COLUMNS.iter().map(|(_, width)| width).sum::<f32>() + REMARK_WIDTH;
    let width = columns + COLUMN_GAP * COLUMNS.len() as f32 + 4.0 * PADDING;
    let size = (viewport.height() * 0.015).clamp(11.0, 24.0);
    size.min(viewport.width() / width)
}

impl ComponentHud for ComponentNetworkView {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        let colors = ui.theme().colors;
        let size = font_size(viewport);
        let write = |line: &str, color| text(line).font_size(size).text_color(color);
        let quiet = colors.muted.on;
        let (content, marked) = this.read(ctx.scene, |view| {
            let Self { remarks, state } = view;
            let marked = (state.marked > 0.0).then(|| {
                let marked = write("Marked", colors.surface.on);
                marked.font(UiFont::Medium)
            });
            if !state.is_open {
                return (Vec::new(), marked);
            }
            let mut lines = state.above().into_iter();
            let title = lines.next().unwrap_or_default();
            let title = write(&title, colors.surface.on).font(UiFont::Medium);
            let mut content = vec![title];
            content.extend(lines.map(|line| write(&line, quiet)));
            let peers = &state.numbers.peers;
            if !peers.is_empty() {
                let own = Some((remarks.as_str(), REMARK_WIDTH));
                let own = own.filter(|(title, _)| !title.is_empty());
                let columns: Vec<_> = COLUMNS.into_iter().chain(own).collect();
                let titles = columns.iter().map(|(title, _)| write(title, quiet));
                let cells = peers.iter().flat_map(|peer| {
                    let cells = peer.cells().into_iter().take(columns.len());
                    cells.map(|cell| {
                        let color = if cell.is_bad {
                            ALARM
                        } else {
                            colors.surface.on
                        };
                        write(&cell.shown(), color)
                    })
                });
                let widths = columns.iter().map(|(_, width)| UiLength::Px(width * size));
                let table = grid(widths)
                    .gap(size * COLUMN_GAP)
                    .line_gap(size * 0.35)
                    .children(titles.chain(cells));
                content.push(table);
            }
            (content, marked)
        })?;
        if content.is_empty() && marked.is_none() {
            return None;
        }
        let box_of = |content: Vec<Element>| {
            column()
                .padding(EdgeInsets::all(size * PADDING))
                .gap(size * 0.35)
                .background(colors.surface.color.with_alpha(0.86))
                .children(content)
        };
        let boxes = [content, marked.into_iter().collect()];
        let boxes = boxes.into_iter().filter(|content| !content.is_empty());
        Some(
            column()
                .width(UiLength::Px(viewport.width()))
                .height(UiLength::Px(viewport.height()))
                .padding(EdgeInsets::all(size * PADDING))
                .gap(size * 0.5)
                .align_items(AlignItems::Start)
                .pointer_events(PointerEvents::None)
                .children(boxes.map(box_of)),
        )
    }
}

#[cfg(test)]
mod tests;
