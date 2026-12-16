#!/bin/sh
set -eu

source_dir=$1
destination=$2

mkdir -p "$destination/pax/src"
cp "$source_dir/VERSION" "$destination/"
cp -R "$source_dir/explainer" "$source_dir/mathlib" "$destination/"
cp "$source_dir/pax/README.md" "$source_dir/pax/project.toml" "$destination/pax/"
cp -R "$source_dir/pax/tests" "$destination/pax/"
for entry in "$source_dir"/pax/src/*; do
    case "${entry##*/}" in
        demo) continue ;;
    esac
    cp -R "$entry" "$destination/pax/src/"
done
