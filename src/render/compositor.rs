use fidget::context::Tree;
use fidget::gui::View3;
use fidget::raster::voxel::{EvalConfig, GeometryPixel, Image as VoxelImage, RenderConfig, RenderSize};
use fidget::render::{CancelToken, ThreadPool};
use fidget::shape::BoundShape;
use nalgebra::Matrix4;

use crate::eval::{DefaultFunction, DefaultShape};
use crate::model::Axis;

/// Interactive cutaway slice plane for inspecting nested volumes (e.g., nested spheres).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlicePlane {
    pub enabled: bool,
    pub axis: Axis,
    /// Coordinate along `axis` where everything `> position` (or `< position` if flipped) is clipped.
    pub position: f32,
    pub flip: bool,
}

impl Default for SlicePlane {
    fn default() -> Self {
        Self {
            enabled: false,
            axis: Axis::Y,
            position: 0.0,
            flip: false,
        }
    }
}

impl SlicePlane {
    /// Intersects `tree` with the active half-space plane if enabled.
    pub fn apply(&self, tree: Tree) -> Tree {
        if !self.enabled {
            return tree;
        }
        let coord = match self.axis {
            Axis::X => Tree::x(),
            Axis::Y => Tree::y(),
            Axis::Z => Tree::z(),
        };
        let halfspace = if self.flip {
            Tree::constant(self.position) - coord
        } else {
            coord - Tree::constant(self.position)
        };
        tree.max(halfspace)
    }
}

/// Visual presentation controls for the hierarchical 3D viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewOptions {
    /// Opacity of the translucent parent container outline (`0.0..=1.0`).
    pub parent_opacity: f32,
    /// Opacity of non-selected sibling children (`0.0..=1.0`).
    pub sibling_opacity: f32,
    /// Show live Geant4 clash/overlap & protrusion volumes.
    pub show_clashes: bool,
    /// Render clash volumes with X-ray visibility so internal overlaps shine through opaque solids.
    pub clash_xray: bool,
    /// Apply slice plane to the parent container outline as well.
    pub slice_parent: bool,
    /// Full-resolution render size (square or viewport-scaled).
    pub max_resolution: u32,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self {
            parent_opacity: 0.30,
            sibling_opacity: 0.65,
            show_clashes: true,
            clash_xray: true,
            slice_parent: true,
            max_resolution: 480,
        }
    }
}

/// A single F-Rep layer to rasterize and composite.
#[derive(Clone)]
pub struct RenderLayer {
    pub tree: Tree,
    pub color: [f32; 3],
    pub opacity: f32,
    pub is_selected: bool,
}

/// Complete scene snapshot sent to the background rasterizer worker.
#[derive(Clone)]
pub struct RenderScene {
    pub view: View3,
    pub width: u32,
    pub height: u32,
    pub slice: SlicePlane,
    pub options: ViewOptions,
    /// Translucent parent container (mother volume) in its own local coordinates.
    pub parent_layer: Option<RenderLayer>,
    /// Direct child volumes in the parent's local coordinates.
    pub child_layers: Vec<RenderLayer>,
    /// Combined sibling-sibling overlap F-Rep (bright red).
    pub overlap_tree: Option<Tree>,
    /// Combined child-outside-parent protrusion F-Rep (bright magenta/amber).
    pub protrusion_tree: Option<Tree>,
}

