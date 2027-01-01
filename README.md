<p align="center"><img src="docs/orb.png" width="112" alt=""></p>
<h1 align="center">Orvyn Bar</h1>
<p align="center">A menu bar for Windows and macOS, with real glass and living light.<br>Native Rust, no browser inside, one small file.</p>

<p align="center">
<a href="https://github.com/ZestSlash1/orvyn-bar/releases/latest/download/orvyn-bar.exe"><b>Download for Windows</b></a>
&nbsp;·&nbsp;
<a href="https://github.com/ZestSlash1/orvyn-bar/releases/latest/download/Orvyn-Bar-macOS.zip"><b>Download for Mac</b></a>
&nbsp;·&nbsp;
<a href="https://zestslash1.github.io/orvyn-bar/#film">Watch the film with sound</a>
</p>

<p align="center"><a href="https://zestslash1.github.io/orvyn-bar/#film"><img src="docs/film.webp" width="100%" alt="Scenes from the film: the bar, its panels for servers, graphics, network, sound and calendar, and its three finishes"></a></p>

It puts what you keep checking in one line at the top of the screen: the app in front and its menus, what is playing, what
Claude Code is working on, the apps you use most, your servers, your graphics card, the network, the sound and the time.
Windows keep clear of it, and it steps aside when something goes full screen.

## Get it

### Windows

1. Download [`orvyn-bar.exe`](https://github.com/ZestSlash1/orvyn-bar/releases/latest/download/orvyn-bar.exe).
2. Open it and press **Install**.

That copies it to your user folder, starts it with Windows unless you switch that off, and lists it under **Installed
apps**, where you can remove it again. It needs no administrator. **Just Try It** runs the bar from where it is. To update,
do the same with the new file. In a script, `orvyn-bar.exe --install` installs it without asking.

The file isn't signed with a paid certificate, so Windows may warn you the first time. Every
[release](https://github.com/ZestSlash1/orvyn-bar/releases/latest) lists its SHA-256, and you can check that GitHub built it from this source:

```powershell
gh attestation verify orvyn-bar.exe --repo ZestSlash1/orvyn-bar
```

Built and tested on Windows 11. Windows 10 is untested.

### Mac

One app for Intel and Apple Silicon, from macOS 11 on. It is new: so far it has run on GitHub's Macs, with macOS 15 and
both processors, and not yet on anyone's own. If something is off on yours, please
[open an issue](https://github.com/ZestSlash1/orvyn-bar/issues).

1. Download [`Orvyn-Bar-macOS.zip`](https://github.com/ZestSlash1/orvyn-bar/releases/latest/download/Orvyn-Bar-macOS.zip), open it and move **Orvyn Bar** to your
   Applications folder.
2. Open it. The app isn't signed with a paid certificate, so macOS stops it the first time: go to **System Settings ›
   Privacy & Security** and press **Open Anyway**.
3. To see the menus of the app in front, click its name on the bar, choose **Show This App's Menus…** and allow Orvyn Bar
   under **Accessibility**. Without that, everything else still works.

It covers the Mac's own menu bar, and opens when you log in; the control centre has a switch for that. **Right-click the
bar** to get the Mac's menu bar with all its icons back for a moment.

To remove it, turn off **Open at Login**, quit it from the Orb menu and move the app to the Bin.

## In use

<p align="center"><img src="docs/hero.webp" width="100%" alt="The bar in use: switching apps, opening the control centre, changing between the Frosted, Clear and Obsidian materials, then looking at the graphics card, servers and calendar"></p>

## Three materials

<p align="center"><img src="docs/materials.png" width="100%" alt="The control centre in Obsidian, Frosted and Clear"></p>

- **Obsidian** is solid and dark.
- **Frosted** blurs and deepens whatever is behind it.
- **Clear** lets the desktop itself through. Over a bright wallpaper, the bar's text turns dark.

Switch in the control centre. The light has three settings too: full, soft and off.

## What it shows

<p align="center"><img src="docs/panels.png" width="100%" alt="The compute, sound and calendar panels"></p>

- **The app in front**, with its menus. On a Mac they are the app's real ones. On Windows they press that app's own
  shortcuts: browsers, terminals, editors and File Explorer have their own sets, and
  you can change them and add more.
- **The pill in the middle** shows what matters now: a server that stopped answering, then Claude Code at work, then music.
- **Your apps.** On the first start it picks the six you use most, from a count Windows already keeps. On a Mac it takes the
  first six in your Dock.
- **Compute:** processor, memory and graphics card. It uses the system's own figures, so no vendor software is needed;
  tested on NVIDIA.
- **Servers:** the machines you list, Docker containers and Tailscale devices.
- **Sound, network, battery and calendar**, each a click away. Scroll on the speaker to change the volume.

Once a panel is open, move along the bar to look through the others, or use the arrow keys.

## Small on purpose

| | |
| --- | --- |
| Memory, as Task Manager shows it | about 13 MB, with bars on two displays |
| Processor | 1 to 2% of one core with the light moving |
| Program | one file, 1.2 MB, fonts and icons included |

Measured on one PC: Windows 11, two 1080p displays, the main one at 239 Hz. The Windows compositor draws the glass and the
light, so part of the cost shows up under Desktop Window Manager.

The Mac version is built the same way, on Core Animation. Its light stands still in Low Power Mode, and when you ask macOS
for less motion.

| | Apple Silicon | Intel |
| --- | --- | --- |
| Memory, as Activity Monitor shows it, just started | 11 MB | 8 MB |
| After every panel was open | 16 MB | 19 MB |
| The same, drawn for a Retina display | 18 MB | 22 MB |
| Processor, with nothing going on | under 0.5% of one core | under 0.5% of one core |

Measured on GitHub's Macs with macOS 15 and one display. The two rows with panels come from the demo, with a wallpaper of
Apple's. macOS itself draws the glass and the light, so part of the cost shows up under WindowServer.

The first version of this bar was a web page in a WebView2 window. It used 386 to 464 MB. This one paints each picture once
with Direct2D, and Windows' own compositor moves, blurs and lights it.

## Private by default

No account, no telemetry, no update check. The bar connects only to the servers you list in its settings. Everything else
stays on your computer: it reads Windows' own usage count or the apps in your Dock, the sessions Claude Code saves in your
user folder, and the local connections of Docker and Tailscale.

## Settings

<p align="center"><img src="docs/settings.png" width="100%" alt="The settings window: the apps on the bar, one app with its picture, and a server whose address is being written"></p>

Choose **Bar Settings…** in the Orb menu. Your apps, servers, services and menus are all there, and so is everything else.
It is kept in one file that you can also change by hand: [docs/settings.md](docs/settings.md).

## Build it

```sh
git clone https://github.com/ZestSlash1/orvyn-bar
cd orvyn-bar
cargo run --release -- --run
```

[CONTRIBUTING.md](CONTRIBUTING.md) explains how it is put together, and how to try changes in a demo window.

## Licence

[MIT](LICENSE). The fonts, Geist and JetBrains Mono, come under the
[SIL Open Font License](assets/fonts/Geist-OFL.txt). App names belong to their owners. Their icons here were drawn for this
project, and none of those companies is connected with it.
