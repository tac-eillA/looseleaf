#!/usr/bin/env python3
"""Run the real GPUI workflow debugger against an isolated, offline graph."""
import argparse
import json
import os
import shutil
import time
import uuid

from run_smoke import OPT_IN_ENV, SmokeFailure, SmokeRunner, require_preflight


def two_adders():
    """Both downstream pins receive the first node's sum."""
    source, target = str(uuid.uuid4()), str(uuid.uuid4())
    nodes = [
        {
            "id": node_id,
            "kind": "function",
            "title": "Add numbers",
            "body": "Add a and b.",
            "image_ids": [],
            "x": x,
            "y": -89.0,
            "blueprint": {
                "inputs": ["a", "b"],
                "outputs": ["total"],
                "code": "return function(input) return { total = input.a + input.b } end",
            },
        }
        for node_id, x in [(source, -118.0), (target, 178.0)]
    ]
    nodes[0]["input_values"] = {"a": "4", "b": "6"}
    edges = [
        {"id": str(uuid.uuid4()), "from": source, "to": target, "output": "total", "input": key}
        for key in ("a", "b")
    ]
    return {"version": 1, "nodes": nodes, "edges": edges, "images": []}


class DebuggerSmoke(SmokeRunner):
    def scroll(self, x, y, direction, count):
        self.move(x, y)
        self.xdo("click", "--repeat", count, "--delay", 27, direction)
        time.sleep(0.55)

    def expect_screen(self, name, *phrases):
        # The debugger deliberately does not write results to disk. Assert its
        # actual labels and values without adding a test API to the application.
        self.move(100, 320)
        time.sleep(0.3)  # let any hover tip disappear before capturing labels
        screenshot = self.artifacts / (name + ".png")
        scaled = self.sandbox / "ocr.png"

        def check():
            self.tool_run(["import", "-window", str(self.win), str(screenshot)])
            self.tool_run([
                "magick", str(screenshot), "-resize", "300%", "-colorspace", "gray",
                "-contrast-stretch", "1%x8%", str(scaled),
            ])
            # Sparse recognition can skip isolated lines and outlined buttons.
            # Retry the same frame as a block without boosting the contrast.
            readings = []
            missing = list(phrases)
            for mode in ("11", "6"):
                if mode == "6":
                    self.tool_run(["magick", str(screenshot), "-resize", "200%",
                                   "-colorspace", "gray", str(scaled)])
                result = self.tool_run(["tesseract", str(scaled), "stdout", "--psm", mode])
                readings.append(result.stdout)
                text = " ".join(result.stdout.lower().split())
                missing = [s for s in missing if s.lower() not in text]
                if not missing:
                    break
            (self.artifacts / (name + ".txt")).write_text("\n".join(readings))
            return not missing, "missing %r in %s" % (missing, screenshot)

        self.wait_for(name, check, timeout=7.0, interval=0.25)

    def run_debugger(self):
        self.build_fixture_env()
        self.start_xvfb()
        self.set_stage("prepare")
        # Let Looseleaf assign the workspace identity, then seed the graph only
        # while the window is closed. No live autosave authority is bypassed.
        self.launch_app("prepare", settle=False)
        self.wait_workspace_ready()
        self.send_wm_delete(self.win)
        self.wait_app_exit()
        graph = two_adders()
        self.graph_path.write_text(json.dumps(graph))
        self.launch_app("debugger")

        self.set_stage("step-wide")
        self.click(800, 360)  # downstream node
        self.click(1100, 644)  # Debug & test
        self.scroll(1204, 595, 5, 20)
        self.scroll(1197, 545, 4, 5)
        self.expect_screen("debug-controls", "History off", "Break here", "Step canvas")
        self.click(1050, 541)  # keep five runs
        self.click(1182, 484)  # breakpoint on the second node
        self.click(1043, 480)  # execute exactly one node
        self.expect_screen("stepped-wide", "Continue", "Step", "Ready", "Complete")

        self.set_stage("breakpoint-narrow")
        self.xdo("windowsize", self.win, 520, 420)
        time.sleep(0.5)
        self.expect_screen("stepped-narrow", "Continue", "Step", "10 total")
        self.click(259, 382)  # finish one step
        self.expect_screen("complete", "20 total", "Run canvas")
        self.click(200, 380)  # a fresh run must stop at the breakpoint
        self.scroll(411, 253, 5, 6)
        self.expect_screen("breakpoint", "Paused before Add numbers", "Keep 5", "Continue")
        self.click(310, 134)
        self.scroll(411, 253, 5, 3)
        self.expect_screen("comparison", "Outputs unchanged", "Capture")

        self.set_stage("fixture")
        self.click(310, 289)  # capture the target's real inputs and result
        self.scroll(411, 253, 5, 2)
        self.click(310, 266)  # Test offline
        self.expect_screen("fixture", "Expect total 20", "Passed", "all outputs match")
        self.send_wm_delete(self.win)
        self.wait_app_exit()
        self.check(self.read_json(self.graph_path) == graph, "debug session changed the saved graph")
        self.check(all(r["kind"] in ("version", "list_models") for r in self.read_pi_log()),
                   "unexpected generation request")
        self.assert_no_unexpected_provider_invocations()
        self.write_run_info(result="pass")
        self.success = True
        self.log("[pass] stepping, breakpoints, comparison and offline fixture")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--artifacts")
    args = parser.parse_args()
    if os.environ.get(OPT_IN_ENV) != "1":
        parser.error("set %s=1 to launch Looseleaf on a private Xvfb" % OPT_IN_ENV)
    for tool in ("magick", "import", "tesseract"):
        if not shutil.which(tool):
            parser.error("missing %s on PATH" % tool)
    runner = DebuggerSmoke(require_preflight(args.binary), args.artifacts, False)
    try:
        runner.run_debugger()
    except SmokeFailure as failure:
        runner.report_failure(failure)
        return 1
    finally:
        runner.cleanup()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
