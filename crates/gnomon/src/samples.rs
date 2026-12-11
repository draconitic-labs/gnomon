//! Demonstration drawings, used by the command line (`gnomon sample`) and the validation suite.

use crate::geom::*;
use crate::math::*;
use crate::model::*;

/// A drawing with one of every entity kind.
pub fn all_entities() -> Drawing {
    let mut d = Drawing::new();
    d.ensure_layer("Walls").color = Color::RED;
    d.ensure_layer("Hidden").linetype = "HIDDEN".into();
    d.add(Entity::line(v2(0.0, 0.0), v2(100.0, 0.0)));
    let mut c = Entity::circle(v2(50.0, 50.0), 20.0);
    c.props.layer = "Hidden".into();
    d.add_raw(c);
    d.add(Entity::arc(v2(0.0, 50.0), 10.0, 0.25, 2.5));
    d.add(Entity::new(EntityKind::Ellipse(Ellipse2 { c: v2(150.0, 50.0), major: v2(30.0, 10.0), ratio: 0.4, e0: 0.5, sweep: 4.0 })));
    let mut pl = Polyline2::new(true);
    pl.push(v2(0.0, 100.0), 0.0);
    pl.push(v2(40.0, 100.0), 0.5);
    pl.push(v2(40.0, 140.0), 0.0);
    pl.push(v2(0.0, 140.0), -0.3);
    let mut w = Entity::polyline(pl.clone());
    w.props.layer = "Walls".into();
    w.props.lineweight = 50;
    d.add_raw(w);
    let sp = Nurbs2::interpolate(&[v2(0.0, 200.0), v2(30.0, 230.0), v2(60.0, 190.0), v2(90.0, 220.0)], 3, None, None).unwrap();
    d.add(Entity::new(EntityKind::Spline(sp)));
    let mut t = Text::justified(v2(10.0, -20.0), 5.0, "Ø25 °C", HAlign::Center, VAlign::Middle);
    t.rotation = 0.3;
    d.add(Entity::text(t));
    d.add(Entity::new(EntityKind::MText(MText {
        at: v2(120.0, 120.0),
        height: 3.5,
        width: 60.0,
        attach: 1,
        rotation: 0.0,
        value: "First line\\PSecond line".into(),
        style: "Standard".into(),
        line_spacing: 1.0,
    })));
    d.add(Entity::new(EntityKind::Dimension(Box::new(Dimension::linear(v2(0.0, 0.0), v2(100.0, 0.0), v2(50.0, -15.0), 0.0)))));
    d.add(Entity::new(EntityKind::Dimension(Box::new(Dimension::radius(v2(50.0, 50.0), v2(70.0, 50.0))))));
    d.add(Entity::new(EntityKind::Hatch(Box::new(Hatch::new(vec![pl.clone()], "ANSI31", 2.0, 0.2)))));
    d.add(Entity::new(EntityKind::Hatch(Box::new(Hatch::new(vec![Polyline2::rect(v2(200.0, 0.0), v2(220.0, 20.0))], "SOLID", 1.0, 0.0)))));
    d.define_block("BOLT", v2(0.0, 0.0), vec![Entity::circle(v2(0.0, 0.0), 3.0), Entity::line(v2(-3.0, 0.0), v2(3.0, 0.0))]);
    let mut ins = Insert::new("BOLT", v2(250.0, 50.0));
    ins.rotation = 0.5;
    ins.scale = v3(2.0, -2.0, 1.0);
    d.add(Entity::new(EntityKind::Insert(Box::new(ins))));
    d.add(Entity::new(EntityKind::Leader(Leader { pts: vec![v2(60.0, 60.0), v2(80.0, 80.0), v2(90.0, 80.0)], arrow: true, style: "Standard".into() })));
    d.add(Entity::new(EntityKind::Point { p: v3(5.0, 5.0, 0.0), angle: 0.0 }));
    d.add(Entity::new(EntityKind::Solid2d { pts: [v2(300.0, 0.0), v2(310.0, 0.0), v2(300.0, 10.0), v2(310.0, 10.0)] }));
    d.add(Entity::new(EntityKind::Face3d { pts: [v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 1.0), v3(1.0, 1.0, 2.0), v3(0.0, 1.0, 1.0)] }));
    let cube = Mesh3 {
        verts: vec![v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), v3(1.0, 1.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, 0.0, 1.0), v3(1.0, 0.0, 1.0), v3(1.0, 1.0, 1.0), v3(0.0, 1.0, 1.0)],
        faces: vec![vec![0, 3, 2, 1], vec![4, 5, 6, 7], vec![0, 1, 5, 4], vec![1, 2, 6, 5], vec![2, 3, 7, 6], vec![3, 0, 4, 7]],
    };
    d.add(Entity::new(EntityKind::Mesh(Box::new(cube))));
    // A block with a through hole, as a boundary-represented solid (3DSOLID).
    let plate = crate::solid::Solid::box_(v3(340.0, 0.0, 0.0), v3(380.0, 30.0, 20.0)).unwrap();
    let hole = crate::solid::Solid::cylinder(v3(360.0, 15.0, -1.0), 8.0, 22.0, 48).unwrap();
    d.add(Entity::new(EntityKind::Solid3d(Box::new(plate.subtract(&hole).unwrap()))));
    d.add(Entity::new(EntityKind::Polyline3d { pts: vec![v3(0.0, 0.0, 0.0), v3(1.0, 2.0, 3.0), v3(4.0, 5.0, 6.0)], closed: false }));
    d.add(Entity::new(EntityKind::XLine { base: v3(0.0, 0.0, 0.0), dir: v3(1.0, 1.0, 0.0) }));
    let mut lay = Layout::new("Sheet A3", 420.0, 297.0);
    lay.viewports.push(Viewport { center: v2(200.0, 150.0), width: 300.0, height: 200.0, view_center: v2(150.0, 100.0), view_height: 400.0, frozen_layers: vec![], locked: false });
    lay.entities.push(Entity::new(EntityKind::Polyline { pl: Polyline2::rect(v2(10.0, 10.0), v2(410.0, 287.0)), width: 0.0, elevation: 0.0 }));
    d.layouts = vec![lay];
    d
}
