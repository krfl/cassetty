# cassetty

Internet radio for your terminal, in the shape of a cassette deck.

![cassetty playing a station in a wide terminal, with a tuner dial and a speaker on each side](assets/screenshot.png)

Pick a station and leave it running in a corner of the screen. The reels turn and the needles follow the music while the display shows what's on. cassetty only streams. It doesn't save or record anything.

## Install

cassetty runs on macOS and Linux. Windows isn't supported.

You need [Rust](https://rustup.rs) 1.88 or newer. On Linux you also need the ALSA headers: `libasound2-dev` on Debian and Ubuntu, `alsa-lib-devel` on Fedora.

```sh
cargo install --git https://github.com/krfl/cassetty
```

Or build it from a clone:

```sh
git clone https://github.com/krfl/cassetty
cd cassetty
cargo install --path .
```

## Listen

```sh
cassetty
```

The first time, you get a list of fourteen stations to start with. Pick one with the arrow keys and press `enter`. After that, cassetty starts on the station you last played.

Press `/` to find more. You can search about 50,000 stations from [Radio Browser](https://www.radio-browser.info) by name, tag or country. `tab` changes what you search by.

| Key | What it does |
|---|---|
| `space` | Play or pause |
| `s` | Stop |
| `n` `p` | Next or previous station |
| `+` `-` | Volume |
| `m` | Mute |
| `/` | Find stations |
| `i` | About this station |
| `F` | Black or silver deck |
| `?` | Show all the keys |
| `q` | Quit |

## Good to know

The left reel is the buffer and the right reel is how long you've listened. If the left one runs low, the connection is struggling.

When a stream drops, cassetty reconnects on its own. Press `r` if you don't want to wait.

Some stations don't send track titles. The deck tells you when that's the case, so you know it isn't broken.

The deck grows with your terminal. In a small pane it's a few lines, and at 184 columns by 35 rows you get a tuner dial and a pair of speakers.

To try a stream that isn't in the directory:

```sh
cassetty play https://kexp.streamguys1.com/kexp160.aac
```

## Settings

Settings are optional. They go in `~/.config/cassetty/config.toml`:

```toml
finish = "auto"    # "auto", "black" or "silver"
ascii = false      # true draws the deck with plain ASCII characters
```

With `auto`, the deck is silver on a light terminal and black on a dark one.

If the deck looks garbled or its parts don't line up, your font or terminal is having trouble with the characters it's drawn with. Set `ascii = true` for a simpler deck that any terminal can draw.

## Stations

The station list comes from Radio Browser, a free directory run by volunteers. cassetty sends your searches there and lets it know when you tune in to a station, which is how its popularity counts work. Beyond that it only talks to the station you're playing.

SomaFM asks third-party apps not to carry its streams, so you won't find them in search.

If you run one of the starter stations and would rather it wasn't on the list, open an issue and I'll take it out.

## Licence

MIT or Apache-2.0, whichever you prefer.
