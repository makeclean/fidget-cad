use fidget::context::Context;
use fidget::render::CancelToken;

use fidget_cad::eval::{detect_level_clashes, lower_expr, lower_volume_in_parent};
use fidget_cad::io::{export_assembly_dag, export_volume_stl, load_assembly, save_assembly};
use fidget_cad::model::{Axis, FrepExpr, Material, Volume, presets};
use fidget_cad::render::compositor::{
    RenderLayer, RenderScene, SlicePlane, ViewOptions, default_view, render_scene_rgba,
};

fn eval_point(expr: &FrepExpr, x: f32, y: f32, z: f32) -> f32 {
    let tree = lower_expr(expr).expect("lowering should succeed");
    let mut ctx = Context::new();
    let node = ctx.import(&tree);
    ctx.eval_xyz(node, x, y, z).expect("eval_xyz should succeed")
}

#[test]
fn test_frep_lowering_primitives_and_antimony_ops() {
    // Sphere r = 3.0
    let s = FrepExpr::Sphere { radius: 3.0 };
    assert!(eval_point(&s, 0.0, 0.0, 0.0) < -2.9);
    assert!((eval_point(&s, 3.0, 0.0, 0.0)).abs() < 1e-4);
    assert!(eval_point(&s, 4.0, 0.0, 0.0) > 0.9);

    // Box 4x4x4
    let b = FrepExpr::Box {
        size: [4.0, 4.0, 4.0],
    };
    assert!(eval_point(&b, 0.0, 0.0, 0.0) < -1.9);
    assert!(eval_point(&b, 2.5, 0.0, 0.0) > 0.4);

    // Shell (hollow sphere r=3, thickness=0.5 -> solid in r in [2.5, 3.0])
    let shell = FrepExpr::Shell {
        child: Box::new(FrepExpr::Sphere { radius: 3.0 }),
        thickness: 0.5,
    };
    assert!(eval_point(&shell, 0.0, 0.0, 0.0) > 0.0, "center must be hollow");
    assert!(eval_point(&shell, 2.75, 0.0, 0.0) < 0.0, "wall must be solid");
    assert!(eval_point(&shell, 3.5, 0.0, 0.0) > 0.0, "outside must be empty");

    // Antimony Linear Array: 3 spheres along X at -3, 0, +3
    let lin = FrepExpr::ArrayLinear {
        child: Box::new(FrepExpr::Sphere { radius: 0.8 }),
        count: [3, 1, 1],
        spacing: [3.0, 3.0, 3.0],
        centered: true,
    };
    assert!(eval_point(&lin, -3.0, 0.0, 0.0) < 0.0);
    assert!(eval_point(&lin, 0.0, 0.0, 0.0) < 0.0);
    assert!(eval_point(&lin, 3.0, 0.0, 0.0) < 0.0);
    assert!(eval_point(&lin, 1.5, 0.0, 0.0) > 0.0);
    assert!(eval_point(&lin, 6.0, 0.0, 0.0) > 0.0, "array must be finite");

    // Antimony Polar Array: 4 spheres around Z at radius 4 (via nested Translate)
    let polar = FrepExpr::ArrayPolar {
        child: Box::new(FrepExpr::Translate {
            child: Box::new(FrepExpr::Sphere { radius: 0.7 }),
            offset: [4.0, 0.0, 0.0],
        }),
        count: 4,
        radius_offset: 0.0,
        axis: Axis::Z,
    };
    assert!(eval_point(&polar, 4.0, 0.0, 0.0) < 0.0);
    assert!(eval_point(&polar, 0.0, 4.0, 0.0) < 0.0);
    assert!(eval_point(&polar, -4.0, 0.0, 0.0) < 0.0);
    assert!(eval_point(&polar, 0.0, -4.0, 0.0) < 0.0);
    assert!(eval_point(&polar, 2.8, 2.8, 0.0) > 0.0);

    // Antimony Polar Array with built-in radius_offset: 6 spheres of r=0.3 at radius 4.0
    let polar_direct = FrepExpr::ArrayPolar {
        child: Box::new(FrepExpr::Sphere { radius: 0.3 }),
        count: 6,
        radius_offset: 4.0,
        axis: Axis::Z,
    };
    for k in 0..6 {
        let angle = (k as f32) * std::f32::consts::TAU / 6.0;
        let px = 4.0 * angle.cos();
        let py = 4.0 * angle.sin();
        assert!(
            eval_point(&polar_direct, px, py, 0.0) < -0.25,
            "Copy {k} at ({px}, {py}, 0) should be strictly inside sphere"
        );
    }
    assert!(eval_point(&polar_direct, 0.0, 0.0, 0.0) > 3.5);

    // Rhai script custom F-Rep
    let rhai = FrepExpr::RhaiScript {
        code: "sqrt(x*x + y*y + z*z) - 2.0".to_string(),
    };
    assert!(eval_point(&rhai, 0.0, 0.0, 0.0) < -1.9);
    assert!(eval_point(&rhai, 3.0, 0.0, 0.0) > 0.9);
}

#[test]
fn test_nested_spheres_shared_boundary_no_false_positive() {
    let mut asm = presets::nested_spheres_preset();
    let mother = &asm.world.children[0];

    // Exact shared boundary at r=5.0 (core vs outer shell) and r=8.0 (outer shell vs mother)
    let report = detect_level_clashes(mother, 10.0, 1e-3, 5);
    assert!(
        !report.has_clashes(),
        "Exact shared boundaries should not false-positive: overlaps={:?}, protrusions={:?}",
        report.sibling_overlaps,
        report.parent_protrusions
    );

    // Now expand inner core radius from 5.0 -> 5.25 so it genuinely overlaps the outer shell
    let mother_mut = &mut asm.world.children[0];
    let core = mother_mut
        .children
        .iter_mut()
        .find(|c| c.name.contains("Core"))
        .unwrap();
    core.expr = FrepExpr::Sphere { radius: 5.25 };

    let report2 = detect_level_clashes(&asm.world.children[0], 10.0, 1e-3, 5);
    assert_eq!(
        report2.sibling_overlaps.len(),
        1,
        "Expanding core into outer shell must trigger sibling overlap"
    );
    assert!(report2.combined_overlap_tree.is_some());
}

