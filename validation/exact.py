"""Exact flattening of DXF curve data for the validators: every point lies on the true
arc, ellipse or line. (ezdxf's own paths approximate arcs by cubic Béziers, whose radial
error of 2.7e-4 of the radius is far above the deviations the validators measure.)"""

import math

from ezdxf.entities.boundary_paths import BoundaryPathType, EdgeType
from ezdxf.math import ConstructionArc, Vec2, Vec3, bulge_to_arc

FINE = 1e-7  # chord deviation, drawing units


def bulge_points(a, b, bulge, tol=FINE):
    """Points from a to b along a polyline segment with the given bulge."""
    if abs(bulge) < 1e-15:
        return [Vec3(a), Vec3(b)]
    c, sa, ea, r = bulge_to_arc(a, b, bulge)
    pts = list(ConstructionArc(c, r, math.degrees(sa), math.degrees(ea)).flattening(tol))
    if Vec3(pts[0]).isclose(Vec3(a.x, a.y, 0), abs_tol=1e-9 * max(1.0, r)):
        return pts
    return pts[::-1]


def bulge_loop(vertices, closed, tol=FINE):
    """Points along (x, y, bulge) vertices; closed loops end at their first point."""
    vs = list(vertices)
    n = len(vs) if closed else len(vs) - 1
    pts = []
    for i in range(n):
        a, b = vs[i], vs[(i + 1) % len(vs)]
        pts += bulge_points(Vec2(a[0], a[1]), Vec2(b[0], b[1]), a[2], tol)[:-1]
    pts.append(Vec3(vs[0][0], vs[0][1], 0) if closed else Vec3(vs[-1][0], vs[-1][1], 0))
    return pts


def lwpolyline_points(e, tol=FINE):
    return [(p.x, p.y) for p in bulge_loop(e.get_points("xyb"), e.closed, tol)]


def edge_ends(edge):
    if edge.type == EdgeType.LINE:
        return [Vec3(edge.start), Vec3(edge.end)]
    q = [Vec3(p) for p in edge.construction_tool().flattening(1.0)]
    return [q[0], q[-1]]


def hatch_path_points(path, tol=FINE):
    """One hatch boundary path as a closed point loop (OCS), edges chained head to tail."""
    if path.type == BoundaryPathType.POLYLINE:
        return bulge_loop(path.vertices, True, tol)[:-1]
    pts = []
    for edge in path.edges:
        if edge.type == EdgeType.LINE:
            seg = [Vec3(edge.start), Vec3(edge.end)]
        else:
            seg = [Vec3(p) for p in edge.construction_tool().flattening(tol)]
        # Chain head to tail, turning round edges stored the other way.
        if pts and not seg[0].isclose(pts[-1], abs_tol=1e-6) and seg[-1].isclose(pts[-1], abs_tol=1e-6):
            seg = seg[::-1]
        if not pts and len(path.edges) > 1:
            ends = edge_ends(path.edges[1])
            if not any(seg[-1].isclose(q, abs_tol=1e-6) for q in ends) and any(seg[0].isclose(q, abs_tol=1e-6) for q in ends):
                seg = seg[::-1]
        pts += seg[1:] if pts and seg[0].isclose(pts[-1], abs_tol=1e-6) else seg
    return pts
