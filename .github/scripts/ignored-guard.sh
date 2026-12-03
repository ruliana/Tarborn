#!/usr/bin/env bash
# Fails if a test is still ignored for a step that is finished.
#
# Tests written ahead of their code carry #[ignore = "W3.1"]: workstream W3,
# test 1. A workstream is finished when its tag (for example "W3") is listed
# in .github/finished-steps.txt, one per line; from then on any test still
# ignored with a tag that starts "W3." (or is exactly "W3") fails CI.
set -euo pipefail
cd "$(dirname "$0")/../.."
finished=$(grep -vE '^\s*(#|$)' .github/finished-steps.txt || true)
status=0
for step in $finished; do
  hits=$(grep -rnE --include='*.rs' "#\[ignore = \"${step}(\.[0-9A-Za-z_.]*)?\"" crates || true)
  if [ -n "$hits" ]; then
    echo "Tests still ignored for finished step $step:"
    echo "$hits"
    status=1
  fi
done
exit $status
