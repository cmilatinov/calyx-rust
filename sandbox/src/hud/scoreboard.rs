//! Live combat statistics, grouped by side, and the result of a finished
//! match. Rendering never synthesizes rows.
use super::menu::{self, MenuScreen};
use super::paint::{BLUE, GREY, RED};
use super::pieces::{heading, screen, table, words, TableRow};
use crate::combat::{combat_team, same_side, ComponentCombatStats};
use crate::match_rules::{match_mode, match_rules, MatchEnd, MatchMode, MatchWinner};
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::ui::{column, row, Element, UiFont};

/// Rows a team section shows per page; free for all's single list shows two
/// sections' worth.
const ROWS_PER_SECTION: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ScoreboardRow {
    name: String,
    kills: u32,
    deaths: u32,
    assists: u32,
    score: u32,
    friendly: bool,
    is_player: bool,
}

/// How a finished match ended for the HUD's player.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Verdict {
    Victory,
    Defeat,
    Draw,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct MatchResult {
    pub verdict: Verdict,
    pub end: MatchEnd,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Scoreboard {
    pub rows: Vec<ScoreboardRow>,
    /// Team deathmatch shows a friendly and an opposing section; free for
    /// all ranks every tank in one list.
    pub teams: bool,
    /// Set once the match is over.
    pub result: Option<MatchResult>,
}

impl Scoreboard {
    pub(super) fn in_scene(scene: &Scene, player: GameObject) -> Self {
        let teams = match_mode(scene) == MatchMode::TeamDeathmatch;
        let mut rows = scoreboard_rows(scene, player);
        if !teams {
            rows.sort_by(rank_order);
        }
        Self {
            rows,
            teams,
            result: match_result(scene, player),
        }
    }

    /// The sections this page shows: each one's side, the rank before its
    /// first row, and its rows.
    fn sections(&self, page: usize) -> Vec<(bool, usize, Vec<&ScoreboardRow>)> {
        if self.teams {
            [true, false]
                .into_iter()
                .map(|friendly| {
                    let rows = self
                        .rows
                        .iter()
                        .filter(|r| r.friendly == friendly)
                        .skip(page * ROWS_PER_SECTION)
                        .take(ROWS_PER_SECTION)
                        .collect();
                    (friendly, page * ROWS_PER_SECTION, rows)
                })
                .collect()
        } else {
            let per_page = ROWS_PER_SECTION * 2;
            let rows = self
                .rows
                .iter()
                .skip(page * per_page)
                .take(per_page)
                .collect::<Vec<_>>();
            let leader_friendly = self.rows.first().is_none_or(|row| row.friendly);
            vec![(leader_friendly, page * per_page, rows)]
        }
    }

    pub(super) fn page_count(&self) -> usize {
        if self.teams {
            page_count(&self.rows)
        } else {
            self.rows.len().div_ceil(ROWS_PER_SECTION * 2).max(1)
        }
    }
}

/// Most kills first, since kills decide the match, then score, fewest deaths
/// and name.
fn rank_order(a: &ScoreboardRow, b: &ScoreboardRow) -> std::cmp::Ordering {
    b.kills
        .cmp(&a.kills)
        .then(b.score.cmp(&a.score))
        .then(a.deaths.cmp(&b.deaths))
        .then(a.name.cmp(&b.name))
}

pub(super) fn match_result(scene: &Scene, player: GameObject) -> Option<MatchResult> {
    let outcome = match_rules(scene)?.outcome()?;
    let verdict = match outcome.winner {
        MatchWinner::Draw => Verdict::Draw,
        MatchWinner::Player(id) if id == scene.uuid(player) => Verdict::Victory,
        MatchWinner::Team(team) if Some(team) == combat_team(scene, player) => Verdict::Victory,
        _ => Verdict::Defeat,
    };
    Some(MatchResult {
        verdict,
        end: outcome.end,
    })
}

pub(super) fn scoreboard_rows(scene: &Scene, player: GameObject) -> Vec<ScoreboardRow> {
    let mut rows = crate::vision::tank_combatants(scene)
        .filter_map(|object| {
            scene.read_component::<ComponentCombatStats, _, _>(object, |stats| ScoreboardRow {
                name: scene.name(object),
                kills: stats.kills,
                deaths: stats.deaths,
                assists: stats.assists,
                score: stats.score,
                friendly: object == player || same_side(scene, player, object),
                is_player: object == player,
            })
        })
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| b.friendly.cmp(&a.friendly).then(rank_order(a, b)));
    rows
}

