#!/usr/bin/env python3
"""Exercise automation approval and recovery using only a disposable local CSV."""
import argparse
import json
import os
import shutil
import subprocess
import time

from run_debugger import DebuggerSmoke, two_adders
from run_smoke import OPT_IN_ENV, SmokeFailure, require_preflight


def workflow():
    graph = two_adders()
    source, target = graph["nodes"]
    source["title"] = "Minutes plus setup"
    source["input_values"]["a"] = "${automation}"
    source["blueprint"]["code"] = (
        "return function(input) "
        "assert(io == nil and os == nil and require == nil and ffi == nil) "
        "return { total = tonumber(input.a) + input.b } end"
    )
    target["title"] = "Double minutes"
    recipe = {
        "trigger": {"kind": "shortcut"},
        "steps": [
            {"call": {"op": "read_file", "path": "sessions.csv"}},
            {"call": {"op": "parse_csv"}},
            {"pick": "/0/minutes"},
            {"canvas": {"node": target["id"], "output": "total"}},
            {"call": {"op": "create_file", "path": "total.json"}},
        ],
    }
    return graph, recipe


class AutomationSmoke(DebuggerSmoke):
    def close(self):
        self.send_wm_delete(self.win)
        self.wait_app_exit()

    def prepare(self):
        self.build_fixture_env()
        self.start_xvfb()
        self.set_stage("prepare")
        self.launch_app("prepare", settle=False)
        self.wait_workspace_ready()
        self.close()
        self.graph, self.recipe = workflow()
        self.graph_path.write_text(json.dumps(self.graph))
        self.journal = self.ws_dir / ("automation-%s.json" % self.read_canvases()["active"])
        self.folder = self.workspace / "Looseleaf Data"
        self.folder.mkdir()
        self.source = self.folder / "sessions.csv"
        self.source.write_text("name,minutes\nReading,15\n")
        self.output = self.folder / "total.json"
        self.launch_app("automation")

    def open_automation(self):
        self.key("ctrl+k")
        self.type_text("automation")
        self.key("Return", settle=0.55)

    def paste(self):
        # This clipboard belongs to the private display and dies with the paste.
        with subprocess.Popen(
            ["xclip", "-selection", "clipboard", "-in", "-quiet"],
            env=self.tool_env, stdin=subprocess.PIPE, stderr=subprocess.DEVNULL
        ) as clip:
            try:
                clip.stdin.write(json.dumps(self.recipe).encode())
                clip.stdin.close()
                time.sleep(0.2)
                self.key("ctrl+v", settle=0.45)
            finally:
                clip.terminate()

    def wait_status(self, expected):
        def probe():
            record = self.read_json(self.journal)
            valid = (set(record) == {"text", "status"} and record["status"] == expected
                     and json.loads(record["text"]) == self.recipe)
            return valid, record

        return self.wait_for("automation %s" % expected, probe, 6)

    def size(self, width, height):
        self.xdo("windowsize", self.win, width, height)
        time.sleep(0.6)

    def inert(self, reason):
        self.key("F9", settle=0.8)
        self.check(not self.output.exists(), "unexpected file creation " + reason)

    def run_automation(self):
        self.prepare()
        self.set_stage("draft")
        self.open_automation()
        self.expect_screen("recipe", "Examples", "parse_csv", "/0/name", "Save recipe")
        self.check(not self.journal.exists(), "opening the editor saved the example")
        self.click(324, 425)
        self.key("ctrl+a")
        self.paste()
        self.click(455, 545)  # Save recipe
        self.wait_status("saved")
        self.inert("before review")

        self.set_stage("review")
        self.click(340, 545)
        self.expect_screen("review-wide", "Review access", "sessions.csv", "Parse CSV",
                           "Double minutes", "total.json", "Back to draft")
        self.size(520, 420)
        self.scroll(478, 316, 5, 21)
        self.expect_screen("review-narrow", "sessions.csv", "Parse CSV", "total.json")
        self.click(85, 367)  # Back to draft
        self.size(1320, 860)
        self.inert("after cancelling review")
        self.wait_status("saved")

        self.set_stage("shortcut")
        self.click(345, 513)  # Review again (the status message is now gone)
        self.size(520, 420)
        self.scroll(478, 316, 5, 21)
        self.click(201, 367)  # Approve & arm
        self.wait_status("armed")
        self.check(not self.output.exists(), "arming ran the shortcut")
        self.click(84, 323)
        self.expect_screen("paused", "Triggers paused", "Resume triggers")
        self.inert("while paused")
        self.click(84, 323)  # resume and leave the job in the background
        self.key("Escape")
        self.key("F9")
        # Source adds 6 to 15 minutes, then two wires send 21 to both target inputs.
        self.wait_for("two-worker result", lambda: (
            self.output.exists() and self.read_json(self.output) == 42,
            self.read_json(self.journal)), 8)
        self.wait_status("armed")
        self.size(1320, 860)
        self.open_automation()
        self.expect_screen("completed", "Latest result", "Background job", "Pause triggers")
        self.click(458, 441)  # Stop & revoke
        self.wait_status("stopped")
        self.check(self.read_json(self.output) == 42, "stopping removed the committed result")
        self.output.unlink()
        self.inert("after revocation")

        self.set_stage("recovery")
        self.click(996, 262)  # clear the in-memory output
        self.click(342, 545)  # explicitly arm once more
        self.size(520, 420)
        self.scroll(478, 316, 5, 21)
        self.click(201, 367)
        self.wait_status("armed")
        # Stop only this isolated process, leaving an armed journal at rest.
        self.stop_app()
        self.launch_app("restart")
        self.inert("on restart")
        self.open_automation()
        self.expect_screen("recovery", "Previous trigger is off", "Save recipe")
        self.inert("after reopening the saved recipe")
        self.close()
        self.check(self.read_json(self.graph_path) == self.graph, "job modified the graph")
        self.check(self.source.read_text() == "name,minutes\nReading,15\n", "input changed")
        self.check(all(r["kind"] in ("version", "list_models") for r in self.read_pi_log()),
                   "unexpected generation request")
        self.assert_no_unexpected_provider_invocations()
        self.write_run_info(result="pass")
        self.success = True
        self.log("[pass] approval, pause, CSV through two LuaJIT workers, revoke and recovery")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--artifacts")
    args = parser.parse_args()
    if os.environ.get(OPT_IN_ENV) != "1":
        parser.error("set %s=1 to launch Looseleaf on a private Xvfb" % OPT_IN_ENV)
    for tool in ("magick", "import", "tesseract", "xclip"):
        if not shutil.which(tool):
            parser.error("missing %s on PATH" % tool)
    runner = AutomationSmoke(require_preflight(args.binary), args.artifacts, False)
    try:
        runner.run_automation()
    except SmokeFailure as failure:
        runner.report_failure(failure)
        return 1
    finally:
        runner.cleanup()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
