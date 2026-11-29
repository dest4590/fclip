{
  lib,
  rustPlatform,
  pkg-config,
  makeBinaryWrapper,
  alsa-lib,
  dbus,
  libGL,
  libxkbcommon,
  wayland,
  libx11,
  libxcursor,
  libxrandr,
  libxi,
  ffmpeg,
}:

let
  cargoToml = lib.importTOML ../Cargo.toml;
  # Loaded at start-up (graphics, windows, keyboard), not linked.
  runtimeLibs = [
    libGL
    libxkbcommon
    wayland
    dbus
    libx11
    libxcursor
    libxrandr
    libxi
  ];
in
rustPlatform.buildRustPackage {
  pname = "fclip";
  inherit (cargoToml.package) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ../assets
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    makeBinaryWrapper
  ];
  buildInputs = [
    alsa-lib
    dbus
  ];

  # The real binary keeps the name "fclip": fclip finds its own service by it.
  # gpu-screen-recorder comes from the system (on NixOS with the capability it
  # needs, see programs.gpu-screen-recorder); ffmpeg is added after it.
  postInstall = ''
    mkdir -p $out/libexec/fclip
    mv $out/bin/fclip $out/libexec/fclip/fclip
    makeWrapper $out/libexec/fclip/fclip $out/bin/fclip \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs} \
      --suffix PATH : ${lib.makeBinPath [ ffmpeg ]}

    install -Dm644 assets/fclip.desktop $out/share/applications/fclip.desktop
    install -Dm644 assets/icon.png $out/share/icons/hicolor/512x512/apps/fclip.png
    install -Dm644 assets/fclip.svg $out/share/icons/hicolor/scalable/apps/fclip.svg
    install -Dm644 assets/fclip-symbolic.svg $out/share/icons/hicolor/symbolic/apps/fclip-symbolic.svg
  '';

  meta = {
    description = "Save the last moments of your game and trim clips";
    homepage = "https://github.com/dest4590/fclip";
    license = lib.licenses.gpl3Only;
    platforms = [ "x86_64-linux" ];
    mainProgram = "fclip";
  };
}
