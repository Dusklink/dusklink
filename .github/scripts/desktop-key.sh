#!/usr/bin/env bash
set -euo pipefail

# Hash tracked paths and blob IDs, including renames. Windows ships the docs.
paths=(. ':!website' ':!.github/workflows/website.yml' ':!server/tests' ':!compose.yaml' ':!server/Dockerfile*')
case "$1" in
  macos) paths+=(':!docs' ':!*.md' ':!*.ps1' ':!installer/windows.nsi' ':!Start-Web.cmd') ;;
  windows) paths+=(':!build-macos.sh' ':!installer/Info.plist') ;;
  *) exit 2 ;;
esac

key=$({
  # Windows shells may uppercase environment variable names.
  echo "${ImageOS:-${IMAGEOS:-$RUNNER_OS}} ${ImageVersion:-${IMAGEVERSION:-}}"
  rustc -Vv
  git ls-files --stage -- "${paths[@]}"
} | git hash-object --stdin)
echo "key=$key" >> "$GITHUB_OUTPUT"
