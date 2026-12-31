<h1 align="center"><img src="docs/banner.png" alt="phtop: your Mac by session" width="820"></h1>

What runs on your Mac, and which agent started it. `phtop` is a table like `top`, with 2 more columns: the session of [phactory](https://github.com/axsaucedo/phactory) (`ph`) that a program belongs to, and the piece of work that the session is at. You can choose programs there and end them together. Beside it a small guard looks once a minute and lets new builds wait while macOS is short of memory.

It is for somebody who runs many agents at once and wants to know which of them makes the Mac slow.

```
 Cores 7.4 of 10   Load 31   Memory 24.1 of 32 GB   Swap 2.0 of 4 GB   Connection 0.05 s

   Program              Session          Piece     Cores   Memory     Disk     Runs  What it is
 · rustc, 6             lantern-shop     a1b         4.1   2.3 GB   12 MB/s    2 min  in ph heavy
 · claude, 3            lantern-shop     a1b         0.6   810 MB        -       3 h
 · node                 glass-works      c2d         1.2   1.1 GB        -       5 h  left over
   WindowServer                                      0.3   410 MB        -       2 d  macOS
```

The names and numbers in this example are made up.

## What you need

- A Mac. The guard and the screen ask macOS itself, so Linux doesn't work.
- git and make, from Apple's command line tools (`xcode-select --install`), which also bring the Python that the guard runs on.
- [Rust](https://rustup.rs). It was built and tested with 1.95 on macOS 27.3 on Apple silicon, and with nothing else.
- phactory (`ph`) for the sessions, the pieces of work and the guard. Without it the table shows your programs all the same, but not which session started them.

## Try it

```sh
git clone https://github.com/axsaucedo/phtop.git
cd phtop
make build
./target/release/phtop
```

The first build takes about a minute. `q` closes the screen. `make install` puts the program into `~/.local/bin`.

To have it in ph, with the key `C-a T`, the command `ph phtop` and the guard:

```sh
make install
ph plugins add https://github.com/axsaucedo/phtop phtop
```

ph shows you what the plugin runs, and nothing of it starts before you press `y` there. From then on the guard runs whenever ph does.

## Keys

| Key | Does |
|---|---|
| `j` `k`, arrows, PageUp, PageDown, `g`, `G` | move |
| `enter` | what the program is: its parts, their process ids, cores and memory |
| `s`, or a click on a column | sort by it |
| `P`, `M`, `r` | sort by processor, by memory, turn the order round |
| `/` | find by name, session, piece or process id |
| `t` | as a tree, or as a table again |
| `space`, or a click | choose a program, or let it go |
| `x` | end the chosen programs, after a question |
| `f` | force those that didn't end, after another question |
| `esc` | let go of what is chosen, then of the search |
| `?` | the keys |
| `q`, `F10`, `ctrl+c` | close. The guard goes on |

It looks again every 2 seconds. The rows stay in their place for 10 seconds after a key or a move of the mouse, so that none slips away under the cursor.

`phtop --below NUMBER` shows only what the program with that process id started.

## Ending programs

1. Choose one or more with `space`, then press `x`.
2. A box names each of them with its process id, and says so if an agent is at work in it or if others may still use it. It shows 4 digits. Only when you type these 4 digits do the programs end. Any other key cancels.
3. Each gets the normal signal to end, so it can still save its work. After 3 seconds phtop says which ended and which stayed. For those that stayed, `f` asks once more and then forces them, and what they hadn't saved is lost.

- phtop looks at each program again right before its signal, and skips it if anything that the box said has changed.
- What belongs to macOS, to another user or to ph itself can't be chosen. The first program of a pane neither: close the pane in ph.
- `x` and `f` work only in a pane of ph, since ph makes sure that the answer comes from your keyboard and not from an agent.

## The guard

The guard belongs to `ph heavy`, the command by which agents start builds and test suites one after another.

- **While macOS warns of memory,** new runs of `ph heavy` wait. After 5 minutes 1 run at a time may go. What runs already goes on.
- **It writes to your phantom,** the leading session of ph, in 3 cases: macOS has warned for 5 minutes, macOS says that memory is critical, or the guard can't measure. Each is said once until it's over, and at most once an hour.
- **It begins with a trial.** The trial ends after 60 minutes or 15 minutes of holding, and then the guard only records. You decide what it does from there:

```sh
/usr/bin/python3 ~/.ph/plugins/phtop/guard.py --set on      # or off, or trial
```

## What it reads, keeps and sends

- It reads the names of programs, their process ids, processor time, memory and disk use, and from ph the names of the sessions. For the session of an agent it also looks at the files in which Claude Code and Copilot note their process ids. It reads no command line and no environment, since those can hold a password or a token.
- The guard keeps its numbers for 14 days in `~/.ph/plugins-data/phtop`. They hold names of programs and sessions, and they stay on your Mac.
- Once a minute the guard opens a connection to github.com and api.anthropic.com and closes it, to see how long that takes. It sends nothing over it. The screen makes no connection.

## What it doesn't do

- **It ends nothing by itself.** Neither the guard nor an agent can end a program with it.
- **It doesn't slow or stop a build that runs.** The guard only lets new ones wait, and only those that start through `ph heavy`.
- **It doesn't see everything.** macOS tells a program without administrator rights little about those of other users. For these phtop shows only the part of the memory that isn't compressed, and 0.0 cores for the first seconds.
- **It can't tell every agent's session.** It knows those of Claude Code and Copilot. A Codex session shows as "a Codex".
- There is no settings file and no history of past hours on the screen.

**Take care:** 1 person has used it so far, on 1 Mac.

## How it is checked

```sh
make lint           # needs ruff and shellcheck
make test           # the rules of the guard, under a minute
make test-screen    # the rules of the screen, and the real screen over programs that the check starts itself
make test-all       # the guard with the real ph heavy, up to 9 minutes. Needs ph
make test-key       # the plugin's key in a ph of its own. Needs a built clone of phactory: PH_SRC=FOLDER, ../phactory if you don't say one
make test-plugin    # ph takes the plugin in, restarts and lets it go. Needs the same
```

The checks end only programs that they started themselves, and nothing of them reaches your real sessions. `make test-all` looks at the real load of your Mac, so it needs a Mac that has room.

## License

[Apache-2.0](LICENSE). [NOTICE](NOTICE) says what comes from others.
