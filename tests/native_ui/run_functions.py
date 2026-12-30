#!/usr/bin/env python3
"""Offline GPUI checks for explicit draft tests and reviewed function updates."""
import argparse
import json
import os
import time
from uuid import uuid4

from run_smoke import COORD, OPT_IN_ENV, SmokeFailure, SmokeRunner, require_preflight


def function_record():
    node = {
        "id": str(uuid4()), "kind": "function", "title": "Double", "body": "Scale a value",
        "x": 0.0, "y": 0.0, "image_ids": [], "input_values": {"value": "12"},
        "blueprint": {
            "inputs": ["value"], "outputs": ["result"],
            "code": "return function(input) return {result = input.value * 2} end",
        },
    }
    return {
        "version": 1, "name": "Scale a value", "description": "Multiply by two",
        "info": {"id": str(uuid4()), "revision": 1, "folder": "Math",
                 "tags": "number, operations", "favorite": True},
        "graph": {"version": 1, "nodes": [node], "edges": [], "images": []},
    }


class FunctionSmoke(SmokeRunner):
    def browser(self):
        self.open_library()
        self.click(*COORD["functions_tab"])

    def run_functions(self):
        self.build_fixture_env()
        self.start_xvfb()
        self.set_stage("draft")
        path = self.xdg_data / "looseleaf" / "functions.json"
        item = function_record()
        path.write_text(json.dumps([item]))
        self.launch_app("functions")
        self.wait_workspace_ready()
        self.click(*COORD["sidebar"])
        self.browser()
        self.click(550, 385)  # open saved definition
        self.click(1144, 48)  # Details & test
        self.click(82, 183, settle=0.8)  # Test draft
        self.expect_screen("draft-result", "1 of 1 executable nodes completed", '"result":24')
        self.xdo("windowsize", self.win, 520, 420)
        time.sleep(0.5)
        self.check(self.read_json(path) == [item], "testing modified the saved definition")
        self.xdo("windowsize", self.win, 1320, 860)
        time.sleep(0.5)
        self.click(1195, 48)  # Editor
        self.click(66, 48)  # Back
        self.click(812, 385)  # Link
        old = self.wait_graph("link", lambda g: g["nodes"][-1]["links"][0]["revision"] == 1)
        self.check(old["nodes"][-1]["links"][0]["function"] == item["info"]["id"],
                   "link points to the wrong function")

        self.set_stage("nested")
        # Simulate a new library version while the browser is closed.
        item["info"]["revision"] = 2
        node = item["graph"]["nodes"][0]
        node["title"] = "Triple"
        node["blueprint"]["code"] = "return function(input) return {result = input.value * 3} end"
        path.write_text(json.dumps([item]))
        self.click(1167, 248)  # select linked card
        self.browser()
        self.click(*COORD["new_function"])
        self.type_text("Outer")
        self.click(1164, 54)
        self.click(1212, 332)  # Link in draft
        self.click(*COORD["save_function"])
        self.wait_for("nested dependency", lambda: (
            len(self.read_json(path)) == 2, "outer function was not saved"), 6.0)
        outer = self.read_json(path)[0]
        self.check(outer["name"] == "Outer" and
                   outer["graph"]["nodes"][0]["links"][0]["revision"] == 2,
                   "the nested child was not pinned at v2")

        self.set_stage("review")
        self.click(818, 336)  # Review update
        self.xdo("windowsize", self.win, 520, 420)
        time.sleep(0.5)
        self.check(self.read_json(self.graph_path) == old, "review changed the graph")
        self.click(64, 108)  # Cancel
        self.xdo("windowsize", self.win, 1320, 860)
        time.sleep(0.5)
        self.check(self.read_json(self.graph_path) == old, "cancel changed the graph")
        self.click(818, 336)
        self.click(917, 288)  # Apply update
        new = self.wait_graph("v2", lambda g: g["nodes"][-1]["title"] == "Triple")
        current = new["nodes"][-1]
        self.check(current["links"][0]["revision"] == 2 and
                   current["blueprint"] == node["blueprint"] and
                   current["id"] == old["nodes"][-1]["id"] and
                   current["input_values"] == old["nodes"][-1]["input_values"],
                   "approved update changed identity or input data")
        self.key("ctrl+z")
        self.wait_graph("exact undo", lambda g: g == old)
        self.check(all(r["kind"] in ("version", "list_models") for r in self.read_pi_log()),
                   "unexpected generation request")
        self.assert_no_unexpected_provider_invocations()
        self.write_run_info(result="pass")
        self.success = True
        self.log("[pass] isolated function draft, nested link, review, cancel, apply and undo")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--artifacts")
    args = parser.parse_args()
    if os.environ.get(OPT_IN_ENV) != "1":
        parser.error("set %s=1 to launch Looseleaf on a private Xvfb" % OPT_IN_ENV)
    runner = FunctionSmoke(require_preflight(args.binary, ocr=True), args.artifacts, False)
    try:
        runner.run_functions()
    except SmokeFailure as failure:
        runner.report_failure(failure)
        return 1
    finally:
        runner.cleanup()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
