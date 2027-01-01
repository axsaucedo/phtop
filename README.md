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
| `s` | sort by the next column |
| a click on a column's name | sort by that column |
| `P`, `M`, `r` | sort by processor, by memory, turn the order round |
| `/` | find by name, session, piece or process id |
| `t` | as a tree, or as a table again |
| `space`, or a click | choose a program, or let it go |
| `x` | end the chosen programs, after a question |
| `f` | force those that didn't end, after another question |
| `a` | choose a program with all that it started, or let them go. It shows the tree, and the search goes |
| `esc` | let go of what is chosen, then of the search |
| `?` | the keys |
| `q`, `F10`, `ctrl+c` | close. The guard goes on |

It looks again every 2 seconds. The rows stay in their place for 10 seconds after a key or a move of the mouse, so that none slips away under the cursor.

`phtop --below NUMBER` shows only what the program with that process id started.

## Ending programs

1. Choose one or more with `space`, or with `a` a program and all that it started, for example a browser with its tabs. Then press `x`.
2. A box names each of them with its process id, many with the same name in 1 line, and says so if an agent is at work in it or if others may still use it. It shows 4 digits. Only when you type these 4 digits do the programs end. Any other key cancels.
3. Each gets the normal signal to end, so it can still save its work. After 3 seconds phtop says which ended and which stayed. For those that stayed, `f` asks once more and then forces them, and what they hadn't saved is lost.

- **1 row can be more than 1 program.** A row such as `rustc, 6` ends only the 1 program that the box names, and the others get no signal. The tree (`t`) shows each of them in a row of its own.
- phtop looks at each program again right before its signal. It skips it if it is another program by now, or if its name, its session or a warning has changed. Only the warning of an agent that got its signal in the same answer may be gone.
- Some can't be chosen: what belongs to macOS, to another user or to ph itself, the phantom with all it started, a program with an agent running below it, and whatever phtop isn't sure of. Nor can the first program of a pane, unless it is the agent: close the pane in ph.
- `x` and `f` work only when you opened phtop with `C-a T`. The answer has to be yours, and ph lets agents type nothing into a pane that asks for permission.
- It needs ph in Ghostty or in Apple's Terminal. In iTerm2 you see the box but can't answer it, since ph can't tell there who types.

## The guard

The guard belongs to `ph heavy`, the command by which agents start builds and test suites one after another.

- **While memory is short,** new runs of `ph heavy` wait, and until it has been enough for 3 minutes. Short means that macOS calls its memory critical, or that the largest program of macOS or another user has 28 GB or more, which the guard looks at every 5 minutes. A mere warning of macOS holds nothing. After 5 minutes of waiting 1 run at a time may go. What runs already goes on.
- **It writes to your phantom,** the leading session of ph, when that program has been so large for 5 minutes, when macOS says that memory is critical, and when the guard couldn't measure for 5 minutes in a row. Each is said once until it's over, and at most once an hour. It also writes the result of its trial.
- **It begins with a trial.** The trial ends after 60 minutes or 15 minutes of holding, and then the guard only records. You decide what it does from there:

```sh
/usr/bin/python3 ~/.ph/plugins/phtop/guard.py --set on      # or off, or trial
```

## What it reads, keeps and sends

- It reads the names of programs, their process ids, when they began and what started them, the path of their files, and their processor time, memory and disk use. For some it compares the folder they work in, and keeps nothing of it. From ph it reads the names of the sessions, their state and what each works on. For the session of an agent it also looks at the files in which Claude Code and Copilot note their process ids. It reads no command line and no environment, since those can hold a password or a token.
- The guard keeps its numbers for 14 days in `~/.ph/plugins-data/phtop`. They hold names of programs and sessions, and phtop sends them nowhere. But the guard's messages to the phantom name the largest programs and the resting sessions with their memory, and what an agent reads goes to the maker of its model.
- Once a minute the guard opens a connection to github.com and api.anthropic.com and closes it, to see how long that takes. It sends nothing over it. The screen makes no connection.

## What it doesn't do

- **It ends nothing by itself.** The guard ends no program, and an agent isn't meant to end one with it.
- **It doesn't slow or stop a build that runs.** The guard only lets new ones wait, and only those that start through `ph heavy`.
- **It doesn't see everything.** macOS tells a program without administrator rights little about those of other users. phtop shows `?` for their cores until it knows them after a few seconds, and asks `top` for their memory about every 30 seconds.
- **It can't tell every agent's session.** It knows those of Claude Code and Copilot. A Codex session shows as "a Codex".
- There is no settings file and no history of past hours on the screen.

**Take care:** 1 person has used it so far, on 1 Mac.

## How it is checked

```sh
make lint           # needs ruff and shellcheck
make test           # the rules of the guard, under a minute
make test-screen    # the rules of the screen, and the real screen over programs that the check starts itself
make test-end       # ending programs, in a ph of its own. Needs a built clone of phactory: PH_SRC=FOLDER, ../phactory if you don't say one
make test-all       # the guard with the real ph heavy, up to 9 minutes. Needs ph
make test-key       # the plugin's key in a ph of its own. Needs the same
make test-plugin    # ph takes the plugin in, restarts and lets it go. Needs the same
```

The checks end only programs that they started themselves, and nothing of them reaches your real sessions. `make test-all` looks at the real load of your Mac, so it needs a Mac that has room.

## License

[Apache-2.0](LICENSE). [NOTICE](NOTICE) says what comes from others.
