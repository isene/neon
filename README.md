# neon

A folder as a neon city at night, in 3D. Each file is a tower, as tall as
the file is big, in the colour of its kind. Each folder is a glowing gate.
Step through a gate and you fly down a tunnel of light into that folder.
The towers near you show what is in their files on their fronts: a
picture shows itself, a text file its first lines.

![A folder as a city](img/city.png)

neon is the 3D mode of the file manager [pointer](https://github.com/isene/pointer).
In pointer, `Ctrl-W` opens the folder you are in; quit neon and pointer is
where you went, on the item you picked. It also runs on its own:
`neon [--trek | --city] [folder or file]`. Then Right opens a file with `xdg-open` (`open` on
macOS). A program that runs in the terminal, like an editor, gets the
terminal, and the city comes back when it ends. q prints the picked path as
neon quits.

## Trek

`t` shows the folder as a star system, framed like a Star Trek screen.
The folder is the star, each file a planet as big as the file (an
asteroid when small), and each folder a jump portal. A starship flies to
what you pick and stops beside it; Right through a portal jumps to warp.

`t` again goes back to the city. neon starts in the view you used last
(kept in `~/.neon/view`), and `--trek` or `--city` picks one.

![Trek](img/trek.png)

It draws with [funkey](https://github.com/isene/funkey), in real pixels in
a terminal that shows images (kitty graphics) and in half-block cells
elsewhere. When the camera has stopped, neon sleeps until the next key.

## Keys

| Key | Does |
|---|---|
| Up, Down | Pick the next or the one before; past either end it goes round |
| Right, Enter | Fly into a folder, or open a file |
| Left, Backspace | Fly up to the parent folder |
| o | Overview of the whole city or system, and back |
| t | Trek: the folder as a star system, and back to the city |
| a | Show or hide dot files |
| q, Esc | Quit, with the picked item handed to pointer |

![Through a gate](img/dive.jpg)

## Colours

| Kind | Colour |
|---|---|
| Folder | cyan |
| Code | green |
| Text and documents | gold |
| Pictures | pink |
| Sound and video | orange |
| Archives | red |
| Data | blue |
| Programs | lime |
| Other | violet |

![The overview](img/overview.png)

## Install

```bash
cargo build --release
ln -s "$PWD/target/release/neon" ~/bin/neon
```

Then add `~/.pointer/plugins/neon.json`:

```json
{
  "name": "Neon",
  "description": "This folder as a neon city in 3D",
  "key": "C-W",
  "command": "neon",
  "interactive": true
}
```

## License

Public domain ([Unlicense](https://unlicense.org)).
