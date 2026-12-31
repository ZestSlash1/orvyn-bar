# Contributing

Bug reports, icons, menus for more apps and code are all welcome. For anything large, open an issue first so we can agree
on the shape before you spend an evening on it.

## Build and run

You need Windows 11 and [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
cargo run --release
```

Only one bar runs at a time. To work on the look without touching the bar you use, build the demo. It has made-up data and
its own backdrop, and it closes by itself:

```powershell
# x, y, width, height, scale, then seconds
cargo run --release --features demo -- --demo 100,100,1600,640,1 60 --material=clear
```

Before you open a pull request:

```powershell
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

## How it is put together

| Where | What |
| --- | --- |
| `src/app.rs` | The loop. It owns everything and is the only place that acts. |
| `src/window.rs` | Windows and displays. The window procedure only writes down what happened, and the loop acts on it afterwards, so no handler ever runs inside another. |
| `src/sources/` | Threads that watch the PC: processor and graphics card, sound, music, Claude Code, Docker, servers. Each puts what it finds into `state.rs` and wakes the loop only when something changed. |
| `src/bar.rs`, `src/panels.rs`, `src/sheet.rs` | The strip, what each panel holds, and the window the panels appear in. |
| `src/draw/` | Drawing. Direct2D paints small pictures once. The Windows compositor then moves, blurs and lights them. |

Three rules keep it small and smooth:

1. **Paint once, then let the compositor move it.** Nothing here redraws at 60 frames a second.
2. **Nothing jumps at the end of an animation.** Text that moves is the finished picture from the first frame. See the
   comment at the top of `src/draw/ignite.rs`.
3. **Measure memory before and after.** Task Manager's figure for a release build is part of the review.

## Icons

They sit in `assets/icons` as SVG on an 18-unit grid, with 1.4-unit lines and round ends. Draw them for this family; don't
paste a brand's own file. Then add the name to the list in `src/draw/icon.rs`, and the program's name below it.

## Menus

A menu is one line of text in `src/menus.rs`. A test checks that every shortcut in it can be pressed.