pub(super) fn page_count(rows: &[ScoreboardRow]) -> usize {
    [true, false]
        .iter()
        .map(|side| {
            rows.iter()
                .filter(|row| row.friendly == *side)
                .count()
                .div_ceil(ROWS_PER_SECTION)
        })
        .max()
        .unwrap_or(1)
        .max(1)
}

fn grouped(value: u32) -> String {
    let text = value.to_string();
    let mut result = String::new();
    for (i, c) in text.chars().enumerate() {
        if i > 0 && (text.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c);
    }
    result
}

impl Scoreboard {
    /// Both sides' kills; in free for all the player's and those of the best
    /// other tank.
    pub(super) fn scores(&self) -> [u32; 2] {
        let kills = |friendly: bool| {
            let rows = self.rows.iter().filter(move |row| {
                if self.teams {
                    row.friendly == friendly
                } else {
                    row.is_player == friendly
                }
            });
            rows.map(|row| row.kills)
        };
        if self.teams {
            [kills(true).sum(), kills(false).sum()]
        } else {
            [true, false].map(|own| kills(own).max().unwrap_or(0))
        }
    }

    /// The card over the match: its result once it has one, and with
    /// `buttons` those of the end screen.
    pub(super) fn element(&self, page: usize, buttons: bool, u: f32) -> Element {
        let pages = self.page_count();
        let page = page.min(pages - 1);
        let title = match self.result.map(|result| result.verdict) {
            Some(Verdict::Victory) => "Victory",
            Some(Verdict::Defeat) => "Defeat",
            Some(Verdict::Draw) => "Draw",
            None => "Scoreboard",
        };
        let note = self.result.map(|result| match result.end {
            MatchEnd::KillLimit => "Kill limit reached",
            MatchEnd::TimeLimit => "Time limit reached",
        });
        let groups = self
            .sections(page)
            .into_iter()
            .filter(|(_, _, rows)| !rows.is_empty())
            .map(|(friendly, _, rows)| {
                let color = match (self.teams, friendly) {
                    (false, _) => GREY,
                    (true, true) => BLUE,
                    (true, false) => RED,
                };
                let rows = rows.into_iter().map(|row| TableRow {
                    name: if row.is_player {
                        "You".into()
                    } else {
                        row.name.clone()
                    },
                    values: vec![
                        row.kills.to_string(),
                        row.deaths.to_string(),
                        row.assists.to_string(),
                        grouped(row.score),
                    ],
                    own: row.is_player,
                });
                (color, rows.collect())
            })
            .collect();
        let small = |value: String| words(value, 18.0 * u, UiFont::Medium, GREY);
        let content = column()
            .gap(16.0 * u)
            .child(heading(
                title,
                Some(self.scores().map(|score| score.to_string())),
                u,
            ))
            .children(note.map(|note| small(note.into())))
            .child(table(&["Kills", "Deaths", "Assists", "Score"], groups, u))
            .children((pages > 1).then(|| small(format!("Page {} of {pages}", page + 1))))
            .children(buttons.then(|| {
                row()
                    .gap(12.0 * u)
                    .children(menu::buttons(MenuScreen::GameOver, u))
            }));
        screen(content, 960.0, u)
    }
}

#[cfg(test)]
mod tests;
