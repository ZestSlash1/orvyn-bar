# Contributing

Bug reports, icons, menus for more apps and code are all welcome. For anything large, open an issue first so we can agree
on the shape before you spend an evening on it.

## Build and run

You need [Rust](https://rustup.rs), and either Windows 11 with the MSVC toolchain or a Mac with the Xcode command line tools.

```sh
cargo run --release -- --run
```

`--run` starts the bar at once. Without it, a copy on Windows that was never installed first offers to install itself.

Only one bar runs at a time. To work on the look without touching the bar you use, build the demo. It has made-up data and
its own backdrop, and it closes by itself:

```powershell
# x, y, width, height, scale, then seconds
cargo run --release --features demo -- --demo 100,100,1600,640,1 60 --material=clear
```

On a Mac the demo covers the main display. Given a folder, it goes through everything, saves a picture of each step there
and ends; without one, press Ctrl+C in the terminal:

```sh
cargo run --release --features demo -- --demo pictures
```

`packaging/mac/package.sh` builds the Mac app for both processors, and `packaging/mac/measure.sh` says what it costs.

On every push, GitHub installs the bar on a fresh Windows computer and two Macs, opens it and removes it again. The scripts
are `packaging/windows/check.ps1` and `packaging/mac/check.sh`. Leave them to GitHub: on your own computer they would replace
the bar you use.

Before you open a pull request:

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

From Windows you can at least type-check the Mac half, and GitHub runs the rest:

```sh
rustup target add aarch64-apple-darwin
cargo clippy --target aarch64-apple-darwin --all-targets --all-features -- -D warnings
```

## How it is put together

What the bar shows is the same code on both systems. Each has its own half below that, with the same names: the files in
`src/mac/` stand in for those of the same name in `src/`. The table is about Windows; where a Mac differs, the comment at
the top of its file says how.

| Where | What |
| --- | --- |
| `src/app.rs` | The loop. It owns everything and is the only place that acts. |
| `src/window.rs` | Windows and displays. The window procedure only writes down what happened, and the loop acts on it afterwards, so no handler ever runs inside another. |
| `src/sources/` | Threads that watch the PC: processor and graphics card, sound, music, Claude Code, Docker, servers. Each puts what it finds into `state.rs` and wakes the loop only when something changed. |
| `src/bar.rs`, `src/panels.rs`, `src/sheet.rs` | The strip, what each panel holds, and the window the panels appear in. |
| `src/settings.rs`, `src/forms.rs` | The settings window: what each press and letter does to the settings file, and how it looks. |
| `src/welcome.rs`, `src/setup.rs` | The card that a downloaded copy opens with, and installing. Windows only; a Mac app is moved to Applications. |
| `src/draw/` | Drawing. Direct2D paints small pictures once. The Windows compositor then moves, blurs and lights them. |

Three rules keep it small and smooth:

1. **Paint once, then let the compositor move it.** Nothing here redraws at 60 frames a second.
2. **Nothing jumps at the end of an animation.** Text that moves is the finished picture from the first frame. See the
   comment at the top of `src/draw/ignite.rs`.
3. **Measure memory before and after.** Task Manager's or Activity Monitor's figure for a release build is part of the review.

## Icons

They sit in `assets/icons` as SVG on an 18-unit grid, with 1.4-unit lines and round ends. Draw them for this family; don't
paste a brand's own file. Then add the name to the list in `src/draw/icon.rs`, and the program's name below it.

## Menus

On Windows, a menu is one line of text in `src/menus.rs`. A test checks that every shortcut in it can be pressed.
