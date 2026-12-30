#!/usr/bin/env python3
"""Exercise Dictate with synthetic PCM and private local speech helper fixtures."""
import argparse
import json
import os
import sys
import time

from run_debugger import DebuggerSmoke, two_adders
from run_smoke import OPT_IN_ENV, SmokeFailure, require_preflight


class VoiceSmoke(DebuggerSmoke):
    def fixture(self, name, code):
        script = self.bin_dir / name
        script.write_text("#!" + sys.executable + "\n" + code)
        script.chmod(0o700)
        return str(script)

    def configure_helpers(self):
        # No real device, system synthesizer, model, or account is used.
        self.fixture("pw-record", """
import math, pathlib, struct, sys, time
pathlib.Path(__file__).with_name("microphone").write_text(" ".join(sys.argv[1:]))
auto_stop = pathlib.Path(__file__).with_name("silence").exists()
block = b"".join(struct.pack("<h", int(6000*math.sin(0.18*n))) for n in range(320))
for i in range(800):
    sys.stdout.buffer.write(block if not auto_stop or i < 37 else bytes(640))
    sys.stdout.buffer.flush()
    time.sleep(0.02)
""")
        self.app_env["LOOSELEAF_WHISPER_CLI"] = self.fixture("whisper-cli", """
import pathlib, sys, wave
with wave.open(sys.argv[sys.argv.index("--file")+1], "rb") as wav:
    assert wav.getframerate() == 16000 and wav.getnframes() > 1000
    with pathlib.Path(__file__).with_name("transcriptions").open("a") as log:
        print(wav.getnframes(), file=log)
pathlib.Path(sys.argv[sys.argv.index("--output-file")+1]+".txt").write_text("loose leaf local dictation")
""")
        self.fixture("espeak-ng", """
import pathlib, sys
pathlib.Path(__file__).with_name("spoken").write_text(sys.stdin.read())
""")
        model = self.sandbox / "model.bin"
        model.write_text("fixture")
        self.app_env["LOOSELEAF_WHISPER_MODEL"] = str(model)
        (self.xdg_data / "looseleaf" / "voice.json").write_text(json.dumps({
            "input": "pipewire:fixture", "vocabulary": "loose leaf=Looseleaf\nloo ah=Lua\nlocal host=localhost",
            "suppress_noise": True, "stop_on_silence": True,
        }))

    def close(self):
        self.send_wm_delete(self.win)
        self.wait_app_exit()

    def dictate(self):
        self.key("ctrl+k")
        self.type_text("dictate")
        self.key("Return", settle=0.9)

    def run_voice(self):
        self.build_fixture_env()
        self.configure_helpers()
        # Repeated key events can include a synthetic release on X11.
        self.start_xvfb(auto_repeat=False)
        self.set_stage("prepare")
        self.launch_app("prepare", settle=False)
        self.wait_workspace_ready()
        self.close()
        graph = two_adders()
        graph["nodes"][0]["title"] = "Source sum"
        graph["nodes"][1]["title"] = "Double sum"
        self.graph_path.write_text(json.dumps(graph))
        self.launch_app("voice")

        self.set_stage("push-to-talk")
        self.click(800, 360)
        self.dictate()
        mic = self.bin_dir / "microphone"
        self.check(not mic.exists(), "opening Dictate started recording")
        self.xdo("keydown", "F8")
        self.wait_for("microphone capture", lambda: (mic.exists(), "not started"), 4)
        takes = self.bin_dir / "transcriptions"
        time.sleep(0.5)
        self.check(not takes.exists(), "recording stopped while F8 was held")
        self.xdo("keyup", "F8")
        self.check("--target=fixture" in mic.read_text(), "selected input ignored")
        self.expect_screen("transcript", "Looseleaf local dictation", "Voice tools")
        self.check(len(takes.read_text().splitlines()) == 1, "expected one F8 transcription")
        self.click(1190, 79)
        self.expect_screen("tools", "Read aloud", "Noise suppression", "Add to chat draft",
                           "local host=localhost")
        self.click(1085, 305)
        spoken = self.bin_dir / "spoken"
        self.wait_for("local playback", lambda: (
            spoken.is_file() and spoken.read_text() == "Looseleaf local dictation",
            "missing corrected transcript"), 5)
        self.check(self.read_json(self.graph_path) == graph, "unreviewed graph change")
        self.click(1065, 268)
        self.wait_graph("append description", lambda g:
                        g["nodes"][1]["body"] == "Add a and b.\nLooseleaf local dictation")
        self.key("ctrl+z")
        self.wait_graph("undo dictated description", lambda g: g == graph)

        self.set_stage("voice-navigation-narrow")
        self.dictate()
        self.type_text("next node")
        self.xdo("windowsize", self.win, 520, 420)
        time.sleep(0.65)
        self.click(394, 79)
        self.scroll(380, 301, 5, 3)
        self.expect_screen("navigate", "Show Source sum")
        self.click(298, 298)
        self.expect_screen("inspector", "Source sum", "Inputs")
        self.xdo("windowsize", self.win, 1320, 860)
        time.sleep(0.75)

        self.set_stage("silence-and-draft")
        (self.bin_dir / "silence").touch()
        self.dictate()
        self.click(64, 180)
        # The recorder keeps emitting silence. No Stop click should be needed.
        self.expect_screen("silence", "Looseleaf local dictation")
        counts = takes.read_text().splitlines()
        self.check(len(counts) == 2 and int(counts[1]) >= 32000,
                   "expected a separate recording with trailing silence")
        self.click(1187, 80)
        self.click(1045, 229)
        self.expect_screen("draft", "local dictation", "Read-only", "fake-vision", "Context")
        self.close()
        self.check(self.read_json(self.graph_path) == graph, "navigation or chat modified graph")
        self.check(all(r["kind"] in ("version", "list_models") for r in self.read_pi_log()),
                   "unexpected generation request")
        self.assert_no_unexpected_provider_invocations()
        self.write_run_info(result="pass")
        self.success = True
        self.log("[pass] push-to-talk, playback, node undo, navigation, silence and chat draft")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--artifacts")
    args = parser.parse_args()
    if os.environ.get(OPT_IN_ENV) != "1":
        parser.error("set %s=1 to launch Looseleaf on a private Xvfb" % OPT_IN_ENV)
    runner = VoiceSmoke(require_preflight(args.binary, ocr=True), args.artifacts, False)
    try:
        runner.run_voice()
    except SmokeFailure as failure:
        runner.report_failure(failure)
        return 1
    finally:
        runner.cleanup()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
