use std::fmt;

use fidget::context::Tree;
use nalgebra::{Affine3, Matrix4, Rotation3, Vector3};

use crate::model::{Axis, FrepExpr, Transform3D, Volume};

#[derive(Debug, Clone)]
pub struct LowerError {
    pub message: String,
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for LowerError {}

/// Applies a `Transform3D` (child-to-parent placement) to a local F-Rep `Tree`
/// using inverse affine domain remapping (`T^-1 * p`).
pub fn apply_transform(tree: Tree, transform: &Transform3D) -> Tree {
    if transform.is_identity() {
        return tree;
    }
    let inv = transform.inverse_matrix();
    let affine = Affine3::from_matrix_unchecked(inv);
    let remapped = tree.remap_affine(affine);
    let s = transform.min_abs_scale();
    if (s - 1.0).abs() > 1e-5 {
        remapped * s
    } else {
        remapped
    }
}

/// Lowers a `Volume`'s expression and places it into its parent's local coordinate frame.
pub fn lower_volume_in_parent(volume: &Volume) -> Result<Tree, LowerError> {
    let local = lower_expr(&volume.expr)?;
    Ok(apply_transform(local, &volume.transform))
}

/// Lowers a `FrepExpr` AST into a Fidget `Tree`.
pub fn lower_expr(expr: &FrepExpr) -> Result<Tree, LowerError> {
    let (x, y, z) = Tree::axes();

    match expr {
        // --- Primitives ---
        FrepExpr::Sphere { radius } => {
            let r = radius.abs().max(1e-5);
            Ok((x.square() + y.square() + z.square()).sqrt() - r)
        }
        FrepExpr::Box { size } => {
            let hx = (size[0].abs() * 0.5).max(1e-5);
            let hy = (size[1].abs() * 0.5).max(1e-5);
            let hz = (size[2].abs() * 0.5).max(1e-5);
            let qx = x.abs() - hx;
            let qy = y.abs() - hy;
            let qz = z.abs() - hz;
            // Exact Euclidean box SDF: length(max(q, 0)) + min(max(qx, qy, qz), 0)
            let outside = (qx.max(0.0).square() + qy.max(0.0).square() + qz.max(0.0).square()).sqrt();
            let inside = qx.max(qy.max(qz)).min(0.0);
            Ok(outside + inside)
        }
        FrepExpr::Cylinder { radius, height } => {
            let r = radius.abs().max(1e-5);
            let hh = (height.abs() * 0.5).max(1e-5);
            let dx = (x.square() + y.square()).sqrt() - r;
            let dz = z.abs() - hh;
            let outside = (dx.max(0.0).square() + dz.max(0.0).square()).sqrt();
            let inside = dx.max(dz).min(0.0);
            Ok(outside + inside)
        }
        FrepExpr::Cone {
            r_bottom,
            r_top,
            height,
        } => {
            let h = height.abs().max(1e-5);
            let hh = h * 0.5;
            let rb = r_bottom.abs().max(1e-5);
            let rt = r_top.abs().max(0.0);
            // Tapered cylinder / frustum along Z in [-hh, hh]
            let r_xy = (x.square() + y.square()).sqrt();
            let t = ((z.clone() + hh) / h).max(0.0).min(1.0);
            let r_at_z = Tree::constant(rb) + t * (rt - rb);
            // Normalize slope for accurate distance
            let slope_len = (h * h + (rb - rt) * (rb - rt)).sqrt();
            let side = (r_xy - r_at_z) * (h / slope_len);
            let caps = z.abs() - hh;
            Ok(side.max(caps))
        }
        FrepExpr::Torus { major_r, minor_r } => {
            let r1 = major_r.abs().max(1e-5);
            let r2 = minor_r.abs().max(1e-5);
            let q = (x.square() + y.square()).sqrt() - r1;
            Ok((q.square() + z.square()).sqrt() - r2)
        }
        FrepExpr::HalfSpace { normal, offset } => {
            let n = Vector3::from(*normal);
            let len = n.norm();
            let u = if len > 1e-6 { n / len } else { Vector3::z() };
            Ok(x * u.x + y * u.y + z * u.z - *offset)
        }

        // --- CSG Booleans ---
        FrepExpr::Union(items) => {
            if items.is_empty() {
                return Ok(Tree::constant(1e6));
            }
            let mut acc = lower_expr(&items[0])?;
            for item in &items[1..] {
                acc = acc.min(lower_expr(item)?);
            }
            Ok(acc)
        }
        FrepExpr::Intersection(items) => {
            if items.is_empty() {
                return Ok(Tree::constant(1e6));
            }
            let mut acc = lower_expr(&items[0])?;
            for item in &items[1..] {
                acc = acc.max(lower_expr(item)?);
            }
            Ok(acc)
        }
        FrepExpr::Difference { a, b } => {
            let ta = lower_expr(a)?;
            let tb = lower_expr(b)?;
            Ok(ta.max(-tb))
        }
        FrepExpr::SmoothUnion { a, b, k } => {
            let ta = lower_expr(a)?;
            let tb = lower_expr(b)?;
            Ok(smooth_min(ta, tb, *k))
        }
        FrepExpr::SmoothDifference { a, b, k } => {
            let ta = lower_expr(a)?;
            let tb = lower_expr(b)?;
            Ok(-smooth_min(-ta, tb, *k))
        }
        FrepExpr::SmoothIntersection { a, b, k } => {
            let ta = lower_expr(a)?;
            let tb = lower_expr(b)?;
            Ok(-smooth_min(-ta, -tb, *k))
        }
        FrepExpr::Complement(inner) => Ok(-lower_expr(inner)?),

        // --- Antimony-style Transforms & Modifiers ---
        FrepExpr::Translate { child, offset } => {
            let c = lower_expr(child)?;
            let inv = Matrix4::new_translation(&(-Vector3::from(*offset)));
            Ok(c.remap_affine(Affine3::from_matrix_unchecked(inv)))
        }
        FrepExpr::Rotate { child, euler_deg } => {
            let c = lower_expr(child)?;
            let inv_r = Rotation3::from_euler_angles(
                euler_deg[0].to_radians(),
                euler_deg[1].to_radians(),
                euler_deg[2].to_radians(),
            )
            .transpose()
            .to_homogeneous();
            Ok(c.remap_affine(Affine3::from_matrix_unchecked(inv_r)))
        }
        FrepExpr::Scale { child, factor } => {
            let c = lower_expr(child)?;
            let sx = if factor[0].abs() < 1e-4 { 1e-4 } else { factor[0] };
            let sy = if factor[1].abs() < 1e-4 { 1e-4 } else { factor[1] };
            let sz = if factor[2].abs() < 1e-4 { 1e-4 } else { factor[2] };
            let inv_s = Matrix4::new_nonuniform_scaling(&Vector3::new(1.0 / sx, 1.0 / sy, 1.0 / sz));
            let s_min = sx.abs().min(sy.abs()).min(sz.abs());
            Ok(c.remap_affine(Affine3::from_matrix_unchecked(inv_s)) * s_min)
        }
        FrepExpr::Shell { child, thickness } => {
            let c = lower_expr(child)?;
            let t = thickness.abs().max(1e-4);
            // Inward shell preserving outer boundary at f = 0: max(f, -(f + t))
            Ok(c.clone().max(-(c + t)))
        }
        FrepExpr::Offset { child, distance } => {
            let c = lower_expr(child)?;
            Ok(c - *distance)
        }
        FrepExpr::Mirror { child, axis } => {
            let c = lower_expr(child)?;
            let mirrored = match axis {
                Axis::X => c.remap_xyz(-x, y, z),
                Axis::Y => c.remap_xyz(x, -y, z),
                Axis::Z => c.remap_xyz(x, y, -z),
            };
            Ok(c.min(mirrored))
        }
        FrepExpr::Twist { child, rate, axis } => {
            let c = lower_expr(child)?;
            let k = *rate;
            match axis {
                Axis::Z => {
                    let angle = z.clone() * k;
                    let ca = angle.cos();
                    let sa = angle.sin();
                    let nx = x.clone() * ca.clone() + y.clone() * sa.clone();
                    let ny = -x * sa + y * ca;
                    Ok(c.remap_xyz(nx, ny, z))
                }
                Axis::Y => {
                    let angle = y.clone() * k;
                    let ca = angle.cos();
                    let sa = angle.sin();
                    let nx = x.clone() * ca.clone() + z.clone() * sa.clone();
                    let nz = -x * sa + z * ca;
                    Ok(c.remap_xyz(nx, y, nz))
                }
                Axis::X => {
                    let angle = x.clone() * k;
                    let ca = angle.cos();
                    let sa = angle.sin();
                    let ny = y.clone() * ca.clone() + z.clone() * sa.clone();
                    let nz = -y * sa + z * ca;
                    Ok(c.remap_xyz(x, ny, nz))
                }
            }
        }
        FrepExpr::Taper { child, rate, axis } => {
            let c = lower_expr(child)?;
            let k = *rate;
            match axis {
                Axis::Z => {
                    let s = (Tree::constant(1.0) + z.clone() * k).max(0.05);
                    Ok(c.remap_xyz(x / s.clone(), y / s, z))
                }
                Axis::Y => {
                    let s = (Tree::constant(1.0) + y.clone() * k).max(0.05);
                    Ok(c.remap_xyz(x / s.clone(), y, z / s))
                }
                Axis::X => {
                    let s = (Tree::constant(1.0) + x.clone() * k).max(0.05);
                    Ok(c.remap_xyz(x, y / s.clone(), z / s))
                }
            }
        }

        // --- Antimony-style Patterning & Arrays ---
        FrepExpr::ArrayLinear {
            child,
            count,
            spacing,
            centered,
        } => {
            let c = lower_expr(child)?;
            let rx = repeat_axis(x, count[0].max(1), spacing[0], *centered);
            let ry = repeat_axis(y, count[1].max(1), spacing[1], *centered);
            let rz = repeat_axis(z, count[2].max(1), spacing[2], *centered);
            Ok(c.remap_xyz(rx, ry, rz))
        }
        FrepExpr::ArrayPolar {
            child,
            count,
            radius_offset,
            axis,
        } => {
            let c = lower_expr(child)?;
            let n = (*count).max(1);
            let ro = *radius_offset;
            if n == 1 {
                if ro.abs() < 1e-5 {
                    return Ok(c);
                }
                return match axis {
                    Axis::Z | Axis::Y => Ok(c.remap_xyz(x - ro, y, z)),
                    Axis::X => Ok(c.remap_xyz(x, y - ro, z)),
                };
            }
            let sector = std::f32::consts::TAU / (n as f32);
            let half_sector = sector * 0.5;
            match axis {
                Axis::Z => {
                    let r = (x.clone().square() + y.clone().square()).sqrt();
                    let theta = y.atan2(x);
                    let folded = (theta + half_sector).modulo(sector) - half_sector;
                    let nx = r.clone() * folded.cos() - ro;
                    let ny = r * folded.sin();
                    Ok(c.remap_xyz(nx, ny, z))
                }
                Axis::Y => {
                    let r = (x.clone().square() + z.clone().square()).sqrt();
                    let theta = z.atan2(x);
                    let folded = (theta + half_sector).modulo(sector) - half_sector;
                    let nx = r.clone() * folded.cos() - ro;
                    let nz = r * folded.sin();
                    Ok(c.remap_xyz(nx, y, nz))
                }
                Axis::X => {
                    let r = (y.clone().square() + z.clone().square()).sqrt();
                    let theta = z.atan2(y);
                    let folded = (theta + half_sector).modulo(sector) - half_sector;
                    let ny = r.clone() * folded.cos() - ro;
                    let nz = r * folded.sin();
                    Ok(c.remap_xyz(x, ny, nz))
                }
            }
        }

        // --- Custom Rhai Script ---
        FrepExpr::RhaiScript { code } => {
            let engine = fidget::rhai::engine();
            engine.eval(code).map_err(|e| LowerError {
                message: format!("Rhai script error: {e}"),
            })
        }
    }
}

fn smooth_min(a: Tree, b: Tree, k: f32) -> Tree {
    let k = k.abs();
    if k < 1e-5 {
        return a.min(b);
    }
    let h = (Tree::constant(k) - (a.clone() - b.clone()).abs()).max(0.0) / k;
    a.min(b) - h.square() * (k * 0.25)
}

fn repeat_axis(coord: Tree, count: u32, spacing: f32, centered: bool) -> Tree {
    if count <= 1 || spacing.abs() < 1e-5 {
        return coord;
    }
    let s = spacing.abs();
    let shifted = if centered {
        coord + s * ((count - 1) as f32) * 0.5
    } else {
        coord
    };
    let max_idx = (count - 1) as f32;
    let idx = (shifted.clone() / s).round().max(0.0).min(max_idx);
    shifted - idx * s
}
