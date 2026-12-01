use nalgebra::{Matrix4, Rotation3, Vector3};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::FrepExpr;

/// Material display & metadata properties for a volume.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub name: String,
    /// RGBA color in `[0.0, 1.0]`
    pub color: [f32; 4],
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            color: [0.35, 0.65, 0.90, 1.0],
        }
    }
}

impl Material {
    pub fn new(name: impl Into<String>, color: [f32; 4]) -> Self {
        Self {
            name: name.into(),
            color,
        }
    }
}

/// Local placement transform of a child volume inside its parent container.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform3D {
    pub translation: [f32; 3],
    /// Intrinsic XYZ Euler angles in degrees
    pub rotation_deg: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for Transform3D {
    fn default() -> Self {
        Self {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
        }
    }
}

impl Transform3D {
    pub fn is_identity(&self) -> bool {
        self.translation == [0.0, 0.0, 0.0]
            && self.rotation_deg == [0.0, 0.0, 0.0]
            && self.scale == [1.0, 1.0, 1.0]
    }

    /// Forward matrix mapping child-local points into parent-local space (`T * R * S`).
    pub fn matrix(&self) -> Matrix4<f32> {
        let t = Matrix4::new_translation(&Vector3::from(self.translation));
        let r = Rotation3::from_euler_angles(
            self.rotation_deg[0].to_radians(),
            self.rotation_deg[1].to_radians(),
            self.rotation_deg[2].to_radians(),
        )
        .to_homogeneous();
        let s = Matrix4::new_nonuniform_scaling(&Vector3::new(
            safe_scale(self.scale[0]),
            safe_scale(self.scale[1]),
            safe_scale(self.scale[2]),
        ));
        t * r * s
    }

    /// Inverse matrix mapping parent-local coordinates into child-local space (`S^-1 * R^T * T^-1`).
    pub fn inverse_matrix(&self) -> Matrix4<f32> {
        let inv_t = Matrix4::new_translation(&(-Vector3::from(self.translation)));
        let inv_r = Rotation3::from_euler_angles(
            self.rotation_deg[0].to_radians(),
            self.rotation_deg[1].to_radians(),
            self.rotation_deg[2].to_radians(),
        )
        .transpose()
        .to_homogeneous();
        let inv_s = Matrix4::new_nonuniform_scaling(&Vector3::new(
            1.0 / safe_scale(self.scale[0]),
            1.0 / safe_scale(self.scale[1]),
            1.0 / safe_scale(self.scale[2]),
        ));
        inv_s * inv_r * inv_t
    }

    pub fn min_abs_scale(&self) -> f32 {
        safe_scale(self.scale[0])
            .abs()
            .min(safe_scale(self.scale[1]).abs())
            .min(safe_scale(self.scale[2]).abs())
    }
}

fn safe_scale(v: f32) -> f32 {
    if v.abs() < 1e-4 {
        if v < 0.0 { -1e-4 } else { 1e-4 }
    } else {
        v
    }
}

/// Geant4-style hierarchical volume container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Volume {
    pub id: Uuid,
    pub name: String,
    pub material: Material,
    pub transform: Transform3D,
    pub expr: FrepExpr,
    pub children: Vec<Volume>,
    pub visible: bool,
}

impl Volume {
    pub fn new(name: impl Into<String>, expr: FrepExpr, material: Material) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            material,
            transform: Transform3D::default(),
            expr,
            children: Vec::new(),
            visible: true,
        }
    }

    pub fn with_translation(mut self, x: f32, y: f32, z: f32) -> Self {
        self.transform.translation = [x, y, z];
        self
    }

    pub fn with_rotation_deg(mut self, rx: f32, ry: f32, rz: f32) -> Self {
        self.transform.rotation_deg = [rx, ry, rz];
        self
    }

    pub fn with_child(mut self, child: Volume) -> Self {
        self.children.push(child);
        self
    }

    pub fn find(&self, id: Uuid) -> Option<&Volume> {
        if self.id == id {
            return Some(self);
        }
        for c in &self.children {
            if let Some(found) = c.find(id) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_mut(&mut self, id: Uuid) -> Option<&mut Volume> {
        if self.id == id {
            return Some(self);
        }
        for c in &mut self.children {
            if let Some(found) = c.find_mut(id) {
                return Some(found);
            }
        }
        None
    }

    /// Returns the parent `Volume` of `target_id`, if any.
    pub fn find_parent(&self, target_id: Uuid) -> Option<&Volume> {
        for c in &self.children {
            if c.id == target_id {
                return Some(self);
            }
            if let Some(p) = c.find_parent(target_id) {
                return Some(p);
            }
        }
        None
    }

    /// Returns the breadcrumb path from `self` down to `target_id` as `(Uuid, String)`.
    pub fn path_to(&self, target_id: Uuid) -> Option<Vec<(Uuid, String)>> {
        if self.id == target_id {
            return Some(vec![(self.id, self.name.clone())]);
        }
        for c in &self.children {
            if let Some(mut sub) = c.path_to(target_id) {
                let mut res = Vec::with_capacity(sub.len() + 1);
                res.push((self.id, self.name.clone()));
                res.append(&mut sub);
                return Some(res);
            }
        }
        None
    }

    /// Removes a descendant volume by ID, returning `true` if removed.
    pub fn remove_descendant(&mut self, target_id: Uuid) -> bool {
        if let Some(pos) = self.children.iter().position(|c| c.id == target_id) {
            self.children.remove(pos);
            return true;
        }
        for c in &mut self.children {
            if c.remove_descendant(target_id) {
                return true;
            }
        }
        false
    }
}

/// Top-level CAD project containing a Geant4-style World volume and clash settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assembly {
    pub name: String,
    /// Tolerance epsilon so exact shared boundaries (e.g., nested spheres) do not false-positive.
    pub clash_epsilon: f32,
    pub world: Volume,
}

impl Assembly {
    pub fn new(name: impl Into<String>, world: Volume) -> Self {
        Self {
            name: name.into(),
            clash_epsilon: 1e-3,
            world,
        }
    }
}