#[test]
fn test_geant4_sibling_overlap_and_parent_protrusion() {
    let c1 = Volume::new(
        "Box A",
        FrepExpr::Box {
            size: [3.0, 3.0, 3.0],
        },
        Material::default(),
    )
    .with_translation(-2.0, 0.0, 0.0);

    let c2 = Volume::new(
        "Box B",
        FrepExpr::Box {
            size: [3.0, 3.0, 3.0],
        },
        Material::default(),
    )
    .with_translation(2.0, 0.0, 0.0);

    let mut mother = Volume::new(
        "Mother Box",
        FrepExpr::Box {
            size: [10.0, 10.0, 10.0],
        },
        Material::default(),
    )
    .with_child(c1)
    .with_child(c2);

    // Initially disjoint & contained
    let clean = detect_level_clashes(&mother, 8.0, 1e-3, 5);
    assert!(!clean.has_clashes());

    // Move Box B to x = 0.0 -> overlaps Box A
    mother.children[1].transform.translation = [0.0, 0.0, 0.0];
    let overlap = detect_level_clashes(&mother, 8.0, 1e-3, 5);
    assert_eq!(overlap.sibling_overlaps.len(), 1);
    assert!(overlap.parent_protrusions.is_empty());

    // Move Box B to x = 4.5 -> extends to x = 6.0 > mother half-width 5.0 (protrusion!)
    mother.children[1].transform.translation = [4.5, 0.0, 0.0];
    let prot = detect_level_clashes(&mother, 8.0, 1e-3, 5);
    assert!(prot.sibling_overlaps.is_empty());
    assert_eq!(prot.parent_protrusions, vec![mother.children[1].id]);
    assert!(prot.combined_protrusion_tree.is_some());
}

#[test]
fn test_project_serialization_roundtrip() {
    let dir = std::env::temp_dir().join("fidget_cad_test_io");
    let _ = std::fs::create_dir_all(&dir);

    for asm in [
        presets::nested_spheres_preset(),
        presets::geant4_detector_preset(),
        presets::antimony_patterns_preset(),
    ] {
        let json_path = dir.join("test.fcad.json");
        save_assembly(&asm, &json_path).expect("save json");
        let loaded_json = load_assembly(&json_path).expect("load json");
        assert_eq!(asm, loaded_json);

        let ron_path = dir.join("test.fcad.ron");
        save_assembly(&asm, &ron_path).expect("save ron");
        let loaded_ron = load_assembly(&ron_path).expect("load ron");
        assert_eq!(asm, loaded_ron);
    }
}

#[test]
fn test_dag_export_deduplication() {
    let asm = presets::nested_spheres_preset();
    let dag = export_assembly_dag(&asm).expect("DAG export should succeed");
    assert_eq!(dag.volumes.len(), 4); // World + Mother + Shell + Core
    // Shared subexpressions (x^2 + y^2 + z^2, sqrt, radius 5.0 and 8.0) are deduplicated
    // across Mother Sphere, Outer Shell, and Inner Core!
    assert!(
        dag.nodes.len() < 45,
        "Expected compact deduplicated DAG, got {} nodes",
        dag.nodes.len()
    );
}

#[test]
fn test_stl_mesh_export() {
    let dir = std::env::temp_dir().join("fidget_cad_test_stl");
    let _ = std::fs::create_dir_all(&dir);
    let stl_path = dir.join("nested_shell.stl");

    let asm = presets::nested_spheres_preset();
    let shell = &asm.world.children[0].children[0];
    let tri_count = export_volume_stl(shell, 10.0, 4, &stl_path).expect("STL export");
    assert!(tri_count > 100, "Expected non-trivial triangle mesh, got {tri_count}");
    assert!(std::fs::metadata(&stl_path).unwrap().len() > 84);
}

#[test]
fn test_multi_layer_raster_compositor() {
    let asm = presets::nested_spheres_preset();
    let mother = &asm.world.children[0];
    let parent_tree = lower_expr(&mother.expr).unwrap();
    let child_layers: Vec<RenderLayer> = mother
        .children
        .iter()
        .enumerate()
        .map(|(i, c)| RenderLayer {
            tree: lower_volume_in_parent(c).unwrap(),
            color: [c.material.color[0], c.material.color[1], c.material.color[2]],
            opacity: 1.0,
            is_selected: i == 0,
        })
        .collect();

    let scene = RenderScene {
        view: default_view(10.0),
        width: 96,
        height: 96,
        slice: SlicePlane {
            enabled: true,
            axis: Axis::Y,
            position: 0.0,
            flip: false,
        },
        options: ViewOptions::default(),
        parent_layer: Some(RenderLayer {
            tree: parent_tree,
            color: [0.3, 0.8, 0.7],
            opacity: 0.3,
            is_selected: false,
        }),
        child_layers,
        overlap_tree: None,
        protrusion_tree: None,
    };

    let cancel = CancelToken::new();
    let rgba = render_scene_rgba(&scene, &cancel).expect("render should succeed");
    assert_eq!(rgba.len(), 96 * 96 * 4);
    // Verify the image is non-uniform (actual geometry rendered)
    let first_px = &rgba[0..4];
    assert!(rgba.chunks_exact(4).any(|px| px != first_px));
}
