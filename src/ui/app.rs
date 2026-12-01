use eframe::egui;
use uuid::Uuid;

use crate::eval::{ClashReport, detect_level_clashes, lower_expr, lower_volume_in_parent};
use crate::io::{
    dag_export::{export_assembly_dag, write_dag_json},
    export_volume_stl, load_assembly, save_assembly,
};
use crate::model::{Assembly, FrepExpr, Material, Volume, presets};
use crate::render::{RenderLayer, RenderScene, RenderWorker};
use crate::ui::hierarchy::{HierarchyAction, make_default_child, show_hierarchy_panel};
use crate::ui::inspector::show_inspector_panel;
use crate::ui::viewport::{ViewportState, show_viewport};

pub struct FidgetCadApp {
    assembly: Assembly,
    active_parent_id: Uuid,
    selected_volume_id: Uuid,
    clash_report: ClashReport,
    viewport: ViewportState,
    render_worker: RenderWorker,
    dirty_clashes: bool,
    dirty_render: bool,
    status_message: Option<String>,
}

impl FidgetCadApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let assembly = presets::nested_spheres_preset();
        // Start drilled into the first child container ("Mother Sphere (r=8)") so the user
        // immediately sees the Geant4 translucent-parent + nested-children workflow!
        let (active_parent_id, selected_volume_id) = initial_focus(&assembly);
        let render_worker = RenderWorker::spawn(Some(cc.egui_ctx.clone()));

        let mut viewport = ViewportState::default();
        viewport.slice.enabled = true;
        viewport.slice.position = 0.0;

        Self {
            assembly,
            active_parent_id,
            selected_volume_id,
            clash_report: ClashReport::default(),
            viewport,
            render_worker,
            dirty_clashes: true,
            dirty_render: true,
            status_message: Some("Loaded Nested Spheres preset (exact shared boundary at r = 5.0)".to_string()),
        }
    }

    fn load_preset(&mut self, assembly: Assembly, label: &str) {
        let (parent_id, selected_id) = initial_focus(&assembly);
        self.assembly = assembly;
        self.active_parent_id = parent_id;
        self.selected_volume_id = selected_id;
        self.viewport.reset_camera(11.0);
        self.dirty_clashes = true;
        self.dirty_render = true;
        self.status_message = Some(format!("Loaded preset: {label}"));
    }

    fn recompute_clashes(&mut self) {
        if let Some(parent) = self.assembly.world.find(self.active_parent_id) {
            let bounds = (self.viewport.view.components().1 * 1.5).max(12.0);
            self.clash_report = detect_level_clashes(
                parent,
                bounds,
                self.assembly.clash_epsilon,
                5,
            );
        } else {
            self.clash_report = ClashReport::default();
        }
        self.dirty_clashes = false;
    }

    fn dispatch_render(&mut self, draft: bool) {
        let Some(parent) = self.assembly.world.find(self.active_parent_id) else {
            return;
        };

        let (base_w, base_h) = self.viewport.last_size;
        let (w, h) = if draft {
            ((base_w / 2).max(96), (base_h / 2).max(96))
        } else {
            (base_w.max(128), base_h.max(128))
        };

        let parent_layer = lower_expr(&parent.expr).ok().map(|tree| RenderLayer {
            tree,
            color: [
                parent.material.color[0],
                parent.material.color[1],
                parent.material.color[2],
            ],
            opacity: self.viewport.options.parent_opacity,
            is_selected: parent.id == self.selected_volume_id,
        });

        let mut child_layers = Vec::new();
        for child in &parent.children {
            if !child.visible {
                continue;
            }
            if let Ok(tree) = lower_volume_in_parent(child) {
                let is_selected = child.id == self.selected_volume_id;
                child_layers.push(RenderLayer {
                    tree,
                    color: [
                        child.material.color[0],
                        child.material.color[1],
                        child.material.color[2],
                    ],
                    opacity: if is_selected {
                        1.0
                    } else {
                        self.viewport.options.sibling_opacity
                    },
                    is_selected,
                });
            }
        }

        let scene = RenderScene {
            view: self.viewport.view,
            width: w,
            height: h,
            slice: self.viewport.slice,
            options: self.viewport.options,
            parent_layer,
            child_layers,
            overlap_tree: self.clash_report.combined_overlap_tree.clone(),
            protrusion_tree: self.clash_report.combined_protrusion_tree.clone(),
        };

        self.render_worker.submit(scene);
        self.dirty_render = false;
    }

    fn show_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New Empty World").clicked() {
                        let world = Volume::new(
                            "World",
                            FrepExpr::Box {
                                size: [20.0, 20.0, 20.0],
                            },
                            Material::new("Air", [0.5, 0.75, 0.85, 0.25]),
                        );
                        self.load_preset(Assembly::new("Untitled", world), "New Empty World");
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Open Project (.json / .ron)...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Fidget CAD Project", &["json", "ron"])
                            .pick_file()
                        {
                            match load_assembly(&path) {
                                Ok(asm) => {
                                    let name = asm.name.clone();
                                    self.load_preset(asm, &name);
                                    self.status_message =
                                        Some(format!("Opened {}", path.display()));
                                }
                                Err(e) => {
                                    self.status_message = Some(format!("Open failed: {e}"));
                                }
                            }
                        }
                        ui.close_menu();
                    }
                    if ui.button("Save Project (.json / .ron)...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("assembly.fcad.json")
                            .add_filter("JSON", &["json"])
                            .add_filter("RON", &["ron"])
                            .save_file()
                        {
                            match save_assembly(&self.assembly, &path) {
                                Ok(()) => {
                                    self.status_message = Some(format!("Saved {}", path.display()));
                                }
                                Err(e) => {
                                    self.status_message = Some(format!("Save failed: {e}"));
                                }
                            }
                        }
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Export Deduplicated Context DAG (.dag.json)...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("assembly.dag.json")
                            .add_filter("DAG JSON", &["json"])
                            .save_file()
                        {
                            match export_assembly_dag(&self.assembly)
                                .and_then(|dag| {
                                    let count = dag.nodes.len();
                                    write_dag_json(&dag, &path).map(|()| count)
                                }) {
                                Ok(count) => {
                                    self.status_message = Some(format!(
                                        "Exported deduplicated DAG ({count} unique ops) to {}",
                                        path.display()
                                    ));
                                }
                                Err(e) => {
                                    self.status_message = Some(format!("DAG export failed: {e}"));
                                }
                            }
                        }
                        ui.close_menu();
                    }
                    if ui.button("Export Selected Volume STL (.stl)...").clicked() {
                        if let Some(vol) = self.assembly.world.find(self.selected_volume_id) {
                            let default_name = format!(
                                "{}.stl",
                                vol.name
                                    .chars()
                                    .map(|c| if c.is_alphanumeric() { c } else { '_' })
                                    .collect::<String>()
                            );
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name(&default_name)
                                .add_filter("STL Mesh", &["stl"])
                                .save_file()
                            {
                                let extent = (self.viewport.view.components().1 * 1.2).max(10.0);
                                match export_volume_stl(vol, extent, 6, &path) {
                                    Ok(tris) => {
                                        self.status_message = Some(format!(
                                            "Exported STL ({tris} triangles) to {}",
                                            path.display()
                                        ));
                                    }
                                    Err(e) => {
                                        self.status_message =
                                            Some(format!("STL export failed: {e}"));
                                    }
                                }
                            }
                        }
                        ui.close_menu();
                    }
                });

                ui.menu_button("Presets", |ui| {
                    if ui.button("Nested Spheres (Shared Boundary)").clicked() {
                        self.load_preset(
                            presets::nested_spheres_preset(),
                            "Nested Spheres (Shared Boundary)",
                        );
                        self.viewport.slice.enabled = true;
                        ui.close_menu();
                    }
                    if ui.button("Geant4 Cylindrical Detector").clicked() {
                        self.load_preset(
                            presets::geant4_detector_preset(),
                            "Geant4 Cylindrical Detector",
                        );
                        self.viewport.slice.enabled = false;
                        ui.close_menu();
                    }
                    if ui.button("Antimony Arrays & Rhai Gyroid").clicked() {
                        self.load_preset(
                            presets::antimony_patterns_preset(),
                            "Antimony Arrays & Rhai Gyroid",
                        );
                        self.viewport.slice.enabled = false;
                        ui.close_menu();
                    }
                });

                ui.separator();

                // Breadcrumb bar for Geant4 hierarchy drill-down
                if let Some(path) = self.assembly.world.path_to(self.active_parent_id) {
                    ui.label(egui::RichText::new("Container:").weak());
                    for (idx, (id, name)) in path.iter().enumerate() {
                        if idx > 0 {
                            ui.label(egui::RichText::new("›").weak());
                        }
                        let is_current = *id == self.active_parent_id;
                        if ui.selectable_label(is_current, name).clicked() && !is_current {
                            self.active_parent_id = *id;
                            self.selected_volume_id = *id;
                            self.dirty_clashes = true;
                            self.dirty_render = true;
                        }
                    }
                }

                // Right-aligned live Clash status pill
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.clash_report.has_clashes() {
                        let o = self.clash_report.sibling_overlaps.len();
                        let p = self.clash_report.parent_protrusions.len();
                        ui.label(
                            egui::RichText::new(format!("⚠ {o} Overlap(s), {p} Protrusion(s)"))
                                .strong()
                                .color(egui::Color32::from_rgb(255, 85, 85)),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("✓ Clash-Free")
                                .strong()
                                .color(egui::Color32::from_rgb(90, 215, 130)),
                        );
                    }
                });
            });
        });
    }
}

