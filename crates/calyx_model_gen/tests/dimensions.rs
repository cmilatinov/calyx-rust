//! Which shapes a parameter file may not ask for.
use std::path::Path;

use calyx_model_gen::params::Model;

#[test]
fn extruded_footprints_and_fused_canopies_reject_invalid_dimensions() {
    for text in [
        "kind='prism'\nrole='walls'\npoints=[[0,0],[1,0],[2,0]]\nheight=1",
        "kind='prism'\nrole='walls'\npoints=[[0,0],[1,0],[0,1]]\nheight=-1",
        "kind='blob'\nrole='tree_canopies'\nlobes=[{center=[0,1,0],radius=1}]\nfuse=-0.1",
        "kind='cylinder'\nrole='tree_trunks'\nradius=0.2\ntop_radius=0\nheight=1",
    ] {
        assert!(
            Model::parse("invalid", text, Path::new("")).is_err(),
            "{text}"
        );
    }
}