/// Rasterizes all layers via `fidget::raster::voxel` and composites them into an RGBA8 buffer.
/// Returns `None` if cancelled mid-frame.
pub fn render_scene_rgba(
    scene: &RenderScene,
    cancel: &CancelToken,
) -> Option<Vec<u8>> {
    let w = scene.width.max(16);
    let h = scene.height.max(16);
    let depth = w.max(h);
    let world_to_model = scene.view.world_to_model();
    let cfg = RenderConfig {
        image_size: RenderSize::new(w, h, depth),
        world_to_model,
    };

    // 1. Rasterize solid child layers
    let mut child_images: Vec<(&RenderLayer, VoxelImage)> = Vec::with_capacity(scene.child_layers.len());
    for layer in &scene.child_layers {
        if cancel.is_cancelled() {
            return None;
        }
        let sliced = scene.slice.apply(layer.tree.clone());
        let img = rasterize_tree(&sliced, &cfg, cancel)?;
        child_images.push((layer, img));
    }

    // 2. Rasterize translucent parent container outline
    let parent_image: Option<(&RenderLayer, VoxelImage)> = if let Some(ref parent) = scene.parent_layer {
        if cancel.is_cancelled() {
            return None;
        }
        let tree = if scene.options.slice_parent {
            scene.slice.apply(parent.tree.clone())
        } else {
            parent.tree.clone()
        };
        let img = rasterize_tree(&tree, &cfg, cancel)?;
        Some((parent, img))
    } else {
        None
    };

    // 3. Rasterize clash volumes (sibling overlaps & parent protrusions)
    let overlap_image = if scene.options.show_clashes {
        if let Some(ref tree) = scene.overlap_tree {
            if cancel.is_cancelled() {
                return None;
            }
            let sliced = scene.slice.apply(tree.clone());
            Some(rasterize_tree(&sliced, &cfg, cancel)?)
        } else {
            None
        }
    } else {
        None
    };

    let protrusion_image = if scene.options.show_clashes {
        if let Some(ref tree) = scene.protrusion_tree {
            if cancel.is_cancelled() {
                return None;
            }
            let sliced = scene.slice.apply(tree.clone());
            Some(rasterize_tree(&sliced, &cfg, cancel)?)
        } else {
            None
        }
    } else {
        None
    };

    // 4. Composite all layers per pixel
    let num_pixels = (w as usize) * (h as usize);
    let mut rgba = vec![0u8; num_pixels * 4];
    let w_usize = w as usize;
    let h_usize = h as usize;

    for y in 0..h_usize {
        let fy = (y as f32) / (h_usize.max(1) as f32);
        for x in 0..w_usize {
            let fx = (x as f32) / (w_usize.max(1) as f32);
            let idx = y * w_usize + x;

            // Subtle dark-slate CAD gradient background
            let dx = fx - 0.5;
            let dy = fy - 0.5;
            let vig = (1.0 - (dx * dx + dy * dy) * 0.65).clamp(0.6, 1.0);
            let mut col = [0.11 * vig, 0.13 * vig, 0.16 * vig];
            let mut best_solid_depth: u32 = 0;

            // Find closest solid child hit at this pixel (Z-buffer over children)
            let mut best_child: Option<(&RenderLayer, GeometryPixel)> = None;
            for (layer, img) in &child_images {
                let px = img[idx];
                if px.depth > best_solid_depth {
                    best_solid_depth = px.depth;
                    best_child = Some((layer, px));
                }
            }

            if let Some((layer, px)) = best_child {
                let shaded = shade_solid(layer.color, px.normal, layer.is_selected);
                let alpha = if layer.is_selected {
                    1.0
                } else {
                    layer.opacity.clamp(0.15, 1.0)
                };
                col = blend(col, shaded, alpha);
            }

            // Composite translucent parent container outline with Fresnel + silhouette edge boost
            if let Some((parent, p_img)) = &parent_image {
                let p_px = p_img[idx];
                if p_px.depth > 0 {
                    let n = normalize_normal(p_px.normal);
                    let fresnel = (1.0 - n[2].abs()).clamp(0.0, 1.0).powf(2.0);
                    let edge = detect_silhouette_edge(p_img, x, y, w_usize, h_usize, depth);
                    let base_alpha = scene.options.parent_opacity.clamp(0.0, 0.95);
                    let alpha = (base_alpha * (0.28 + 0.72 * fresnel) + edge * 0.65).clamp(0.0, 0.92);

                    let p_shaded = shade_ghost(parent.color, n, fresnel, edge);
                    // If parent is behind an opaque selected child, attenuate slightly
                    let final_alpha = if best_solid_depth > p_px.depth {
                        alpha * 0.35
                    } else {
                        alpha
                    };
                    col = blend(col, p_shaded, final_alpha);
                }
            }

            // Composite sibling-sibling overlap volume (vivid crimson red)
            if let Some(ref o_img) = overlap_image {
                let o_px = o_img[idx];
                if o_px.depth > 0 && (scene.options.clash_xray || o_px.depth >= best_solid_depth) {
                    let shaded = shade_clash([1.0, 0.12, 0.12], o_px.normal);
                    let alpha = if o_px.depth >= best_solid_depth { 0.95 } else { 0.78 };
                    col = blend(col, shaded, alpha);
                }
            }

            // Composite parent-protrusion volume (vivid magenta/amber)
            if let Some(ref pr_img) = protrusion_image {
                let pr_px = pr_img[idx];
                if pr_px.depth > 0 && (scene.options.clash_xray || pr_px.depth >= best_solid_depth) {
                    let shaded = shade_clash([1.0, 0.22, 0.78], pr_px.normal);
                    let alpha = if pr_px.depth >= best_solid_depth { 0.95 } else { 0.78 };
                    col = blend(col, shaded, alpha);
                }
            }

            let out = idx * 4;
            rgba[out] = to_u8(col[0]);
            rgba[out + 1] = to_u8(col[1]);
            rgba[out + 2] = to_u8(col[2]);
            rgba[out + 3] = 255;
        }
    }

    Some(rgba)
}

