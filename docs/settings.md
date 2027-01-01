# Settings

Everything is in one file: `%APPDATA%\Orvyn Bar\config.json` on Windows, `~/Library/Application Support/Orvyn
Bar/config.json` on a Mac. The quickest way there is the Orb menu, **Edit Bar
Settings…** The bar reads the file again a moment after you save it.

To make a portable copy, put a `config.json` beside the program. That one then wins.

Anything missing or misspelled falls back to its default. If the file is not valid JSON, the bar runs on defaults and
leaves your file as it is.

```json
{
  "material": "frosted",
  "light": "full",
  "all_displays": true,
  "claude": true,
  "apps": [
    { "name": "Edge", "exe": "msedge.exe", "launch": "msedge.exe" },
    { "name": "Paint", "exe": "mspaint.exe", "launch": "mspaint.exe", "icon": "C:\\icons\\paint.svg" }
  ],
  "servers": [
    { "name": "Home server", "host": "192.168.1.10", "port": 22 },
    { "name": "Website", "host": "example.com", "port": 443, "url": "https://example.com" }
  ],
  "services": [
    { "name": "Local model", "port": 11434, "start": "C:\\tools\\start-model.cmd", "stop": "C:\\tools\\stop-model.cmd" }
  ],
  "menus": {
    "mspaint.exe": {
      "Image": { "Resize…": "ctrl+w", "-": "", "Properties…": "ctrl+e" }
    }
  }
}
```

| Setting | What it does |
| --- | --- |
| `material` | `obsidian`, `frosted` or `clear`. Also in the control centre. |
| `light` | `full`, `soft` or `off`. Also in the control centre. |
| `all_displays` | `true` puts a bar on every display, `false` only on the main one. |
| `claude` | `true` shows running Claude Code sessions, if you use it. |
| `apps` | The icons on the bar, in order. On the first start, the six apps you use most, or on a Mac the first six in your Dock. |
| `servers` | Machines to watch. The bar opens a connection to `host` on `port` every 12 seconds and closes it again. `url` is what a click opens. |
| `services` | Programs on this computer that listen on a port. `start` and `stop` are optional commands behind the button. |
| `menus` | Your own menus, by program. |

## Apps

`exe` is the program's file name, or the start of a Store package's folder name. `launch` is what starts it when it is
not running, and `args` is passed along. `icon` is the name of a built-in glyph (the file names in
[`assets/icons/apps`](../assets/icons/apps)) or the path of an SVG file. Leave it out and the bar picks one that fits.

On a Mac, `exe` is the app's bundle identifier, such as `com.apple.Safari`, and `launch` its path. The path can stay out:
macOS finds the app by its identifier. To look one up, run `osascript -e 'id of app "Safari"'` in Terminal.

```text
{ "name": "Safari", "exe": "com.apple.Safari" }
```

## Menus

On a Mac, the bar shows the real menus of the app in front once it is allowed to under **Accessibility**, and your own only
until then.

Windows apps don't share their menus with other programs, so each entry presses the app's own shortcut. Under a program,
each title is a menu, and each entry is a label with a shortcut. A title that already exists is replaced, and a new one
is added before **Window**. A label starting with `-` draws a line.

Shortcuts are joined with `+`: `ctrl`, `shift`, `alt`, `win`, a letter or digit, `f1` to `f24`, `left`, `right`, `up`,
`down`, `home`, `end`, `plus`, `minus`, `tick`, `dot`, `tab`, `enter`, `del`, `esc`. Four entries act on the window instead:
`!minimise`, `!zoom`, `!close` and `!quit`.

On a Mac there is also `cmd`, which is the same as `win`, and the function keys end at `f20`.
