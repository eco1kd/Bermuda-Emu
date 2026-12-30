#!/usr/bin/env python3
"""
Extract real OB37 (1.94.1) WaitingIsland (level4) and Bermuda (PVP_Paradise 1202 split scenes)
BoxCollider / CapsuleCollider geometry and ground heightmap from the Unity 2018.4.11f1 OBB
into a compact binary navigation grid: server/data/bermuda_nav.bin.
"""
import math
import os
import re
import struct
import zipfile
from collections import deque

OBB_PATH = "/home/eco1kd/projects/bermuda-emu/client_dump/Android/obb/com.dts.freefireth/main.2019115740.com.dts.freefireth.obb"
GGM_PATH = "/home/eco1kd/projects/bermuda-emu/client_dump/apk_extracted/assets/bin/Data/globalgamemanagers"
OUT_PATH = "/home/eco1kd/projects/bermuda-emu/server/data/bermuda_nav.bin"

BOT_RADIUS = 0.55  # inflate colliders by bot capsule radius (meters)
BERMUDA_TERRAIN_MESH_PIDS = {131, 141, 166, 181, 207, 208, 209, 210}


def read_split(z: zipfile.ZipFile, prefix: str) -> bytes:
    parts = [n for n in z.namelist() if n == prefix or n.startswith(prefix + ".split")]
    parts.sort(key=lambda s: int(s.split(".split")[1]) if ".split" in s else -1)
    return b"".join(z.read(p) for p in parts)


def read_mesh_tris(raw: bytes, off: int):
    """Parse Unity 2018.4 Mesh (classID 43, uncompressed float32 positions + index buffer)."""
    p = off
    nlen = struct.unpack_from("<i", raw, p)[0]
    p += 4
    name = raw[p : p + nlen].decode("utf-8", errors="ignore")
    p += nlen
    if p % 4:
        p += 4 - (p % 4)
    sub_cnt = struct.unpack_from("<i", raw, p)[0]
    p += 4 + sub_cnt * 48
    # m_Shapes (4 empty vectors on static terrain meshes)
    for _ in range(4):
        cnt = struct.unpack_from("<i", raw, p)[0]
        p += 4
        if cnt != 0:
            return name, [], []
    bp_cnt = struct.unpack_from("<i", raw, p)[0]
    p += 4 + bp_cnt * 64
    bn_cnt = struct.unpack_from("<i", raw, p)[0]
    p += 4 + bn_cnt * 4
    p += 8  # m_RootBoneNameHash + 4 flags
    idx_fmt = struct.unpack_from("<i", raw, p)[0]  # 0 = u16, 1 = u32
    p += 4
    ib_len = struct.unpack_from("<i", raw, p)[0]
    p += 4
    ib_bytes = raw[p : p + ib_len]
    p += ib_len
    if p % 4:
        p += 4 - (p % 4)
    vcount = struct.unpack_from("<I", raw, p)[0]
    p += 4
    ch_cnt = struct.unpack_from("<i", raw, p)[0]
    p += 4 + ch_cnt * 4
    vdata_len = struct.unpack_from("<i", raw, p)[0]
    p += 4
    vdata = raw[p : p + vdata_len]
    if vcount == 0 or vdata_len == 0:
        return name, [], []
    stride = vdata_len // vcount
    verts = [struct.unpack_from("<3f", vdata, i * stride) for i in range(vcount)]
    if idx_fmt == 0:
        idx_cnt = ib_len // 2
        indices = struct.unpack_from(f"<{idx_cnt}H", ib_bytes, 0)
    else:
        idx_cnt = ib_len // 4
        indices = struct.unpack_from(f"<{idx_cnt}I", ib_bytes, 0)
    tris = []
    for i in range(0, len(indices) - 2, 3):
        i0, i1, i2 = indices[i], indices[i + 1], indices[i + 2]
        if i0 < vcount and i1 < vcount and i2 < vcount:
            tris.append((verts[i0], verts[i1], verts[i2]))
    return name, verts, tris


