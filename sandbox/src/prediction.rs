//! A client's guess of where the host will drive its own tank. The tank acts
//! on each input at once, and only a wrong guess is corrected.

use crate::match_snapshot::TankDrive;
use crate::tank_input::TankInput;
use std::collections::VecDeque;

/// How many inputs apart the host and this peer may fire the same shot. The
/// host can shorten an input, which leaves its cooldown a moment behind.
const SHOT_SLACK: u32 = 10;

/// The local player's inputs the host has not confirmed yet, and what each
/// did to their tank here.
#[derive(Clone, Debug, Default)]
pub(crate) struct Prediction {
    pending: VecDeque<(TankInput, TankDrive)>,
    /// The tank after the last input the host confirmed. `None` before the
    /// host's first word.
    confirmed: Option<TankDrive>,
    /// The numbers of the inputs whose shots were shown here before the host
    /// told of them.
    shots: Vec<u32>,
}

impl Prediction {
    /// Remembers that `input` left the tank as `after`, until the host
    /// confirms it.
    pub(crate) fn predicted(&mut self, input: TankInput, after: TankDrive) {
        self.pending.push_back((input, after));
    }

    /// Remembers that the shot of the input `number` was shown.
    pub(crate) fn shot(&mut self, number: u32) {
        self.shots.push(number);
    }

    /// Takes in that the input `number` fired on the host. Returns the number
    /// of the input that showed this shot here already, which is not always
    /// the same one: see [`SHOT_SLACK`].
    pub(crate) fn confirm_shot(&mut self, number: u32) -> Option<u32> {
        let shown = self
            .shots
            .iter()
            .copied()
            .filter(|shot| shot.abs_diff(number) <= SHOT_SLACK)
            .min_by_key(|shot| shot.abs_diff(number));
        // The host tells of shots in order, so it refused the ones before.
        let last = shown.unwrap_or(number);
        self.shots.retain(|shot| *shot > last);
        shown
    }

    /// Takes in that the host's tank is as `host` after the input with the
    /// number `last_input`. When this peer predicted something else, returns
    /// the inputs to simulate again from there. Each of them needs
    /// [`Self::predicted`] anew.
    pub(crate) fn confirm(&mut self, last_input: u32, host: &TankDrive) -> Option<Vec<TankInput>> {
        while let Some((_, after)) = self
            .pending
            .pop_front_if(|(input, _)| input.number <= last_input)
        {
            self.confirmed = Some(after);
        }
        if self.confirmed.is_some_and(|here| here.agrees_with(host)) {
            return None;
        }
        self.confirmed = Some(*host);
        Some(self.pending.drain(..).map(|(input, _)| input).collect())
    }
}

#[cfg(test)]
mod tests;
