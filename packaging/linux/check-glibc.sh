#!/bin/sh
# Says which glibc a Linux program needs, and fails if it is newer than 2.34.
# A program runs only on the glibc it was built with or a newer one, so the
# release is built on AlmaLinux 9 (glibc 2.34) to start on Ubuntu 22.04,
# Debian 12, RHEL 9 and everything newer. A build on a newer system fails here.
#
#   check-glibc.sh target/release/TBCombine
set -eu

program=$1
oldest=2.34

needed=$(objdump -T "$program" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/^GLIBC_//' | sort -uV | tail -n 1)
echo "Needs glibc $needed or newer."
if [ "$(printf '%s\n%s\n' "$oldest" "$needed" | sort -V | tail -n 1)" != "$oldest" ]; then
    echo "It must run on glibc $oldest: build it on AlmaLinux 9 (see the workflows)." >&2
    exit 1
fi
echo "OK on glibc $oldest."
