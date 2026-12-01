use fidget::context::Tree;
use fidget::eval::{Function, TracingEvaluator};
use fidget::shape::ShapeTape;
use fidget::types::Interval;
use uuid::Uuid;

use crate::eval::{DefaultFunction, DefaultShape, lower_expr, lower_volume_in_parent};
use crate::model::Volume;

/// Result of Geant4-style overlap & containment verification at a single hierarchy level.
#[derive(Debug, Clone, Default)]
pub struct ClashReport {
    /// Pairs of direct sibling children `(child_a, child_b)` that overlap in 3D space.
    pub sibling_overlaps: Vec<(Uuid, Uuid)>,
    /// Direct children that protrude outside their parent container.
    pub parent_protrusions: Vec<Uuid>,
    /// Combined F-Rep of all sibling overlap volumes (negative strictly inside clash regions).
    pub combined_overlap_tree: Option<Tree>,
    /// Combined F-Rep of all parent protrusion volumes (negative strictly inside protrusion regions).
    pub combined_protrusion_tree: Option<Tree>,
    /// Non-fatal lowering errors encountered while checking this level.
    pub errors: Vec<(Uuid, String)>,
}

impl ClashReport {
    pub fn has_clashes(&self) -> bool {
        !self.sibling_overlaps.is_empty() || !self.parent_protrusions.is_empty()
    }

    pub fn has_overlap(&self, id: Uuid) -> bool {
        self.sibling_overlaps.iter().any(|(a, b)| *a == id || *b == id)
    }

    pub fn has_protrusion(&self, id: Uuid) -> bool {
        self.parent_protrusions.contains(&id)
    }
}

/// Evaluates Geant4-style clashes for all visible direct children of `parent` inside `parent`'s
/// local coordinate frame.
///
/// - `bounds_half_extent`: half-width of the cubic search domain `[-B, B]^3` in `parent`'s frame.
/// - `epsilon`: positive tolerance so exact shared boundaries (`f_a == 0` and `f_b == 0`) do not
///   trigger false-positive clashes.
pub fn detect_level_clashes(
    parent: &Volume,
    bounds_half_extent: f32,
    epsilon: f32,
    max_depth: u8,
) -> ClashReport {
    let mut report = ClashReport::default();
    let eps = epsilon.abs().max(1e-6);

    let parent_tree = match lower_expr(&parent.expr) {
        Ok(t) => t,
        Err(e) => {
            report.errors.push((parent.id, e.message));
            return report;
        }
    };

    let mut lowered_children: Vec<(Uuid, Tree)> = Vec::new();
    for child in &parent.children {
        if !child.visible {
            continue;
        }
        match lower_volume_in_parent(child) {
            Ok(t) => lowered_children.push((child.id, t)),
            Err(e) => report.errors.push((child.id, e.message)),
        }
    }

    // 1. Check child-outside-parent protrusions: max(C_i + eps, -P + eps) < 0
    let mut protrusion_trees: Vec<Tree> = Vec::new();
    let neg_parent_eps = (-parent_tree) + eps;
    for (cid, ctree) in &lowered_children {
        let prot = (ctree.clone() + eps).max(neg_parent_eps.clone());
        if has_negative_region(&prot, bounds_half_extent, max_depth) {
            report.parent_protrusions.push(*cid);
            protrusion_trees.push(prot);
        }
    }

    // 2. Check pairwise sibling overlaps: max(C_i + eps, C_j + eps) < 0
    let mut overlap_trees: Vec<Tree> = Vec::new();
    for i in 0..lowered_children.len() {
        for j in (i + 1)..lowered_children.len() {
            let (id_a, tree_a) = &lowered_children[i];
            let (id_b, tree_b) = &lowered_children[j];
            let overlap = (tree_a.clone() + eps).max(tree_b.clone() + eps);
            if has_negative_region(&overlap, bounds_half_extent, max_depth) {
                report.sibling_overlaps.push((*id_a, *id_b));
                overlap_trees.push(overlap);
            }
        }
    }

    if !overlap_trees.is_empty() {
        let mut acc = overlap_trees[0].clone();
        for t in &overlap_trees[1..] {
            acc = acc.min(t.clone());
        }
        report.combined_overlap_tree = Some(acc);
    }

    if !protrusion_trees.is_empty() {
        let mut acc = protrusion_trees[0].clone();
        for t in &protrusion_trees[1..] {
            acc = acc.min(t.clone());
        }
        report.combined_protrusion_tree = Some(acc);
    }

    report
}

