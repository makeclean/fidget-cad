use eframe::egui;
use uuid::Uuid;

use crate::eval::ClashReport;
use crate::model::{Assembly, Axis, FrepExpr, Transform3D, Volume};

/// Renders the right-hand Volume Inspector, F-Rep Expression Tree builder, and Clash Report.
/// Returns `true` if any parameter was edited.
pub fn show_inspector_panel(
    ui: &mut egui::Ui,
    assembly: &mut Assembly,
    selected_id: Uuid,
    active_parent_id: Uuid,
    clash_report: &ClashReport,
) -> bool {
    let mut changed = false;

    ui.heading("Inspector");
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("inspector_scroll")
        .show(ui, |ui| {
            if let Some(vol) = assembly.world.find_mut(selected_id) {
                changed |= show_volume_properties(ui, vol);
                ui.add_space(6.0);
                ui.separator();
                ui.label(egui::RichText::new("F-Rep Geometry Tree").strong());
                ui.add_space(4.0);
                let mut depth_id = 0usize;
                changed |= show_frep_editor(ui, &mut vol.expr, &mut depth_id);
            } else {
                ui.label("Select a volume in the hierarchy.");
            }

            ui.add_space(10.0);
            ui.separator();
            changed |= show_clash_section(ui, assembly, active_parent_id, clash_report);
        });

    changed
}

fn show_volume_properties(ui: &mut egui::Ui, vol: &mut Volume) -> bool {
    let mut changed = false;

    egui::Grid::new("vol_meta_grid")
        .num_columns(2)
        .spacing([8.0, 4.0])
        .show(ui, |ui| {
            ui.label("Name:");
            if ui.text_edit_singleline(&mut vol.name).changed() {
                changed = true;
            }
            ui.end_row();

            ui.label("Material:");
            ui.horizontal(|ui| {
                if ui.text_edit_singleline(&mut vol.material.name).changed() {
                    changed = true;
                }
                let mut rgb = [
                    vol.material.color[0],
                    vol.material.color[1],
                    vol.material.color[2],
                ];
                if ui.color_edit_button_rgb(&mut rgb).changed() {
                    vol.material.color[0] = rgb[0];
                    vol.material.color[1] = rgb[1];
                    vol.material.color[2] = rgb[2];
                    changed = true;
                }
            });
            ui.end_row();
        });

    ui.add_space(4.0);
    egui::CollapsingHeader::new("Local Placement (in Parent)")
        .default_open(true)
        .show(ui, |ui| {
            changed |= drag_vec3(ui, "Translate", &mut vol.transform.translation, 0.05);
            changed |= drag_vec3(ui, "Rotate (°)", &mut vol.transform.rotation_deg, 1.0);
            changed |= drag_vec3(ui, "Scale", &mut vol.transform.scale, 0.02);
            if ui.small_button("Reset Transform").clicked() {
                vol.transform = Transform3D::default();
                changed = true;
            }
        });

    changed
}

