# fclip

A replay recorder and clip editor for games on Linux, written in Rust.

fclip keeps the last minutes of your screen in a buffer. Press a key, and that
buffer is saved as a clip, sorted into a folder for the game you were playing.
You can then trim it, or export it for Discord or as a vertical video,
all from the same window.

Recording is done by [gpu-screen-recorder](https://git.dec05eba.com/gpu-screen-recorder/about/),
which encodes on the graphics card, so the cost in frame rate is very small.
fclip works on Wayland.

![The fclip home screen](docs/screenshots/01-home.png)

- [Features](#features)
- [Screenshots](#screenshots)
- [Installation](#installation)
- [First start](#first-start)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Command line](#command-line)
- [Settings](#settings)
- [Clip editor](#clip-editor)
- [Dual GPU recording](#dual-gpu-recording)
- [How it works](#how-it-works)
- [Files and folders](#files-and-folders)
- [Troubleshooting](#troubleshooting)
- [Reporting problems](#reporting-problems)
- [Uninstalling](#uninstalling)
- [Building from source](#building-from-source)
- [License](#license)

## Features

- **Replay buffer** kept in RAM or on disk, from a few seconds up to an hour.
- **Hardware encoding** with H.264, HEVC or AV1 (VAAPI on AMD and Intel, NVENC on NVIDIA), with optional HDR.
- **Global shortcuts** that work in games on Wayland (through the GlobalShortcuts portal).
- **Gamepad shortcut**: save a replay by holding a button combination on your controller.
- **Game detection**: Steam games are recognised by their app id, and each game gets its own clip folder and cover art. Games fclip does not know can be added by hand.
- **Games-only mode**: the buffer runs only while a game is open.
- **Separate audio tracks** for desktop audio and microphone, and optionally one track per app (game, Discord, music), so you can mute or turn down each one later.
- **Microphone noise suppression** and a microphone boost with a soft limiter.
- **Clip editor** with a filmstrip timeline, frame stepping, markers, highlight detection, fullscreen playback, cropping, text, image, video and sound overlays, and a volume for each audio track.
- **Exports**: lossless cut, exact cut, Discord (under 10 MB), vertical 9:16, GIF and MP3.
- **Library** with search, favourites, notes and tags, rename, merging several clips into one, and an optional storage limit.
- **Audio sync** correction for setups where sound and picture drift apart.
- **Dual GPU recording**: play on one graphics card and encode on the other.
- **Self-healing recorder**: if gpu-screen-recorder crashes (driver reset, monitor unplugged), fclip starts it again.
- **Command line** for everything the shortcuts do, for scripts and window manager bindings.
- **Problem reports** from the window or `fclip report`: a report file with your system details and recent logs, and a prefilled GitHub issue.

## Screenshots

Trimming a clip: drag the start and end of the selection on the filmstrip while it plays.

![Trimming a clip in the editor](docs/screenshots/trim-demo.gif)

The library, filtered by game, and the share menu.

![Browsing the clip library](docs/screenshots/library-demo.gif)

The settings tabs.

![Going through the settings](docs/screenshots/settings-demo.gif)

|                                                             |                                                                   |
| ----------------------------------------------------------- | ----------------------------------------------------------------- |
| ![Clip library](docs/screenshots/02-library.png)            | ![Share menu](docs/screenshots/03-share-menu.png)                 |
| ![Clip editor](docs/screenshots/04-editor.png)              | ![Recording settings](docs/screenshots/05-settings-recording.png) |
| ![Game settings](docs/screenshots/06-settings-games.png)    | ![Audio settings](docs/screenshots/07-settings-audio.png)         |
| ![About and problem reports](docs/screenshots/08-about.png) |                                                                   |

## Installation

fclip needs these programs at run time. The packages below pull them in for
you; with the plain binary you install them yourself.

| Program                                                        | Needed for                    | Required    |
| -------------------------------------------------------------- | ----------------------------- | ----------- |
| `gpu-screen-recorder`                                          | Recording                     | Yes         |
| `ffmpeg` (with `ffprobe`)                                      | Trimming, exports, thumbnails | Yes         |
| `xdg-desktop-portal` (with your desktop's backend) or `zenity` | File dialogs                  | Recommended |

### Arch Linux and derivatives (AUR)

Two packages are available. Use an AUR helper such as `yay` or `paru`.

Compiled on your machine from the latest source:

```bash
yay -S fclip-git
```

Ready-made binary, no compiling:

```bash
yay -S fclip-bin
```

Updates come with your normal system update (`yay -Syu`).

### Debian, Ubuntu, Linux Mint, Pop!\_OS (.deb)

Download `fclip_<version>-1_amd64.deb` from the
[releases page](https://github.com/dest4590/fclip/releases/latest), then:

```bash
sudo apt install ./fclip_<version>-1_amd64.deb
```

`apt` installs the dependencies listed in the package. gpu-screen-recorder is
not in the Debian and Ubuntu archives; install it from
[its own instructions](https://git.dec05eba.com/gpu-screen-recorder/about/)
or use the Flatpak or AppImage below.

### Fedora, openSUSE, Nobara (.rpm)

Download `fclip-<version>-1.x86_64.rpm` from the
[releases page](https://github.com/dest4590/fclip/releases/latest), then:

```bash
sudo dnf install ./fclip-<version>-1.x86_64.rpm
```

On openSUSE use `sudo zypper install ./fclip-<version>-1.x86_64.rpm`.

Fedora's own `ffmpeg-free` can't encode H.264 in software, so exports then always
use the GPU. For software exports too, switch to the full ffmpeg from
[RPM Fusion](https://rpmfusion.org/Configuration):
`sudo dnf swap ffmpeg-free ffmpeg --allowerasing`. Install gpu-screen-recorder
from [its own instructions](https://git.dec05eba.com/gpu-screen-recorder/about/)
if your distribution doesn't have it.

### Gentoo (compiled with make)

Download `fclip-<version>.ebuild` from the
[releases page](https://github.com/dest4590/fclip/releases/latest) and put it in
a local overlay:

```bash
sudo mkdir -p /var/db/repos/local/media-video/fclip
sudo cp fclip-<version>.ebuild /var/db/repos/local/media-video/fclip/
cd /var/db/repos/local/media-video/fclip
sudo ebuild fclip-<version>.ebuild manifest
sudo emerge --ask media-video/fclip
```

Portage downloads the source and the Rust crates and compiles fclip.

If you have not set up a local overlay yet, see
[the Gentoo wiki](https://wiki.gentoo.org/wiki/Creating_an_ebuild_repository).

Or build it with the install script, from the source tarball
(`fclip-<version>-source.tar.gz` on the releases page) or a git clone:

```bash
tar xzf fclip-<version>-source.tar.gz
cd fclip-<version>
./install.sh
```

It checks for Rust, `pkg-config` and ALSA first and prints the `emerge` command
for anything missing, builds fclip, and installs it into `~/.local` for your
user. For every user, build as yourself and then run `sudo ./install.sh --no-build`
(installs into `/usr/local`). gpu-screen-recorder is in the GURU overlay:

```bash
sudo eselect repository enable guru
sudo emaint sync -r guru
sudo emerge --ask media-video/gpu-screen-recorder
```

To build by hand with `make` instead (on Gentoo or any other system):

```bash
git clone https://github.com/dest4590/fclip.git
cd fclip
make
sudo make install          # to /usr/local
```

Without `sudo`, `make install` installs to `~/.local` for your user only.
`make uninstall` removes it again (use the same `sudo` or not as for install).

### musl systems (Alpine, Void musl)

The ready-made packages need glibc, so on musl fclip is built from source.
Install the build tools and the libraries the window loads.

Alpine:

```bash
sudo apk add cargo pkgconf alsa-lib-dev make libxkbcommon-x11 ffmpeg
```

Void musl:

```bash
sudo xbps-install cargo pkg-config alsa-lib-devel make libxkbcommon-x11 ffmpeg gpu-screen-recorder
```

Then build and install it for your user:

```bash
git clone https://github.com/dest4590/fclip.git
cd fclip
./install.sh
```

Rust from your distribution or from [rustup](https://rustup.rs) both work.
Alpine doesn't package gpu-screen-recorder; build it from
[its source](https://git.dec05eba.com/gpu-screen-recorder/about/), or use the
Flatpak, which includes it.

### NixOS and Nix

Run it once without installing:

```bash
nix run github:dest4590/fclip
```

Install it into your profile:

```bash
nix profile install github:dest4590/fclip
```

On NixOS, add the flake to your system configuration:

```nix
{
  inputs.fclip.url = "github:dest4590/fclip";

  outputs = { nixpkgs, fclip, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      modules = [
        ({ pkgs, ... }: {
          environment.systemPackages = [ fclip.packages.${pkgs.system}.default ];
          programs.gpu-screen-recorder.enable = true;
        })
      ];
    };
  };
}
```

`programs.gpu-screen-recorder.enable` gives gpu-screen-recorder the capability
it needs to capture the screen without asking for a password each time.

### Flatpak

Download `fclip-<version>-x86_64.flatpak` from the
[releases page](https://github.com/dest4590/fclip/releases/latest), then:

```bash
flatpak install --user ./fclip-<version>-x86_64.flatpak
flatpak run io.github.dest4590.fclip
```

gpu-screen-recorder is included in the Flatpak, and ffmpeg comes with its runtime.

Up to 2.2.1 the Flatpak was called `com.dest4590.fclip`. To move your settings and
remove the old one:

```bash
cp -rn ~/.var/app/com.dest4590.fclip/. ~/.var/app/io.github.dest4590.fclip/
flatpak uninstall com.dest4590.fclip
```

### AppImage

Download `fclip-<version>-x86_64.AppImage` from the
[releases page](https://github.com/dest4590/fclip/releases/latest), then:

```bash
chmod +x fclip-<version>-x86_64.AppImage
./fclip-<version>-x86_64.AppImage
```

It starts the recording service and opens the window. It runs on any
distribution with glibc 2.35 or newer (Ubuntu 22.04, Debian 12 and later);
gpu-screen-recorder and ffmpeg must be installed on the system. On musl systems
(Alpine, Void musl) build from source (see above) or use the Flatpak.

### Plain binary (any distribution)

Download `fclip-<version>-x86_64.tar.gz` from the
[releases page](https://github.com/dest4590/fclip/releases/latest), then:

```bash
tar xzf fclip-<version>-x86_64.tar.gz
cd fclip-<version>-x86_64
./install.sh
```

This installs fclip for your user into `~/.local/bin`, with a menu entry and
icon. Run it with `sudo` to install for every user into `/usr/local/bin`.
Make sure `~/.local/bin` is in your `PATH`.

### Which one should I pick?

- Your distribution has a package above (AUR, .deb, .rpm, Gentoo, Nix): use it. Updates then come with the rest of your system.
- Alpine, Void musl or another musl system: build from source with `./install.sh`.
- You want it sandboxed: Flatpak.
- You want one file and nothing installed: AppImage.
- Anything else: the plain binary.

## First start

Start fclip from your application menu, or run:

```bash
fclip start
```

This starts the background service (the daemon) and opens the window. On the
first start a short setup asks for the language, the quality and buffer length,
and shows your shortcuts. Closing the window does not stop recording; fclip keeps running in the
tray. The tray menu has **Show fclip**, **Save Replay Now**,
**Start / Stop Recording**, **Open Clips Folder** and **Quit fclip**.

On Wayland, GNOME and KDE ask once whether fclip may use global shortcuts.
Accept, or the keys will only work while the fclip window has focus.

fclip starts by itself when you log in. You can turn this off under
Settings > Autostart.

Drag the sidebar's right edge to make it wider or narrower. The button in its
top-left corner shrinks it to icons and back; dragging the edge almost shut does
the same. fclip remembers the width.

## Keyboard shortcuts

### Recording (global, work inside games)

| Shortcut    | Action                                                             |
| ----------- | ------------------------------------------------------------------ |
| `F10`       | Save the replay buffer as a clip                                   |
| `F9`        | Start or stop a manual recording                                   |
| `Shift+F10` | Save only the last 30 seconds (length can be changed)              |
| `Ctrl+F10`  | Take a screenshot (PNG) of the recorded monitor                    |
| `Shift+F9`  | Mark this moment; the mark shows on the timeline of the saved clip |

All of them can be changed under Settings > Hotkeys. Click **Change Key**,
then press the new combination. `Ctrl`, `Alt`, `Shift` and `Super` can be
combined with any key. The last three shortcuts can be turned off together
with **More shortcuts**.

A gamepad can save the replay too (default: hold **Select + R3**). Turn it on
under Settings > Hotkeys > Gamepad. Reading the controller needs your user to
be in the `input` group:

```bash
sudo usermod -aG input $USER
```

Log out and in again afterwards.

### Clip editor

| Key                 | Action                               |
| ------------------- | ------------------------------------ |
| `Space` or `K`      | Play / pause                         |
| `Left` / `Right`    | Back / forward 5 seconds             |
| `J` / `L`           | Back / forward 10 seconds            |
| `,` / `.`           | Previous / next frame                |
| `Up` / `Down`       | Volume                               |
| `M`                 | Mute                                 |
| `0` to `9`          | Jump to 0% to 90% of the clip        |
| `I` / `O`           | Set the start / end of the selection |
| `F` or double-click | Fullscreen (`Esc` leaves it)         |

## Command line

Every command talks to the running daemon. Start it first with `fclip start`.

| Command                     | What it does                                                                 |
| --------------------------- | ---------------------------------------------------------------------------- |
| `fclip start`               | Start the daemon and open the window                                         |
| `fclip start --no-gui`      | Start only the daemon                                                        |
| `fclip stop`                | Stop the daemon                                                              |
| `fclip gui`                 | Open the window (brings it to the front if it is already open)               |
| `fclip clip`                | Save the replay buffer (same as `F10`)                                       |
| `fclip save-last [seconds]` | Save only the last seconds, e.g. `fclip save-last 30`                        |
| `fclip screenshot`          | Save a PNG of the recorded monitor                                           |
| `fclip mark`                | Mark this moment for the next saved clip                                     |
| `fclip status`              | Show whether the daemon runs, what it records, and any share link            |
| `fclip clips`               | List saved clips                                                             |
| `fclip share [clip]`        | Get a public link for a clip (the newest one if none is given)               |
| `fclip reload`              | Make the daemon re-read the configuration file                               |
| `fclip config`              | Print the configuration file and its path                                    |
| `fclip open-config`         | Open the configuration file in `$EDITOR`                                     |
| `fclip list-keys`           | List key names that can be used for shortcuts                                |
| `fclip doctor`              | Check GPU, audio, init system and tools, and print what is missing           |
| `fclip gpus`                | Show the graphics cards and the dual GPU setup                               |
| `fclip run -- <command>`    | Start a game on the game GPU (see [Dual GPU recording](#dual-gpu-recording)) |
| `fclip uninstall`           | Remove the autostart entry (keeps clips and settings)                        |
| `fclip help`                | Show this list                                                               |

The commands make it easy to bind fclip in a window manager. For example in
Hyprland:

```
bind = , F10, exec, fclip clip
bind = SHIFT, F10, exec, fclip save-last 30
```

or in Sway:

```
bindsym F10 exec fclip clip
```

## Settings

Settings are grouped in tabs. Changes are saved and applied automatically. Use
the search box in the header to filter settings across all tabs.

### Recording

- **Quick quality**: Light, Balanced, High, Ultra or Custom. Each sets the codec quality, bitrate and frame rate together, and shows how much memory the buffer will use. **Custom** reveals inline controls for Resolution, FPS and Bitrate.
- **Replay buffer storage**: RAM is fastest. Disk saves memory, which helps with long or 4K buffers.
- **HDR**: record 10-bit HEVC or AV1. Only useful when HDR is on for your monitor; HDR clips look pale on normal screens and on many websites.
- **Graphics card**: which GPU captures and encodes. **Auto** uses the card your monitor is connected to.
- **Video codec**: AV1 gives the best quality for the size, HEVC is widely supported, H.264 plays everywhere.
- **Quality and bitrate**: a fixed bitrate profile, or constant quality.
- **Maximum bitrate**: the encoder never goes above this. Calm scenes use less, so clips are usually smaller.
- **Buffer duration**: how many seconds the replay buffer holds (up to 3600).
- **Frame rate**: up to 500 FPS.
- **Monitor**: which screen to record. **Auto** follows the focused screen.
- **Advanced**: [Dual GPU recording](#dual-gpu-recording). Not needed on most systems.
- **When a clip is saved**:
  - **Play a sound**: a short shutter sound. **Choose file...** sets your own sound (ogg, wav, mp3 or flac, cut after 4 seconds); **Reset** goes back to the shutter.
  - **Show a notification**: shows the clip name with **Open** and **Trim** buttons.
  - **Clear the buffer after saving**: off means two saves close together share footage; on means each clip only has what happened since the last save.

### Games

- **What to record**: **Desktop** keeps the buffer running all the time. **Games only** starts it when a game opens and stops it on the desktop.
- **Auto-record full sessions**: automatically records the full game session while a game is running, and resumes the replay buffer when it closes (works in both Desktop and Games only modes).
- **Your games**: add games fclip does not recognise. **Detect by** is any word from the game's process name, command line or window title. Each game can have its own frame rate and bitrate (0 means use the Recording settings).
- **Auto clips**: see [Automatic clips](#automatic-clips).

### Audio

- **Desktop output**: the device whose sound is recorded.
- **Microphone**: the input device, or None.
- **Noise suppression** (Linux): removes keyboard, fan and background noise from your microphone with RNNoise. fclip adds a microphone called "Virtual-Microphone"; pick it in Discord or games too, or turn on **Use as default microphone** so every app hears the cleaned-up voice.
- **Microphone boost**: makes your voice louder in clips, with a soft limiter so it does not clip.
- **Separate tracks**: desktop sound and microphone become two audio tracks, so you can mute your voice later.
- **Separate app audio**: chosen apps (for example the game, Discord and Spotify) each get their own track, so you can mute or turn one down in the editor. **Find apps automatically** gives every app that plays sound its own track. Applies to new clips.
- **Never record**: apps whose sound is left out of every track.
- **Audio sync**: if sound arrives before or after the picture in your clips, shift it here (in milliseconds). **Measure from the last clip** compares loud sounds with sudden changes on screen and suggests a value; it works best with gunshots or explosions.

### Hotkeys

- The recording shortcuts listed under [Keyboard shortcuts](#keyboard-shortcuts), and the length used by **Save the last seconds**.
- **Clips folder**: where clips are saved. Default: `~/Videos/fclip`.
- **Gamepad**: on/off and which button combination saves.
- **Shortcut system**: uses the Wayland GlobalShortcuts portal. Force it if shortcuts do not work.
- **Voice trigger**: see [Voice trigger](#voice-trigger).

### Services

- **Launch on login**: starts fclip from your desktop's autostart (`~/.config/autostart/fclip.desktop`), inside the session, so it can reach the screen. Window managers that don't run autostart entries (Hyprland, sway) need `exec fclip --daemon` in their config.
- **Storage limit**: delete the oldest clips when the folder grows past a size. Off by default. Starred clips are never deleted.

### Appearance

- **Language**: English or Turkish.
- **Colour palette** for the window.

### Updates

- **Check on startup**: look for a new release when the window opens.
- **Check for updates**: check now.

## Clip editor

Click a clip in the library to open it. From top to bottom:

- **Name**: click the pencil to rename the clip.
- **Player**: click to play or pause, double-click or press `F` for fullscreen.
- **Timeline**: a strip of frames from the clip. Drag the two handles to select a part, or drag the selected region between them to shift the whole window. Marks you set with `Shift+F9` appear as small chips, and in Counter-Strike 2 and Dota 2 (with auto clips on) every kill gets a red crosshair mark; click one to jump there. **Find highlights** looks for the loudest moments.
- **Selection**: exact start and end, quick buttons for the last 10, 15 or 30 seconds, and a loop switch to preview only the selection.
- **Audio**: a volume slider for each track (desktop, microphone, and each app on its own track), and **Even out loudness** so every clip is about as loud.
- **Crop**: keep only part of the picture.
- **Text and media**: put text, an image, a video or a sound on the clip, with its own start and end time, position, size and opacity.
- **Export**:

| Preset   | Result                                                                                                   |
| -------- | -------------------------------------------------------------------------------------------------------- |
| Fast     | Lossless stream copy. Instant, but the cut can land up to about 2 seconds off (on the nearest keyframe). |
| Precise  | Re-encoded, cut on the exact frame.                                                                      |
| Discord  | Re-encoded to fit Discord's 10 MB limit.                                                                 |
| Vertical | 9:16 crop for Shorts, Reels and TikTok, with a slider to choose which part of the picture stays.         |
| GIF      | Animated GIF.                                                                                            |
| MP3      | Audio only.                                                                                              |

## Dual GPU recording

gpu-screen-recorder always captures and encodes on the card your monitor is
plugged into. To play on one card and record on another:

1. Plug your monitor into the card that should record (the encoder GPU).
2. Under Settings > Recording > Advanced, turn on **Dual GPU recording** and pick the game GPU and the encoder GPU.
3. Start games on the game GPU. In Steam, set the game's launch options to:

   ```
   fclip run -- %command%
   ```

   This sets `DRI_PRIME` and `MESA_VK_DEVICE_SELECT` for the game. Frames reach the encoder GPU over PCIe (PRIME).

Run `fclip gpus` to check the setup.

## How it works

fclip is one program that runs in two roles.

**The daemon** (`fclip --daemon`, started by `fclip start`) runs in the
background:

- It starts gpu-screen-recorder in replay mode, which keeps the last N seconds of encoded video in RAM or on disk. Nothing is written as a file until you save.
- It listens for shortcuts: the Wayland GlobalShortcuts portal and gamepads through `/dev/input`.
- When you save, it sends gpu-screen-recorder a signal, which writes the buffer to a file. fclip then trims it to the exact length you asked for, applies the audio sync shift, renames it, moves it into the game's folder, makes a thumbnail, plays the sound and shows the notification.
- It watches running processes and Steam to know which game is open, and restarts gpu-screen-recorder if it stops unexpectedly.
- It serves Game State Integration data for automatic clips on a local port.
- The tray icon lives here. It is a StatusNotifierItem with a symbolic icon, so the panel draws it in its own colours like the other tray icons.

**The window** (`fclip gui`) is a separate process that talks to the daemon
over a Unix socket (`$XDG_RUNTIME_DIR/fclip.sock`). Closing it never stops
recording. Only one window is open at a time; starting it again brings the
open one to the front.

Trimming and exports run `ffmpeg`. A Fast export copies the video stream
without re-encoding, which is why it is instant and lossless.

## Files and folders

| Path                                    | Contents                                                     |
| --------------------------------------- | ------------------------------------------------------------ |
| `~/Videos/fclip/`                       | Clips, in one folder per game (can be changed)               |
| `~/Videos/fclip/.thumbnails/`           | Thumbnails and markers                                       |
| `~/.config/fclip/config.toml`           | Settings                                                     |
| `~/.local/state/fclip/daemon.log`       | What the background service did                              |
| `~/.local/state/fclip/recorder.log`     | gpu-screen-recorder output, useful when recording fails      |
| `~/.local/state/fclip/gui.log`          | Errors from the window, including crashes                    |
| `~/.local/state/fclip/fclip-report.txt` | The last report made with **Report a bug** or `fclip report` |
| `$XDG_RUNTIME_DIR/fclip.sock`           | Socket between the window, the CLI and the daemon            |

The configuration file can be edited by hand. Run `fclip reload` afterwards.
If it can't be read, the window shows a red bar with the line that is wrong and
fclip uses the defaults until it is fixed.

The Flatpak keeps them under `~/.var/app/io.github.dest4590.fclip/`.

## Troubleshooting

Start with:

```bash
fclip doctor
```

It checks the graphics card, audio devices, init system and required tools,
and tells you what is missing.

- **Nothing is recorded**: look at `~/.local/state/fclip/recorder.log` (Settings > Advanced > **Open Log**). Check that `gpu-screen-recorder` is installed and can run on your card.
- **Shortcuts do nothing in games on Wayland**: you may have declined the portal prompt. Allow fclip in your desktop's shortcut settings, or bind `fclip clip` in your compositor (see [Command line](#command-line)).
- **Shortcuts do nothing on Hyprland, Sway or other wlroots compositors**: these have no GlobalShortcuts portal for most setups. Bind the CLI commands in the compositor's configuration.
- **Sound is early or late in clips**: Settings > Audio > Audio sync.
- **The gamepad shortcut does nothing**: your user must be in the `input` group (see [Keyboard shortcuts](#keyboard-shortcuts)).
- **Auto clips do nothing**: the card must say **Receiving live data**. Restart the game after **Connect**; Dota 2 also needs `-gamestateintegration`.
- **Something else**: [report it](#reporting-problems). The report has the logs we need.

## Uninstalling

First remove the autostart entry:

```bash
fclip uninstall
```

Then remove the program the same way you installed it:

| Installed with | Remove with                                                                                          |
| -------------- | ---------------------------------------------------------------------------------------------------- |
| AUR            | `yay -R fclip-git` or `yay -R fclip-bin`                                                             |
| .deb           | `sudo apt remove fclip`                                                                              |
| .rpm           | `sudo dnf remove fclip`                                                                              |
| Gentoo         | `sudo emerge --deselect media-video/fclip && sudo emerge --depclean`                                 |
| Nix            | `nix profile remove fclip`, or remove it from your NixOS configuration                               |
| Flatpak        | `flatpak uninstall io.github.dest4590.fclip`                                                         |
| AppImage       | Delete the file                                                                                      |
| `install.sh`   | `./uninstall.sh` from the same folder (`sudo` for a system install; `--purge` also deletes settings) |
| `make install` | `make uninstall` (with `sudo` if you installed with it)                                              |

Moving from `install.sh` to a package? Remove the old copy first. Otherwise the
menu entry and the `fclip` command keep starting the old one from `~/.local`.

Your clips and settings are kept. Delete `~/Videos/fclip` and
`~/.config/fclip` to remove them too.

## Building from source

You need Rust (stable, through [rustup](https://rustup.rs) or your
distribution), `pkg-config`, and the development files for ALSA:

| Distribution    | Command                                                                   |
| --------------- | ------------------------------------------------------------------------- |
| Arch            | `sudo pacman -S --needed rust pkgconf alsa-lib`                           |
| Debian / Ubuntu | `sudo apt install cargo pkg-config libasound2-dev`                        |
| Fedora          | `sudo dnf install cargo pkgconf alsa-lib-devel`                           |
| Gentoo          | `sudo emerge --ask dev-lang/rust media-libs/alsa-lib`                     |
| Alpine          | `sudo apk add cargo pkgconf alsa-lib-dev make libxkbcommon-x11`           |
| Void            | `sudo xbps-install cargo pkg-config alsa-lib-devel make libxkbcommon-x11` |

It builds on glibc and on musl. Then:

```bash
git clone https://github.com/dest4590/fclip.git
cd fclip
cargo build --release
./target/release/fclip start
```

`make` builds the same way, and `make install` installs it (see
[Gentoo](#gentoo-compiled-with-make)). `cargo test` runs the tests.

The package recipes:

| File                                                                     | What it is                                                    |
| ------------------------------------------------------------------------ | ------------------------------------------------------------- |
| `packaging/arch/fclip-bin/PKGBUILD`, `packaging/arch/fclip-git/PKGBUILD` | AUR recipes                                                   |
| `packaging/debian/control`                                               | .deb metadata                                                 |
| `packaging/rpm/fclip.spec`                                               | .rpm recipe                                                   |
| `packaging/gentoo/ebuild.py`                                             | writes the ebuild, with the crates from `Cargo.lock`          |
| `packaging/appimage/AppRun`                                              | AppImage start script                                         |
| `io.github.dest4590.fclip.yml`, `flatpak/`                               | Flatpak manifest; `flatpak/cargo-sources.py` lists the crates |
| `flake.nix`, `nix/package.nix`                                           | Nix flake                                                     |

## License

fclip is free software under the [GNU General Public License v3.0](LICENSE).

Source code and releases: <https://github.com/dest4590/fclip>