/// Uses Fidget's interval arithmetic + adaptive octree subdivision to determine whether
/// `tree(x, y, z) < 0` anywhere inside `[-extent, extent]^3`.
pub fn has_negative_region(tree: &Tree, extent: f32, max_depth: u8) -> bool {
    let shape = DefaultShape::from(tree.clone());

    let mut i_eval = DefaultShape::new_interval_eval();
    let i_tape = shape.interval_tape(Default::default());

    let mut p_eval = DefaultShape::new_point_eval();
    let p_tape = shape.point_tape(Default::default());

    let root = [
        Interval::new(-extent, extent),
        Interval::new(-extent, extent),
        Interval::new(-extent, extent),
    ];

    subdivide_check(&mut i_eval, &i_tape, &mut p_eval, &p_tape, root, 0, max_depth)
}

fn subdivide_check(
    i_eval: &mut fidget::shape::ShapeTracingEval<
        <DefaultFunction as Function>::IntervalEval,
    >,
    i_tape: &ShapeTape<<<DefaultFunction as Function>::IntervalEval as TracingEvaluator>::Tape>,
    p_eval: &mut fidget::shape::ShapeTracingEval<
        <DefaultFunction as Function>::PointEval,
    >,
    p_tape: &ShapeTape<<<DefaultFunction as Function>::PointEval as TracingEvaluator>::Tape>,
    cell: [Interval; 3],
    depth: u8,
    max_depth: u8,
) -> bool {
    let (val, _) = match i_eval.eval(i_tape, cell[0], cell[1], cell[2]) {
        Ok(v) => v,
        Err(_) => return false,
    };

    // Entire cell is strictly positive (provably outside)
    if val.lower() >= 0.0 {
        return false;
    }
    // Entire cell is strictly negative (provably inside -> clash!)
    if val.upper() < 0.0 {
        return true;
    }

    // Quick center-point witness check before subdividing
    let cx = 0.5 * (cell[0].lower() + cell[0].upper());
    let cy = 0.5 * (cell[1].lower() + cell[1].upper());
    let cz = 0.5 * (cell[2].lower() + cell[2].upper());
    if let Ok((pv, _)) = p_eval.eval(p_tape, cx, cy, cz) {
        if pv < 0.0 {
            return true;
        }
    }

    if depth >= max_depth {
        // Sample 8 corners at leaf to catch thin features
        for &x in &[cell[0].lower(), cell[0].upper()] {
            for &y in &[cell[1].lower(), cell[1].upper()] {
                for &z in &[cell[2].lower(), cell[2].upper()] {
                    if let Ok((pv, _)) = p_eval.eval(p_tape, x, y, z) {
                        if pv < 0.0 {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }

    let xs = [Interval::new(cell[0].lower(), cx), Interval::new(cx, cell[0].upper())];
    let ys = [Interval::new(cell[1].lower(), cy), Interval::new(cy, cell[1].upper())];
    let zs = [Interval::new(cell[2].lower(), cz), Interval::new(cz, cell[2].upper())];

    for ix in xs {
        for iy in ys {
            for iz in zs {
                if subdivide_check(i_eval, i_tape, p_eval, p_tape, [ix, iy, iz], depth + 1, max_depth) {
                    return true;
                }
            }
        }
    }
    false
}
