// The objects the selection outline is drawn around, for the passes that draw their silhouettes.

struct OutlineTargets {
    // The object ids; 0 is no object.
    hovered: u32,
    selected: u32,
    _padding: vec2u,
};

@group(2) @binding(0)
var<uniform> outline_targets: OutlineTargets;

// What a pixel of `object_id` writes to the silhouettes: 1 in red for the hovered object and in
// green for the selected one.
fn silhouette_of(object_id: u32) -> vec2f {
    let targets = vec2u(outline_targets.hovered, outline_targets.selected);
    return select(vec2f(0.0), vec2f(1.0), targets == vec2u(max(object_id, 1u)));
}