impl eframe::App for FidgetCadApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Poll completed background render frames
        if let Some(res) = self.render_worker.poll() {
            self.viewport
                .update_texture(ctx, res.width, res.height, res.rgba);
        }

        self.show_top_bar(ctx);

        // Status bar at bottom
        if let Some(ref msg) = self.status_message {
            egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(msg).small().weak());
                });
            });
        }

        // Left panel: Geant4 Volume Hierarchy
        egui::SidePanel::left("hierarchy_panel")
            .default_width(255.0)
            .resizable(true)
            .show(ctx, |ui| {
                match show_hierarchy_panel(
                    ui,
                    &mut self.assembly,
                    self.active_parent_id,
                    self.selected_volume_id,
                    &self.clash_report,
                ) {
                    HierarchyAction::None => {}
                    HierarchyAction::Select(id) => {
                        self.selected_volume_id = id;
                        // If selecting a child of a different parent, automatically drill into its parent
                        if let Some(parent) = self.assembly.world.find_parent(id) {
                            if parent.id != self.active_parent_id && id != self.active_parent_id {
                                self.active_parent_id = parent.id;
                                self.dirty_clashes = true;
                            }
                        }
                        self.dirty_render = true;
                    }
                    HierarchyAction::DrillInto(id) => {
                        self.active_parent_id = id;
                        self.selected_volume_id = self
                            .assembly
                            .world
                            .find(id)
                            .and_then(|v| v.children.first().map(|c| c.id))
                            .unwrap_or(id);
                        self.dirty_clashes = true;
                        self.dirty_render = true;
                    }
                    HierarchyAction::AddChild { parent_id } => {
                        if let Some(parent) = self.assembly.world.find_mut(parent_id) {
                            let child = make_default_child(parent.children.len());
                            let new_id = child.id;
                            parent.children.push(child);
                            // Automatically devolve into the parent container view!
                            self.active_parent_id = parent_id;
                            self.selected_volume_id = new_id;
                            self.dirty_clashes = true;
                            self.dirty_render = true;
                            self.status_message = Some(
                                "Added child volume — showing parent outline transparently"
                                    .to_string(),
                            );
                        }
                    }
                    HierarchyAction::Delete(id) => {
                        if id != self.assembly.world.id {
                            self.assembly.world.remove_descendant(id);
                            if self.selected_volume_id == id {
                                self.selected_volume_id = self.assembly.world.id;
                            }
                            if self.active_parent_id == id {
                                self.active_parent_id = self.assembly.world.id;
                            }
                            self.dirty_clashes = true;
                            self.dirty_render = true;
                        }
                    }
                    HierarchyAction::Modified => {
                        self.dirty_clashes = true;
                        self.dirty_render = true;
                    }
                }
            });

        // Right panel: Volume & F-Rep Inspector
        egui::SidePanel::right("inspector_panel")
            .default_width(330.0)
            .resizable(true)
            .show(ctx, |ui| {
                if show_inspector_panel(
                    ui,
                    &mut self.assembly,
                    self.selected_volume_id,
                    self.active_parent_id,
                    &self.clash_report,
                ) {
                    self.dirty_clashes = true;
                    self.dirty_render = true;
                }
            });

        // Center panel: Multi-Layer Fidget Viewport
        let mut draft_drag = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            let (needs_render, is_dragging) = show_viewport(ui, &mut self.viewport);
            if needs_render {
                self.dirty_render = true;
            }
            draft_drag = is_dragging;
        });

        if self.dirty_clashes {
            self.recompute_clashes();
        }
        if self.dirty_render {
            self.dispatch_render(draft_drag);
        }
    }
}

fn initial_focus(assembly: &Assembly) -> (Uuid, Uuid) {
    if let Some(first_container) = assembly.world.children.first() {
        let selected = first_container
            .children
            .first()
            .map(|c| c.id)
            .unwrap_or(first_container.id);
        (first_container.id, selected)
    } else {
        (assembly.world.id, assembly.world.id)
    }
}
