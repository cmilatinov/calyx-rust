//! The screens around a match: the main menu, the lobby, and the end
//! screen's buttons under the final scoreboard. They follow the scene's Game
//! State (`crate::game_state`); a scene without one goes straight to play.
//!
//! The buttons are runtime UI elements, each with its action's
//! [`MenuAction::element_id`], so the HUD's update learns which was clicked
//! from [`Input::hud_clicked`](calyx_engine::input::Input::hud_clicked).
use super::paint::{Painter, CYAN, LIGHT, MUTED, PANEL, RED, STEEL};
use crate::combat::same_side;
use crate::game_state::{game_phase, ComponentGameState, GamePhase};
use crate::match_rules::{match_rules, MatchMode};
use calyx_engine::audio::Volumes;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::ui::{
    Anchor, EdgeInsets, Element, LayoutNode, PaintCommand, Slider, StateLook, Transition, UiColor,
    UiContext, UiCursor, UiFont, UiLength, UiWidget, WidgetLook,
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
            Self::Master => "MASTER",
            Self::Music => "MUSIC",
            Self::Effects => "EFFECTS",
            Self::Ui => "UI",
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

/// One button, in HUD points from the view's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuButton {
    pub action: MenuAction,
    pub label: &'static str,
    /// The screen's main choice, which Enter also picks.
    pub primary: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl MenuButton {
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

/// The interface scale for a view `height` points tall, shared with the
/// scoreboard.
pub(super) fn unit(height: f32) -> f32 {
    (height / 941.0).clamp(0.65, 1.2)
}

fn button_size(height: f32) -> (f32, f32) {
    let u = unit(height);
    (330.0 * u, 64.0 * u)
}

/// The height the end screen's buttons take from the bottom of the view; the
/// final scoreboard centres above it.
pub(super) fn game_over_reserve(height: f32) -> f32 {
    let (_, h) = button_size(height);
    h + 2.0 * 26.0 * unit(height)
}

struct Panel {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn main_menu_panel(width: f32, height: f32) -> Panel {
    let u = unit(height);
    let (bw, bh) = button_size(height);
    let w = (bw + 2.0 * 60.0 * u).min(width - 36.0);
    let sliders = VolumeSlider::ALL.len() as f32 * VOLUME_ROW * u;
    let h = 150.0 * u + 2.0 * bh + 20.0 * u + 30.0 * u + sliders + 36.0 * u;
    Panel {
        x: (width - w) * 0.5,
        y: (height - h) * 0.5 + 20.0 * u,
        w,
        h,
    }
}

/// The height of a volume slider's row at a scale of 1.
const VOLUME_ROW: f32 = 40.0;

/// The rows of the main menu's volume sliders, as wide as its buttons.
fn volume_rows(width: f32, height: f32) -> impl Iterator<Item = (VolumeSlider, Panel)> {
    let u = unit(height);
    let (w, bh) = button_size(height);
    let top = main_menu_panel(width, height).y + 150.0 * u + 2.0 * bh + 50.0 * u;
    VolumeSlider::ALL
        .into_iter()
        .enumerate()
        .map(move |(index, slider)| {
            let row = Panel {
                x: (width - w) * 0.5,
                y: top + index as f32 * VOLUME_ROW * u,
                w,
                h: VOLUME_ROW * u,
            };
            (slider, row)
        })
}

/// The main menu's volume sliders as runtime UI elements, for a stack over the
/// view, between the labels and percentages [`paint_main_menu`] paints.
pub(super) fn volume_sliders(
    volumes: Volumes,
    width: f32,
    height: f32,
) -> impl Iterator<Item = Element> {
    let u = unit(height);
    let state = |fill| StateLook::new(STEEL, fill, STEEL);
    let look = WidgetLook {
        resting: state(CYAN),
        hovered: state(LIGHT),
        pressed: state(LIGHT),
        focused: state(LIGHT),
        selected: state(CYAN),
        disabled: state(MUTED),
        transition: Transition::NONE,
    };
    volume_rows(width, height).map(move |(slider, row)| {
        Slider::new(slider.element_id(), slider.percent(volumes), 0.0..=100.0)
            .step(5.0)
            .build()
            .font_size(18.0 * u)
            .look(look)
            .margin(EdgeInsets {
                left: row.x + 104.0 * u,
                top: row.y,
                ..EdgeInsets::ZERO
            })
            .width(UiLength::Px(row.w - (104.0 + 62.0) * u))
            .height(UiLength::Px(row.h))
    })
}

fn lobby_panel(width: f32, height: f32) -> Panel {
    let u = unit(height);
    let w = (width * 0.62)
        .clamp(640.0 * u, 1180.0 * u)
        .min(width - 36.0);
    let h = (height * 0.72).max(420.0 * u).min(height - 60.0 * u);
    Panel {
        x: (width - w) * 0.5,
        y: (height - h) * 0.5 + 20.0 * u,
        w,
        h,
    }
}

/// The buttons `screen` shows in a `width` by `height` view.
pub fn menu_buttons(screen: MenuScreen, width: f32, height: f32) -> Vec<MenuButton> {
    let u = unit(height);
    let (bw, bh) = button_size(height);
    let button = |action, label, x, y| MenuButton {
        action,
        label,
        primary: action == screen.primary(),
        x,
        y,
        w: bw,
        h: bh,
    };
    // Two buttons side by side, centred: the way back on the left, the way
    // on to the right. Both fit in `room`.
    let pair =
        |y: f32, room: f32, back: (MenuAction, &'static str), on: (MenuAction, &'static str)| {
            let gap = 28.0 * u;
            let w = bw.min((room - gap) * 0.5);
            let center = width * 0.5;
            vec![
                MenuButton {
                    w,
                    ..button(back.0, back.1, center - gap * 0.5 - w, y)
                },
                MenuButton {
                    w,
                    ..button(on.0, on.1, center + gap * 0.5, y)
                },
            ]
        };
    match screen {
        MenuScreen::MainMenu => {
            let panel = main_menu_panel(width, height);
            let x = (width - bw) * 0.5;
            let top = panel.y + 150.0 * u;
            vec![
                button(MenuAction::Play, "PLAY", x, top),
                button(MenuAction::Quit, "QUIT", x, top + bh + 20.0 * u),
            ]
        }
        MenuScreen::Lobby => {
            let panel = lobby_panel(width, height);
            let margin = 36.0 * u;
            pair(
                panel.y + panel.h - bh - margin,
                panel.w - 2.0 * margin,
                (MenuAction::MainMenu, "MAIN MENU"),
                (MenuAction::Ready, "READY"),
            )
        }
        MenuScreen::GameOver => pair(
            height - bh - 26.0 * u,
            width - 36.0,
            (MenuAction::MainMenu, "MAIN MENU"),
            (MenuAction::Rematch, "REMATCH"),
        ),
    }
}

/// "TEAM DEATHMATCH  /  20 KILLS  /  05:00" for the scene's Match Rules.
fn rules_line(scene: &Scene) -> Option<String> {
    let rules = match_rules(scene)?;
    let mut parts = vec![match rules.mode() {
        MatchMode::FreeForAll => "FREE FOR ALL".to_string(),
        MatchMode::TeamDeathmatch => "TEAM DEATHMATCH".to_string(),
    }];
    if rules.kill_limit > 0 {
        parts.push(format!("{} KILLS", rules.kill_limit));
    }
    if rules.time_limit > 0.0 {
        parts.push(super::format_time(rules.time_limit));
    }
    Some(parts.join("  /  "))
}

/// The runtime UI elements of `buttons`, for a stack over the view: each
/// placed by its margin and carrying its action's element id.
pub(super) fn button_elements(buttons: &[MenuButton]) -> impl Iterator<Item = Element> + '_ {
    buttons.iter().map(|button| {
        Element::new(ButtonWidget {
            label: button.label,
            primary: button.primary,
        })
        .id(button.action.element_id())
        .cursor(UiCursor::Hand)
        .margin(EdgeInsets {
            left: button.x,
            top: button.y,
            ..EdgeInsets::ZERO
        })
        .width(UiLength::Px(button.w))
        .height(UiLength::Px(button.h))
    })
}

/// A bevelled menu button, painted for the pointer's hover and press over
/// it.
struct ButtonWidget {
    label: &'static str,
    primary: bool,
}

impl UiWidget for ButtonWidget {
    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let hovered = node.hovered;
        let pressed = hovered && node.pressed;
        let edge = match (self.primary, hovered) {
            (true, _) => CYAN,
            (false, true) => UiColor::rgba(150, 166, 180, 255),
            (false, false) => STEEL,
        };
        let fill = match (self.primary, hovered, pressed) {
            (_, _, true) => UiColor::rgba(10, 16, 22, 250),
            (true, true, _) => UiColor::rgba(25, 64, 81, 255),
            (true, false, _) => UiColor::rgba(17, 38, 50, 250),
            (false, true, _) => UiColor::rgba(36, 48, 60, 250),
            (false, false, _) => PANEL,
        };
        let (w, h) = (node.rect.width(), node.rect.height());
        let u = h / 64.0;
        let cut = 16.0 * u;
        let mut p = Painter::at(node.rect.min);
        p.bevel(0.0, 0.0, w, h, cut, edge);
        p.bevel(3.0, 3.0, w - 6.0, h - 6.0, (cut - 2.0).max(1.0), fill);
        p.middle(
            w * 0.5,
            h * 0.5,
            self.label,
            28.0 * u,
            if self.primary || hovered {
                LIGHT
            } else {
                MUTED
            },
            Some(w - 24.0 * u),
        );
        commands.append(&mut p.commands);
    }
}

/// A bevelled panel with its title plate across the top edge, as the
/// scoreboard's. The plate widens to hold the whole title.
fn titled_panel(p: &mut Painter, ui: &UiContext, panel: &Panel, title: &str, u: f32) {
    p.panel(panel.x, panel.y, panel.w, panel.h, 30.0 * u);
    let title_h = 86.0 * u;
    let title_size = 44.0 * u;
    let text_w = ui.measure_text(UiFont::Bold, title_size, title).width;
    // The plate's pointed ends take 0.4 of its height each; the title stays
    // between them.
    let title_w = (panel.w * 0.5)
        .max(300.0 * u)
        .min(panel.w - 40.0 * u)
        .max(text_w + title_h);
    let title_x = panel.x + (panel.w - title_w) * 0.5;
    let title_y = panel.y - title_h * 0.48;
    p.title_plate(title_x, title_y, title_w, title_h);
    p.middle(
        panel.x + panel.w * 0.5,
        title_y + title_h * 0.5,
        title,
        title_size,
        LIGHT,
        None,
    );
}

pub(super) fn paint_main_menu(
    p: &mut Painter,
    ui: &UiContext,
    scene: &Scene,
    volumes: Volumes,
    width: f32,
    height: f32,
) {
    let u = unit(height);
    p.backdrop(width, height);
    let panel = main_menu_panel(width, height);
    titled_panel(p, ui, &panel, "TANK ARENA", u);
    if let Some(line) = rules_line(scene) {
        p.middle(
            width * 0.5,
            panel.y + 82.0 * u,
            line,
            20.0 * u,
            MUTED,
            Some(panel.w - 40.0 * u),
        );
    }
    for (slider, row) in volume_rows(width, height) {
        let mut text = |x, text: String, color, anchor| {
            let y = row.y + row.h * 0.5;
            p.label(x, y, text, 18.0 * u, color, anchor, None, false, None);
        };
        text(row.x, slider.label().into(), MUTED, Anchor::CenterLeft);
        let percent = format!("{}%", slider.percent(volumes));
        text(row.x + row.w, percent, LIGHT, Anchor::CenterRight);
    }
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

pub(super) fn paint_lobby(
    p: &mut Painter,
    ui: &UiContext,
    scene: &Scene,
    player: GameObject,
    width: f32,
    height: f32,
) {
    let u = unit(height);
    p.backdrop(width, height);
    let panel = lobby_panel(width, height);
    titled_panel(p, ui, &panel, "LOBBY", u);
    if let Some(line) = rules_line(scene) {
        p.middle(
            width * 0.5,
            panel.y + 82.0 * u,
            line,
            20.0 * u,
            MUTED,
            Some(panel.w - 40.0 * u),
        );
    }
    let ready = scene
        .objects_with::<ComponentGameState>()
        .find_map(|object| {
            scene.read_component::<ComponentGameState, _, _>(object, |state| state.players_ready)
        })
        .unwrap_or(false);
    let entrants = roster(scene, player);
    let teams = crate::match_rules::match_mode(scene) == MatchMode::TeamDeathmatch;
    let (_, bh) = button_size(height);
    let padding = 36.0 * u;
    let top = panel.y + 120.0 * u;
    let bottom = panel.y + panel.h - bh - 36.0 * u - 28.0 * u;
    let inner = panel.w - padding * 2.0;
    let gap = 28.0 * u;
    // Team deathmatch shows each side in its own column; free for all lists
    // every tank in one, each in its side's colour.
    let columns: Vec<(Option<bool>, f32, f32)> = if teams {
        let w = (inner - gap) * 0.5;
        vec![
            (Some(true), panel.x + padding, w),
            (Some(false), panel.x + padding + w + gap, w),
        ]
    } else {
        vec![(None, panel.x + padding, inner)]
    };
    let row_h = 46.0 * u;
    let font = 22.0 * u;
    for (side, x, w) in columns {
        let rows: Vec<_> = entrants
            .iter()
            .filter(|entrant| side.is_none_or(|friendly| entrant.friendly == friendly))
            .collect();
        let color = if side == Some(false) { RED } else { CYAN };
        let heading = match side {
            Some(true) => "FRIENDLY",
            Some(false) => "OPPOSING",
            None => "PLAYERS",
        };
        p.label(
            x + 18.0 * u,
            top + 16.0 * u,
            heading,
            18.0 * u,
            color,
            Anchor::CenterLeft,
            None,
            false,
            None,
        );
        let list_top = top + 36.0 * u;
        let capacity = (((bottom - list_top) / row_h).floor() as usize).max(1);
        let shown = rows.len().clamp(1, capacity);
        let list_h = shown as f32 * row_h;
        p.bevel(
            x,
            list_top,
            w,
            list_h,
            14.0 * u,
            UiColor::rgba(77, 95, 108, 220),
        );
        p.bevel(
            x + 2.0,
            list_top + 2.0,
            w - 4.0,
            list_h - 4.0,
            13.0 * u,
            UiColor::rgba(14, 23, 30, 250),
        );
        p.fill(
            x + 2.0,
            list_top + 14.0 * u,
            4.0 * u,
            list_h - 28.0 * u,
            color,
            0.0,
        );
        if rows.is_empty() {
            p.label(
                x + 28.0 * u,
                list_top + row_h * 0.5,
                "No combatants",
                font,
                MUTED,
                Anchor::CenterLeft,
                None,
                false,
                None,
            );
        }
        let overflow = rows.len() > capacity;
        for (index, entrant) in rows.iter().take(capacity).enumerate() {
            let cy = list_top + index as f32 * row_h + row_h * 0.5;
            if overflow && index + 1 == capacity {
                p.label(
                    x + 28.0 * u,
                    cy,
                    format!("+{} MORE", rows.len() - capacity + 1),
                    font,
                    MUTED,
                    Anchor::CenterLeft,
                    None,
                    false,
                    None,
                );
                break;
            }
            if index % 2 == 1 {
                p.fill(
                    x + 8.0 * u,
                    cy - row_h * 0.5,
                    w - 12.0 * u,
                    row_h,
                    UiColor::rgba(25, 35, 44, 255),
                    0.0,
                );
            }
            let name_color = if entrant.friendly { CYAN } else { RED };
            if entrant.is_player {
                p.polygon(
                    &[
                        (x + 16.0 * u, cy - 6.0 * u),
                        (x + 23.0 * u, cy),
                        (x + 16.0 * u, cy + 6.0 * u),
                    ],
                    name_color,
                );
            }
            let ts = (row_h * 0.4) / 24.0;
            p.tank(x + 32.0 * u, cy - 12.0 * ts, ts, LIGHT);
            let status_x = x + w - 20.0 * u;
            p.label(
                x + 32.0 * u + 58.0 * ts,
                cy,
                &entrant.name,
                font * 1.05,
                name_color,
                Anchor::CenterLeft,
                Some(w - 58.0 * ts - 190.0 * u),
                false,
                None,
            );
            // Bots are always ready; the local player readies with the button.
            let entrant_ready = !entrant.is_player || ready;
            p.label(
                status_x,
                cy,
                if entrant_ready { "READY" } else { "NOT READY" },
                18.0 * u,
                if entrant_ready { LIGHT } else { MUTED },
                Anchor::CenterRight,
                None,
                false,
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests;
