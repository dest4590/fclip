{
  description = "fclip: save the last moments of your game and trim clips";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        fclip = pkgs.callPackage ./nix/package.nix { };
        default = fclip;
      });

      # `nix run github:dest4590/fclip` starts the service and the window;
      # with arguments it passes them on (`nix run ... -- clip`).
      apps = forAllSystems (
        pkgs:
        let
          fclip = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
          run = pkgs.writeShellScript "fclip-run" ''
            if [ $# -eq 0 ]; then exec ${fclip}/bin/fclip start; fi
            exec ${fclip}/bin/fclip "$@"
          '';
        in
        {
          default = {
            type = "app";
            program = "${run}";
          };
        }
      );

      overlays.default = final: _prev: { fclip = final.callPackage ./nix/package.nix { }; };
    };
}
