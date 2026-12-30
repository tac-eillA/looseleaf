#!/usr/bin/env python3
"""Exercise workspace recovery, profiles, search and manual folder sync offline."""
import argparse
import json
import os
import time

from run_smoke import OPT_IN_ENV, SmokeFailure, SmokeRunner, require_preflight


class ProjectSmoke(SmokeRunner):
    def tools(self):
        self.key("ctrl+k")
        self.type_text("project tools")
        self.key("Return", settle=0.6)

    def close(self):
        self.send_wm_delete(self.win)
        self.wait_app_exit()

    def run_projects(self):
        self.build_fixture_env()
        self.start_xvfb()
        self.set_stage("snapshot")
        self.launch_app("snapshot")
        self.wait_workspace_ready()
        root = self.graph_path.parent
        settings = root / "project.json"
        original = self.read_canvases()["active"]
        self.tools()
        self.click(345, 266)
        self.wait_for("snapshot created", lambda: (
            len(list((root / "revisions").glob("*.snapshot.*.json"))) == 1,
            "missing recovery point"), 4)
        point = next((root / "revisions").glob("*.snapshot.*.json"))
        self.click(480, 265)
        self.check(self.read_json(settings)["rolling"], "rolling saves were not enabled")
        self.click(475, 202)
        self.click(330, 335)
        self.key("ctrl+a")
        self.type_text("Demo")
        self.click(330, 423)
        self.type_text("days=7")
        self.click(355, 565)
        profile = self.read_json(settings)
        self.check(profile["active"] == "Demo" and profile["profiles"]["Demo"] == {"days": "7"},
                   "workspace profile was not saved")
        self.click(316, 202)
        self.click(924, 391)
        self.check(len(self.read_canvases()["canvases"]) == 1, "review mutated the canvas list")
        self.click(333, 301)
        book = self.wait_canvases("restored as copy", lambda b:
                                  len(b["canvases"]) == 2 and b["active"] != original)
        copy = root / "canvases" / (book["active"] + ".json")
        self.check(self.read_json(copy) == self.read_json(point), "restored graph changed")
        self.close()

        self.set_stage("transfer")
        # A disposable folder stands in for a mounted sync service. Only set
        # this path while the test window is closed. No network or portal.
        folder = self.sandbox / "shared"
        folder.mkdir()
        profile["sync_folder"] = str(folder)
        settings.write_text(json.dumps(profile))
        self.launch_app("transfer")
        self.tools()
        self.click(399, 202)
        self.check(not list(folder.iterdir()), "unexpected automatic sync")
        self.click(341, 434)
        self.wait_for("publish", lambda: (len(list(folder.glob("*.json"))) == 1,
                                          "missing manual backup"), 5)
        archive = self.read_json(next(folder.glob("*.json")))
        self.check(set(archive) == {"looseleaf_project", "canvases"} and
                   len(archive["canvases"]) == 2 and
                   archive["canvases"][1]["graph"] == self.read_json(point),
                   "unexpected backup contents")

        self.set_stage("search")
        self.click(551, 203)
        self.type_text("Canvas 1")
        self.key("Return", settle=0.6)
        self.xdo("windowsize", self.win, 520, 420)
        time.sleep(0.6)
        self.xdo("windowsize", self.win, 1320, 860)
        time.sleep(0.6)
        self.click(996, 430)
        self.wait_canvases("search selected original", lambda b: b["active"] == original)
        self.close()
        self.check(all(r["kind"] in ("version", "list_models") for r in self.read_pi_log()),
                   "unexpected generation request")
        self.assert_no_unexpected_provider_invocations()
        self.write_run_info(result="pass")
        self.success = True
        self.log("[pass] recovery, profiles, manual sync and search")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--artifacts")
    args = parser.parse_args()
    if os.environ.get(OPT_IN_ENV) != "1":
        parser.error("set %s=1 to launch Looseleaf on a private Xvfb" % OPT_IN_ENV)
    runner = ProjectSmoke(require_preflight(args.binary), args.artifacts, False)
    try:
        runner.run_projects()
    except SmokeFailure as failure:
        runner.report_failure(failure)
        return 1
    finally:
        runner.cleanup()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
