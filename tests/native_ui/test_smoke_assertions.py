#!/usr/bin/env python3
"""Isolated negative tests for the native UI smoke assertions.

These tests do not launch Looseleaf, Xvfb, or any external command. They construct
a valid fake Pi capture record and mutate one isolated field at a time to make
sure the checked-in smoke assertions reject unsafe PATH, environment, provider
credential, tool-flag and attachment states instead of silently passing.
"""

import copy
import hashlib
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import run_smoke  # noqa: E402


class SmokeAssertionTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="looseleaf-smoke-assertions-")
        self.root = Path(self._tmp.name).resolve()
        sandbox = self.root / "sandbox"
        for name in (
            "home",
            "config",
            "data/looseleaf",
            "cache",
            "state",
            "tmp",
            "runtime",
            "work/Workspace",
            "bin",
        ):
            (sandbox / name).mkdir(parents=True, exist_ok=True)
        artifacts = self.root / "artifacts"
        (artifacts / "received-images").mkdir(parents=True, exist_ok=True)

        self.runner = object.__new__(run_smoke.SmokeRunner)
        self.runner.sandbox = sandbox
        self.runner.artifacts = artifacts
        self.runner.workspace = sandbox / "work" / "Workspace"
        self.runner.build_fixture_env()
        self.runner.display = ":321"
        self.runner.xauth = sandbox / "Xauthority"
        self.runner.xauth.touch(mode=0o600)
        self.runner.baseline_titles = []
        self.runner.evidence = {}
        self.runner.stage = "assertion-test"
        self.runner.log = lambda _message: None

        self.cwd = self.runner.tmp / "job"
        self.cwd.mkdir()
        self.png = self.make_png()
        self.source = self.runner.tmp / "capture.png"
        self.saved = self.runner.artifacts / "received-images" / "capture.png"
        self.source.write_bytes(self.png)
        self.saved.write_bytes(self.png)
        self.record = self.make_record()

    def make_png(self, width=480, height=220, *, ink=True, offset=0, extra=False):
        # Draw a real crop at an arbitrary uniform scale. Coordinates are
        # relative to the marquee, independent of the renderer's zoom.
        image = Image.new("RGB", (width, height), "white")
        draw = ImageDraw.Draw(image)
        if ink:
            draw.line([(80 + offset, 100), (240 + offset, 100), (300 + offset, 140)],
                      fill="black", width=12)
        if extra:
            draw.line([(445, 20), (445, 190)], fill="black", width=12)
        data = io.BytesIO()
        image.save(data, "PNG")
        return data.getvalue()

    def set_attachment_png(self, records, width, height):
        self.set_attachment_bytes(records, self.make_png(width, height))

    def set_attachment_bytes(self, records, png):
        self.source.write_bytes(png)
        self.saved.write_bytes(png)
        attachment = records[0]["attachments"][0]
        attachment["bytes"] = len(png)
        attachment["sha256"] = hashlib.sha256(png).hexdigest()

    def tearDown(self):
        self._tmp.cleanup()

    def make_record(self):
        env = {
            "HOME": str(self.runner.home),
            "TMPDIR": str(self.runner.tmp),
            "PATH": str(self.runner.bin_dir),
            "DISPLAY": self.runner.display,
            "XAUTHORITY": str(self.runner.xauth),
            "LOOSELEAF_PI_CLI": str(self.runner.fake_pi),
            "LOOSELEAF_OPENCODE_CLI": str(self.runner.dummy_opencode),
            "LOOSELEAF_CODEX_CLI": str(self.runner.dummy_codex),
            "LOOSELEAF_CLAUDE_CLI": str(self.runner.dummy_claude),
            "XDG_CONFIG_HOME": str(self.runner.xdg_config),
            "XDG_DATA_HOME": str(self.runner.xdg_data),
            "XDG_CACHE_HOME": str(self.runner.xdg_cache),
            "XDG_STATE_HOME": str(self.runner.xdg_state),
            "XDG_RUNTIME_DIR": str(self.runner.xdg_runtime),
        }
        argv = [
            "--mode",
            "json",
            "--print",
            "--no-session",
            "--offline",
            "--no-extensions",
            "--no-mcp",
            "--no-skills",
            "--no-prompt-templates",
            "--no-themes",
            "--no-approve",
            "--no-context-files",
            "--no-tools",
            "--exclude-tools",
            "*",
            "--system-prompt",
            "system",
            "--append-system-prompt",
            "",
            "--provider",
            "looseleaf-fake",
            "--model",
            "fake-vision",
            "@%s" % self.source,
        ]
        return {
            "kind": "proposal",
            "argv": argv,
            "cwd": str(self.cwd),
            "cwd_entries": [],
            "env": env,
            "env_keys": sorted(list(env.keys()) + ["LOOSELEAF_FAKE_PI_LOG", "LANG"]),
            "prompt": "Interpret the attached hand-drawn sketch\nDo NOT use any tools",
            "attachments": [
                {
                    "path": str(self.source),
                    "basename": self.source.name,
                    "bytes": len(self.png),
                    "sha256": hashlib.sha256(self.png).hexdigest(),
                    "saved": str(self.saved),
                }
            ],
        }

    def records(self):
        return [copy.deepcopy(self.record)]

    def assert_rejected(self, records, expected_message=None):
        with self.assertRaises(run_smoke.SmokeFailure) as caught:
            self.runner.assert_capture_payload(records)
        if expected_message is not None:
            self.assertIn(expected_message, caught.exception.message)

    def test_fixture_env_uses_only_private_path_and_absolute_python_launcher(self):
        env = self.runner.app_env
        self.assertEqual(env["PATH"], str(self.runner.bin_dir))
        self.assertTrue(Path(env["PATH"]).is_absolute())
        self.assertTrue(run_smoke.path_within(env["PATH"], self.runner.sandbox))
        self.assertFalse((self.runner.bin_dir / "python3").exists())
        first_line = self.runner.fake_pi.read_text(encoding="utf-8").splitlines()[0]
        self.assertTrue(first_line.startswith("#!"))
        interpreter = first_line[2:]
        self.assertTrue(os.path.isabs(interpreter))
        self.assertEqual(Path(interpreter), Path(sys.executable).resolve())
        self.assertTrue(os.access(self.runner.fake_pi, os.X_OK))
        overrides = [
            env["LOOSELEAF_PI_CLI"],
            env["LOOSELEAF_OPENCODE_CLI"],
            env["LOOSELEAF_CODEX_CLI"],
            env["LOOSELEAF_CLAUDE_CLI"],
        ]
        self.assertEqual(len(set(overrides)), 4)
        for value in overrides:
            self.assertTrue(os.path.isabs(value))
            self.assertTrue(run_smoke.path_within(value, self.runner.sandbox))
            self.assertTrue(os.access(value, os.X_OK))
            first = Path(value).read_text(encoding="utf-8").splitlines()[0]
            self.assertTrue(first.startswith("#!"))
            self.assertTrue(os.path.isabs(first[2:]))
        self.assertEqual(env["LOOSELEAF_PI_CLI"], str(self.runner.fake_pi))
        self.assertEqual(env["LOOSELEAF_OPENCODE_CLI"], str(self.runner.dummy_opencode))
        self.assertEqual(env["LOOSELEAF_CODEX_CLI"], str(self.runner.dummy_codex))
        self.assertEqual(self.runner.dummy_opencode.name, "opencode")
        self.assertEqual(self.runner.dummy_codex.name, "codex")
        self.assertEqual(self.runner.dummy_claude.name, "claude")
        self.assertEqual(env["LOOSELEAF_CLAUDE_CLI"], str(self.runner.dummy_claude))
        self.assertTrue(run_smoke.path_within(self.runner.unexpected_provider_log, self.runner.sandbox))
        self.assertEqual(self.runner.unexpected_provider_log.stat().st_size, 0)
        markers = ("API_KEY", "TOKEN", "SECRET", "PASSWORD", "CREDENTIAL")
        for key in env:
            upper = key.upper()
            self.assertFalse(any(marker in upper for marker in markers), key)

    def test_editor_copy_rejects_cross_wiring_and_changed_inputs(self):
        def node(key):
            return dict(id=key, kind="function", title="Test", body="Offline",
                        input_values={"minutes": "60"}, x=0, y=0)

        def wire(key, source, target, pin):
            return {"id": key, "from": source, "to": target, "input": pin, "output": pin}

        original = dict(version=1, images=[], nodes=[node(n) for n in "abc"],
                        edges=[wire("1", "a", "c", "news"), wire("2", "b", "c", "research")])
        copied = dict(original, nodes=original["nodes"] + [node("d"), node("e")],
                      edges=original["edges"] + [wire("3", "d", "e", "news")])
        self.runner.assert_editor_copy(original, copied)
        for field, value in (("from", "a"), ("to", "c"), ("input", "research"), ("output", "other")):
            invalid = copy.deepcopy(copied)
            invalid["edges"][-1][field] = value
            with self.subTest(field=field), self.assertRaises(run_smoke.SmokeFailure):
                self.runner.assert_editor_copy(original, invalid)
        copied["nodes"][-1]["input_values"]["minutes"] = "30"
        with self.assertRaises(run_smoke.SmokeFailure):
            self.runner.assert_editor_copy(original, copied)

    def test_valid_record_passes(self):
        self.runner.assert_capture_payload(self.records())

    def test_rejects_ambient_fallback_path_entry(self):
        records = self.records()
        records[0]["env"]["PATH"] += os.pathsep + "/run/current-system/sw/bin"
        self.assert_rejected(records, "expected isolated")

    def test_rejects_empty_relative_duplicate_and_workspace_path_entries(self):
        for suffix in (
            os.pathsep,
            os.pathsep + ".",
            os.pathsep + "relative-bin",
            os.pathsep + str(self.runner.bin_dir),
            os.pathsep + str(self.runner.workspace),
            os.pathsep + os.getcwd(),
        ):
            with self.subTest(suffix=suffix):
                records = self.records()
                records[0]["env"]["PATH"] += suffix
                self.assert_rejected(records, "expected isolated")

    def test_rejects_missing_or_non_string_path(self):
        for value in (None, "", "relative-bin"):
            with self.subTest(value=value):
                records = self.records()
                if value is None:
                    records[0]["env"].pop("PATH", None)
                else:
                    records[0]["env"]["PATH"] = value
                self.assert_rejected(records)

    def test_rejects_wrong_isolated_env_values(self):
        mutations = {
            "HOME": str(self.root / "real-home"),
            "XDG_CONFIG_HOME": str(self.root / "real-config"),
            "XDG_DATA_HOME": str(self.root / "real-data"),
            "XDG_CACHE_HOME": str(self.root / "real-cache"),
            "XDG_STATE_HOME": str(self.root / "real-state"),
            "XDG_RUNTIME_DIR": str(self.root / "real-runtime"),
            "XAUTHORITY": str(self.root / "real-Xauthority"),
            "DISPLAY": ":0",
            "LOOSELEAF_PI_CLI": "/usr/bin/pi",
            "LOOSELEAF_OPENCODE_CLI": "/usr/bin/opencode",
            "LOOSELEAF_CODEX_CLI": "/usr/bin/codex",
            "LOOSELEAF_CLAUDE_CLI": "/usr/bin/claude",
        }
        for key, value in mutations.items():
            with self.subTest(key=key):
                records = self.records()
                records[0]["env"][key] = value
                self.assert_rejected(records, key)
        for key in self.runner.provider_overrides:
            with self.subTest(missing=key):
                records = self.records()
                records[0]["env"].pop(key, None)
                self.assert_rejected(records, key)
        # Cross-wired overrides (e.g. OpenCode pointed at the scripted fake Pi
        # or the dummy Codex launcher) must also fail closed.
        for key, other in (
            ("LOOSELEAF_OPENCODE_CLI", "LOOSELEAF_PI_CLI"),
            ("LOOSELEAF_CODEX_CLI", "LOOSELEAF_PI_CLI"),
            ("LOOSELEAF_OPENCODE_CLI", "LOOSELEAF_CODEX_CLI"),
            ("LOOSELEAF_CLAUDE_CLI", "LOOSELEAF_PI_CLI"),
            ("LOOSELEAF_CLAUDE_CLI", "LOOSELEAF_CODEX_CLI"),
        ):
            with self.subTest(cross_wired=key, to=other):
                records = self.records()
                records[0]["env"][key] = records[0]["env"][other]
                self.assert_rejected(records, key)

    def test_rejects_unexpected_dummy_provider_invocation_marker(self):
        self.runner.unexpected_provider_log.write_text(
            json.dumps({"provider": "opencode", "argv": ["models", "--standalone"], "cwd": str(self.cwd)}) + "\n"
        )
        with self.assertRaises(run_smoke.SmokeFailure) as caught:
            self.runner.assert_capture_payload(self.records())
        self.assertIn("unexpected provider invocation", caught.exception.message)

    def test_rejects_provider_keys_and_forbidden_environment_variables(self):
        for key in ("OPENAI_API_KEY", "ANTHROPIC_API_KEY", "AWS_ACCESS_KEY_ID"):
            with self.subTest(key=key):
                records = self.records()
                records[0]["env_keys"].append(key)
                self.assert_rejected(records, "credential-like")
        for key in ("CODEX_HOME", "CLAUDE_CONFIG_DIR", "PI_CODING_AGENT_DIR", "SSH_AUTH_SOCK"):
            with self.subTest(key=key):
                records = self.records()
                records[0]["env_keys"].append(key)
                self.assert_rejected(records, "forbidden environment")

    def test_rejects_extra_or_tool_enabled_proposal_invocations(self):
        duplicates = self.records()
        duplicates.append(copy.deepcopy(duplicates[0]))
        self.assert_rejected(duplicates, "exactly 1 capture proposal")

        missing_no_tools = self.records()
        missing_no_tools[0]["argv"].remove("--no-tools")
        self.assert_rejected(missing_no_tools, "missing --no-tools")

        with_tools = self.records()
        with_tools[0]["argv"].append("--tools")
        self.assert_rejected(with_tools, "unexpectedly passes --tools")

        missing_exclude = self.records()
        index = missing_exclude[0]["argv"].index("--exclude-tools")
        del missing_exclude[0]["argv"][index : index + 2]
        self.assert_rejected(missing_exclude, "--exclude-tools")

    def test_rejects_prompt_leak_and_bad_attachments(self):
        leaked_prompt = self.records()
        leaked_prompt[0]["prompt"] += "\n%s" % self.runner.workspace
        self.assert_rejected(leaked_prompt, "leaked path")

        workspace_attachment = self.records()
        workspace_attachment[0]["attachments"][0]["path"] = str(
            self.runner.workspace / "capture.png"
        )
        self.assert_rejected(workspace_attachment, "not under the isolated TMPDIR")

        two_attachments = self.records()
        two_attachments[0]["attachments"].append(
            copy.deepcopy(two_attachments[0]["attachments"][0])
        )
        self.assert_rejected(two_attachments, "exactly 1 captured PNG attachment")

        nonempty_cwd = self.records()
        nonempty_cwd[0]["cwd_entries"] = ["leak.txt"]
        self.assert_rejected(nonempty_cwd, "temporary workspace was not empty")

    def test_rejects_crop_that_does_not_match_dragged_region_or_bounds(self):
        wrong_aspect = self.records()
        self.set_attachment_png(wrong_aspect, 600, 500)
        self.assert_rejected(wrong_aspect, "does not match the dragged region")

        non_uniform = self.records()
        self.set_attachment_png(non_uniform, 720, 160)
        self.assert_rejected(non_uniform, "does not match the dragged region")

        too_small = self.records()
        self.set_attachment_png(too_small, 200, 92)
        self.assert_rejected(too_small, "smaller than the dragged region")

        whole_window = self.records()
        self.set_attachment_png(whole_window, 1320, 860)
        self.assert_rejected(whole_window, "whole window")

        for width, height in ((2402, 1100), (2200, 2100)):
            with self.subTest(width=width, height=height):
                records = self.records()
                self.set_attachment_png(records, width, height)
                self.assert_rejected(records, "exceeds the 2400 px")

    def test_rejects_missing_extra_or_corrupt_visible_attachment(self):
        extra = self.records()
        extra_file = self.runner.fake_images / "extra.png"
        extra_file.write_bytes(self.png)
        try:
            self.assert_rejected(extra, "exactly 1 model-visible attachment file")
        finally:
            extra_file.unlink()

        bad_hash = self.records()
        bad_hash[0]["attachments"][0]["sha256"] = "0" * 64
        self.assert_rejected(bad_hash, "sha256 mismatch")

        for data, reason in [(b"not a png", "not a PNG"), (self.png[:44], "invalid PNG"),
                             (self.png[:-16], "invalid PNG")]:
            with self.subTest(length=len(data)):
                records = self.records()
                self.set_attachment_bytes(records, data)
                self.assert_rejected(records, reason)

    def test_rejects_blank_displaced_and_overinclusive_crops(self):
        for change, reason in [
            (dict(ink=False), "missing expected ink"),
            (dict(offset=70), "missing expected ink"),
            (dict(extra=True), "unexpected ink"),
        ]:
            with self.subTest(change=change):
                records = self.records()
                self.set_attachment_bytes(records, self.make_png(**change))
                self.assert_rejected(records, reason)



if __name__ == "__main__":
    unittest.main(verbosity=2)
