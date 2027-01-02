#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Checks around the published Docker images: both architectures, one digest, and
# the floating tags that a release may move. Uses only bash, git, jq and coreutils.
set -euo pipefail

# The major that owns `latest`. The 9.x branch holds the same constant.
# docs/rust-rewrite/RENAME-CHECKLIST.md lists the steps for moving it.
readonly LATEST_MAJOR=10

check_manifest_arches() {
  if (( $# > 2 )); then
    echo "usage: image-tags.sh check-manifest-arches [tag [expected-digest]]" >&2
    return 2
  fi
  local tag="${1:-<image>}"
  local has_expected=0
  local expected=""
  if (( $# == 2 )); then
    has_expected=1
    expected="$2"
  fi

  jq -s -r \
    --arg tag "$tag" \
    --arg has_expected "$has_expected" \
    --arg expected "$expected" '
    if length != 1 then
      ("error: the standard input is not a JSON index\n" | halt_error(1))
    else
      .[0] as $raw
      | (if ($raw | type) == "object" then $raw else {} end) as $index
      | (
          [
            ($index.manifests | if type == "array" then . else [] end)[]
            | select(type == "object")
            | .platform
            | select(type == "object")
            | select((.os | type) == "string" and .os != "unknown")
            | "\(.os)/\(if (.architecture | type) == "string" then .architecture else "" end)"
          ] | unique
        ) as $platforms
      | (if ($platforms | length) == 0 then "no platform manifests" else ($platforms | join(", ")) end) as $found
      | (["linux/amd64", "linux/arm64"] - $platforms) as $missing
      | [
          if ($missing | length) > 0 then
            "\($tag) is missing \($missing | join(", "))"
          else empty end,
          if $has_expected == "1" then
            ($index.digest | if type == "string" then . else "" end) as $actual
            | if (($expected | startswith("sha256:")) | not) or $actual != $expected then
                "\($tag) is \(if $actual == "" then "an index without a digest" else $actual end), expected \(if $expected == "" then "a digest" else $expected end)"
              else empty end
          else empty end
        ] as $problems
      | "\($tag): \($found)",
        ($problems[] | "::error::\(.)"),
        (if ($problems | length) > 0 then ("" | halt_error(1)) else empty end)
    end
  '
}

release_aliases() {
  if (( $# > 1 )); then
    echo "usage: image-tags.sh release-aliases [remote]" >&2
    return 2
  fi
  local remote="${1:-origin}"

  if [[ -z ${GITHUB_EVENT_NAME+x} ]]; then
    echo "error: 'GITHUB_EVENT_NAME' is not set" >&2
    return 1
  fi
  if [[ -z ${GITHUB_REF+x} ]]; then
    echo "error: 'GITHUB_REF' is not set" >&2
    return 1
  fi

  local event="$GITHUB_EVENT_NAME"
  local reference="$GITHUB_REF"
  local stable_re='^refs/tags/v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
  if [[ $event != "push" || ! $reference =~ $stable_re ]]; then
    return 0
  fi

  local remote_output
  local rc=0
  remote_output=$(timeout 120 git ls-remote --refs --tags "$remote") || rc=$?
  if (( rc != 0 )); then
    printf 'error: git ls-remote exited %d\n' "$rc" >&2
    return 1
  fi

  printf '%s' "$remote_output" | jq -R -s -r \
    --arg ref "$reference" \
    --argjson latest_major "$LATEST_MAJOR" '
    def parse:
      capture("^refs/tags/v(?<maj>0|[1-9][0-9]*)\\.(?<min>0|[1-9][0-9]*)\\.(?<pat>0|[1-9][0-9]*)$")
      | [.maj, .min, .pat | tonumber];

    ($ref | parse) as $ver
    | (
        [
          split("\n")[]
          | select(contains("\t"))
          | (split("\t") | .[1:] | join("\t"))
          | try parse catch empty
        ] | unique
      ) as $releases
    | if ($releases | any(. == $ver)) | not then
        ("error: The release tag is missing from origin. No floating tag was changed.\n" | halt_error(1))
      else
        $ver[0] as $maj
        | $ver[1] as $min
        | (
            (if $maj == $latest_major then [[1, "latest"]] else [] end)
            + [[1, ($maj | tostring)], [2, "\($maj).\($min)"]]
          )
        | .[]
        | .[0] as $depth
        | .[1] as $alias
        | select(([$releases[] | select(.[:$depth] == $ver[:$depth])] | max) == $ver)
        | $alias
      end
  '
}

main() {
  local cmd="${1:-}"
  if [[ -z $cmd ]]; then
    echo "usage: image-tags.sh <check-manifest-arches|release-aliases> ..." >&2
    return 2
  fi
  shift
  case "$cmd" in
    check-manifest-arches) check_manifest_arches "$@" ;;
    release-aliases) release_aliases "$@" ;;
    *)
      printf 'error: unknown command %s\n' "$cmd" >&2
      return 2
      ;;
  esac
}

main "$@"