def extract_bermuda_terrain_tris(z: zipfile.ZipFile):
    """Extract all world-space triangles of Main_Large_Terrain01..08 from level5 + sharedassets5.assets."""
    raw_lvl5 = read_split(z, "assets/bin/Data/level5")
    objs5 = parse_serialized_file(raw_lvl5)
    tfs = {}
    go_to_tf = {}
    for pid, (cid, off, sz) in objs5.items():
        if cid == 4:
            tf = read_transform(raw_lvl5, off)
            tfs[pid] = tf
            go_to_tf[tf[0]] = pid

    mesh_chains = {}
    for pid, (cid, off, sz) in objs5.items():
        if cid == 33 and sz >= 24:  # MeshFilter
            _, go_pid = struct.unpack_from("<iq", raw_lvl5, off)
            _, m_pid = struct.unpack_from("<iq", raw_lvl5, off + 12)
            if m_pid in BERMUDA_TERRAIN_MESH_PIDS:
                tf_pid = go_to_tf.get(go_pid)
                if tf_pid:
                    mesh_chains[m_pid] = build_world_chain(tfs, tf_pid)

    raw_sa5 = read_split(z, "assets/bin/Data/sharedassets5.assets")
    objs_sa5 = parse_serialized_file(raw_sa5)
    world_tris = []
    for m_pid, chain in mesh_chains.items():
        if m_pid not in objs_sa5:
            continue
        cid, off, sz = objs_sa5[m_pid]
        if cid != 43:
            continue
        name, _, local_tris = read_mesh_tris(raw_sa5, off)
        for v0, v1, v2 in local_tris:
            w0 = transform_point(chain, v0)
            w1 = transform_point(chain, v1)
            w2 = transform_point(chain, v2)
            world_tris.append((w0, w1, w2))
    return world_tris


def parse_serialized_file(raw: bytes):
    meta_sz, file_sz, ver, data_off, endian = struct.unpack_from(">IIIIB", raw, 0)
    nul = raw.find(b"\x00", 20)
    pos = nul + 1 + 5  # target_platform(4) + enable_type_tree(1)
    type_cnt = struct.unpack_from("<i", raw, pos)[0]
    pos += 4
    types = []
    for _ in range(type_cnt):
        cid = struct.unpack_from("<i", raw, pos)[0]
        pos += 4
        pos += 3  # is_stripped(1) + script_type_index(2)
        if cid == 114:
            pos += 16  # script_id
        pos += 16  # old_type_hash
        types.append(cid)
    obj_cnt = struct.unpack_from("<i", raw, pos)[0]
    pos += 4
    objs = {}
    for _ in range(obj_cnt):
        if pos % 4:
            pos += 4 - (pos % 4)
        pid, bstart, bsize, tidx = struct.unpack_from("<qIII", raw, pos)
        pos += 20
        objs[pid] = (types[tidx], data_off + bstart, bsize)
    return objs


def read_transform(raw: bytes, off: int):
    _, go_pid = struct.unpack_from("<iq", raw, off)
    rx, ry, rz, rw, px, py, pz, sx, sy, sz = struct.unpack_from("<10f", raw, off + 12)
    cnt = struct.unpack_from("<i", raw, off + 52)[0]
    _, f_pid = struct.unpack_from("<iq", raw, off + 56 + cnt * 12)
    return go_pid, (rx, ry, rz, rw), (px, py, pz), (sx, sy, sz), f_pid


def quat_rot(q, v):
    qx, qy, qz, qw = q
    vx, vy, vz = v
    tx = 2.0 * (qy * vz - qz * vy)
    ty = 2.0 * (qz * vx - qx * vz)
    tz = 2.0 * (qx * vy - qy * vx)
    return (
        vx + qw * tx + (qy * tz - qz * ty),
        vy + qw * ty + (qz * tx - qx * tz),
        vz + qw * tz + (qx * ty - qy * tx),
    )


def build_world_chain(tfs, tf_pid):
    chain = []
    cur = tf_pid
    seen = set()
    while cur and cur in tfs and cur not in seen:
        seen.add(cur)
        chain.append(tfs[cur])
        cur = tfs[cur][4]
    return chain


def transform_point(chain, pt):
    x, y, z = pt
    for _, q, pos, sc, _ in chain:
        x, y, z = x * sc[0], y * sc[1], z * sc[2]
        x, y, z = quat_rot(q, (x, y, z))
        x, y, z = x + pos[0], y + pos[1], z + pos[2]
    return x, y, z


def transform_scale(chain):
    wsx = wsy = wsz = 1.0
    for _, _, _, sc, _ in chain:
        wsx *= abs(sc[0])
        wsy *= abs(sc[1])
        wsz *= abs(sc[2])
    return wsx, wsy, wsz


