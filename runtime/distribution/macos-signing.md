<!-- Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE. -->
# macOS release signing and notarization

`app/scripts/release.sh` signs and notarises the runtime with the rest of the app, on the Mac that makes the release.
Its header lists the certificate, notarytool profile and updater key it needs. Local builds use ad-hoc signing.

The signature uses the stable identifier `dev.assieme.core`. The executable has
a bound Info.plist naming **Assieme Core** and explaining privacy requests made
by terminal programs. Existing Assieme.app grants do not transfer. Grants to
ad-hoc builds may need to be granted again on the first Developer ID release.
Keep the signing team and identifier stable across updates. This does not
guarantee that macOS's session-scoped permissions stop prompting.

The hardened-runtime entitlement
`com.apple.security.cs.allow-dyld-environment-variables` preserves `DYLD_*`
for terminal programs. It does not disable library validation for core itself,
nor override restrictions in Apple-protected child programs. Core needs no JIT,
debugging or unsigned-memory exceptions. Camera, audio-input and Apple Events
entitlements permit user-approved terminal workloads; they do not grant access
without consent. There is no App Sandbox.

`scripts/mac-bundle` assembles **Assieme Core.app** with the same Info.plist as
its executable.

The installer and new `asm update` stage and verify the complete bundle, check
that it runs, then atomically exchange it with the installed bundle. They do
not re-sign, strip, or add quarantine. Entry points in `ASM_INSTALL_DIR` (default
`~/.local/bin`) resolve to the newest bundle at the fixed physical path
`~/.local/share/assieme-core/active/Assieme Core.app`, via the `current` symlink.
Previous bundles are kept aside while their cores or holders run; later installs
reclaim unused previous bundles.
Run `asm update` to complete a bare install with the bundle, even if the version
is already current; the app completes this during its update. Startup never downloads
updates. Updates keep running terminals.

After launchd detachment the core uses a SETEXEC responsibility disclaimer;
each holder does the same. Terminal programs never disclaim: the live holder
must remain their privacy subject across core restarts. Missing SPI falls back
to inherited responsibility with a diagnostic. Existing pre-upgrade holders
cannot be repaired by restarting the core: users must recreate those terminals
if privacy access is broken. Updates never kill them automatically.

## Verification

`release.sh` stops when signing or notarization fails.

For native scratch checks, `tests/it/macos.rs` verifies launchd isolation and the
embedded identity. Compile `crates/assieme-core/tests/macos-dyld.c` with `cc`
for a non-Apple probe: with no arguments it checks that DYLD_LIBRARY_PATH equals
`/assieme-identity-test`; with core PID and caller PID arguments it checks their
coalitions differ. Start only an isolated core with scratch XDG paths and
ASM_SESSION, set that DYLD value on startup, then run the probe using both
`asm exec` and `asm run`. Reject a smoke if its core.log contains
`launchd startup failed`, even if child commands succeed.

These checks do not attempt LAN access or trigger privacy prompts. A GUI Mac
still needs a separately approved Local Network test; these checks cannot prove
prompt wording, System Settings visibility or user-grant persistence.
