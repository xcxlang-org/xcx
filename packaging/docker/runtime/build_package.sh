#!/usr/bin/env bash
set -Ee -o pipefail
umask 077

target_platform=
source_revision=
output_dir=
evidence_dir=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h)
            printf '%s\n' 'Usage: bash build_package.sh [--platform linux/amd64|linux/arm64] [--source-revision FULL_SHA] [--output DIR] [--evidence-dir DIR]'
            exit 0 ;;
        --platform|--source-revision|--output|--evidence-dir)
            [ "$#" -ge 2 ] && [ -n "$2" ] || { printf 'Missing value for %s\n' "$1" >&2; exit 2; }
            case "$1" in
                --platform) target_platform=$2 ;;
                --source-revision) source_revision=$2 ;;
                --output) output_dir=$2 ;;
                --evidence-dir) evidence_dir=$2 ;;
            esac
            shift 2 ;;
        *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
    esac
done

native_system=$(uname -s)
case "$native_system" in Linux|Darwin) ;; *) printf '%s\n' 'Use build_package.ps1 on Windows.' >&2; exit 2 ;; esac
case "$(uname -m)" in x86_64|amd64) native_arch=amd64 ;; aarch64|arm64) native_arch=arm64 ;; *) printf '%s\n' 'Unsupported native architecture.' >&2; exit 2 ;; esac
target_platform=${target_platform:-linux/$native_arch}
if [ "$target_platform" != "linux/$native_arch" ]; then printf '%s\n' 'The platform must match the native host; build the other archive on a matching machine.' >&2; exit 2; fi
if [ -n "$source_revision" ] && ! [[ "$source_revision" =~ ^([a-fA-F0-9]{40}|[a-fA-F0-9]{64})$ ]]; then printf '%s\n' 'Source revision must be a full Git SHA.' >&2; exit 2; fi
for dependency in docker bash curl jq gzip tar od mktemp; do
    command -v "$dependency" >/dev/null 2>&1 || { printf 'Required command is missing: %s\n' "$dependency" >&2; exit 1; }
done
if [ "$native_system" = Darwin ]; then hash_command=(shasum -a 256); else hash_command=(sha256sum); fi
command -v "${hash_command[0]}" >/dev/null 2>&1 || { printf '%s\n' 'SHA-256 utility is missing.' >&2; exit 1; }
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
project_root=$(cd "$script_dir/../../.." && pwd -P)
checker="$project_root/tools/docker/runtime/check_runtime.sh"
version=$(tr -d '[:space:]' < "$project_root/lib/VERSION")
[[ "$version" =~ ^[0-9][a-zA-Z0-9._-]{0,63}$ ]] || { printf '%s\n' 'Invalid lib/VERSION for an archive name.' >&2; exit 1; }
artifact_name="xcx-runtime-$version-linux-$native_arch.tar.gz"
output_dir=${output_dir:-$script_dir/dist}
[ ! -e "$output_dir/$artifact_name" ] || { printf 'Archive already exists: %s/%s\n' "$output_dir" "$artifact_name" >&2; exit 1; }
[ -f "$checker" ] && [ -f "$project_root/tests/fixtures/docker/runtime.xcx" ] || { printf '%s\n' 'Runtime qualification inputs are missing.' >&2; exit 1; }
owner=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
evidence_dir=${evidence_dir:-$project_root/temp/docker-runtime-package/$owner}
mkdir -p -- "$output_dir" "$evidence_dir"
output_dir=$(cd "$output_dir" && pwd -P)
evidence_dir=$(cd "$evidence_dir" && pwd -P)
archive_path="$output_dir/$artifact_name"
stage=$(mktemp -d "$output_dir/.xcx-runtime-package.XXXXXXXX")
printf '%s\n' "$owner" > "$stage/owner"
temporary_tag="xcx-runtime-build:$owner"
release_tag="xcx-runtime:$version-linux-$native_arch"
built_image_id=
loaded_image_id=
previous_release_id=
release_tag_changed=false
published=false
package_written=false
failure_message=

fail() { failure_message=$1; printf '[FAIL] %s\n' "$failure_message" >&2; exit 1; }

