#!/bin/bash
# Runs the tests without a board. From the root of the project:
#   docker run --rm -v "$PWD:/w" -w /w/firmware/test_app espressif/idf:v5.5.1 ./emulator.sh
set -eo pipefail
out=$(mktemp -d)
idf.py -B "$out" -DSDKCONFIG="$out/sdkconfig" -DSDKCONFIG_DEFAULTS="sdkconfig.defaults;emulator.defaults" build
(cd "$out" && esptool.py --chip esp32s3 merge_bin --fill-flash-size 8MB -o flash.bin @flash_args)
# The tests run again and again; stop after the first round.
timeout 60 qemu-system-xtensa -nographic -machine esp32s3 -drive "file=$out/flash.bin,if=mtd,format=raw" -serial mon:stdio \
  </dev/null >"$out/tests.log" 2>&1 &
while kill -0 $! 2>/dev/null && ! grep -q ' Tests .* Failures' "$out/tests.log"; do sleep 0.5; done
kill $! 2>/dev/null || true
cat "$out/tests.log"
grep -Eq '[1-9][0-9]* Tests 0 Failures' "$out/tests.log"
