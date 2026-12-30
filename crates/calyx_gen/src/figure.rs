//! Finding out which bone of a rigged character is which.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::glb::{Glb, Joint};

/// The bones a motion moves, by their names in the character's file.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bones {
    pub hips: String,
    /// From the hips up.
    pub spine: Vec<String>,
    pub neck: Vec<String>,
    pub head: String,
    /// Those of [`LIMBS`] on both sides, such as `left_hand`.
    pub limbs: BTreeMap<String, String>,
}

/// The parts of the limbs, what files call them without the side, and whether a motion
/// needs them.
const LIMBS: [(&str, &[&str], bool); 8] = [
    ("shoulder", &["shoulder", "clavicle", "collar"], false),
    ("upper_arm", &["arm", "upperarm"], true),
    ("forearm", &["forearm", "lowerarm"], true),
    ("hand", &["hand", "wrist"], true),
    ("thigh", &["upleg", "thigh", "upperleg"], true),
    ("shin", &["leg", "shin", "calf", "lowerleg"], true),
    ("foot", &["foot", "ankle"], true),
    ("toe", &["toebase", "toe", "toes", "ball"], false),
];

/// Words in bone names that say nothing about the bone.
const NOISE: [&str; 6] = ["mixamorig", "bip", "def", "bone", "joint", "jnt"];

const SIDES: [&str; 2] = ["left", "right"];

/// The side and the part that a bone's name speaks of: `mixamorig:LeftUpLeg` and
/// `upleg_l` are the left `upleg`.
fn read(name: &str) -> (Option<&'static str>, String) {
    let name = name.rsplit(':').next().unwrap_or(name);
    let mut words = vec![String::new()];
    let mut before = ' ';
    for letter in name.chars() {
        let starts = letter.is_uppercase() && before.is_lowercase();
        if starts || !letter.is_alphabetic() || !before.is_alphabetic() {
            words.push(String::new());
        }
        if letter.is_alphabetic() {
            words
                .last_mut()
                .expect("there is always a word")
                .extend(letter.to_lowercase());
        }
        before = letter;
    }
    let mut side = None;
    let mut part = String::new();
    for word in &words {
        match word.as_str() {
            "left" | "l" => side = Some(SIDES[0]),
            "right" | "r" => side = Some(SIDES[1]),
            word if NOISE.contains(&word) => {}
            word => part.push_str(word),
        }
    }
    (side, part)
}

impl Bones {
    /// The bones of the character in `glb`. `named` gives the bones whose names say too
    /// little, by their part: `hips`, `head`, or one such as `left_hand`.
    pub(crate) fn find(glb: &Glb, named: &BTreeMap<String, String>) -> Result<Self, String> {
        let joints = glb.joints();
        if joints.is_empty() {
            return Err("it has no skeleton".to_string());
        }
        let parts: Vec<(String, Vec<&str>, bool)> = ["hips", "head"]
            .into_iter()
            .map(|part| (part.to_string(), Vec::new(), true))
            .chain(SIDES.iter().flat_map(|side| {
                LIMBS.iter().map(move |(part, words, needed)| {
                    (format!("{side}_{part}"), words.to_vec(), *needed)
                })
            }))
            .collect();
        if let Some(wrong) = named.keys().find(|key| !parts.iter().any(|p| p.0 == **key)) {
            let all: Vec<_> = parts.iter().map(|part| part.0.as_str()).collect();
            return Err(format!(
                "there is no part called {wrong}. There are {}",
                all.join(", ")
            ));
        }
        let mut found = BTreeMap::new();
        for (part, words, needed) in parts {
            let is_it = |joint: &&Joint| {
                if let Some(name) = named.get(&part) {
                    return joint.name == *name;
                }
                let (side, word) = read(&joint.name);
                match part.as_str() {
                    "hips" => side.is_none() && ["hips", "pelvis", "hip"].contains(&word.as_str()),
                    "head" => side.is_none() && word == "head",
                    _ => {
                        side.is_some_and(|side| part.starts_with(side))
                            && words.contains(&word.as_str())
                    }
                }
            };
            match joints.iter().find(is_it) {
                Some(joint) => {
                    found.insert(part, joint.name.clone());
                }
                None if needed || named.contains_key(&part) => {
                    let all: Vec<_> = joints.iter().map(|joint| joint.name.as_str()).collect();
                    return Err(format!(
                        "found no bone for {part}. Name it in the table of bones, `[motion.bones]` or `[character.bones]`. There are {}",
                        all.join(", ")
                    ));
                }
                None => {}
            }
        }
        let (hips, head) = (take(&mut found, "hips"), take(&mut found, "head"));
        let (mut spine, mut neck) = (Vec::new(), Vec::new());
        let mut at = joints.iter().find(|joint| joint.name == head);
        loop {
            at = at.and_then(|joint| joints.get(joint.parent?));
            match at {
                None => return Err(format!("its bone {head} does not hang on {hips}")),
                Some(joint) if joint.name == hips => break,
                Some(joint) if read(&joint.name).1.contains("neck") => {
                    neck.insert(0, joint.name.clone());
                }
                Some(joint) => spine.insert(0, joint.name.clone()),
            }
        }
        if spine.is_empty() {
            return Err(format!(
                "it has no bone between {hips} and {head} for the chest"
            ));
        }
        Ok(Self {
            hips,
            spine,
            neck,
            head,
            limbs: found,
        })
    }

    /// Whether the bone called `name` is one of them.
    pub(crate) fn has(&self, name: &str) -> bool {
        let line = self.spine.iter().chain(&self.neck);
        let mut all = line
            .chain(self.limbs.values())
            .chain([&self.hips, &self.head]);
        all.any(|bone| bone == name)
    }
}

fn take(found: &mut BTreeMap<String, String>, part: &str) -> String {
    found.remove(part).expect("a needed part was found")
}

#[cfg(test)]
mod tests;