run() {
    local step=$1 timeout_seconds=$2 child started elapsed next_progress=30 command_status attempt
    shift 2
    "$@" > "$evidence_dir/$step.stdout.log" 2> "$evidence_dir/$step.stderr.log" &
    child=$!
    started=$SECONDS
    while kill -0 "$child" 2>/dev/null; do
        elapsed=$((SECONDS - started))
        if [ "$elapsed" -ge "$timeout_seconds" ]; then
            kill -TERM "$child" 2>/dev/null || true
            for ((attempt=0; attempt<150; attempt++)); do kill -0 "$child" 2>/dev/null || break; sleep 0.2; done
            kill -KILL "$child" 2>/dev/null || true
            wait "$child" 2>/dev/null || true
            fail "$step exceeded its time limit; inspect $evidence_dir"
        fi
        if [ "$elapsed" -ge "$next_progress" ]; then printf '%s is running (%s s); logs: %s\n' "$step" "$elapsed" "$evidence_dir"; next_progress=$((next_progress + 30)); fi
        sleep 0.2
    done
    if wait "$child"; then command_status=0; else command_status=$?; fi
    if [ "$command_status" -ne 0 ]; then tail -n 20 "$evidence_dir/$step.stderr.log" >&2; fail "$step exited $command_status; inspect $evidence_dir"; fi
}

inspect_image() {
    docker image inspect "$1" --format '{{.Id}}'
}

finish() {
    local result=$? child tag_id cleanup_failed=0 attempt
    trap - EXIT ERR INT TERM
    set +e
    for child in $(jobs -pr); do
        kill -TERM "$child" 2>/dev/null
        for ((attempt=0; attempt<150; attempt++)); do kill -0 "$child" 2>/dev/null || break; sleep 0.2; done
        kill -KILL "$child" 2>/dev/null
        wait "$child" 2>/dev/null
    done
    if [ "$published" != true ] && [ "$release_tag_changed" = true ]; then
        tag_id=$(inspect_image "$release_tag" 2>/dev/null)
        if [ "$tag_id" = "$built_image_id" ] || { [ -n "$loaded_image_id" ] && [ "$tag_id" = "$loaded_image_id" ]; }; then
            if [ -n "$previous_release_id" ]; then docker image tag "$previous_release_id" "$release_tag"; else docker image rm "$release_tag" >/dev/null; fi
            [ "$?" = 0 ] || cleanup_failed=1
        else
            printf '%s\n' 'Release tag changed outside this run; leaving it untouched.' >&2
            cleanup_failed=1
        fi
    fi
    if [ -n "$built_image_id" ]; then
        tag_id=$(inspect_image "$temporary_tag" 2>/dev/null)
        if [ "$tag_id" = "$built_image_id" ]; then docker image rm "$temporary_tag" >/dev/null || cleanup_failed=1
        else printf '%s\n' 'Temporary image tag ownership changed; leaving it untouched.' >&2; cleanup_failed=1; fi
    fi
    if [ -d "$stage" ] && [ ! -L "$stage" ] && [ "$(cat "$stage/owner")" = "$owner" ]; then rm -rf -- "$stage" || cleanup_failed=1
    else printf '%s\n' 'Refusing to remove an unowned staging directory.' >&2; cleanup_failed=1; fi
    if [ "$cleanup_failed" -ne 0 ]; then result=1; printf '%s\n' '[FAIL] Package cleanup failed.' >&2; fi
    if [ "$result" -ne 0 ] && [ "$package_written" = true ]; then
        jq '.status = "failed"' "$evidence_dir/package.json" > "$evidence_dir/package.failed.json" &&
            mv -- "$evidence_dir/package.failed.json" "$evidence_dir/package.json"
    fi
    if [ "$result" -ne 0 ]; then printf '%s\n' "${failure_message:-Package creation failed or was interrupted.}" > "$evidence_dir/failure.txt"; fi
    exit "$result"
}
trap finish EXIT
trap 'failure_message="Command failed at line $LINENO"' ERR
trap 'failure_message="Package creation interrupted"; exit 130' INT
trap 'failure_message="Package creation terminated"; exit 143' TERM

