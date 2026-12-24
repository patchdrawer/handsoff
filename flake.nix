{
  description = "Handsoff: control your Linux desktop with your voice";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, rust-overlay, flake-utils, ... }:
    flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
        };

        rustToolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = [ "rust-src" "rust-analyzer" "clippy" "rustfmt" ];
        };

        modelName = "sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20";
        model = pkgs.runCommand modelName
          {
            src = pkgs.fetchurl {
              url = "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/${modelName}.tar.bz2";
              sha256 = "68447f4fbc67e70eee3a93961f36e81e98f47aef73ce7e7ca00885c6cd3616a6";
            };
          } ''
          mkdir $out
          tar xf $src -C $out --strip-components=1
        '';
      in
      {
        packages.model = model;

        devShells.default = pkgs.mkShell {
          buildInputs = [
            rustToolchain
            pkgs.sherpa-onnx
            pkgs.onnxruntime
            pkgs.pipewire
          ];

          # Without this the sherpa-onnx crate downloads prebuilt binaries
          SHERPA_ONNX_LIB_DIR = "${pkgs.sherpa-onnx}/lib";
          HANDSOFF_MODEL_DIR = "${model}";
          RUST_SRC_PATH = "${rustToolchain}/lib/rustlib/src/rust/library";
        };
      });
}
