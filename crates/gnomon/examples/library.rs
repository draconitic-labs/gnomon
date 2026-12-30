//! gnomon as a library: a drawing made with commands, saved as DXF and PDF, and a solid
//! made with the modeller, measured, viewed and saved as STL.
//!
//!     cargo run --release --example library [out-dir]

use gnomon::cmd::{Session, save_drawing};
use gnomon::io::{dxf, stl};
use gnomon::math::v3;
use gnomon::model::Drawing;
use gnomon::solid::{Solid, View};
use std::path::PathBuf;

fn main() -> Result<(), String> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));

    // A plate with rounded corners, a hole, a hatch and a dimension, drawn with commands
    // exactly as a script would draw them (a blank line is Enter).
    let mut s = Session::new(Drawing::new());
    s.run_script("RECTANG F 5 0,0 80,50\nCIRCLE 40,25 12\nHATCH P ANSI31 1 0 10,10\n\nDIMLINEAR 0,0 80,0 40,-10\n")?;
    std::fs::write(out.join("plate.dxf"), dxf::write(&s.dwg, dxf::Version::R2000)).map_err(|e| e.to_string())?;
    save_drawing(&s, &out.join("plate.pdf"), None, None, None)?;

    // The same plate as a solid: a block minus a cylinder.
    let err = |e| format!("{e:?}");
    let block = Solid::box_(v3(0.0, 0.0, 0.0), v3(80.0, 50.0, 10.0)).map_err(err)?;
    let hole = Solid::cylinder(v3(40.0, 25.0, -1.0), 12.0, 12.0, 64).map_err(err)?;
    let plate = block.subtract(&hole).map_err(err)?;
    let m = plate.mass_props();
    println!("volume {:.3}, area {:.3}, centroid ({:.3}, {:.3}, {:.3})", m.volume, m.area, m.centroid.x, m.centroid.y, m.centroid.z);
    let iso = plate.view(View::IsoSE);
    println!("isometric view: {} visible and {} hidden line segments", iso.visible.len(), iso.hidden.len());
    std::fs::write(out.join("plate.stl"), stl::write_binary(&plate)).map_err(|e| e.to_string())?;
    println!("wrote plate.dxf, plate.pdf and plate.stl in {}", out.display());
    Ok(())
}