fn rasterize_tree(
    tree: &Tree,
    cfg: &RenderConfig,
    cancel: &CancelToken,
) -> Option<VoxelImage> {
    let shape = DefaultShape::from(tree.clone());
    let bound: BoundShape<DefaultFunction, f32> = shape.try_into().ok()?;
    let eval_cfg = EvalConfig {
        tile_sizes: None,
        threads: Some(&ThreadPool::Global),
        cancel: cancel.clone(),
    };
    fidget::raster::voxel::render(bound, cfg, &eval_cfg)
}

fn normalize_normal(n: [f32; 3]) -> [f32; 3] {
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 1e-6 {
        [n[0] / len, n[1] / len, n[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn shade_solid(base: [f32; 3], raw_normal: [f32; 3], is_selected: bool) -> [f32; 3] {
    let n = normalize_normal(raw_normal);
    // Key light (top-right-front) + cool fill light (left)
    let key = [0.45f32, 0.55, 0.70];
    let fill = [-0.60f32, -0.20, 0.50];

    let diff_key = (n[0] * key[0] + n[1] * key[1] + n[2] * key[2]).max(0.0);
    let diff_fill = (n[0] * fill[0] + n[1] * fill[1] + n[2] * fill[2]).max(0.0);

    // Half-vector specular for key light with view = [0, 0, 1]
    let h_len = (key[0] * key[0] + key[1] * key[1] + (key[2] + 1.0).powi(2)).sqrt();
    let hx = key[0] / h_len;
    let hy = key[1] / h_len;
    let hz = (key[2] + 1.0) / h_len;
    let spec = (n[0] * hx + n[1] * hy + n[2] * hz).max(0.0).powf(28.0) * 0.25;

    let rim = (1.0 - n[2].abs()).clamp(0.0, 1.0).powf(2.5);
    let rim_boost = if is_selected { rim * 0.28 } else { rim * 0.08 };

    let intensity = 0.24 + 0.68 * diff_key + 0.20 * diff_fill;
    [
        (base[0] * intensity + spec + rim_boost).clamp(0.0, 1.0),
        (base[1] * intensity + spec + rim_boost).clamp(0.0, 1.0),
        (base[2] * intensity + spec + rim_boost * 1.1).clamp(0.0, 1.0),
    ]
}

fn shade_ghost(base: [f32; 3], n: [f32; 3], fresnel: f32, edge: f32) -> [f32; 3] {
    let glow = (0.35 + 0.65 * fresnel + edge * 0.5).clamp(0.0, 1.4);
    let lift = 0.15 * n[1].max(0.0);
    [
        (base[0] * glow + edge * 0.35 + lift).clamp(0.0, 1.0),
        (base[1] * glow + edge * 0.45 + lift).clamp(0.0, 1.0),
        (base[2] * glow + edge * 0.50 + lift).clamp(0.0, 1.0),
    ]
}

fn shade_clash(base: [f32; 3], raw_normal: [f32; 3]) -> [f32; 3] {
    let n = normalize_normal(raw_normal);
    let diff = (n[0] * 0.35 + n[1] * 0.45 + n[2] * 0.80).max(0.0);
    let rim = (1.0 - n[2].abs()).clamp(0.0, 1.0).powf(1.8) * 0.35;
    let k = 0.50 + 0.50 * diff;
    [
        (base[0] * k + rim).clamp(0.0, 1.0),
        (base[1] * k + rim * 0.4).clamp(0.0, 1.0),
        (base[2] * k + rim * 0.4).clamp(0.0, 1.0),
    ]
}

fn detect_silhouette_edge(
    img: &VoxelImage,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    max_depth: u32,
) -> f32 {
    let d0 = img[y * w + x].depth as i64;
    let thresh = ((max_depth as i64) / 28).max(4);
    let mut is_edge = false;
    if x + 1 < w && (img[y * w + (x + 1)].depth as i64 - d0).abs() > thresh {
        is_edge = true;
    } else if x > 0 && (img[y * w + (x - 1)].depth as i64 - d0).abs() > thresh {
        is_edge = true;
    } else if y + 1 < h && (img[(y + 1) * w + x].depth as i64 - d0).abs() > thresh {
        is_edge = true;
    } else if y > 0 && (img[(y - 1) * w + x].depth as i64 - d0).abs() > thresh {
        is_edge = true;
    }
    if is_edge { 1.0 } else { 0.0 }
}

fn blend(bg: [f32; 3], fg: [f32; 3], alpha: f32) -> [f32; 3] {
    let inv = 1.0 - alpha;
    [
        bg[0] * inv + fg[0] * alpha,
        bg[1] * inv + fg[1] * alpha,
        bg[2] * inv + fg[2] * alpha,
    ]
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Convenience helper for testing or headless camera setup.
pub fn default_view(scale: f32) -> View3 {
    View3::from_components(nalgebra::Vector3::zeros(), scale, 0.65, 1.10)
}

/// Helper to build a default identity matrix when needed.
#[allow(dead_code)]
pub fn identity_mat() -> Matrix4<f32> {
    Matrix4::identity()
}
