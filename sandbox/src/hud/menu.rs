//! The screens around a match: the main menu, the lobby, and the end
//! screen's buttons under the final scoreboard. They follow the scene's Game
//! State (`crate::game_state`); a scene without one goes straight to play.
//!
//! The buttons are runtime UI elements, each with its action's
//! [`MenuAction::element_id`], so the HUD's update learns which was clicked
//! from [`Input::hud_clicked`](calyx_engine::input::Input::hud_clicked).
use super::paint::{BLUE, GREY, INK, RED, WAITING};
use super::pieces::{heading, menu_button, px, screen, words};
use crate::combat::same_side;
use crate::game_state::{game_phase, ComponentGameState, GamePhase};
use crate::match_rules::{match_rules, MatchMode};
use calyx_engine::audio::Volumes;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::ui::{
    column, row, sized_box, AlignItems, Anchor, EdgeInsets, Element, Slider, StateLook, Transition,
    UiFont, UiLength, WidgetLook,
};

/// What a button does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuAction {
    /// Main menu: enter the lobby.
    Play,
    /// Main menu: leave play.
    Quit,
    /// Lobby: the local player is ready, which starts the match.
    Ready,
    /// Lobby and end screen: back to the main menu.
    MainMenu,
    /// End screen: back to the lobby for another match.
    Rematch,
}

impl MenuAction {
    pub const ALL: [Self; 5] = [
        Self::Play,
        Self::Quit,
        Self::Ready,
        Self::MainMenu,
        Self::Rematch,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Quit => "Quit",
            Self::Ready => "Ready",
            Self::MainMenu => "Main menu",
            Self::Rematch => "Play again",
        }
    }

    /// The HUD element id of this action's button.
    pub fn element_id(self) -> &'static str {
        match self {
            Self::Play => "menu-play",
            Self::Quit => "menu-quit",
            Self::Ready => "menu-ready",
            Self::MainMenu => "menu-main-menu",
            Self::Rematch => "menu-rematch",
        }
    }
}

/// The screen the HUD shows over the arena, outside play.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuScreen {
    MainMenu,
    Lobby,
    /// The final scoreboard and its buttons.
    GameOver,
}

impl MenuScreen {
    /// The screen of the scene's Game State, or `None` while it is playing or
    /// when the scene has none.
    pub fn in_scene(scene: &Scene) -> Option<Self> {
        match game_phase(scene)? {
            GamePhase::MainMenu => Some(Self::MainMenu),
            GamePhase::Lobby => Some(Self::Lobby),
            GamePhase::GameOver => Some(Self::GameOver),
            GamePhase::Playing => None,
        }
    }

    /// The screen's main choice, which Enter also picks.
    pub fn primary(self) -> MenuAction {
        match self {
            Self::MainMenu => MenuAction::Play,
            Self::Lobby => MenuAction::Ready,
            Self::GameOver => MenuAction::Rematch,
        }
    }
}

/// A slider of the main menu, which sets one of the game's volumes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum VolumeSlider {
    Master,
    Music,
    Effects,
    Ui,
}

impl VolumeSlider {
    pub(super) const ALL: [Self; 4] = [Self::Master, Self::Music, Self::Effects, Self::Ui];

    /// The HUD element id of the slider.
    pub(super) fn element_id(self) -> &'static str {
        match self {
            Self::Master => "menu-volume-master",
            Self::Music => "menu-volume-music",
            Self::Effects => "menu-volume-effects",
            Self::Ui => "menu-volume-ui",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Master => "Master",
            Self::Music => "Music",
            Self::Effects => "Effects",
            Self::Ui => "Interface",
        }
    }

    pub(super) fn volume(self, volumes: &mut Volumes) -> &mut f32 {
        match self {
            Self::Master => &mut volumes.master,
            Self::Music => &mut volumes.music,
            Self::Effects => &mut volumes.effects,
            Self::Ui => &mut volumes.ui,
        }
    }

    fn percent(self, mut volumes: Volumes) -> f32 {
        (*self.volume(&mut volumes) * 100.0).round()
    }
}

