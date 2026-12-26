{
  description = "Development environment for AdocWeave";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
    in
    {
      devShells.${system}.default = pkgs.mkShell {
        PLAYWRIGHT_CORE = "${pkgs.playwright-driver}";
        BROWSER_FONTS = pkgs.makeFontsConf {
          fontDirectories = [
            pkgs.dejavu_fonts
            pkgs.ipaexfont
          ];
        };
        CHROMIUM = "${pkgs.chromium}/bin/chromium";
        # The downloaded VS Code executable uses the host loader on NixOS.
        VSCODE_LIBRARIES = pkgs.lib.makeLibraryPath (
          with pkgs;
          [
            alsa-lib
            at-spi2-core
            cairo
            cups
            dbus
            expat
            fontconfig
            glib
            gtk3
            libx11
            libxcb
            libxcomposite
            libxdamage
            libxext
            libxfixes
            libxkbcommon
            libxkbfile
            libxrandr
            libgbm
            nspr
            nss
            pango
            systemd
            stdenv.cc.cc
          ]
        );
        packages = [
          (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml)
          pkgs.cargo-make
          pkgs.cargo-deny
          pkgs.xvfb-run
          pkgs.poppler-utils
          pkgs.wasm-bindgen-cli
          pkgs.nodejs_24
          pkgs.git

          # formatter & linter
          pkgs.biome
          pkgs.rumdl
          pkgs.tombi
          pkgs.yamlfmt
          pkgs.yamllint
          pkgs.actionlint
          pkgs.nixfmt
        ];
      };
    };
}
