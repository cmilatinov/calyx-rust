//! Reading the bones of a GLB file and replacing its images.

use std::collections::BTreeSet;

use serde_json::Value;

/// A GLB's description and its binary data.
pub struct Glb {
    json: Value,
    bin: Vec<u8>,
}

/// A bone, and where it is in the one that holds it.
pub struct Bone {
    pub name: String,
    pub position: [f64; 3],
    /// A quaternion, whose last number is the real part.
    pub rotation: [f64; 4],
    pub children: Vec<Bone>,
}

/// A bone, and the number of the one that holds it.
pub struct Joint {
    pub name: String,
    pub parent: Option<usize>,
}

/// The type of the chunk with the description, "JSON".
const JSON: u32 = 0x4E4F_534A;

/// The type of the chunk with the data, "BIN\0".
const BIN: u32 = 0x004E_4942;

impl Glb {
    pub fn read(file: &[u8]) -> Result<Self, String> {
        let number = |at: usize| -> Option<u32> {
            Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?))
        };
        let chunk = |at: usize, kind: u32| -> Option<&[u8]> {
            let length = number(at)? as usize;
            (number(at + 4)? == kind).then(|| file.get(at + 8..at + 8 + length))?
        };
        let parts = || {
            let json = chunk(12, JSON)?;
            let bin = chunk(20 + json.len(), BIN)?;
            Some((serde_json::from_slice(json).ok()?, bin.to_vec()))
        };
        let (json, bin) = parts().ok_or("not a GLB file with data")?;
        Ok(Self { json, bin })
    }

    #[cfg(test)]
    pub fn of(json: Value) -> Self {
        Self {
            json,
            bin: Vec::new(),
        }
    }

    /// The first node of the first skin: the bone that holds all others.
    pub fn root_bone(&self) -> Result<Bone, String> {
        self.json["skins"][0]["joints"][0]
            .as_u64()
            .and_then(|index| self.bone(index as usize))
            .ok_or_else(|| "it has no skeleton".to_string())
    }

    /// The bones of all skins, each before those it holds.
    pub fn joints(&self) -> Vec<Joint> {
        let list = |value: &Value| -> Vec<usize> {
            let numbers = value.as_array().into_iter().flatten();
            numbers
                .filter_map(|number| Some(number.as_u64()? as usize))
                .collect()
        };
        let skins = self.json["skins"].as_array().into_iter().flatten();
        let used: BTreeSet<usize> = skins.flat_map(|skin| list(&skin["joints"])).collect();
        let nodes = self.json["nodes"].as_array().map_or(0, Vec::len);
        let children = |node: usize| list(&self.json["nodes"][node]["children"]);
        let held: BTreeSet<usize> = (0..nodes).flat_map(children).collect();
        // Nodes still to visit, with the number of the bone above them.
        let mut waiting: Vec<(usize, Option<usize>)> = (0..nodes)
            .rev()
            .filter(|node| !held.contains(node))
            .map(|node| (node, None))
            .collect();
        let mut joints = Vec::new();
        while let Some((node, mut above)) = waiting.pop() {
            if used.contains(&node) {
                let name = self.json["nodes"][node]["name"].as_str().unwrap_or("");
                joints.push(Joint {
                    name: name.to_string(),
                    parent: above,
                });
                above = Some(joints.len() - 1);
            }
            waiting.extend(children(node).into_iter().rev().map(|child| (child, above)));
        }
        joints
    }

    fn bone(&self, index: usize) -> Option<Bone> {
        let node = &self.json["nodes"][index];
        fn numbers<const N: usize>(value: &Value, unset: [f64; N]) -> [f64; N] {
            serde_json::from_value::<Vec<f64>>(value.clone())
                .ok()
                .and_then(|numbers| numbers.try_into().ok())
                .unwrap_or(unset)
        }
        Some(Bone {
            name: node["name"].as_str()?.to_string(),
            position: numbers(&node["translation"], [0.0; 3]),
            rotation: numbers(&node["rotation"], [0.0, 0.0, 0.0, 1.0]),
            children: node["children"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|child| self.bone(child.as_u64()? as usize))
                .collect::<Option<_>>()?,
        })
    }

    /// The buffer view of the image called `name`.
    fn view_of(&self, name: &str) -> Result<usize, String> {
        self.json["images"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|image| image["name"] == name)
            .and_then(|image| image["bufferView"].as_u64())
            .map(|view| view as usize)
            .ok_or_else(|| format!("it has no image called {name}"))
    }

    fn data_of(&self, view: &Value) -> Option<&[u8]> {
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        self.bin
            .get(start..start + view["byteLength"].as_u64()? as usize)
    }

    /// The file of the image called `name`.
    pub fn image(&self, name: &str) -> Result<&[u8], String> {
        let view = self.view_of(name)?;
        self.data_of(&self.json["bufferViews"][view])
            .ok_or_else(|| format!("the image {name} has no data"))
    }

    /// Puts `file` in the place of the image called `name`, which has to be a
    /// file of the same type.
    pub fn set_image(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        let changed = self.view_of(name)?;
        let views = self.json["bufferViews"].as_array().cloned();
        let mut bin = Vec::new();
        for (index, view) in views.unwrap_or_default().iter().enumerate() {
            let data = if index == changed {
                file
            } else {
                self.data_of(view).ok_or("a buffer view has no data")?
            };
            // Numbers have to start at a multiple of four.
            let start = bin.len().next_multiple_of(4);
            bin.resize(start, 0);
            bin.extend_from_slice(data);
            self.json["bufferViews"][index]["byteOffset"] = start.into();
            self.json["bufferViews"][index]["byteLength"] = (bin.len() - start).into();
        }
        self.json["buffers"][0]["byteLength"] = bin.len().into();
        self.bin = bin;
        Ok(())
    }

    pub fn write(&self) -> Vec<u8> {
        let mut json = serde_json::to_vec(&self.json).expect("JSON values serialize");
        json.resize(json.len().next_multiple_of(4), b' ');
        let mut bin = self.bin.clone();
        bin.resize(bin.len().next_multiple_of(4), 0);
        let mut file = b"glTF".to_vec();
        let mut number = |value: usize| file.extend((value as u32).to_le_bytes());
        number(2);
        number(12 + 8 + json.len() + 8 + bin.len());
        for (kind, data) in [(JSON, json), (BIN, bin)] {
            file.extend((data.len() as u32).to_le_bytes());
            file.extend(kind.to_le_bytes());
            file.extend(data);
        }
        file
    }
}

#[cfg(test)]
mod tests;
