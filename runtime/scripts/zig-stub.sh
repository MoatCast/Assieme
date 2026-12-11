#!/bin/sh
# Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
# Stands in for zig when only type-checking (clippy, check), here or for the Linux
# targets: leaves an empty libghostty-vt where the build script looks. Nothing links.
#   ZIG=$PWD/scripts/zig-stub.sh cargo check --all-targets
while [ $# -gt 0 ]; do
    [ "$1" = --prefix ] && prefix=$2
    shift
done
mkdir -p "$prefix/lib"
: >"$prefix/lib/libghostty-vt.a"
