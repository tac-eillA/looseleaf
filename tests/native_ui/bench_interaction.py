"""Measure input to first visible change on the smoke runner's private Xvfb.

Run with python3 tests/native_ui/bench_interaction.py target/debug/looseleaf.
Compare builds on the same idle machine. Times include xdotool, software Vulkan
and X11 readback. They are diagnostic measurements, not CI pass thresholds.
"""

import argparse
import ctypes
import json
import os
import statistics
import time
from unittest.mock import patch

from run_smoke import SmokeRunner, require_preflight


class XImage(ctypes.Structure):
    # Only the public prefix through bytes_per_line is needed for readback.
    _fields_ = [
        ("width", ctypes.c_int), ("height", ctypes.c_int),
        ("xoffset", ctypes.c_int), ("format", ctypes.c_int),
        ("data", ctypes.c_void_p), ("byte_order", ctypes.c_int),
        ("bitmap_unit", ctypes.c_int), ("bitmap_bit_order", ctypes.c_int),
        ("bitmap_pad", ctypes.c_int), ("depth", ctypes.c_int),
        ("bytes_per_line", ctypes.c_int),
    ]


def benchmark(runner):
    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XGetImage.restype = ctypes.POINTER(XImage)
    with patch.dict(os.environ, XAUTHORITY=str(runner.xauth)):
        display = ctypes.c_void_p(x11.XOpenDisplay(runner.display.encode()))
    if not display:
        raise RuntimeError("Could not connect to private Xvfb")

    def sample(region):
        # Read a small region of the app window. Avoid a whole-screen capture
        # on every poll, which can dominate the latency being measured.
        image = x11.XGetImage(display, ctypes.c_ulong(int(runner.win)), *region,
                              ctypes.c_ulong(-1), 2)  # AllPlanes, ZPixmap
        if not image:
            raise RuntimeError("XGetImage failed")
        try:
            pixels = image.contents
            return ctypes.string_at(pixels.data, pixels.height * pixels.bytes_per_line)
        finally:
            x11.XDestroyImage(image)

    def measure(region, *args):
        before = sample(region)
        start = time.monotonic()
        runner.xdo(*args)
        while sample(region) == before:
            if time.monotonic() - start > 5:
                raise RuntimeError(f"No visible response to {args}")
            time.sleep(0.002)
        elapsed = (time.monotonic() - start) * 1000
        time.sleep(0.25)
        return elapsed

    try:
        runner.launch_app("tabs")
        header = (55, 20, 80, 40)
        graph_header = sample(header)
        chat, graph = [], []
        for _ in range(7):
            chat.append(measure(header, "key", "--delay", "1", "ctrl+2"))
            if sample(header) == graph_header:
                raise RuntimeError("Chat did not open")
            graph.append(measure(header, "key", "--delay", "1", "ctrl+1"))
            if sample(header) != graph_header:
                raise RuntimeError("Graph did not reopen")
        runner.stop_app()

        # Mirror the editor smoke test's fitted three-node fixture.
        root = runner.sandbox / "editor-data"
        runner.graph_path = root / "looseleaf" / "draft-graph.json"
        runner.graph_path.parent.mkdir(parents=True)
        runner.graph_path.write_text(json.dumps({
            "version": 1, "nodes": [], "edges": [], "images": [],
            "build_instruction": "Offline editor test",
        }))
        runner.app_env["XDG_DATA_HOME"] = str(root)
        runner.launch_app("drag")
        for command in ("daily reading plan", "editor tutorial"):
            runner.key("ctrl+k", 0.6)
            runner.type_text(command, 0.6)
            runner.key("Return", 1)
        initial = runner.wait_graph("reader", lambda g: len(g["nodes"]) == 3)
        runner.move(450, 303)
        time.sleep(0.4)
        runner.xdo("mousedown", "1")
        time.sleep(0.5)
        moves = []
        for step in range(13):
            x = 504 if step % 2 == 0 else 450
            moves.append(measure((280, 260, 360, 120), "mousemove", *runner.abs_xy(x, 303)))
        runner.xdo("mouseup", "1")
        runner.wait_graph("drag", lambda g: g["nodes"][0]["x"] != initial["nodes"][0]["x"])
        for label, samples in (("Open Chat", chat), ("Open Graph", graph), ("Move node", moves)):
            print(f"{label} median {statistics.median(samples[1:]):.1f} ms "
                  f"after warmup, samples in ms {[round(s, 1) for s in samples[1:]]}")
    finally:
        x11.XCloseDisplay(display)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    runner = SmokeRunner(require_preflight(parser.parse_args().binary), None, False)
    try:
        runner.build_fixture_env()
        runner.start_xvfb()
        benchmark(runner)
        runner.success = True
    finally:
        runner.cleanup()
