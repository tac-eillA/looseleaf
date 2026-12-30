{ pkgs ? import <nixpkgs> { } }:

let
  # Opt-in speech_graph test tools are added only when the test is enabled,
  # so normal development shells do not pull in audio/video machinery.
  speechTestTools =
    if builtins.getEnv "LOOSELEAF_SPEECH_GRAPH_E2E" != "" then [
      pkgs.ffmpeg-headless
      pkgs.espeak-ng
    ] else [];
in
pkgs.mkShell {
  packages = with pkgs; [
    pkg-config
    (python3.withPackages (ps: [ ps.pillow ]))

    # Native libraries linked by gpui on Linux.
    freetype          # freetype-sys / zed-font-kit
    libxkbcommon      # xkbcommon crate (links libxkbcommon and libxkbcommon-x11)

    # C/asm toolchain for aws-lc-sys (via ureq -> rustls), plus build scripts.
    cmake
    clang
    perl

    # Local speech-to-text (CPU) used by crates/storage/src/speech.rs.
    whisper-cpp
  ] ++ lib.optionals stdenv.hostPlatform.isLinux [ libxcb vulkan-headers vulkan-loader shaderc ] ++ speechTestTools;

  shellHook = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
    # GPUI loads Wayland at runtime, so the linker cannot infer this path.
    # Keep it in the executable for launches outside the development shell.
    export NIX_LDFLAGS="-rpath ${pkgs.lib.makeLibraryPath [ pkgs.wayland ]} $NIX_LDFLAGS"
  '' + ''
    # The speech-to-graph fixture checks Pi's exact environment. Use the plain
    # interpreter there because the Pillow wrapper adds PYTHONNOUSERSITE.
    export LOOSELEAF_TEST_PYTHON3="''${LOOSELEAF_TEST_PYTHON3:-${pkgs.python3}/bin/python3}"
  '';

  # Captured at compile time by crates/storage/src/speech.rs so the GUI app can still find
  # whisper-cli when launched outside nix-shell (where PATH is minimal).
  LOOSELEAF_WHISPER_CLI_BUILD = "${pkgs.whisper-cpp}/bin/whisper-cli";
}