/// The buttons of `shown`, its main choice first.
pub(super) fn buttons(shown: MenuScreen, u: f32) -> Vec<Element> {
    let actions = match shown {
        MenuScreen::MainMenu => [MenuAction::Play, MenuAction::Quit],
        MenuScreen::Lobby => [MenuAction::Ready, MenuAction::MainMenu],
        MenuScreen::GameOver => [MenuAction::Rematch, MenuAction::MainMenu],
    };
    actions
        .into_iter()
        .map(|action| {
            let primary = action == shown.primary();
            let key = primary.then_some("Enter");
            menu_button(action.element_id(), action.label(), key, primary, u)
        })
        .collect()
}

/// "Team deathmatch, 20 kills, 5:00" for the scene's Match Rules.
fn rules_line(scene: &Scene) -> Option<String> {
    let rules = match_rules(scene)?;
    let mut parts = vec![match rules.mode() {
        MatchMode::FreeForAll => "Free for all".to_string(),
        MatchMode::TeamDeathmatch => "Team deathmatch".to_string(),
    }];
    if rules.kill_limit > 0 {
        parts.push(format!("{} kills", rules.kill_limit));
    }
    if rules.time_limit > 0.0 {
        parts.push(super::pieces::clock(rules.time_limit));
    }
    Some(parts.join(", "))
}

fn rules(scene: &Scene, u: f32) -> impl Iterator<Item = Element> {
    rules_line(scene)
        .map(|line| words(line, 18.0 * u, UiFont::Medium, GREY))
        .into_iter()
}

/// The slider of one volume between its name and its percentage.
fn volume_row(slider: VolumeSlider, volumes: Volumes, u: f32) -> Element {
    let state = |fill| StateLook::new(WAITING, fill, WAITING);
    let look = WidgetLook {
        resting: state(INK),
        hovered: state(BLUE),
        pressed: state(BLUE),
        focused: state(BLUE),
        selected: state(INK),
        disabled: state(GREY),
        transition: Transition::NONE,
    };
    let h = 36.0 * u;
    let text = |value: String, width: f32, anchor| {
        words(value, 18.0 * u, UiFont::Medium, INK)
            .text_anchor(anchor)
            .width(px(width * u))
            .height(px(h))
            .flex_shrink(0.0)
    };
    let percent = slider.percent(volumes);
    row()
        .width(UiLength::Fill)
        .height(px(h))
        .child(text(slider.label().into(), 100.0, Anchor::CenterLeft))
        .child(
            Slider::new(slider.element_id(), percent, 0.0..=100.0)
                .step(5.0)
                .build()
                .font_size(18.0 * u)
                .look(look)
                .width(UiLength::Fill)
                .height(px(h)),
        )
        .child(text(format!("{percent}%"), 62.0, Anchor::CenterRight))
}

pub(super) fn main_menu(scene: &Scene, volumes: Volumes, u: f32) -> Element {
    let buttons = buttons(MenuScreen::MainMenu, u)
        .into_iter()
        .map(|button| button.width(UiLength::Fill));
    let sliders = VolumeSlider::ALL.map(|slider| volume_row(slider, volumes, u));
    let content = column()
        .gap(12.0 * u)
        .child(heading("Tank Arena", None, u))
        .children(rules(scene, u))
        .child(sized_box().height(px(4.0 * u)))
        .children(buttons)
        .child(sized_box().height(px(4.0 * u)))
        .child(column().width(UiLength::Fill).children(sliders));
    screen(content, 480.0, u)
}

/// One tank in the lobby's roster.
struct Entrant {
    name: String,
    friendly: bool,
    is_player: bool,
}

