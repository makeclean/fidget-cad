use std::collections::HashMap;
use std::fs;
use std::path::Path;

use fidget::context::{Context, Node, Op, Tree};
use fidget::var::Var;
use nalgebra::{Affine3, Matrix4};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::eval::lower_expr;
use crate::model::{Assembly, Material, Volume};

/// A single deduplicated mathematical operation in the flat topological DAG table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DagOp {
    VarX,
    VarY,
    VarZ,
    VarOther(String),
    Const(f32),
    Unary { op: String, arg: usize },
    Binary { op: String, lhs: usize, rhs: usize },
}

/// Entry mapping a CAD volume to its root node index in `DagExport::nodes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DagVolumeRoot {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub material: Material,
    pub root_node: usize,
}

/// Layer 2 serialization format: a canonical, deduplicated Fidget `Context` DAG
/// containing all volumes in an assembly in world coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DagExport {
    pub format_version: u32,
    pub assembly_name: String,
    pub nodes: Vec<DagOp>,
    pub volumes: Vec<DagVolumeRoot>,
}

/// Lowers every volume in `assembly` into world space, imports them into a single
/// shared `fidget::context::Context` for hash-consing deduplication, and emits a
/// compact topologically-sorted `DagExport`.
pub fn export_assembly_dag(assembly: &Assembly) -> Result<DagExport, String> {
    let mut ctx = Context::new();
    let mut roots: Vec<(Uuid, Option<Uuid>, String, Material, Node)> = Vec::new();

    collect_volume_nodes(
        &assembly.world,
        None,
        Matrix4::identity(),
        &mut ctx,
        &mut roots,
    )?;

    let mut node_to_idx: HashMap<Node, usize> = HashMap::new();
    let mut dag_nodes: Vec<DagOp> = Vec::new();
    let mut volumes: Vec<DagVolumeRoot> = Vec::with_capacity(roots.len());

    for (id, parent_id, name, material, root_node) in roots {
        let root_idx = emit_topo(&ctx, root_node, &mut node_to_idx, &mut dag_nodes)?;
        volumes.push(DagVolumeRoot {
            id,
            parent_id,
            name,
            material,
            root_node: root_idx,
        });
    }

    Ok(DagExport {
        format_version: 1,
        assembly_name: assembly.name.clone(),
        nodes: dag_nodes,
        volumes,
    })
}

pub fn write_dag_json(dag: &DagExport, path: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(dag)
        .map_err(|e| format!("Failed to serialize DAG JSON: {e}"))?;
    fs::write(path, text).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

fn collect_volume_nodes(
    vol: &Volume,
    parent_id: Option<Uuid>,
    parent_world_from_local: Matrix4<f32>,
    ctx: &mut Context,
    out: &mut Vec<(Uuid, Option<Uuid>, String, Material, Node)>,
) -> Result<(), String> {
    let world_from_local = parent_world_from_local * vol.transform.matrix();
    let local_tree = lower_expr(&vol.expr).map_err(|e| format!("{}: {}", vol.name, e))?;

    let world_tree: Tree = if world_from_local == Matrix4::identity() {
        local_tree
    } else {
        let inv = world_from_local
            .try_inverse()
            .unwrap_or_else(Matrix4::identity);
        local_tree.remap_affine(Affine3::from_matrix_unchecked(inv))
    };

    let node = ctx.import(&world_tree);
    out.push((
        vol.id,
        parent_id,
        vol.name.clone(),
        vol.material.clone(),
        node,
    ));

    for child in &vol.children {
        collect_volume_nodes(child, Some(vol.id), world_from_local, ctx, out)?;
    }
    Ok(())
}

fn emit_topo(
    ctx: &Context,
    node: Node,
    node_to_idx: &mut HashMap<Node, usize>,
    out: &mut Vec<DagOp>,
) -> Result<usize, String> {
    if let Some(&idx) = node_to_idx.get(&node) {
        return Ok(idx);
    }

    let op = ctx
        .get_op(node)
        .ok_or_else(|| format!("Invalid Fidget context node {:?}", node))?;

    let dag_op = match op {
        Op::Input(v) => {
            if *v == Var::X {
                DagOp::VarX
            } else if *v == Var::Y {
                DagOp::VarY
            } else if *v == Var::Z {
                DagOp::VarZ
            } else {
                DagOp::VarOther(format!("{v:?}"))
            }
        }
        Op::Const(c) => DagOp::Const(c.0),
        Op::Unary(u, a) => {
            let arg = emit_topo(ctx, *a, node_to_idx, out)?;
            DagOp::Unary {
                op: format!("{u:?}"),
                arg,
            }
        }
        Op::Binary(b, a, c) => {
            let lhs = emit_topo(ctx, *a, node_to_idx, out)?;
            let rhs = emit_topo(ctx, *c, node_to_idx, out)?;
            DagOp::Binary {
                op: format!("{b:?}"),
                lhs,
                rhs,
            }
        }
    };

    let idx = out.len();
    out.push(dag_op);
    node_to_idx.insert(node, idx);
    Ok(idx)
}
