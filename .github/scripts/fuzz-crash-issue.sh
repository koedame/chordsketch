#!/usr/bin/env bash
# Leave a trace of a fuzzer crash that outlives the workflow run.
#
# For each fuzz target that crashed, opens an issue titled "Fuzzing found a
# crash in the <parser>", or adds a comment to the open one with that exact
# title. It never closes an issue: a night without a crash does not mean the
# input was fixed. The pull request that fixes the crash closes it
# (`Closes #N`), or a maintainer does.
#
# The line `No fuzz crash issue is open.` is printed only when no target
# crashed, no such issue is open and every fuzz job finished successfully, so a
# night where a fuzzer never ran does not look clean.
#
# Environment: GH_TOKEN, RUN_URL (this run), FUZZ_RESULT (the combined result
# of the fuzz jobs), TARGETS (one `target|parser|crashed` line per target, with
# `true` in the last field when it crashed). The issue carries the link to the
# run and the name of the encrypted artifact and nothing taken from the
# crashing input: this repository is public, and an input that crashes the
# parser is a denial of service until it is fixed.
set -euo pipefail

: "${RUN_URL:?link to the run}"
: "${TARGETS:?one target|parser|crashed line per target}"
FUZZ_RESULT="${FUZZ_RESULT:-}"

issue_body() {
  cat <<BODY
The scheduled fuzzer found an input that crashes the $2 (a panic, an out-of-memory abort or an input that never finishes): [run]($RUN_URL).

The input and the fuzzer output are not published. They are in the artifact \`fuzz-$1-crash\` of that run, encrypted with the age public key in \`.github/fuzz-crash-recipient.txt\`; only the holder of the private key can read it. The log shows the kind, size and SHA-256 of each input. Actions keeps the artifact only for the repository's retention period, so fetch it before it expires.

This issue is not closed automatically: a later run that does not crash does not mean the input was fixed. The pull request that fixes the crash closes it (\`Closes #N\`) and adds a regression test; a later crash is added here as a comment.
BODY
}

clean=true
while IFS='|' read -r target parser crashed; do
  [ -n "$target" ] || continue
  title="Fuzzing found a crash in the $parser"
  number=$(gh issue list --state open --search "in:title \"$title\"" \
    --json number,title \
    | jq -r --arg t "$title" 'map(select(.title == $t)) | first | .number // empty')

  if [ "$crashed" = "true" ]; then
    clean=false
    if [ -z "$number" ]; then
      gh issue create --title "$title" --body "$(issue_body "$target" "$parser")" \
        --label type:bug --label priority:high < /dev/null
    else
      gh issue comment "$number" --body "The fuzzer crashed again: [run]($RUN_URL)." < /dev/null
      echo "Commented on #$number"
    fi
  elif [ -n "$number" ]; then
    clean=false
    echo "A fuzz crash issue is still open: #$number"
  fi
done <<< "$TARGETS"

if [ "$FUZZ_RESULT" != "success" ]; then
  echo "The fuzz jobs ended with '$FUZZ_RESULT'."
elif [ "$clean" = "true" ]; then
  echo "No fuzz crash issue is open."
fi
