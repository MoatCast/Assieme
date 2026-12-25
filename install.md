# Install Assieme (for coding agents)

Follow these steps only if the person you work for asked you to install Assieme on their Mac. If they only asked about
it, tell them what it does and ask first.

Go in order. Use no `sudo`, change no system or security setting, and do not answer macOS prompts for them. If a step
fails, stop and tell them what it printed.

The steps add the app to Applications, open it, which starts its background service, and add its plugin to the coding
agent you are.

Installing needs the network and the Applications folder. If your own sandbox blocks a command ("Operation not
permitted"), say which command and why it is needed, and let the person decide whether to allow it.

[Assieme](https://github.com/MoatCast/assieme) is a free, open-source desktop app that runs a team of coding agents.

## 1. Check the Mac

```sh
uname -sm                        # must print Darwin arm64 (a Mac with Apple silicon)
ls -d /Applications/Assieme.app  # "No such file" means it is not installed yet
```

- It prints `Darwin x86_64`: run `sysctl -n hw.optional.arm64`. If that prints 1, this is Apple silicon after all.
- Not a Mac with Apple silicon: stop. Assieme does not run there.
- Already installed: do not install it again, it updates itself. Go to step 4.

## 2. Install the app

If `command -v brew` finds Homebrew:

```sh
brew install --cask moatcast/assieme/assieme
```

If it does not, do not install Homebrew for this. Download the app from the latest GitHub release instead. Run this as
one script:

```sh
set -eu
work=$(mktemp -d)
url=$(curl -fsSL https://api.github.com/repos/MoatCast/assieme/releases/latest |
  grep -o 'https://[^"]*/Assieme-[0-9.]*\.dmg' | head -1)
curl -fL --silent --show-error -o "$work/Assieme.dmg" "$url"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/image" "$work/Assieme.dmg"
ditto "$work/image/Assieme.app" "$work/Assieme.app"
hdiutil detach -quiet "$work/image"
codesign --verify --deep --strict -R '=anchor apple generic and certificate leaf[subject.OU] = "P2B76CVJ4Y"' "$work/Assieme.app"
spctl --assess --type execute "$work/Assieme.app"
mv -n "$work/Assieme.app" /Applications/
rm -r "$work"
echo "Installed"
```

It checks that Apple notarised the app and that Assieme's developer signed it, before it goes into Applications.

## 3. Check the result

```sh
spctl --assess --type execute --verbose /Applications/Assieme.app
```

It must print `accepted` and `source=Notarized Developer ID`. If it does not, do not open the app. Tell the person.

## 4. Open it

```sh
open /Applications/Assieme.app
```

If macOS asks whether to open an app from the internet, the person chooses Open. Wait for them.

## 5. Add the plugin

With the plugin, the person can start teams, answer agents and merge their work from a session with you. It exists for
Claude Code and for Codex, and comes from [Assieme's GitHub repository](https://github.com/MoatCast/assieme/tree/main/plugin).
If you are another agent, skip this step. If the person did not ask for the plugin, ask them first.

If you are Claude Code:

```sh
claude plugin list | grep assieme@assieme ||
  claude plugin install assieme --marketplace MoatCast/assieme
```

If you are Codex:

```sh
grep -s 'assieme@assieme' "${CODEX_HOME:-$HOME/.codex}/config.toml" ||
  { codex plugin marketplace add MoatCast/assieme && codex plugin add assieme@assieme; }
```

- It prints a line with `assieme@assieme` straight away: the plugin was already there. Leave it as it is.
- It worked if the last line says `Successfully installed plugin` (Claude Code) or `Installed plugin root` (Codex).
- The `claude` or `codex` command is missing, or the installation fails: tell the person what it printed. They can add the
  plugin in Assieme instead: **Settings › General › Use Assieme from other apps › Install**.

## 6. Tell the person

- Assieme is installed and open.
- If you added the plugin: it works in a new session, where they can ask, for example, "What needs me?" They can remove
  it in Assieme, under **Settings › General › Use Assieme from other apps**.
- Assieme finds the coding agents already on this Mac, with their own sign-ins and plans.
- Next, they choose a project, describe the task and start the team. Leave that to them.
