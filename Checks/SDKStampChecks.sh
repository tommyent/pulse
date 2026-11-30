#!/bin/zsh
set -euo pipefail
cd "$(dirname "$0")/.."
check_stamp() (
    local linked_min="$1" observed_sdk="$2" observed_min="$3" stamped=0
    xcrun() {
        if [[ "$*" == "--sdk macosx --show-sdk-version" ]]; then print 27.0
        elif [[ "$2" == -show-build ]]; then
            if (( stamped )); then
                [[ -z "$observed_min" ]] || print "    minos $observed_min"
                [[ -z "$observed_sdk" ]] || print "      sdk $observed_sdk"
            else
                [[ -z "$linked_min" ]] || print "    minos $linked_min"
                print "      sdk $linked_min"
            fi
        elif [[ "$2" == -set-build-version && "$3" == macos && "$4" == "$linked_min" && "$5" == 27.0 ]]; then
            stamped=1
        else
            return 1
        fi
    }
    set -- /tmp/fixture-Pulse
    source scripts/stamp-sdk.sh
)
check_stamp 14.0 27.0 14.0 > /dev/null
check_stamp 26.0 27.0 26.0 > /dev/null
if check_stamp 14.0 14.0 14.0 > /dev/null 2>&1; then print -u2 'Accepted a stale SDK'; exit 1; fi
if check_stamp 14.0 27.0 26.0 > /dev/null 2>&1; then print -u2 'Accepted a changed deployment target'; exit 1; fi
if check_stamp 14.0 27.0 '' > /dev/null 2>&1; then print -u2 'Accepted a missing stamped deployment target'; exit 1; fi
if check_stamp '' 27.0 14.0 > /dev/null 2>&1; then print -u2 'Accepted a missing linked deployment target'; exit 1; fi
if check_stamp 14.0 '' 14.0 > /dev/null 2>&1; then print -u2 'Accepted a missing SDK'; exit 1; fi
print 'SDK stamp checks passed: current SDK and deployment target preserved'
