# Install Assieme (for coding agents)

You are a coding agent, and the person you work for asked you to install Assieme on their Mac. Follow these steps in
order. Use no `sudo`, change no system or security setting, and do not answer macOS prompts for them. If a step fails,
stop and tell them what it printed.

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

Then tell the person:

- Assieme is installed and open. If macOS asks whether to open an app from the internet, choosing Open is up to them.
- Assieme finds the coding agents already on this Mac, with their own sign-ins and plans.
- Next, they choose a project, describe the task and start the team. Leave that to them.