if [ -z "${DOCKER_CONTEXT:-}" ] && [ -n "${DOCKER_HOST:-}" ]; then case "$DOCKER_HOST" in unix://*) ;; *) fail 'A local Docker daemon is required.' ;; esac; fi
run context 30 docker context inspect
jq -e '.[0].Endpoints.docker.Host | startswith("unix://")' "$evidence_dir/context.stdout.log" >/dev/null || fail 'A local Docker context is required.'
context_name=$(jq -er '.[0].Name' "$evidence_dir/context.stdout.log")
run daemon 30 docker info --format '{{json .}}'
jq -e --arg arch "$native_arch" '.OSType == "linux" and (if .Architecture == "x86_64" then "amd64" elif .Architecture == "aarch64" then "arm64" else .Architecture end) == $arch' "$evidence_dir/daemon.stdout.log" >/dev/null || fail 'Docker daemon architecture must match the native host.'
run builders 30 docker buildx ls --format '{{json .}}'
jq -se --arg name "$context_name" 'map(select(.Name == $name)) | length > 0 and all(.[]; .Driver == "docker" and all(.Nodes[]; .Endpoint == $name))' "$evidence_dir/builders.stdout.log" >/dev/null || fail 'The current context must have its local built-in Docker builder.'
run versions 30 docker version --format '{{json .}}'
run compose 30 docker compose version
printf 'Building XCX %s for %s. Evidence: %s\n' "$version" "$target_platform" "$evidence_dir"
run build 3300 env BUILDX_METADATA_PROVENANCE=max BUILDX_METADATA_WARNINGS=1 docker buildx build \
    --builder "$context_name" --file "$script_dir/Dockerfile" --platform "$target_platform" \
    --build-arg "XCX_VERSION=$version" --build-arg "SOURCE_REVISION=$source_revision" \
    --metadata-file "$evidence_dir/build-metadata.json" --tag "$temporary_tag" \
    --progress plain --provenance=false --sbom=false --load "$project_root"
run built-image 30 docker image inspect "$temporary_tag"
built_image_id=$(jq -er '.[0].Id' "$evidence_dir/built-image.stdout.log")
run previous-image 30 docker image ls --no-trunc --quiet "$release_tag"
previous_release_id=$(cat "$evidence_dir/previous-image.stdout.log")
if [ -n "$previous_release_id" ] && ! [[ "$previous_release_id" =~ ^sha256:[a-f0-9]{64}$ ]]; then fail 'Unexpected previous image identity.'; fi
run tag 30 docker image tag "$built_image_id" "$release_tag"
release_tag_changed=true
run save 300 docker image save --output "$stage/image.tar" "$release_tag"
tar -xOf "$stage/image.tar" manifest.json > "$evidence_dir/archive-manifest.json"
config_entry=$(jq -er --arg tag "$release_tag" 'select(length == 1 and .[0].RepoTags == [$tag]) | .[0].Config' "$evidence_dir/archive-manifest.json")
if [[ "$config_entry" =~ ^blobs/sha256/([a-f0-9]{64})$ ]] || [[ "$config_entry" =~ ^([a-f0-9]{64})\.json$ ]]; then config_digest="sha256:${BASH_REMATCH[1]}"; else fail 'Unexpected Docker archive config path.'; fi
tar -xOf "$stage/image.tar" "$config_entry" > "$evidence_dir/archive-config.json"
jq -e --arg arch "$native_arch" --arg version "$version" '.os == "linux" and .architecture == $arch and .config.Labels["org.opencontainers.image.version"] == $version' "$evidence_dir/archive-config.json" >/dev/null || fail 'Saved archive platform/version mismatch.'
gzip -n -c "$stage/image.tar" > "$stage/$artifact_name"
gzip -t "$stage/$artifact_name"
run load 300 docker image load --input "$stage/$artifact_name"
run loaded-image 30 docker image inspect "$release_tag"
loaded_image_id=$(jq -er '.[0].Id' "$evidence_dir/loaded-image.stdout.log")
printf 'Checking the image imported from the compressed archive.\n'
run qualification 300 bash "$checker" --image "$loaded_image_id" --platform "$target_platform" --report "$evidence_dir/qualification.json"
jq -e --arg image "$loaded_image_id" '.status == "passed" and .image_id == $image and (.checks | length == 8)' "$evidence_dir/qualification.json" >/dev/null || fail 'Qualification report does not match the imported image.'
archive_sha256=$("${hash_command[@]}" "$stage/$artifact_name" | awk '{print $1}')
jq -n --arg version "$version" --arg platform "$target_platform" --arg archive "$artifact_name" \
    --arg digest "$archive_sha256" --arg config "$config_digest" --arg image "$loaded_image_id" \
    --arg built "$built_image_id" --arg tag "$release_tag" --arg revision "$source_revision" \
    '{schema: 1, status: "passed", version: $version, platform: $platform, archive: $archive,
      archive_sha256: $digest, image_config_digest: $config, image_store_id: $image,
      built_image_store_id: $built, image_tag: $tag, source_revision: $revision}' > "$evidence_dir/package.json"
package_written=true
ln -- "$stage/$artifact_name" "$archive_path" || fail 'Cannot publish archive without replacing an existing file.'
published=true
printf 'Package ready: %s\nLocal image: %s\nEvidence: %s\n' "$archive_path" "$release_tag" "$evidence_dir"
