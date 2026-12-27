{
  description = "omn-shell, a desktop shell for niri built with Rune";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      system = "x86_64-linux";
      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
      rustToolchain = pkgs.rust-bin.stable."1.99.1".default;
      rustPlatform = pkgs.makeRustPlatform {
        cargo = rustToolchain;
        rustc = rustToolchain;
      };
      source = pkgs.lib.cleanSourceWith {
        src = ./.;
        filter = path: type:
          pkgs.lib.cleanSourceFilter path type
          && baseNameOf path != "target"
          && baseNameOf path != "result";
      };
      runtimeLibraries = with pkgs; [
        wayland
        libxkbcommon
        libglvnd
        vulkan-loader
        libx11
        libxcursor
        libxi
        libxrandr
        fontconfig
        freetype
      ];
      # Every git package comes from the same repository and rev, so they share one hash.
      gitPackages = [
        "accesskit_atspi_common-0.21.1"
        "accesskit_macos-0.27.2"
        "accesskit_windows-0.35.2"
        "naga-30.0.1"
        "parley_engine-0.12.0"
        "rune-0.0.1"
        "rune-core-0.0.1"
        "rune-edit-0.0.1"
        "rune-gpu-0.0.1"
        "rune-image-0.0.1"
        "rune-media-0.0.1"
        "rune-motion-0.1.0"
        "rune-spell-0.0.1"
        "rune-staging-0.0.1"
        "rune-taffy-0.0.1"
        "rune-text-0.0.1"
        "rune-tiny-skia-path-0.11.4"
        "sctk-adwaita-0.10.1"
        "wgpu-hal-30.0.1"
        "winit-0.30.13"
      ];
      # One package recipe for every shell binary: the shared workspace source, its crate
      # selected with buildAndTestSubdir, the same runtime library wrapper and the same
      # documented metadata. The whole-repository source filter stays (one vendor tree, not
      # three) until a crate-local filter proves it saves enough to pay for the workspace copy.
      mkShellPackage = { pname, description }:
        rustPlatform.buildRustPackage {
          inherit pname;
          inherit version;
          src = source;
          buildAndTestSubdir = "crates/${pname}";
          cargoLock = {
            lockFile = ./Cargo.lock;
            outputHashes = pkgs.lib.genAttrs gitPackages (_: "sha256-F86bnJwt58kJ3zkZCeUklQ+HViWcRTekFuFjdOF+pN4=");
          };
          nativeBuildInputs = with pkgs; [ pkg-config makeWrapper ];
          buildInputs = runtimeLibraries;
          doCheck = true;
          # Cargo vendors a git workspace member as `<name>-<version>/`, but `rune-text`
          # includes `../../../rune/assets/*.ttf`; alias whichever `rune-<version>` the
          # lock resolved back to `rune`.
          preBuild = ''
            for dir in "$NIX_BUILD_TOP"/cargo-vendor-dir/rune-[0-9]*; do
              if [ -d "$dir" ]; then
                ln -sfn "$dir" "$NIX_BUILD_TOP/cargo-vendor-dir/rune"
              fi
            done
          '';
          # Only the runtime libraries are wrapped; compositor CLIs (`niri`, `mmsg`,
          # `hyprctl`) stay on the session PATH so a missing backend still reports itself.
          postFixup = ''
            wrapProgram $out/bin/${pname} \
              --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath runtimeLibraries}"
          '';
          meta = {
            inherit description;
            platforms = [ system ];
            mainProgram = pname;
          };
        };
      omn-bar = mkShellPackage {
        pname = "omn-bar";
        description = "Frosted Wayland bar built with Rune";
      };
      omn-dock = mkShellPackage {
        pname = "omn-dock";
        description = "Bottom dock for niri built with Rune";
      };
      omn-settings-app = mkShellPackage {
        pname = "omn-settings-app";
        description = "Shared settings window for the omn-shell bar and dock";
      };
      omn-shell = pkgs.symlinkJoin {
        pname = "omn-shell";
        inherit version;
        paths = [ omn-bar omn-dock omn-settings-app ];
        meta = {
          description = "The omn-shell shell: bar, dock and settings window";
          platforms = [ system ];
          mainProgram = "omn-bar";
        };
      };
      app = program: description: {
        type = "app";
        inherit program;
        meta = { inherit description; };
      };
    in
    {
      packages.${system} = {
        default = omn-bar;
        inherit omn-bar omn-dock omn-settings-app omn-shell;
      };
      apps.${system} = {
        default = app "${omn-bar}/bin/omn-bar" "Frosted Wayland bar built with Rune";
        omn-bar = self.apps.${system}.default;
        omn-dock = app "${omn-dock}/bin/omn-dock" "Magnifying Wayland dock built with Rune";
        omn-settings-app = app "${omn-settings-app}/bin/omn-settings-app" "Shared settings window for the omn-shell bar and dock";
      };
      devShells.${system}.default = pkgs.mkShell {
        packages = [ rustToolchain pkgs.pkg-config ];
        buildInputs = runtimeLibraries;
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibraries;
      };
    };
}
