use crate::model::{Assembly, Axis, FrepExpr, Material, Volume};

/// Preset 1: Nested Spheres with exact shared boundaries (`r = 5.0` core inside `r = 8.0` mother).
/// Also includes an inner cavity shell to showcase zero false-positive shared boundaries.
pub fn nested_spheres_preset() -> Assembly {
    let core = Volume::new(
        "Inner Core (r=5)",
        FrepExpr::Sphere { radius: 5.0 },
        Material::new("Copper", [0.85, 0.45, 0.25, 1.0]),
    );

    let outer_shell = Volume::new(
        "Outer Shell (r=5..8)",
        FrepExpr::Difference {
            a: Box::new(FrepExpr::Sphere { radius: 8.0 }),
            b: Box::new(FrepExpr::Sphere { radius: 5.0 }),
        },
        Material::new("Steel", [0.45, 0.65, 0.85, 1.0]),
    );

    let vessel = Volume::new(
        "Mother Sphere (r=8)",
        FrepExpr::Sphere { radius: 8.0 },
        Material::new("Vacuum Envelope", [0.30, 0.80, 0.70, 0.35]),
    )
    .with_child(outer_shell)
    .with_child(core);

    let world = Volume::new(
        "World",
        FrepExpr::Box {
            size: [24.0, 24.0, 24.0],
        },
        Material::new("Air", [0.7, 0.75, 0.8, 0.2]),
    )
    .with_child(vessel);

    Assembly::new("Nested Spheres (Shared Boundary)", world)
}

/// Preset 2: Geant4-style Cylindrical Detector with polar array of calorimeter modules
/// and a central beam pipe inside a cryostat container.
pub fn geant4_detector_preset() -> Assembly {
    let beam_pipe = Volume::new(
        "Beam Pipe",
        FrepExpr::Shell {
            child: Box::new(FrepExpr::Cylinder {
                radius: 1.5,
                height: 12.0,
            }),
            thickness: 0.3,
        },
        Material::new("Beryllium", [0.75, 0.78, 0.82, 1.0]),
    );

    let calorimeter_ring = Volume::new(
        "Calorimeter Ring (8x Polar)",
        FrepExpr::ArrayPolar {
            child: Box::new(FrepExpr::Box {
                size: [2.2, 2.0, 8.0],
            }),
            count: 8,
            radius_offset: 4.5,
            axis: Axis::Z,
        },
        Material::new("Lead Tungstate", [0.25, 0.62, 0.88, 1.0]),
    );

    let endcap_sensors = Volume::new(
        "Endcap Sensors (Mirror Z)",
        FrepExpr::Mirror {
            child: Box::new(FrepExpr::Translate {
                child: Box::new(FrepExpr::Difference {
                    a: Box::new(FrepExpr::Cylinder {
                        radius: 5.5,
                        height: 1.0,
                    }),
                    b: Box::new(FrepExpr::Cylinder {
                        radius: 1.8,
                        height: 1.4,
                    }),
                }),
                offset: [0.0, 0.0, 5.2],
            }),
            axis: Axis::Z,
        },
        Material::new("Silicon", [0.90, 0.72, 0.28, 1.0]),
    );

    let cryostat = Volume::new(
        "Cryostat Vessel",
        FrepExpr::Cylinder {
            radius: 7.5,
            height: 14.0,
        },
        Material::new("Liquid Argon", [0.35, 0.80, 0.90, 0.3]),
    )
    .with_child(beam_pipe)
    .with_child(calorimeter_ring)
    .with_child(endcap_sensors);

    let world = Volume::new(
        "World",
        FrepExpr::Box {
            size: [24.0, 24.0, 24.0],
        },
        Material::new("Air", [0.7, 0.75, 0.8, 0.2]),
    )
    .with_child(cryostat);

    Assembly::new("Geant4 Cylindrical Detector", world)
}

/// Preset 3: Antimony Patterns + Custom Rhai Gyroid infill inside a container.
pub fn antimony_patterns_preset() -> Assembly {
    let pin_array = Volume::new(
        "3x3x1 Pin Array",
        FrepExpr::ArrayLinear {
            child: Box::new(FrepExpr::Cylinder {
                radius: 0.65,
                height: 4.0,
            }),
            count: [3, 3, 1],
            spacing: [2.5, 2.5, 2.5],
            centered: true,
        },
        Material::new("Brass", [0.85, 0.70, 0.25, 1.0]),
    )
    .with_translation(0.0, 0.0, 2.5);

    let gyroid_core = Volume::new(
        "Rhai Gyroid Slab",
        FrepExpr::Intersection(vec![
            FrepExpr::Box {
                size: [8.0, 8.0, 3.0],
            },
            FrepExpr::RhaiScript {
                code: "let k = 1.4;\n(sin(x*k)*cos(y*k) + sin(y*k)*cos(z*k) + sin(z*k)*cos(x*k)).abs() - 0.35"
                    .to_string(),
            },
        ]),
        Material::new("Titanium Lattice", [0.55, 0.45, 0.88, 1.0]),
    )
    .with_translation(0.0, 0.0, -2.5);

    let housing = Volume::new(
        "Device Housing",
        FrepExpr::Box {
            size: [11.0, 11.0, 11.0],
        },
        Material::new("Polycarbonate", [0.4, 0.8, 0.6, 0.3]),
    )
    .with_child(pin_array)
    .with_child(gyroid_core);

    let world = Volume::new(
        "World",
        FrepExpr::Box {
            size: [22.0, 22.0, 22.0],
        },
        Material::new("Air", [0.7, 0.75, 0.8, 0.2]),
    )
    .with_child(housing);

    Assembly::new("Antimony Arrays & Rhai Gyroid", world)
}
