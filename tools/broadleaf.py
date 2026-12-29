"""Geometry cooking for the CC0 small deciduous tree.

Group the source mesh by connected UV islands, then solve a weighted
least-squares patch per pattern. Each instance keeps the measured curvature
and normals of its source twig. Distant meshes reuse the patch corners.
"""
import numpy as np


def islands(triangles, count):
    """Find components even when disconnected leaves interleave in the index buffer."""
    parent = np.arange(count, dtype=np.int32)
    while True:
        corners = parent[triangles]
        low, high = corners.min(1), corners.max(1)
        if np.all(low == high):
            break
        for i in range(3):
            np.minimum.at(parent, corners[:, i], low)
        parent = parent[parent]
    _, labels, counts = np.unique(parent, return_inverse=True, return_counts=True)
    order = np.argsort(labels, kind="stable")
    offsets = np.r_[0, np.cumsum(counts)]
    for length in np.unique(counts):
        yield length, order[offsets[:-1][counts == length, None] + np.arange(length)]


def rectangles(grid, rows, cols):
    """Re-index the same UV corners at runtime, preserving complete silhouettes."""
    cells = grid[np.ix_(rows, cols)]
    return np.stack([cells[:-1, :-1], cells[1:, :-1], cells[1:, 1:],
                     cells[:-1, :-1], cells[1:, 1:], cells[:-1, 1:]], -1).reshape(-1, 3)


def patch(uv, shape):
    # There are six solitary blades, a stem and several variations on a
    # compound twig in this source atlas. Avoid spilling into adjacent charts.
    if shape in (14, 17):
        lo, hi = uv.min(0), uv.max(0)
        u0, v0 = lo - (0.002, 0.003)
        u1, v1 = hi + (0.002, 0.003)
        return np.array([[[u0, v0], [u1, v0]], [[u0, v1], [u1, v1]]])
    if shape == 71:
        return np.array([[[0.398, 0.171], [0.509, 0.171]],
                         [[0.396, 0.390], [0.511, 0.390]],
                         [[0.404, 0.665], [0.512, 0.665]]])
    # Top, left and right edges follow the chart's measured envelope.
    return np.array([[[0.541, 0.034], [0.711, 0.034], [0.839, 0.034]],
                     [[0.541, 0.340], [0.693, 0.340], [0.857, 0.340]],
                     [[0.550, 0.621], [0.702, 0.631], [0.841, 0.603]]])


def solve(source, targets):
    # For a target point u, solve a plane over the source samples v in
    # coordinates (1, v.x-u.x, v.y-u.y). Its intercept gives the fitted point.
    delta = source[None, :, :] - targets[:, None, :]
    scales = np.maximum(np.ptp(source, axis=0), 0.005)
    d2 = np.sum((delta / scales) ** 2, axis=2)
    weights = (1. + d2 / 0.063) ** -1.75
    design = np.concatenate([np.ones_like(delta[:, :, 0:1]), delta / scales], axis=2)
    weighted = np.swapaxes(design * weights[:, :, None], 1, 2)
    coefficients = np.linalg.solve(weighted @ design + np.diag([0., 0.001, 0.001]), weighted)
    return coefficients[:, 0, :], weights / weights.sum(1, keepdims=True)


def barycentric(samples, grid, faces):
    """Piecewise linear interpolation on a UV patch, including the diagonal."""
    a, b, c = (grid[faces[:, i]] for i in range(3))
    # A sample just outside the trim is projected on the closest face.
    jacobian = np.stack((b-a, c-a), axis=2)
    local = np.einsum("tji,tsi->tsj", np.linalg.inv(jacobian), samples[None, :, :] - a[:, None, :])
    weights = np.concatenate([1-local.sum(2, keepdims=True), local], axis=2)
    nearest = weights.min(2).argmax(0)
    ids = np.arange(len(samples))
    matrix = np.zeros((len(samples), len(grid)))
    matrix[ids[:, None], faces[nearest]] = weights[nearest, ids]
    return matrix


def optimize(source, grid, first, fit, influence):
    # A patch should look like the original once its output triangles are
    # actually interpolated. Penalize large unsupported displacements in
    # corners of the chart where the scan carries no sample.
    basis = barycentric(source, grid, first)
    prior = np.eye(len(grid))*0.35
    projection = np.linalg.solve(basis.T @ basis + prior, basis.T + prior @ fit)
    shade = np.maximum(basis, 0.).T
    return projection, 0.49*influence + 0.51*shade/np.maximum(shade.sum(1, keepdims=True), 1e-8)


def broadleaf(pos, normal, texcoords, triangles):
    points, normals, coords = [], [], []
    full, medium, distant = [], [], []
    offset = 0
    squared_error, samples = 0., 0
    for size, parts in islands(triangles, len(pos)):
        # Woody junctions overlap the branch mesh and carry no leaf area.
        if size in (21, 37, 42):
            continue
        if size not in (14, 17, 71, 117, 119, 132, 137, 146):
            raise ValueError(f"Unexpected leaf topology with {size} vertices")
        _, labels = np.unique(texcoords[parts].round(4).reshape(len(parts), -1), axis=0, return_inverse=True)
        for label in np.unique(labels):
            ids = parts[labels == label]
            source = texcoords[ids[0]].astype(float)
            grid = patch(source, size)
            ny, nx = grid.shape[:2]
            uv = grid.reshape(-1, 2)
            corners = np.arange(len(uv)).reshape(ny, nx)
            first = rectangles(corners, range(ny), range(nx))
            fits, influence = solve(source, uv)
            fits, influence = optimize(source, uv, first, fits, influence)
            # Work in double precision about each twig base.
            stem = pos[ids[:, :1]]
            p = stem + fits @ (pos[ids] - stem)
            original = pos[ids]
            interpolation = barycentric(source, uv, first)
            squared_error += np.square(interpolation @ p - original).sum()
            samples += original.shape[0] * original.shape[1]
            n = influence @ normal[ids]
            n /= np.maximum(1e-7, np.linalg.norm(n, axis=2, keepdims=True))
            points.append(p.reshape(-1, 3))
            normals.append(n.reshape(-1, 3))
            coords.append(np.tile(uv, (len(ids), 1)))
            second = rectangles(corners, [0, ny-1], range(nx))
            last = rectangles(corners, [0, ny-1], [0, nx-1])
            # Orient each card against its fitted normal. Both signs occur
            # in the source artwork. One winding for all cards breaks lighting.
            def batch(template):
                a, b, c = template[0]
                axis = np.cross(p[:, b]-p[:, a], p[:, c]-p[:, a])
                flip = np.sum(axis * n[:, a], axis=1) < 0
                starts = offset + np.arange(len(ids))*len(uv)
                result = starts[:, None, None] + template[None, :, :]
                result[flip] = result[flip, :, ::-1]
                return result.reshape(-1, 3)
            full.append(batch(first))
            medium.append(batch(second))
            distant.append(batch(last))
            offset += len(ids)*len(uv)
    print(f"Projected {samples} vertices, RMS fit error {1000*np.sqrt(squared_error/samples):.3f} mm")
    return tuple(np.concatenate(group) for group in [points, normals, coords, full, medium, distant])