fn roster(scene: &Scene, player: GameObject) -> Vec<Entrant> {
    let mut entrants: Vec<_> = crate::vision::tank_combatants(scene)
        .map(|object| Entrant {
            name: scene.name(object),
            friendly: object == player || same_side(scene, player, object),
            is_player: object == player,
        })
        .collect();
    entrants.sort_by(|a, b| {
        b.is_player
            .cmp(&a.is_player)
            .then(b.friendly.cmp(&a.friendly))
            .then(a.name.cmp(&b.name))
    });
    entrants
}

/// The most tanks a column of the lobby lists.
const LISTED: usize = 10;

pub(super) fn lobby(scene: &Scene, player: GameObject, u: f32) -> Element {
    let ready = scene
        .objects_with::<ComponentGameState>()
        .find_map(|object| {
            scene.read_component::<ComponentGameState, _, _>(object, |state| state.players_ready)
        })
        .unwrap_or(false);
    let entrants = roster(scene, player);
    let teams = crate::match_rules::match_mode(scene) == MatchMode::TeamDeathmatch;
    // Team deathmatch shows each side in its own column; free for all lists
    // every tank in one.
    let sides: &[Option<bool>] = if teams {
        &[Some(true), Some(false)]
    } else {
        &[None]
    };
    let columns = sides.iter().filter_map(|side| {
        let rows: Vec<_> = entrants
            .iter()
            .filter(|entrant| side.is_none_or(|friendly| entrant.friendly == friendly))
            .collect();
        let color = match side {
            Some(true) => BLUE,
            Some(false) => RED,
            None => GREY,
        };
        (!rows.is_empty()).then(|| roster_column(&rows, color, ready, u))
    });
    let content = column()
        .gap(14.0 * u)
        .child(heading("Lobby", None, u))
        .children(rules(scene, u))
        .child(
            row()
                .width(UiLength::Fill)
                .gap(28.0 * u)
                .align_items(AlignItems::Start)
                .children(columns),
        )
        .child(sized_box().height(px(4.0 * u)))
        .child(row().gap(12.0 * u).children(buttons(MenuScreen::Lobby, u)));
    screen(content, if teams { 960.0 } else { 640.0 }, u)
}

fn roster_column(
    rows: &[&Entrant],
    color: calyx_engine::ui::UiColor,
    ready: bool,
    u: f32,
) -> Element {
    let h = 46.0 * u;
    let entry = |name: String, status: &'static str, own: bool| {
        let font = if own { UiFont::Bold } else { UiFont::Medium };
        let back = calyx_engine::ui::UiColor::rgba(227, 220, 203, if own { 255 } else { 0 });
        row()
            .width(UiLength::Fill)
            .height(px(h))
            .padding(EdgeInsets::symmetric(16.0 * u, 0.0))
            .background(back)
            .child(
                words(name, 21.0 * u, font, INK)
                    .text_anchor(Anchor::CenterLeft)
                    .width(UiLength::Fill)
                    .height(px(h)),
            )
            .child(
                words(status, 16.0 * u, UiFont::Medium, GREY)
                    .text_anchor(Anchor::CenterRight)
                    .width(px(90.0 * u))
                    .height(px(h))
                    .flex_shrink(0.0),
            )
    };
    let overflow = rows.len() > LISTED;
    let shown = if overflow { LISTED - 1 } else { rows.len() };
    let mut list: Vec<_> = rows[..shown]
        .iter()
        .map(|entrant| {
            // Bots are always ready; the local player readies with the button.
            let status = if !entrant.is_player || ready {
                "Ready"
            } else {
                "Not ready"
            };
            let name = if entrant.is_player {
                "You"
            } else {
                &entrant.name
            };
            entry(name.into(), status, entrant.is_player)
        })
        .collect();
    if overflow {
        list.push(entry(format!("{} more", rows.len() - shown), "", false));
    }
    let stripe = sized_box()
        .width(px(5.0 * u))
        .height(px(h * list.len() as f32))
        .flex_shrink(0.0)
        .background(color);
    row()
        .width(UiLength::Fill)
        .child(stripe)
        .child(column().width(UiLength::Fill).children(list))
}

#[cfg(test)]
mod tests;
