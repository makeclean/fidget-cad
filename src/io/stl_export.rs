use std::fs::File;
use std::path::Path;

use fidget::context::Tree;
use fidget::mesh::{Octree, Settings};
use fidget::shape::BoundShape;
use nalgebra::Matrix4;

use crate::eval::{DefaultFunction, DefaultShape, lower_expr};
use crate::model::Volume;

/// Meshes a single `Volume` in its local frame using Fidget's Manifold Dual Contouring
/// and writes a binary STL file to `path`.
///
/// - `bounds_half_extent`: half-size of the meshing cube `[-B, B]^3`.
/// - `depth`: octree recursion depth (typically 5–7; higher = finer mesh).
pub fn export_volume_stl(
    volume: &Volume,
    bounds_half_extent: f32,
    depth: u8,
    path: &Path,
) -> Result<usize, String> {
    let tree = lower_expr(&volume.expr).map_err(|e| format!("{}: {}", volume.name, e))?;
    export_tree_stl(&tree, bounds_half_extent, depth, path)
}

pub fn export_tree_stl(
    tree: &Tree,
    bounds_half_extent: f32,
    depth: u8,
    path: &Path,
) -> Result<usize, String> {
    let shape = DefaultShape::from(tree.clone());
    let bound: BoundShape<DefaultFunction, f32> = shape
        .try_into()
        .map_err(|e| format!("Failed to bind shape for meshing: {e}"))?;

    // Octree meshes in [-1, 1]^3 world space, mapped to model space via world_to_model
    let settings = Settings {
        depth,
        world_to_model: Matrix4::new_scaling(bounds_half_extent.abs().max(1e-3)),
        ..Default::default()
    };

    let octree = Octree::build(&bound, &settings)
        .ok_or_else(|| "Octree meshing was cancelled".to_string())?;
    let mesh = octree.walk_dual();

    let mut file = File::create(path)
        .map_err(|e| format!("Failed to create {}: {e}", path.display()))?;
    mesh.write_stl(&mut file)
        .map_err(|e| format!("Failed to write STL {}: {e}", path.display()))?;

    Ok(mesh.triangles.len())
}
