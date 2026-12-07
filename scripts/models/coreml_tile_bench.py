"""Time Core ML Denoise models of different tile sizes: milliseconds per megapixel of tile.

    python coreml_tile_bench.py a.mlpackage [b.mlpackage ...] [--runs 5] [--units all]

For each model, loads it, warms up, then times --runs rounds of 8 predictions (the engine's
COREML_BATCH) and prints median, min and max ms per tile megapixel. A frame's model time is
about that times its megapixels times the overlap factor ((TILE / (TILE - 16))^2 for the
engine's 16 px overlap: 1.14 at 256 px, 1.06 at 512). macOS only (Core ML). Run it at
background priority while Greg works: taskpolicy -c utility nice -n 10 python ...
"""
import statistics
import sys
import time

import coremltools as ct
import numpy as np

args = sys.argv[1:]
runs = int(args[args.index("--runs") + 1]) if "--runs" in args else 5
units = args[args.index("--units") + 1] if "--units" in args else "all"
paths = [a for a in args if a.endswith(".mlpackage")]
unit = {"all": ct.ComputeUnit.ALL, "gpu": ct.ComputeUnit.CPU_AND_GPU, "ane": ct.ComputeUnit.CPU_AND_NE}[units]

for path in paths:
    m = ct.models.MLModel(path, compute_units=unit)
    shape = m.get_spec().description.input[0].type.multiArrayType.shape
    tile = int(shape[-1])
    rng = np.random.default_rng(1)
    batch = [{"input": rng.random((1, 3, tile, tile), dtype=np.float32)} for _ in range(8)]
    m.predict(batch[0])
    per_mp = []
    for _ in range(runs):
        t = time.perf_counter()
        m.predict(batch)
        dt = time.perf_counter() - t
        per_mp.append(dt * 1000 / (8 * tile * tile / 1e6))
    overlap = (tile / (tile - 16)) ** 2
    print(
        f"{path}: tile {tile}, ms per tile MP median {statistics.median(per_mp):.0f} "
        f"(min {min(per_mp):.0f}, max {max(per_mp):.0f}); "
        f"61 MP frame about {statistics.median(per_mp) * 61 * overlap / 1000:.0f} s"
    )