def extract_colliders_from_scenes(z: zipfile.ZipFile, level_indices, y_offset=0.0):
    """
    Returns:
      boxes: list of (cx, cz, ux, uz, vx, vz, hx, hz, min_y, max_y, is_floor)
        where (ux, uz) and (vx, vz) are orthonormal 2D axes of the oriented box in XZ,
        and (hx, hz) are half-extents along those axes.
      capsules: list of (cx, cz, radius, min_y, max_y)
    """
    boxes = []
    capsules = []
    namelist = set(z.namelist())
    for lvl in level_indices:
        fname = f"assets/bin/Data/level{lvl}"
        if fname not in namelist:
            continue
        raw = z.read(fname)
        objs = parse_serialized_file(raw)
        tfs = {}
        go_to_tf = {}
        for pid, (cid, off, sz) in objs.items():
            if cid == 4:
                tf = read_transform(raw, off)
                tfs[pid] = tf
                go_to_tf[tf[0]] = pid

        for pid, (cid, off, sz) in objs.items():
            if cid == 65 and sz >= 52:  # BoxCollider
                _, go_pid = struct.unpack_from("<iq", raw, off)
                is_trig, enabled = raw[off + 24], raw[off + 25]
                if is_trig or not enabled:
                    continue
                sx, sy, sz_, cx, cy, cz = struct.unpack_from("<6f", raw, off + 28)
                if sx <= 0.01 or sy <= 0.01 or sz_ <= 0.01:
                    continue
                tf_pid = go_to_tf.get(go_pid)
                if not tf_pid:
                    continue
                chain = build_world_chain(tfs, tf_pid)
                hx, hy, hz = sx * 0.5, sy * 0.5, sz_ * 0.5
                w_center = transform_point(chain, (cx, cy, cz))
                w_px = transform_point(chain, (cx + hx, cy, cz))
                w_pz = transform_point(chain, (cx, cy, cz + hz))
                w_py = transform_point(chain, (cx, cy + hy, cz))

                # 2D half-axes in XZ plane
                ax_x, ax_z = w_px[0] - w_center[0], w_px[2] - w_center[2]
                az_x, az_z = w_pz[0] - w_center[0], w_pz[2] - w_center[2]
                len_x = math.hypot(ax_x, ax_z)
                len_z = math.hypot(az_x, az_z)
                span_y = abs(w_py[1] - w_center[1]) * 2.0 + abs(w_px[1] - w_center[1]) * 2.0 + abs(w_pz[1] - w_center[1]) * 2.0
                min_y = w_center[1] + y_offset - span_y * 0.5
                max_y = w_center[1] + y_offset + span_y * 0.5

                # Skip huge map-wide volumes (> 120m) or degenerate XZ axes
                if len_x > 60.0 or len_z > 60.0 or (len_x < 0.05 and len_z < 0.05):
                    continue
                ux, uz = (ax_x / len_x, ax_z / len_x) if len_x >= 0.05 else (1.0, 0.0)
                # Orthogonalize v against u in XZ
                vx, vz = -uz, ux
                # Project az onto v to get true half-extent along v
                eff_hz = max(0.05, abs(az_x * vx + az_z * vz))
                eff_hx = max(0.05, len_x)

                # Wide horizontal ground/floor/deck slabs: use for heightmap, NOT wall!
                is_floor = (span_y < 0.55 and max(eff_hx, eff_hz) > 1.25) or (
                    span_y < 2.6 and min(eff_hx, eff_hz) >= 3.0
                )
                boxes.append((w_center[0], w_center[2], ux, uz, vx, vz, eff_hx, eff_hz, min_y, max_y, is_floor))

            elif cid == 136 and sz >= 48:  # CapsuleCollider (trees, poles, pillars)
                _, go_pid = struct.unpack_from("<iq", raw, off)
                is_trig, enabled = raw[off + 24], raw[off + 25]
                if is_trig or not enabled:
                    continue
                radius, height, direction = struct.unpack_from("<ffi", raw, off + 28)
                cx, cy, cz = struct.unpack_from("<3f", raw, off + 40)
                if radius <= 0.05 or height <= 0.2:
                    continue
                tf_pid = go_to_tf.get(go_pid)
                if not tf_pid:
                    continue
                chain = build_world_chain(tfs, tf_pid)
                wx, wy, wz = transform_point(chain, (cx, cy, cz))
                wsx, wsy, wsz = transform_scale(chain)
                wr = radius * max(wsx, wsz)
                wh = height * wsy
                if wr > 15.0:
                    continue
                capsules.append((wx, wz, wr, wy + y_offset - wh * 0.5, wy + y_offset + wh * 0.5))

    return boxes, capsules


