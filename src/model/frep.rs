use serde::{Deserialize, Serialize};

/// Primary coordinate axis used by transforms, mirrors, twists, tapers, and polar arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

    pub fn label(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }
}

/// Hybrid F-Rep expression AST combining structured CAD primitives, CSG booleans,
/// Antimony-style domain operations / arrays, and embedded Rhai scripts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FrepExpr {
    // --- Primitives ---
    Sphere {
        radius: f32,
    },
    Box {
        size: [f32; 3],
    },
    Cylinder {
        radius: f32,
        height: f32,
    },
    Cone {
        r_bottom: f32,
        r_top: f32,
        height: f32,
    },
    Torus {
        major_r: f32,
        minor_r: f32,
    },
    HalfSpace {
        normal: [f32; 3],
        offset: f32,
    },

    // --- CSG Booleans ---
    Union(Vec<FrepExpr>),
    Intersection(Vec<FrepExpr>),
    Difference {
        a: Box<FrepExpr>,
        b: Box<FrepExpr>,
    },
    SmoothUnion {
        a: Box<FrepExpr>,
        b: Box<FrepExpr>,
        k: f32,
    },
    SmoothDifference {
        a: Box<FrepExpr>,
        b: Box<FrepExpr>,
        k: f32,
    },
    SmoothIntersection {
        a: Box<FrepExpr>,
        b: Box<FrepExpr>,
        k: f32,
    },
    Complement(Box<FrepExpr>),

    // --- Antimony-style Transforms & Deformations ---
    Translate {
        child: Box<FrepExpr>,
        offset: [f32; 3],
    },
    Rotate {
        child: Box<FrepExpr>,
        euler_deg: [f32; 3],
    },
    Scale {
        child: Box<FrepExpr>,
        factor: [f32; 3],
    },
    Shell {
        child: Box<FrepExpr>,
        thickness: f32,
    },
    Offset {
        child: Box<FrepExpr>,
        distance: f32,
    },
    Mirror {
        child: Box<FrepExpr>,
        axis: Axis,
    },
    Twist {
        child: Box<FrepExpr>,
        rate: f32,
        axis: Axis,
    },
    Taper {
        child: Box<FrepExpr>,
        rate: f32,
        axis: Axis,
    },

    // --- Antimony-style Patterning & Arrays ---
    /// Finite 1D/2D/3D linear array using bounded domain repetition (`O(1)` expression size).
    ArrayLinear {
        child: Box<FrepExpr>,
        count: [u32; 3],
        spacing: [f32; 3],
        centered: bool,
    },
    /// Radial/polar array around an axis using angular sector folding.
    ArrayPolar {
        child: Box<FrepExpr>,
        count: u32,
        /// Optional radial offset applied to each copy before polar folding.
        #[serde(default)]
        radius_offset: f32,
        axis: Axis,
    },

    // --- Custom Math / Rhai Script ---
    RhaiScript {
        code: String,
    },
}

impl Default for FrepExpr {
    fn default() -> Self {
        FrepExpr::Sphere { radius: 2.0 }
    }
}

impl FrepExpr {
    pub fn kind_name(&self) -> &'static str {
        match self {
            FrepExpr::Sphere { .. } => "Sphere",
            FrepExpr::Box { .. } => "Box",
            FrepExpr::Cylinder { .. } => "Cylinder",
            FrepExpr::Cone { .. } => "Cone",
            FrepExpr::Torus { .. } => "Torus",
            FrepExpr::HalfSpace { .. } => "Half-Space",
            FrepExpr::Union(_) => "Union",
            FrepExpr::Intersection(_) => "Intersection",
            FrepExpr::Difference { .. } => "Difference",
            FrepExpr::SmoothUnion { .. } => "Smooth Union",
            FrepExpr::SmoothDifference { .. } => "Smooth Difference",
            FrepExpr::SmoothIntersection { .. } => "Smooth Intersection",
            FrepExpr::Complement(_) => "Complement",
            FrepExpr::Translate { .. } => "Translate",
            FrepExpr::Rotate { .. } => "Rotate",
            FrepExpr::Scale { .. } => "Scale",
            FrepExpr::Shell { .. } => "Shell",
            FrepExpr::Offset { .. } => "Offset",
            FrepExpr::Mirror { .. } => "Mirror",
            FrepExpr::Twist { .. } => "Twist",
            FrepExpr::Taper { .. } => "Taper",
            FrepExpr::ArrayLinear { .. } => "Linear Array",
            FrepExpr::ArrayPolar { .. } => "Polar Array",
            FrepExpr::RhaiScript { .. } => "Rhai Script",
        }
    }
}