fn show_frep_editor(ui: &mut egui::Ui, expr: &mut FrepExpr, id_counter: &mut usize) -> bool {
    let mut changed = false;
    let node_id = *id_counter;
    *id_counter += 1;

    egui::Frame::group(ui.style())
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(expr.kind_name()).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Wrap current node in an Antimony / CSG modifier
                    ui.menu_button("Wrap ▾", |ui| {
                        if ui.button("Shell (Hollow)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Shell {
                                child: Box::new(inner),
                                thickness: 0.5,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Offset (Dilate/Erode)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Offset {
                                child: Box::new(inner),
                                distance: 0.2,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Linear Array (Antimony)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::ArrayLinear {
                                child: Box::new(inner),
                                count: [3, 1, 1],
                                spacing: [2.5, 2.5, 2.5],
                                centered: true,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Polar Array (Antimony)").clicked() {
                            let inner = expr.clone();
                            let default_offset =
                                if matches!(inner, FrepExpr::Translate { .. }) {
                                    0.0
                                } else {
                                    3.0
                                };
                            *expr = FrepExpr::ArrayPolar {
                                child: Box::new(inner),
                                count: 6,
                                radius_offset: default_offset,
                                axis: Axis::Z,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Mirror (Symmetry)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Mirror {
                                child: Box::new(inner),
                                axis: Axis::X,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Twist").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Twist {
                                child: Box::new(inner),
                                rate: 0.25,
                                axis: Axis::Z,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Taper").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Taper {
                                child: Box::new(inner),
                                rate: 0.1,
                                axis: Axis::Z,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Translate").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Translate {
                                child: Box::new(inner),
                                offset: [2.0, 0.0, 0.0],
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Rotate").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Rotate {
                                child: Box::new(inner),
                                euler_deg: [0.0, 0.0, 45.0],
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Scale").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Scale {
                                child: Box::new(inner),
                                factor: [1.0, 1.0, 1.0],
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Difference (A \\ B)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Difference {
                                a: Box::new(inner),
                                b: Box::new(FrepExpr::Sphere { radius: 1.5 }),
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Union (A ∪ B)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Union(vec![
                                inner,
                                FrepExpr::Sphere { radius: 1.5 },
                            ]);
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Intersection (A ∩ B)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Intersection(vec![
                                inner,
                                FrepExpr::Box {
                                    size: [4.0, 4.0, 4.0],
                                },
                            ]);
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Smooth Union").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::SmoothUnion {
                                a: Box::new(inner),
                                b: Box::new(FrepExpr::Sphere { radius: 1.5 }),
                                k: 0.6,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Complement (-f)").clicked() {
                            let inner = expr.clone();
                            *expr = FrepExpr::Complement(Box::new(inner));
                            changed = true;
                            ui.close_menu();
                        }
                    });

                    // Replace node with a primitive or Rhai script
                    ui.menu_button("Type ▾", |ui| {
                        if ui.button("Sphere").clicked() {
                            *expr = FrepExpr::Sphere { radius: 2.0 };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Box").clicked() {
                            *expr = FrepExpr::Box {
                                size: [3.0, 3.0, 3.0],
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Cylinder").clicked() {
                            *expr = FrepExpr::Cylinder {
                                radius: 1.5,
                                height: 4.0,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Cone / Frustum").clicked() {
                            *expr = FrepExpr::Cone {
                                r_bottom: 2.0,
                                r_top: 0.5,
                                height: 4.0,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Torus").clicked() {
                            *expr = FrepExpr::Torus {
                                major_r: 2.5,
                                minor_r: 0.7,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        if ui.button("Half-Space").clicked() {
                            *expr = FrepExpr::HalfSpace {
                                normal: [0.0, 0.0, 1.0],
                                offset: 0.0,
                            };
                            changed = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Rhai Script (Custom F-Rep)").clicked() {
                            *expr = FrepExpr::RhaiScript {
                                code: "sqrt(x*x + y*y + z*z) - 2.0".to_string(),
                            };
                            changed = true;
                            ui.close_menu();
                        }
                    });
                });
            });

            // Parameters & children
            ui.push_id(node_id, |ui| match expr {
                FrepExpr::Sphere { radius } => {
                    changed |= drag_f32(ui, "Radius", radius, 0.05, 0.05..=50.0);
                }
                FrepExpr::Box { size } => {
                    changed |= drag_vec3(ui, "Size", size, 0.05);
                }
                FrepExpr::Cylinder { radius, height } => {
                    changed |= drag_f32(ui, "Radius", radius, 0.05, 0.05..=50.0);
                    changed |= drag_f32(ui, "Height", height, 0.05, 0.05..=100.0);
                }
                FrepExpr::Cone {
                    r_bottom,
                    r_top,
                    height,
                } => {
                    changed |= drag_f32(ui, "R Bottom", r_bottom, 0.05, 0.01..=50.0);
                    changed |= drag_f32(ui, "R Top", r_top, 0.05, 0.0..=50.0);
                    changed |= drag_f32(ui, "Height", height, 0.05, 0.05..=100.0);
                }
                FrepExpr::Torus { major_r, minor_r } => {
                    changed |= drag_f32(ui, "Major R", major_r, 0.05, 0.1..=50.0);
                    changed |= drag_f32(ui, "Minor R", minor_r, 0.02, 0.05..=25.0);
                }
                FrepExpr::HalfSpace { normal, offset } => {
                    changed |= drag_vec3(ui, "Normal", normal, 0.05);
                    changed |= drag_f32(ui, "Offset", offset, 0.05, -50.0..=50.0);
                }
                FrepExpr::Union(items) | FrepExpr::Intersection(items) => {
                    let mut remove_idx = None;
                    let num_items = items.len();
                    for (i, item) in items.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("Term {}:", i + 1));
                            if num_items > 1 && ui.small_button("×").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                        changed |= show_frep_editor(ui, item, id_counter);
                    }
                    if let Some(i) = remove_idx {
                        items.remove(i);
                        changed = true;
                    }
                    if ui.small_button("+ Add Term").clicked() {
                        items.push(FrepExpr::Sphere { radius: 1.5 });
                        changed = true;
                    }
                }
                FrepExpr::Difference { a, b } => {
                    ui.label("Base (A):");
                    changed |= show_frep_editor(ui, a, id_counter);
                    ui.label("Subtract (B):");
                    changed |= show_frep_editor(ui, b, id_counter);
                }
                FrepExpr::SmoothUnion { a, b, k }
                | FrepExpr::SmoothDifference { a, b, k }
                | FrepExpr::SmoothIntersection { a, b, k } => {
                    changed |= drag_f32(ui, "Blend k", k, 0.02, 0.0..=10.0);
                    ui.label("A:");
                    changed |= show_frep_editor(ui, a, id_counter);
                    ui.label("B:");
                    changed |= show_frep_editor(ui, b, id_counter);
                }
                FrepExpr::Complement(child) => {
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Translate { child, offset } => {
                    changed |= drag_vec3(ui, "Offset", offset, 0.05);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Rotate { child, euler_deg } => {
                    changed |= drag_vec3(ui, "Euler (°)", euler_deg, 1.0);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Scale { child, factor } => {
                    changed |= drag_vec3(ui, "Factor", factor, 0.02);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Shell { child, thickness } => {
                    changed |= drag_f32(ui, "Thickness", thickness, 0.02, 0.02..=20.0);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Offset { child, distance } => {
                    changed |= drag_f32(ui, "Distance", distance, 0.02, -10.0..=10.0);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Mirror { child, axis } => {
                    changed |= axis_selector(ui, "Mirror Axis", axis);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Twist { child, rate, axis } => {
                    changed |= axis_selector(ui, "Twist Axis", axis);
                    changed |= drag_f32(ui, "Rate (rad/u)", rate, 0.02, -5.0..=5.0);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::Taper { child, rate, axis } => {
                    changed |= axis_selector(ui, "Taper Axis", axis);
                    changed |= drag_f32(ui, "Rate", rate, 0.01, -1.0..=1.0);
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::ArrayLinear {
                    child,
                    count,
                    spacing,
                    centered,
                } => {
                    ui.horizontal(|ui| {
                        ui.label("Count:");
                        for c in count.iter_mut() {
                            changed |= ui
                                .add(egui::DragValue::new(c).range(1..=20).speed(0.1))
                                .changed();
                        }
                    });
                    changed |= drag_vec3(ui, "Spacing", spacing, 0.05);
                    changed |= ui.checkbox(centered, "Centered").changed();
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::ArrayPolar {
                    child,
                    count,
                    radius_offset,
                    axis,
                } => {
                    changed |= axis_selector(ui, "Polar Axis", axis);
                    ui.horizontal(|ui| {
                        ui.label("Count:");
                        changed |= ui
                            .add(egui::DragValue::new(count).range(1..=64).speed(0.1))
                            .changed();
                        ui.label("Radius:");
                        changed |= ui
                            .add(egui::DragValue::new(radius_offset).speed(0.05).range(-50.0..=50.0))
                            .on_hover_text("Radial distance of each copy from the polar axis")
                            .changed();
                    });
                    if radius_offset.abs() < 1e-4 && !matches!(child.as_ref(), FrepExpr::Translate { .. }) {
                        ui.label(
                            egui::RichText::new("Tip: set Radius > 0 so copies separate around the axis (Local Placement moves the whole array).")
                                .small()
                                .color(egui::Color32::from_rgb(240, 195, 90)),
                        );
                    }
                    changed |= show_frep_editor(ui, child, id_counter);
                }
                FrepExpr::RhaiScript { code } => {
                    ui.label(
                        egui::RichText::new("Rhai expression using x, y, z (returns Tree):")
                            .small()
                            .weak(),
                    );
                    let resp = ui.add(
                        egui::TextEdit::multiline(code)
                            .code_editor()
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    );
                    if resp.changed() {
                        changed = true;
                    }
                }
            });
        });

    changed
}

fn show_clash_section(
    ui: &mut egui::Ui,
    assembly: &mut Assembly,
    active_parent_id: Uuid,
    clash_report: &ClashReport,
) -> bool {
    let mut changed = false;
    ui.label(egui::RichText::new("Geant4 Level Clash Analysis").strong());

    ui.horizontal(|ui| {
        ui.label("Boundary ε:");
        if ui
            .add(
                egui::DragValue::new(&mut assembly.clash_epsilon)
                    .speed(0.0005)
                    .range(0.00001..=0.5)
                    .fixed_decimals(4),
            )
            .on_hover_text("Tolerance so exact shared boundaries do not false-positive")
            .changed()
        {
            changed = true;
        }
    });

    let parent_name = assembly
        .world
        .find(active_parent_id)
        .map(|v| v.name.as_str())
        .unwrap_or("World");
    ui.label(
        egui::RichText::new(format!("Active mother container: {parent_name}"))
            .small()
            .weak(),
    );

    if !clash_report.has_clashes() && clash_report.errors.is_empty() {
        ui.label(
            egui::RichText::new("✓ Geometry valid — no overlaps or protrusions")
                .color(egui::Color32::from_rgb(90, 215, 130)),
        );
    } else {
        for (a, b) in &clash_report.sibling_overlaps {
            let na = assembly
                .world
                .find(*a)
                .map(|v| v.name.as_str())
                .unwrap_or("?");
            let nb = assembly
                .world
                .find(*b)
                .map(|v| v.name.as_str())
                .unwrap_or("?");
            ui.label(
                egui::RichText::new(format!("● Overlap: {na} ∩ {nb}"))
                    .color(egui::Color32::from_rgb(255, 85, 85)),
            );
        }
        for cid in &clash_report.parent_protrusions {
            let nc = assembly
                .world
                .find(*cid)
                .map(|v| v.name.as_str())
                .unwrap_or("?");
            ui.label(
                egui::RichText::new(format!("▲ Protrusion: {nc} extends outside {parent_name}"))
                    .color(egui::Color32::from_rgb(255, 100, 225)),
            );
        }
        for (vid, err) in &clash_report.errors {
            let nv = assembly
                .world
                .find(*vid)
                .map(|v| v.name.as_str())
                .unwrap_or("?");
            ui.label(
                egui::RichText::new(format!("⚠ {nv}: {err}"))
                    .color(egui::Color32::from_rgb(255, 190, 70))
                    .small(),
            );
        }
    }

    changed
}

fn drag_f32(
    ui: &mut egui::Ui,
    label: &str,
    val: &mut f32,
    speed: f32,
    range: std::ops::RangeInclusive<f32>,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        changed = ui
            .add(egui::DragValue::new(val).speed(speed).range(range))
            .changed();
    });
    changed
}

fn drag_vec3(ui: &mut egui::Ui, label: &str, v: &mut [f32; 3], speed: f32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        for (axis_lbl, val) in ["X", "Y", "Z"].iter().zip(v.iter_mut()) {
            ui.label(egui::RichText::new(*axis_lbl).small().weak());
            changed |= ui.add(egui::DragValue::new(val).speed(speed)).changed();
        }
    });
    changed
}

fn axis_selector(ui: &mut egui::Ui, label: &str, axis: &mut Axis) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        for candidate in Axis::ALL {
            if ui
                .selectable_label(*axis == candidate, candidate.label())
                .clicked()
            {
                *axis = candidate;
                changed = true;
            }
        }
    });
    changed
}
