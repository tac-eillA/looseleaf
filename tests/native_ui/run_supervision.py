#!/usr/bin/env python3
"""Exercise review, checkpoint and rollback in Looseleaf with a disposable Git worktree."""
import argparse
import json
import os
import shutil
import subprocess
import time

from run_debugger import DebuggerSmoke
from run_smoke import OPT_IN_ENV, SmokeFailure, require_preflight


class SupervisionSmoke(DebuggerSmoke):
    def command(self, name):
        self.key("ctrl+k")
        self.type_text(name)
        self.key("Return", settle=0.65)

    def resize(self, width, height):
        self.xdo("windowsize", self.win, width, height)
        time.sleep(0.55)

    def git(self, *args):
        return subprocess.check_output(
            [self.app_env["LOOSELEAF_GIT_CLI"], *args], env=self.app_env,
            cwd=self.workspace, text=True, stderr=subprocess.STDOUT)

    def prepare(self):
        self.build_fixture_env()
        self.start_xvfb()
        self.set_stage("prepare")
        self.app_env["LOOSELEAF_GIT_CLI"] = shutil.which("git")
        self.git("init", "-b", "fixture")
        self.target = self.workspace / "story.txt"
        self.unrelated = self.workspace / "draft.txt"
        self.target.write_text("Initial draft\n")
        self.unrelated.write_text("Unrelated\n")
        self.git("add", ".")
        self.git("-c", "user.name=Looseleaf fixture", "-c", "user.email=fixture@example.invalid",
                 "commit", "-m", "First draft")
        self.unrelated.write_text("Staged work\n")
        self.git("add", "draft.txt")
        self.target.write_text("Uncommitted paragraph\n")
        self.unrelated.write_text("Unstaged work\n")
        self.index = self.git("ls-files", "--stage")
        self.gate = self.sandbox / "finish"
        settings = self.xdg_data / "looseleaf" / "settings.json"
        settings.write_text(json.dumps(dict(self.read_json(settings), guidance="Keep every draft")))
        # Specialize the private launcher, leaving the default fixture fail-closed.
        source = self.fake_pi.read_text()
        marker = '    is_capture = ('
        self.check(marker in source, "unexpected fixture source")
        source = source.replace(marker, f'''
    if os.getcwd() == {str(self.workspace)!r} and "Revise the story" in prompt:
        from pathlib import Path
        import time
        record.update(kind="build", prompt=prompt)
        append_log(os.environ["LOOSELEAF_FAKE_PI_LOG"], record)
        assert "read,bash,edit,write,grep,find,ls" in argv
        emit({{"type":"tool_execution_start", "toolName":"read", "args":{{"path":"story.txt"}}}})
        Path("story.txt").write_text("Revised paragraph\\n")
        for _ in range(900):
            if Path({str(self.gate)!r}).exists():
                break
            time.sleep(0.1)
        emit({{"type":"message_end","message":{{"role":"assistant",
              "content":[{{"type":"text", "text":"Revised the story."}}], "stopReason":"stop",
              "usage":{{"input":42, "output":8, "cost":{{"total":0.125}}}}}}}})
        return 0
''' + marker)
        self.fake_pi.write_text(source)
        self.launch_app("supervision")
        self.wait_workspace_ready()

    def builds(self):
        return [row for row in self.read_pi_log() if row["kind"] == "build"]

    def run_supervision(self):
        self.prepare()
        self.set_stage("routing")
        self.command("model routing")
        self.expect_screen("model-routing", "Proposals", "Generation", "Discover",
                           "Follows picker", "fake-vision")
        self.click(915, 346)  # Pin just the Build role.
        pins = self.xdg_data / "looseleaf" / "model-routes.json"
        self.check(list(self.read_json(pins)["pins"]) == ["build"], "wrong role pinned")
        self.send_wm_delete(self.win)
        self.wait_app_exit()
        settings = self.xdg_data / "looseleaf" / "settings.json"
        settings.write_text(json.dumps(dict(self.read_json(settings), model="looseleaf-fake/reader")))
        self.launch_app("routed")
        self.set_stage("review")
        self.key("ctrl+2")
        self.type_text("Revise the story")
        self.click(1014, 512)  # Ask context
        self.resize(520, 420)
        self.expect_screen("ask-narrow", "Review chat context", "Keep every draft", "reader")
        self.key("Escape")
        self.resize(1320, 860)
        self.click(515, 510)
        self.key("ctrl+Return")
        self.expect_screen("build-review", "Authorize workspace build", "Keep every draft",
                           "Revise the story", "fake-vision", "checkpoints")
        self.key("Escape")
        self.key("ctrl+Return")
        self.resize(520, 420)
        self.expect_screen("build-narrow", "Authorize workspace build", "Cancel", "Authorize")
        self.key("End")
        self.expect_screen("prompt-narrow", "Keep every draft", "Revise the story")
        self.key("Home")
        self.expect_screen("review-top", "Workspace", "fake-vision")
        self.check(not self.builds() and self.target.read_text() == "Uncommitted paragraph\n",
                   "preview or cancellation started a build")

        self.set_stage("live")
        self.click(422, 369)
        self.wait_for("approved write", lambda: (
            self.target.read_text() == "Revised paragraph\n", self.target.read_text()), 6)
        self.command("agent tasks")
        self.expect_screen("tools-narrow", "Workspace build", "Recent tool events", "story.txt")
        self.resize(1320, 860)
        self.expect_screen("tasks-wide", "Running", "story.txt", "Copy safe log")
        self.gate.touch()
        self.expect_screen("usage", "Finished", "42 input tokens", "8 output tokens", "0.125")
        self.check(len(self.builds()) == 1, "wrong number of builds")
        request = self.builds()[0]
        self.check(request["prompt"] == "Guidance:\nKeep every draft\n\nUser request:\nRevise the story",
                   "unexpected outgoing context")
        self.check("fake-vision" in request["argv"], "build did not use pinned provider")
        self.click(858, 230)
        log = self.tool_run(["xclip", "-selection", "clipboard", "-out"]).stdout
        self.check("Pi | Build | Finished" in log and "Tool events 1" in log and
                   all(s not in log for s in ("story", "draft", "Workspace", "fake-vision", "0.125")),
                   "unsafe or missing diagnostic log")

        self.set_stage("git")
        self.click(415, 172)
        self.click(372, 172)
        self.expect_screen("status", "fixture", "story.txt", "draft.txt")
        self.click(448, 172)
        self.expect_screen("branches", "fixture", "current branch")
        self.click(534, 172)
        self.expect_screen("commits", "First draft")
        self.click(619, 172)
        self.expect_screen("unstaged", "Revised paragraph", "Unstaged work")
        self.click(700, 172)
        self.expect_screen("staged", "Staged work", "Unrelated")
        self.click(310, 172)
        self.expect_screen("changes", "Modified", "story.txt", "Review")
        self.click(993, 325)
        self.expect_screen("file-review", "Restore file", "Uncommitted paragraph", "Revised paragraph")
        self.resize(520, 420)
        self.scroll(403, 348, 5, 14)
        self.expect_screen("file-narrow", "From line 1", "Uncommitted paragraph", "Revised paragraph")
        self.click(165, 286)
        self.scroll(403, 348, 5, 12)
        self.expect_screen("confirm-restore", "entire file", "concurrent edits")
        self.check(self.target.read_text() == "Revised paragraph\n", "restored before confirmation")
        self.click(215, 286)
        self.wait_for("restored original local edits", lambda: (
            self.target.read_text() == "Uncommitted paragraph\n", self.target.read_text()), 6)
        self.check(self.unrelated.read_text() == "Unstaged work\n" and
                   self.git("ls-files", "--stage") == self.index, "changed unrelated work")
        self.set_stage("offline-updates")
        self.command("looseleaf updates")
        self.expect_screen("updates-narrow", "Installed", "Check for updates")
        self.resize(1320, 860)
        self.expect_screen("updates", "Check for updates", "Agent supervision")
        self.send_wm_delete(self.win)
        self.wait_app_exit()
        self.check(all(r["kind"] in ("version", "list_models", "build") for r in self.read_pi_log()),
                   "unexpected model request")
        self.assert_no_unexpected_provider_invocations()
        self.write_run_info(result="pass")
        self.success = True
        self.log("[pass] route, context, one approval, live tool, usage, safe log, Git and restore")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--artifacts")
    args = parser.parse_args()
    if os.environ.get(OPT_IN_ENV) != "1":
        parser.error("set %s=1 for a private Xvfb session" % OPT_IN_ENV)
    for tool in ("magick", "import", "tesseract", "xclip", "git"):
        if not shutil.which(tool):
            parser.error("missing %s on PATH" % tool)
    runner = SupervisionSmoke(require_preflight(args.binary), args.artifacts, False)
    try:
        runner.run_supervision()
    except SmokeFailure as failure:
        runner.report_failure(failure)
        return 1
    finally:
        runner.cleanup()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