def build_grid(label, min_x, max_x, min_z, max_z, cell_size, default_y, boxes, capsules, terrain_tris=None):
    width = int(math.ceil((max_x - min_x) / cell_size))
    height = int(math.ceil((max_z - min_z) / cell_size))
    n = width * height
    blocked = bytearray((n + 7) // 8)
    # Heightmap: true terrain surface (from terrain_tris if available; else minimum floor height)
    terrain_h = [None] * n
    floor_min_h = [None] * n

    def mark_blocked(gx, gz):
        idx = gz * width + gx
        blocked[idx >> 3] |= 1 << (idx & 7)

    # 1. Rasterize true Bermuda Terrain mesh triangles with exact barycentric interpolation!
    terrain_cells = 0
    if terrain_tris:
        for (x0, y0, z0), (x1, y1, z1), (x2, y2, z2) in terrain_tris:
            tmin_x = min(x0, x1, x2)
            tmax_x = max(x0, x1, x2)
            tmin_z = min(z0, z1, z2)
            tmax_z = max(z0, z1, z2)
            gx0 = max(0, int((tmin_x - min_x) / cell_size))
            gx1 = min(width - 1, int((tmax_x - min_x) / cell_size))
            gz0 = max(0, int((tmin_z - min_z) / cell_size))
            gz1 = min(height - 1, int((tmax_z - min_z) / cell_size))
            denom = (z1 - z2) * (x0 - x2) + (x2 - x1) * (z0 - z2)
            if abs(denom) < 1e-6:
                continue
            inv_denom = 1.0 / denom
            for gz in range(gz0, gz1 + 1):
                pz = min_z + (gz + 0.5) * cell_size
                for gx in range(gx0, gx1 + 1):
                    px = min_x + (gx + 0.5) * cell_size
                    w0 = ((z1 - z2) * (px - x2) + (x2 - x1) * (pz - z2)) * inv_denom
                    if w0 < -1e-4:
                        continue
                    w1 = ((z2 - z0) * (px - x2) + (x0 - x2) * (pz - z2)) * inv_denom
                    if w1 < -1e-4:
                        continue
                    w2 = 1.0 - w0 - w1
                    if w2 < -1e-4:
                        continue
                    py = w0 * y0 + w1 * y1 + w2 * y2
                    idx = gz * width + gx
                    if terrain_h[idx] is None:
                        terrain_h[idx] = py
                        terrain_cells += 1
                    elif py < terrain_h[idx]:
                        # Keep lower true ground surface if overlapping terrain chunks
                        terrain_h[idx] = py

    wall_boxes = 0
    floor_boxes = 0
    for cx, cz, ux, uz, vx, vz, hx, hz, bmin_y, bmax_y, is_floor in boxes:
        inf = 0.0 if is_floor else BOT_RADIUS
        ehx = hx + inf
        ehz = hz + inf
        # Tight world AABB of the oriented box for loop bounds
        ext_x = abs(ux) * ehx + abs(vx) * ehz
        ext_z = abs(uz) * ehx + abs(vz) * ehz
        gx0 = max(0, int((cx - ext_x - min_x) / cell_size))
        gx1 = min(width - 1, int((cx + ext_x - min_x) / cell_size))
        gz0 = max(0, int((cz - ext_z - min_z) / cell_size))
        gz1 = min(height - 1, int((cz + ext_z - min_z) / cell_size))

        if is_floor:
            floor_boxes += 1
            for gz in range(gz0, gz1 + 1):
                wc_z = min_z + (gz + 0.5) * cell_size
                dz = wc_z - cz
                for gx in range(gx0, gx1 + 1):
                    wc_x = min_x + (gx + 0.5) * cell_size
                    dx = wc_x - cx
                    if abs(dx * ux + dz * uz) <= ehx and abs(dx * vx + dz * vz) <= ehz:
                        idx = gz * width + gx
                        # Use MINIMUM floor height (never roof/2nd-story floor!)
                        if floor_min_h[idx] is None or bmin_y < floor_min_h[idx]:
                            floor_min_h[idx] = bmin_y
        else:
            wall_boxes += 1
            for gz in range(gz0, gz1 + 1):
                wc_z = min_z + (gz + 0.5) * cell_size
                dz = wc_z - cz
                for gx in range(gx0, gx1 + 1):
                    wc_x = min_x + (gx + 0.5) * cell_size
                    dx = wc_x - cx
                    if abs(dx * ux + dz * uz) <= ehx and abs(dx * vx + dz * vz) <= ehz:
                        mark_blocked(gx, gz)

    for cx, cz, wr, cmin_y, cmax_y in capsules:
        r_inf = wr + BOT_RADIUS
        gx0 = max(0, int((cx - r_inf - min_x) / cell_size))
        gx1 = min(width - 1, int((cx + r_inf - min_x) / cell_size))
        gz0 = max(0, int((cz - r_inf - min_z) / cell_size))
        gz1 = min(height - 1, int((cz + r_inf - min_z) / cell_size))
        for gz in range(gz0, gz1 + 1):
            wc_z = min_z + (gz + 0.5) * cell_size
            for gx in range(gx0, gx1 + 1):
                wc_x = min_x + (gx + 0.5) * cell_size
                if (wc_x - cx) ** 2 + (wc_z - cz) ** 2 <= r_inf ** 2:
                    mark_blocked(gx, gz)

    # Combine terrain_h (priority 1) and floor_min_h (fallback only when no terrain_tris)
    h_vals = [None] * n
    q = deque()
    known = 0
    for idx in range(n):
        if terrain_h[idx] is not None:
            h_vals[idx] = terrain_h[idx]
            q.append(idx)
            known += 1
        elif not terrain_tris and floor_min_h[idx] is not None:
            h_vals[idx] = floor_min_h[idx]
            q.append(idx)
            known += 1

    while q:
        cur = q.popleft()
        val = h_vals[cur]
        cx = cur % width
        cz = cur // width
        for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            nx, nz = cx + dx, cz + dz
            if 0 <= nx < width and 0 <= nz < height:
                nidx = nz * width + nx
                if h_vals[nidx] is None:
                    h_vals[nidx] = val
                    q.append(nidx)

    # Convert heightmap to i16 centimeters
    heights_cm = bytearray(n * 2)
    for idx in range(n):
        yv = h_vals[idx] if h_vals[idx] is not None else default_y
        cm = max(-32000, min(32000, int(round(yv * 100.0))))
        struct.pack_into("<h", heights_cm, idx * 2, cm)

    blocked_cells = sum(bin(b).count("1") for b in blocked)
    print(
        f"[{label}] {width}x{height} ({n} cells, step={cell_size}m): "
        f"walls={wall_boxes} floors={floor_boxes} capsules={len(capsules)} | "
        f"blocked={blocked_cells} ({blocked_cells * 100.0 / n:.1f}%) | "
        f"terrain_cells={terrain_cells} height_seeds={known}"
    )

    header = struct.pack(
        "<fffIIhH",
        float(min_x),
        float(min_z),
        float(cell_size),
        width,
        height,
        int(round(default_y * 100.0)),
        0,
    )
    return header + bytes(blocked) + bytes(heights_cm)


def main():
    with open(GGM_PATH, "rb") as f:
        ggm = f.read()
    scenes = [s.decode("utf-8", errors="ignore") for s in re.findall(rb"Assets/[^\x00]{3,140}\.unity", ggm)]
    paradise_lvls = [i for i, s in enumerate(scenes) if "BattleSplitScenes/PVP_Paradise/" in s]

    with zipfile.ZipFile(OBB_PATH, "r") as z:
        # 1. WaitingIsland (level4) — live floor measured at Y = -70.6 (local deck top ~ -6.4 => offset -64.2)
        wi_boxes, wi_caps = extract_colliders_from_scenes(z, [4], y_offset=-64.2)
        wi_blob = build_grid(
            "WaitingIsland",
            min_x=-36.0,
            max_x=42.0,
            min_z=-32.0,
            max_z=36.0,
            cell_size=1.0,
            default_y=-70.6,
            boxes=wi_boxes,
            capsules=wi_caps,
        )

        # 2. Bermuda (PVP_Paradise 1202 split scenes + true Main_Large_Terrain01..08 mesh surface)
        bm_terrain_tris = extract_bermuda_terrain_tris(z)
        print(f"Extracted {len(bm_terrain_tris)} real Bermuda terrain triangles from level5 + sharedassets5.assets")
        bm_boxes, bm_caps = extract_colliders_from_scenes(z, paradise_lvls, y_offset=0.0)
        bm_blob = build_grid(
            "Bermuda",
            min_x=-350.0,
            max_x=1400.0,
            min_z=-700.0,
            max_z=910.0,
            cell_size=2.0,
            default_y=0.0,
            boxes=bm_boxes,
            capsules=bm_caps,
            terrain_tris=bm_terrain_tris,
        )

    os.makedirs(os.path.dirname(OUT_PATH), exist_ok=True)
    with open(OUT_PATH, "wb") as f:
        f.write(b"BNAV")
        f.write(struct.pack("<I", 1))  # version 1
        f.write(struct.pack("<I", len(wi_blob)))
        f.write(wi_blob)
        f.write(struct.pack("<I", len(bm_blob)))
        f.write(bm_blob)

    print(f"Wrote {OUT_PATH} ({os.path.getsize(OUT_PATH) / 1024.0:.1f} KB)")


if __name__ == "__main__":
    main()
